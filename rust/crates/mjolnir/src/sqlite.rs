//! Minimal read-only SQLite file-format reader (pure Rust).
//!
//! Replaces the C++ `Sqlite3` wrapper (`src/mjolnir/sqlite3.cc`) for reading the admin and
//! timezone databases. It walks table b-trees directly (header, interior/leaf table pages,
//! overflow chains, record format), resolves tables through `sqlite_master`, and returns rows in
//! rowid order. There is no SQL engine: callers filter and sort the scanned rows themselves.
//!
//! Unsupported, and rejected with an error: UTF-16 databases, `WITHOUT ROWID` tables, and
//! databases with an uncheckpointed `-wal` file.

use std::fs::File;
use std::path::Path;

use memmap2::Mmap;

use crate::error::{MjolnirError, Result};

const HEADER_MAGIC: &[u8; 16] = b"SQLite format 3\0";
/// Guard against corrupt files with cyclic page pointers.
const MAX_BTREE_DEPTH: usize = 64;

fn corrupt(msg: impl Into<String>) -> MjolnirError {
    MjolnirError::Runtime(format!("sqlite: {}", msg.into()))
}

/// One column value, as `sqlite3_column_type` would classify it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}

impl Value {
    /// The text, when the column type is `SQLITE_TEXT`.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Value::Text(s) => Some(s),
            _ => None,
        }
    }

    /// The integer, when the column type is `SQLITE_INTEGER`.
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Value::Integer(i) => Some(*i),
            _ => None,
        }
    }

    /// The blob, when the column type is `SQLITE_BLOB`.
    pub fn as_blob(&self) -> Option<&[u8]> {
        match self {
            Value::Blob(b) => Some(b),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }
}

/// One table row: its rowid and the declared columns in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub rowid: i64,
    pub values: Vec<Value>,
}

/// One `sqlite_master` entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaEntry {
    pub kind: String,
    pub name: String,
    pub tbl_name: String,
    pub rootpage: u32,
    pub sql: Option<String>,
}

/// A table resolved from the schema: its root page and declared columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub rootpage: u32,
    pub columns: Vec<String>,
    /// Index of the `INTEGER PRIMARY KEY` column (an alias of the rowid), if any.
    pub rowid_alias: Option<usize>,
}

impl Table {
    /// Index of the column with this name (case-insensitive, as in SQL).
    pub fn column_index(&self, name: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|c| c.eq_ignore_ascii_case(name))
    }

    /// The column index, or an error naming the table.
    pub fn require_column(&self, name: &str) -> Result<usize> {
        self.column_index(name)
            .ok_or_else(|| corrupt(format!("table {} has no column {name}", self.name)))
    }
}

/// A read-only, memory-mapped SQLite database.
pub struct Database {
    data: Mmap,
    page_size: usize,
    usable_size: usize,
    page_count: usize,
}

impl std::fmt::Debug for Database {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Database")
            .field("page_size", &self.page_size)
            .field("page_count", &self.page_count)
            .finish_non_exhaustive()
    }
}

/// Read a SQLite varint (1-9 bytes, big-endian, high bit = continuation; 9th byte is 8 bits).
fn read_varint(buf: &[u8], pos: &mut usize) -> Result<i64> {
    let mut v: u64 = 0;
    for i in 0..9 {
        let b = *buf.get(*pos).ok_or_else(|| corrupt("truncated varint"))?;
        *pos += 1;
        if i == 8 {
            v = (v << 8) | u64::from(b);
            return Ok(v as i64);
        }
        v = (v << 7) | u64::from(b & 0x7f);
        if b & 0x80 == 0 {
            return Ok(v as i64);
        }
    }
    Ok(v as i64)
}

fn be_u16(buf: &[u8], pos: usize) -> Result<u16> {
    buf.get(pos..pos + 2)
        .map(|b| u16::from_be_bytes([b[0], b[1]]))
        .ok_or_else(|| corrupt("truncated u16"))
}

fn be_u32(buf: &[u8], pos: usize) -> Result<u32> {
    buf.get(pos..pos + 4)
        .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| corrupt("truncated u32"))
}

