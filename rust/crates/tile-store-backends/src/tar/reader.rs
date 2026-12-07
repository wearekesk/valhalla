//! mmap tar reader, ported from `midgard::tar` (`valhalla/midgard/sequence.h`) and
//! `load_tiles` (`src/baldr/graphreader.cc`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use bytes::Bytes;

use crate::provisional::{GraphId, StoreError, TileBytes};

pub const BLOCK: usize = 512;
pub const INDEX_FILE: &str = "index.bin";
pub const INDEX_ENTRY_SIZE: usize = 16;

const NAME: std::ops::Range<usize> = 0..100;
const SIZE_OFF: usize = 124;
const CHKSUM_OFF: usize = 148;
const TYPEFLAG_OFF: usize = 156;
const MAGIC: std::ops::Range<usize> = 257..262;

/// Port of `header_t::octal_to_int`: digits up to the first NUL/space within `field[0..=size]`
/// (the C++ scan includes the byte just past the field), no digit validation, wrapping math.
fn octal_to_int(block: &[u8], off: usize, size: usize) -> u64 {
    let window = &block[off..(off + size + 1).min(block.len())];
    let end = window
        .iter()
        .position(|&c| c == 0 || c == b' ')
        .unwrap_or(window.len());
    let mut sum: u64 = 0;
    for &c in &window[..end] {
        sum = sum
            .wrapping_mul(8)
            .wrapping_add(u64::from(c).wrapping_sub(48));
    }
    sum
}

/// A raw 512-byte ustar header block.
#[derive(Clone, Copy)]
pub struct Header<'a>(pub &'a [u8]);

impl Header<'_> {
    #[must_use]
    pub fn name(&self) -> String {
        let n = &self.0[NAME];
        let end = n.iter().position(|&c| c == 0).unwrap_or(n.len());
        String::from_utf8_lossy(&n[..end]).into_owned()
    }

    #[must_use]
    pub fn file_size(&self) -> u64 {
        octal_to_int(self.0, SIZE_OFF, 12)
    }

    #[must_use]
    pub fn typeflag(&self) -> u8 {
        self.0[TYPEFLAG_OFF]
    }

    #[must_use]
    pub fn is_ustar(&self) -> bool {
        &self.0[MAGIC] == b"ustar"
    }

    #[must_use]
    pub fn blank(&self) -> bool {
        self.0.iter().all(|&b| b == 0)
    }

    /// `header_t::verify`: unsigned or signed byte sum with the checksum field as spaces.
    #[must_use]
    pub fn verify(&self) -> bool {
        let mut usum: u64 = 0;
        let mut ssum: i64 = 0;
        for (i, &b) in self.0.iter().enumerate() {
            let b = if (CHKSUM_OFF..CHKSUM_OFF + 8).contains(&i) {
                b' '
            } else {
                b
            };
            usum += u64::from(b);
            ssum += i64::from(b.cast_signed());
        }
        let rsum = octal_to_int(self.0, CHKSUM_OFF, 12);
        rsum == usum || rsum.cast_signed() == ssum
    }
}

/// An mmapped tar archive.
pub struct TarArchive {
    path: PathBuf,
    data: Bytes,
}

impl std::fmt::Debug for TarArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TarArchive")
            .field("path", &self.path)
            .field("len", &self.data.len())
            .finish()
    }
}

/// Result of walking an archive.
#[derive(Debug, Default)]
pub struct LoadedTiles {
    /// tile base id -> (byte offset of data, size)
    pub tiles: HashMap<GraphId, (u64, u64)>,
    pub corrupt_blocks: usize,
    pub used_index: bool,
    /// index entries pointing past the end of the archive (dropped)
    pub bad_index_entries: usize,
}

