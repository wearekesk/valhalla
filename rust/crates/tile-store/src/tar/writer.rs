//! Tar extract writer reproducing `scripts/valhalla_build_extract`: `index.bin` first (16-byte
//! `<QLL` records: data offset, `level | tileid << 3`, size), then the `.gph` tiles sorted by path,
//! and optionally a `traffic.tar` skeleton of zeroed `TrafficTileHeader` + 8 bytes per edge.

use std::borrow::Cow;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::header;
use crate::tar::reader::{BLOCK, INDEX_ENTRY_SIZE, INDEX_FILE, TarArchive};
use crate::{GraphId, StoreError};

/// Python's `tarfile.RECORDSIZE`: archives are padded to a multiple of 20 blocks.
const RECORD: u64 = 20 * BLOCK as u64;

/// What was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractSummary {
    pub path: PathBuf,
    /// `(tile id, data offset, size)` in archive order
    pub index: Vec<(GraphId, u64, u32)>,
}

/// One archive member.
pub struct Member<'a> {
    pub name: String,
    pub data: MemberData<'a>,
}

/// Where a member's bytes come from; `File` and `Lazy` are loaded one member at a time while
/// writing, so an extract never holds more than one tile in memory.
pub enum MemberData<'a> {
    Bytes(Cow<'a, [u8]>),
    File(PathBuf),
    Lazy(Box<dyn Fn() -> Vec<u8> + 'a>),
}

impl MemberData<'_> {
    fn load(&self) -> Result<Cow<'_, [u8]>, StoreError> {
        match self {
            Self::Bytes(b) => Ok(Cow::Borrowed(b)),
            Self::File(p) => std::fs::read(p).map(Cow::Owned).map_err(|e| io(p, e)),
            Self::Lazy(f) => Ok(Cow::Owned(f())),
        }
    }
}

impl<'a> From<Cow<'a, [u8]>> for MemberData<'a> {
    fn from(b: Cow<'a, [u8]>) -> Self {
        Self::Bytes(b)
    }
}

impl<'a> From<&'a [u8]> for MemberData<'a> {
    fn from(b: &'a [u8]) -> Self {
        Self::Bytes(Cow::Borrowed(b))
    }
}

impl From<Vec<u8>> for MemberData<'_> {
    fn from(b: Vec<u8>) -> Self {
        Self::Bytes(Cow::Owned(b))
    }
}

fn io(path: &Path, e: std::io::Error) -> StoreError {
    StoreError::io(path.display().to_string(), e)
}

/// `get_tile_id`: `int(level) | int(idx) << 3` from a `.gph` path.
fn index_tile_id(name: &str) -> Option<GraphId> {
    std::path::Path::new(name)
        .extension()
        .is_some_and(|e| e == "gph")
        .then(|| GraphId::from_tile_path(name).ok())
        .flatten()
}