/// Decode one record (header of serial types + body) into values.
fn decode_record(payload: &[u8]) -> Result<Vec<Value>> {
    let mut pos = 0usize;
    let header_size = usize::try_from(read_varint(payload, &mut pos)?)
        .map_err(|_| corrupt("bad record header size"))?;
    if header_size > payload.len() {
        return Err(corrupt("record header exceeds payload"));
    }
    let mut types = Vec::new();
    while pos < header_size {
        types.push(read_varint(payload, &mut pos)?);
    }
    let mut body = header_size;
    let mut values = Vec::with_capacity(types.len());
    for t in types {
        let take = |n: usize, body: &mut usize| -> Result<&[u8]> {
            let s = payload
                .get(*body..*body + n)
                .ok_or_else(|| corrupt("record body truncated"))?;
            *body += n;
            Ok(s)
        };
        let int_of = |b: &[u8]| -> i64 {
            // big-endian two's complement of 1..8 bytes
            let mut v: i64 = if b[0] & 0x80 != 0 { -1 } else { 0 };
            for &x in b {
                v = (v << 8) | i64::from(x);
            }
            v
        };
        let value = match t {
            0 => Value::Null,
            1 => Value::Integer(int_of(take(1, &mut body)?)),
            2 => Value::Integer(int_of(take(2, &mut body)?)),
            3 => Value::Integer(int_of(take(3, &mut body)?)),
            4 => Value::Integer(int_of(take(4, &mut body)?)),
            5 => Value::Integer(int_of(take(6, &mut body)?)),
            6 => Value::Integer(int_of(take(8, &mut body)?)),
            7 => {
                let b = take(8, &mut body)?;
                let mut a = [0u8; 8];
                a.copy_from_slice(b);
                Value::Real(f64::from_be_bytes(a))
            }
            8 => Value::Integer(0),
            9 => Value::Integer(1),
            10 | 11 => return Err(corrupt(format!("reserved serial type {t}"))),
            n if n >= 12 && n % 2 == 0 => {
                let len = ((n - 12) / 2) as usize;
                Value::Blob(take(len, &mut body)?.to_vec())
            }
            n if n >= 13 => {
                let len = ((n - 13) / 2) as usize;
                let b = take(len, &mut body)?;
                Value::Text(String::from_utf8_lossy(b).into_owned())
            }
            n => return Err(corrupt(format!("invalid serial type {n}"))),
        };
        values.push(value);
    }
    Ok(values)
}