impl TarArchive {
    /// Maps `path` read-only (shared mapping, so in-place writers such as traffic updaters stay
    /// visible).
    ///
    /// # Errors
    /// The file is missing, empty, or not a multiple of 512 bytes.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        let disp = path.display().to_string();
        let file =
            std::fs::File::open(&path).map_err(|e| StoreError::io(format!("(stat): {disp}"), e))?;
        let len = file
            .metadata()
            .map_err(|e| StoreError::io(format!("(stat): {disp}"), e))?
            .len();
        if len == 0 || len % BLOCK as u64 != 0 {
            return Err(StoreError::Integrity(format!(
                "{disp}(stat): invalid archive size {len} with header size {BLOCK}"
            )));
        }
        // SAFETY: the mapping is read-only; concurrent external writers can only change byte
        // values (tile files are replaced via rename, traffic is updated in place by design).
        let mmap = unsafe { memmap2::Mmap::map(&file) }.map_err(|e| StoreError::io(disp, e))?;
        Ok(Self {
            path,
            data: Bytes::from_owner(mmap),
        })
    }

    /// Wraps an in-memory archive (tests, downloaded tars).
    ///
    /// # Errors
    /// Same size rules as [`TarArchive::open`].
    pub fn from_bytes(data: Bytes) -> Result<Self, StoreError> {
        if data.is_empty() || !data.len().is_multiple_of(BLOCK) {
            return Err(StoreError::Integrity(format!(
                "(memory): invalid archive size {} with header size {BLOCK}",
                data.len()
            )));
        }
        Ok(Self {
            path: PathBuf::from("(memory)"),
            data,
        })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn bytes(&self) -> &Bytes {
        &self.data
    }

    /// Zero-copy slice of the archive, copied only if the offset is not 8-byte aligned.
    #[must_use]
    pub fn slice(&self, offset: u64, size: u64) -> Option<TileBytes> {
        let start = usize::try_from(offset).ok()?;
        let end = start.checked_add(usize::try_from(size).ok()?)?;
        if end > self.data.len() {
            return None;
        }
        Some(crate::integrity::ensure_aligned(
            self.data.slice(start..end),
        ))
    }

    /// `tar::for_each`: visits regular files as `(name, data_offset, size)`; the visitor returns
    /// false to stop. Returns the number of corrupt (non-blank, unverifiable) blocks.
    pub fn for_each(&self, mut visitor: impl FnMut(&str, usize, usize) -> bool) -> usize {
        let mut corrupt = 0;
        let mut pos = 0usize;
        let len = self.data.len();
        while pos < len {
            let h = Header(&self.data[pos..pos + BLOCK]);
            pos += BLOCK;
            if !h.verify() {
                corrupt += usize::from(!h.blank());
                continue;
            }
            let size = usize::try_from(h.file_size()).unwrap_or(usize::MAX);
            if size > len - pos {
                // C++ would read past the mapping; we count it and stop
                corrupt += 1;
                break;
            }
            let tf = h.typeflag();
            if (tf == b'0' || tf == 0) && !visitor(&h.name(), pos, size) {
                break;
            }
            pos += size.div_ceil(BLOCK) * BLOCK;
        }
        corrupt
    }

    /// `load_tiles`: `index.bin` fast path (wherever it is found; it replaces anything scanned so
    /// far), otherwise every entry whose name parses with `GraphId::FromTilePath`.
    #[must_use]
    pub fn load_tiles(&self) -> LoadedTiles {
        let mut out = LoadedTiles::default();
        let total = self.data.len() as u64;
        let data = self.data.clone();
        let corrupt = self.for_each(|name, off, size| {
            if name == INDEX_FILE {
                out.tiles.clear();
                out.used_index = true;
                let idx = &data[off..off + size];
                out.tiles.reserve(idx.len() / INDEX_ENTRY_SIZE);
                for e in idx.as_chunks::<INDEX_ENTRY_SIZE>().0 {
                    let (offset, tile_id, size) = parse_index_entry(e);
                    if offset
                        .checked_add(u64::from(size))
                        .is_none_or(|end| end > total)
                    {
                        out.bad_index_entries += 1;
                        continue;
                    }
                    out.tiles.insert(
                        GraphId::from_value(u64::from(tile_id)),
                        (offset, u64::from(size)),
                    );
                }
                return false;
            }
            if let Ok(id) = GraphId::from_tile_path(name) {
                out.tiles.insert(id, (off as u64, size as u64));
            }
            true
        });
        out.corrupt_blocks = corrupt;
        out
    }
}

/// `tile_index_entry { uint64_t offset; uint32_t tile_id; uint32_t size; }`, little-endian.
#[must_use]
pub fn parse_index_entry(e: &[u8]) -> (u64, u32, u32) {
    let mut o = [0u8; 8];
    o.copy_from_slice(&e[0..8]);
    let mut t = [0u8; 4];
    t.copy_from_slice(&e[8..12]);
    let mut s = [0u8; 4];
    s.copy_from_slice(&e[12..16]);
    (
        u64::from_le_bytes(o),
        u32::from_le_bytes(t),
        u32::from_le_bytes(s),
    )
}

/// Parses a whole `index.bin` body into `(tile id, offset, size)`; a trailing partial record is
/// ignored like C++ (`size / sizeof(tile_index_entry)`).
#[must_use]
pub fn parse_index(body: &[u8]) -> Vec<(GraphId, u64, u32)> {
    body.as_chunks::<INDEX_ENTRY_SIZE>()
        .0
        .iter()
        .map(|e| {
            let (off, id, size) = parse_index_entry(e);
            (GraphId::from_value(u64::from(id)), off, size)
        })
        .collect()
}