/// Writes `index.bin` + `members` (in the given order) to `out` via tmp + rename and fills the
/// index with every `.gph` member. `mtime` is the header mtime (seconds).
///
/// # Errors
/// I/O failures or a tile larger than `u32::MAX`.
pub fn write_indexed_tar(
    members: &[Member<'_>],
    out: &Path,
    mtime: u64,
) -> Result<ExtractSummary, StoreError> {
    let tile_count = members
        .iter()
        .filter(|m| index_tile_id(&m.name).is_some())
        .count();
    let index_size = INDEX_ENTRY_SIZE * tile_count;

    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
    }
    let tmp = tmp_path(out);
    let file = std::fs::File::create(&tmp).map_err(|e| io(&tmp, e))?;
    let mut builder = tar::Builder::new(std::io::BufWriter::new(file));

    let append =
        |builder: &mut tar::Builder<_>, name: &str, data: &[u8]| -> Result<(), StoreError> {
            let mut h = tar::Header::new_ustar();
            h.set_size(data.len() as u64);
            h.set_mode(0o644);
            h.set_mtime(mtime);
            h.set_entry_type(tar::EntryType::Regular);
            builder
                .append_data(&mut h, name, data)
                .map_err(|e| io(&tmp, e))
        };

    // the index placeholder, like the python script's b"0" * size
    append(&mut builder, INDEX_FILE, &vec![b'0'; index_size])?;
    let mut pos = (BLOCK + index_size.div_ceil(BLOCK) * BLOCK) as u64;
    let mut index = Vec::with_capacity(tile_count);
    for m in members {
        // the C++ reader only looks at the 100-byte name field (no prefix / long-name support)
        if m.name.len() >= 100 {
            let _ = std::fs::remove_file(&tmp);
            return Err(StoreError::Config(format!(
                "tar member name too long: {}",
                m.name
            )));
        }
        let data = match m.data.load() {
            Ok(d) => d,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        };
        append(&mut builder, &m.name, &data)?;
        let data_off = pos + BLOCK as u64;
        if let Some(id) = index_tile_id(&m.name) {
            let size = u32::try_from(data.len())
                .map_err(|_| StoreError::Integrity(format!("{} is larger than 4 GiB", m.name)))?;
            index.push((id, data_off, size));
        }
        pos = data_off + (data.len() as u64).div_ceil(BLOCK as u64) * BLOCK as u64;
    }
    // into_inner writes the end-of-archive marker (two zero blocks); pad to the record size
    let mut w = builder.into_inner().map_err(|e| io(&tmp, e))?;
    let end = pos + 2 * BLOCK as u64;
    let padded = end.div_ceil(RECORD) * RECORD;
    let zeros = vec![0u8; usize::try_from(padded - end).unwrap_or(0)];
    w.write_all(&zeros).map_err(|e| io(&tmp, e))?;

    // patch the index into the first data block
    w.seek(SeekFrom::Start(BLOCK as u64))
        .map_err(|e| io(&tmp, e))?;
    let mut buf = Vec::with_capacity(index_size);
    for (id, off, size) in &index {
        buf.extend_from_slice(&off.to_le_bytes());
        // level | tileid << 3 fits in 25 bits
        #[allow(clippy::cast_possible_truncation)]
        buf.extend_from_slice(&(id.value as u32).to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }
    w.write_all(&buf).map_err(|e| io(&tmp, e))?;
    let file = w.into_inner().map_err(|e| io(&tmp, e.into_error()))?;
    file.sync_all().map_err(|e| io(&tmp, e))?;
    drop(file);
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        io(out, e)
    })?;
    Ok(ExtractSummary {
        path: out.to_path_buf(),
        index,
    })
}

pub(crate) fn tmp_path(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(format!(
        ".tmp_{:?}_{}",
        std::thread::current().id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    ));
    PathBuf::from(s)
}

/// All `*.gph` files below `tile_dir` as sorted `/`-separated relative paths.
///
/// # Errors
/// I/O failures while walking.
pub fn list_dir_tiles(tile_dir: &Path) -> Result<Vec<String>, StoreError> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) -> Result<(), StoreError> {
        for entry in std::fs::read_dir(dir).map_err(|e| io(dir, e))? {
            let p = entry.map_err(|e| io(dir, e))?.path();
            if p.is_dir() {
                walk(&p, root, out)?;
            } else if p.extension().is_some_and(|e| e == "gph")
                && let Ok(rel) = p.strip_prefix(root)
            {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(tile_dir, tile_dir, &mut out)?;
    out.sort();
    Ok(out)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// `valhalla_build_extract`: tars every `.gph` below `tile_dir` (sorted) into `out`, and with
/// `traffic_out` also writes the traffic skeleton.
///
/// # Errors
/// No tiles found or I/O failures.
pub fn build_extract(
    tile_dir: &Path,
    out: &Path,
    traffic_out: Option<&Path>,
) -> Result<ExtractSummary, StoreError> {
    let names = list_dir_tiles(tile_dir)?;
    if names.is_empty() {
        return Err(StoreError::Config(format!(
            "Couldn't find usable tiles in {}",
            tile_dir.display()
        )));
    }
    let members: Vec<Member<'_>> = names
        .into_iter()
        .map(|name| Member {
            data: MemberData::File(tile_dir.join(&name)),
            name,
        })
        .collect();
    let summary = write_indexed_tar(&members, out, now_secs())?;
    if let Some(t) = traffic_out {
        build_traffic_extract(out, t)?;
    }
    Ok(summary)
}

/// `--with-traffic`: for each `.gph` in `tile_extract`, a member of the same name holding a
/// `TrafficTileHeader { tile_id, 0, edge_count, 3, 0, 0 }` and `8 * edge_count` zero bytes.
///
/// # Errors
/// Unreadable extract or I/O failures.
pub fn build_traffic_extract(
    tile_extract: &Path,
    out: &Path,
) -> Result<ExtractSummary, StoreError> {
    let tar = TarArchive::open(tile_extract)?;
    let bytes = tar.bytes().clone();
    let mut members = Vec::new();
    tar.for_each(|name, off, size| {
        if let Some(id) = index_tile_id(name) {
            let edges = header::directededgecount(&bytes[off..off + size]).unwrap_or(0);
            members.push(Member {
                name: name.to_string(),
                data: MemberData::Lazy(Box::new(move || header::empty_traffic_tile(id, edges))),
            });
        }
        true
    });
    write_indexed_tar(&members, out, now_secs())
}