impl Database {
    /// Open a database file read-only (the C++ `SQLITE_OPEN_READONLY`).
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let file = File::open(path)
            .map_err(|e| MjolnirError::io(format!("sqlite: {}", path.display()), e))?;
        // SAFETY: the file is opened read-only and only read through the map.
        let data = unsafe { Mmap::map(&file) }
            .map_err(|e| MjolnirError::io(format!("sqlite: mmap {}", path.display()), e))?;
        if data.len() < 100 || &data[..16] != HEADER_MAGIC {
            return Err(corrupt(format!(
                "{} is not a SQLite 3 database",
                path.display()
            )));
        }
        let raw_page_size = be_u16(&data, 16)?;
        let page_size = if raw_page_size == 1 {
            65536
        } else {
            usize::from(raw_page_size)
        };
        if page_size < 512 || !page_size.is_power_of_two() {
            return Err(corrupt(format!("invalid page size {page_size}")));
        }
        let read_version = data[19];
        if read_version > 2 {
            return Err(corrupt(format!(
                "unsupported file format read version {read_version}"
            )));
        }
        if read_version == 2 {
            let mut wal = path.as_os_str().to_owned();
            wal.push("-wal");
            if std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0) {
                return Err(corrupt(format!(
                    "{} has an uncheckpointed write-ahead log; checkpoint it first \
                     (`PRAGMA wal_checkpoint(TRUNCATE)`)",
                    path.display()
                )));
            }
        }
        let reserved = usize::from(data[20]);
        let encoding = be_u32(&data, 56)?;
        if encoding != 0 && encoding != 1 {
            return Err(corrupt(format!(
                "unsupported text encoding {encoding} (only UTF-8 is supported)"
            )));
        }
        let usable_size = page_size - reserved;
        let page_count = data.len() / page_size;
        Ok(Database {
            data,
            page_size,
            usable_size,
            page_count,
        })
    }

    fn page(&self, number: u32) -> Result<&[u8]> {
        let n = number as usize;
        if n == 0 || n > self.page_count {
            return Err(corrupt(format!("page {number} out of range")));
        }
        let start = (n - 1) * self.page_size;
        Ok(&self.data[start..start + self.page_size])
    }

    /// Assemble a cell payload of `total` bytes starting at `pos` in `page`, following overflow
    /// pages when the payload does not fit locally (table b-tree leaf rules).
    fn payload(&self, page: &[u8], pos: usize, total: usize) -> Result<Vec<u8>> {
        let u = self.usable_size;
        let x = u - 35;
        let local = if total <= x {
            total
        } else {
            let m = ((u - 12) * 32 / 255) - 23;
            let k = m + ((total - m) % (u - 4));
            if k <= x { k } else { m }
        };
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(
            page.get(pos..pos + local)
                .ok_or_else(|| corrupt("cell payload out of page"))?,
        );
        if local < total {
            let mut next = be_u32(page, pos + local)?;
            let mut guard = 0usize;
            while out.len() < total {
                if next == 0 || guard > self.page_count {
                    return Err(corrupt("broken overflow chain"));
                }
                guard += 1;
                let ov = self.page(next)?;
                next = be_u32(ov, 0)?;
                let n = (total - out.len()).min(u - 4);
                out.extend_from_slice(&ov[4..4 + n]);
            }
        }
        Ok(out)
    }

    /// Visit every row of the table b-tree rooted at `root`, in rowid order.
    fn walk_table(
        &self,
        root: u32,
        depth: usize,
        f: &mut dyn FnMut(i64, Vec<Value>) -> Result<()>,
    ) -> Result<()> {
        if depth > MAX_BTREE_DEPTH {
            return Err(corrupt("b-tree too deep (cyclic pages?)"));
        }
        let page = self.page(root)?;
        let hdr = if root == 1 { 100 } else { 0 };
        let kind = page[hdr];
        let cell_count = usize::from(be_u16(page, hdr + 3)?);
        match kind {
            0x0d => {
                let ptrs = hdr + 8;
                for i in 0..cell_count {
                    let mut pos = usize::from(be_u16(page, ptrs + 2 * i)?);
                    let size = usize::try_from(read_varint(page, &mut pos)?)
                        .map_err(|_| corrupt("bad payload size"))?;
                    let rowid = read_varint(page, &mut pos)?;
                    let payload = self.payload(page, pos, size)?;
                    f(rowid, decode_record(&payload)?)?;
                }
                Ok(())
            }
            0x05 => {
                let right = be_u32(page, hdr + 8)?;
                let ptrs = hdr + 12;
                for i in 0..cell_count {
                    let pos = usize::from(be_u16(page, ptrs + 2 * i)?);
                    let child = be_u32(page, pos)?;
                    self.walk_table(child, depth + 1, f)?;
                }
                self.walk_table(right, depth + 1, f)
            }
            0x02 | 0x0a => Err(corrupt(format!(
                "page {root} is an index b-tree (WITHOUT ROWID tables are not supported)"
            ))),
            k => Err(corrupt(format!(
                "page {root} has invalid b-tree page type {k}"
            ))),
        }
    }

    /// All `sqlite_master` entries in rowid order.
    pub fn schema(&self) -> Result<Vec<SchemaEntry>> {
        let mut out = Vec::new();
        self.walk_table(1, 0, &mut |_, v| {
            let text = |i: usize| v.get(i).and_then(Value::as_text).unwrap_or("").to_string();
            out.push(SchemaEntry {
                kind: text(0),
                name: text(1),
                tbl_name: text(2),
                rootpage: v
                    .get(3)
                    .and_then(Value::as_integer)
                    .and_then(|i| u32::try_from(i).ok())
                    .unwrap_or(0),
                sql: v.get(4).and_then(Value::as_text).map(str::to_string),
            });
            Ok(())
        })?;
        Ok(out)
    }

    /// Resolve a table by name (case-insensitive), parsing its `CREATE TABLE` for column names.
    pub fn table(&self, name: &str) -> Result<Table> {
        let entry = self
            .schema()?
            .into_iter()
            .find(|e| e.kind == "table" && e.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| corrupt(format!("no such table: {name}")))?;
        if entry.rootpage == 0 {
            return Err(corrupt(format!(
                "table {name} is a virtual table and cannot be read"
            )));
        }
        let sql = entry.sql.unwrap_or_default();
        let (columns, rowid_alias, without_rowid) = parse_create_table(&sql)?;
        if without_rowid {
            return Err(corrupt(format!(
                "table {name} is a WITHOUT ROWID table, which is not supported"
            )));
        }
        Ok(Table {
            name: entry.name,
            rootpage: entry.rootpage,
            columns,
            rowid_alias,
        })
    }

    /// Whether a table with this name exists.
    pub fn has_table(&self, name: &str) -> Result<bool> {
        Ok(self
            .schema()?
            .iter()
            .any(|e| e.kind == "table" && e.name.eq_ignore_ascii_case(name)))
    }

    /// Visit every row of `table` in rowid order. Records shorter than the declared column list
    /// (columns added by `ALTER TABLE`) are padded with NULL; the rowid alias column is filled
    /// with the rowid.
    pub fn for_each_row(&self, table: &Table, mut f: impl FnMut(&Row) -> Result<()>) -> Result<()> {
        let ncols = table.columns.len();
        self.walk_table(table.rootpage, 0, &mut |rowid, mut values| {
            values.resize(ncols.max(values.len()), Value::Null);
            if let Some(i) = table.rowid_alias {
                values[i] = Value::Integer(rowid);
            }
            f(&Row { rowid, values })
        })
    }

    /// The row with this rowid (a b-tree seek), if present.
    pub fn get_row(&self, table: &Table, rowid: i64) -> Result<Option<Row>> {
        let mut page_no = table.rootpage;
        for _ in 0..=MAX_BTREE_DEPTH {
            let page = self.page(page_no)?;
            let hdr = if page_no == 1 { 100 } else { 0 };
            let cell_count = usize::from(be_u16(page, hdr + 3)?);
            match page[hdr] {
                0x05 => {
                    let ptrs = hdr + 12;
                    let mut next = be_u32(page, hdr + 8)?;
                    for i in 0..cell_count {
                        let pos = usize::from(be_u16(page, ptrs + 2 * i)?);
                        let mut kpos = pos + 4;
                        let key = read_varint(page, &mut kpos)?;
                        if rowid <= key {
                            next = be_u32(page, pos)?;
                            break;
                        }
                    }
                    page_no = next;
                }
                0x0d => {
                    let ptrs = hdr + 8;
                    for i in 0..cell_count {
                        let mut pos = usize::from(be_u16(page, ptrs + 2 * i)?);
                        let size = usize::try_from(read_varint(page, &mut pos)?)
                            .map_err(|_| corrupt("bad payload size"))?;
                        let id = read_varint(page, &mut pos)?;
                        if id == rowid {
                            let mut values = decode_record(&self.payload(page, pos, size)?)?;
                            values.resize(table.columns.len().max(values.len()), Value::Null);
                            if let Some(a) = table.rowid_alias {
                                values[a] = Value::Integer(rowid);
                            }
                            return Ok(Some(Row { rowid, values }));
                        }
                    }
                    return Ok(None);
                }
                k => {
                    return Err(corrupt(format!(
                        "page {page_no} has invalid table page type {k}"
                    )));
                }
            }
        }
        Err(corrupt("b-tree too deep (cyclic pages?)"))
    }

    /// All rows of `table` in rowid order.
    pub fn rows(&self, table: &Table) -> Result<Vec<Row>> {
        let mut out = Vec::new();
        self.for_each_row(table, |r| {
            out.push(r.clone());
            Ok(())
        })?;
        Ok(out)
    }
}

/// Split the column definitions of a `CREATE TABLE` statement. Returns the column names, the
/// index of an `INTEGER PRIMARY KEY` column, and whether the table is `WITHOUT ROWID`.
fn parse_create_table(sql: &str) -> Result<(Vec<String>, Option<usize>, bool)> {
    let open = sql
        .find('(')
        .ok_or_else(|| corrupt(format!("cannot parse table definition: {sql}")))?;
    // find the matching close paren, honouring quotes
    let bytes = sql.as_bytes();
    let mut depth = 0i32;
    let mut i = open;
    let mut close = None;
    let mut defs: Vec<String> = Vec::new();
    let mut cur = String::new();
    while i < bytes.len() {
        let c = bytes[i] as char;
        match c {
            '\'' | '"' | '`' | '[' => {
                let end_ch = if c == '[' { ']' } else { c };
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] as char == end_ch {
                        // doubled quote = escaped
                        if end_ch != ']' && i + 1 < bytes.len() && bytes[i + 1] as char == end_ch {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                cur.push_str(&sql[start..=i.min(bytes.len() - 1)]);
            }
            '(' => {
                depth += 1;
                if depth > 1 {
                    cur.push(c);
                }
            }
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    defs.push(std::mem::take(&mut cur));
                    break;
                }
                cur.push(c);
            }
            ',' if depth == 1 => defs.push(std::mem::take(&mut cur)),
            _ => {
                if depth >= 1 {
                    cur.push(c);
                }
            }
        }
        i += 1;
    }
    let close = close.ok_or_else(|| corrupt(format!("unterminated table definition: {sql}")))?;
    let tail = sql[close + 1..].to_ascii_uppercase();
    let without_rowid = tail
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .any(|w| w[0] == "WITHOUT" && w[1].trim_end_matches([';', ',']) == "ROWID");

    let mut columns = Vec::new();
    let mut rowid_alias = None;
    for def in defs {
        let def = def.trim();
        if def.is_empty() {
            continue;
        }
        let first_word = def
            .split(|c: char| c.is_whitespace() || c == '(')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        if matches!(
            first_word.as_str(),
            "CONSTRAINT" | "PRIMARY" | "UNIQUE" | "CHECK" | "FOREIGN"
        ) {
            continue;
        }
        let (name, rest) = split_identifier(def);
        let upper: Vec<String> = rest
            .split_whitespace()
            .map(str::to_ascii_uppercase)
            .collect();
        let is_ipk = upper.first().is_some_and(|t| t == "INTEGER")
            && upper.windows(2).any(|w| w[0] == "PRIMARY" && w[1] == "KEY")
            && !upper.iter().any(|t| t == "DESC");
        if is_ipk && rowid_alias.is_none() {
            rowid_alias = Some(columns.len());
        }
        columns.push(name);
    }
    Ok((columns, rowid_alias, without_rowid))
}

/// Split a leading (possibly quoted) identifier from the rest of a column definition.
fn split_identifier(def: &str) -> (String, &str) {
    let mut chars = def.char_indices();
    let Some((_, first)) = chars.next() else {
        return (String::new(), "");
    };
    let close = match first {
        '"' => Some('"'),
        '`' => Some('`'),
        '[' => Some(']'),
        '\'' => Some('\''),
        _ => None,
    };
    if let Some(close) = close {
        let mut name = String::new();
        let body = &def[first.len_utf8()..];
        let mut it = body.char_indices().peekable();
        while let Some((i, c)) = it.next() {
            if c == close {
                if close != ']' && it.peek().is_some_and(|(_, n)| *n == close) {
                    name.push(c);
                    it.next();
                    continue;
                }
                return (name, &body[i + c.len_utf8()..]);
            }
            name.push(c);
        }
        (name, "")
    } else {
        let end = def.find(|c: char| c.is_whitespace()).unwrap_or(def.len());
        (def[..end].to_string(), &def[end..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints() {
        let mut p = 0;
        assert_eq!(read_varint(&[0x7f], &mut p).unwrap(), 127);
        p = 0;
        assert_eq!(read_varint(&[0x81, 0x00], &mut p).unwrap(), 128);
        p = 0;
        assert_eq!(read_varint(&[0xff; 9], &mut p).unwrap(), -1);
        assert_eq!(p, 9);
    }

    #[test]
    fn create_table_columns() {
        let (c, ipk, wr) = parse_create_table(
            "CREATE TABLE admins (admin_level INTEGER NOT NULL,iso_code TEXT, \"geom\" MULTIPOLYGON)",
        )
        .unwrap();
        assert_eq!(c, vec!["admin_level", "iso_code", "geom"]);
        assert_eq!(ipk, None);
        assert!(!wr);
        let (c, ipk, _) = parse_create_table(
            "CREATE TABLE t (id INTEGER PRIMARY KEY AUTOINCREMENT, x NUMERIC(10, 2), CONSTRAINT pk UNIQUE (x))",
        )
        .unwrap();
        assert_eq!(c, vec!["id", "x"]);
        assert_eq!(ipk, Some(0));
        let (_, _, wr) =
            parse_create_table("CREATE TABLE t (a TEXT PRIMARY KEY) WITHOUT ROWID").unwrap();
        assert!(wr);
    }

    #[test]
    fn record_decoding() {
        // header: size 4, types: int8 (1), text len 2 (17), NULL (0); body: 0xfe, "hi"
        let rec = [4u8, 1, 17, 0, 0xfe, b'h', b'i'];
        let v = decode_record(&rec).unwrap();
        assert_eq!(
            v,
            vec![Value::Integer(-2), Value::Text("hi".into()), Value::Null]
        );
    }
}
