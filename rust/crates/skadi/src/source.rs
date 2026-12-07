//! Where `.hgt` tile bytes come from.
//!
//! [`HgtSource`] is the seam between the sampling cache in [`crate::Sample`] and storage. The
//! local-directory implementation [`DirHgtSource`] reproduces the C++ `cache_initialisation` /
//! `cache_t::insert` / lazy-load / `sample::store` behaviour of `src/skadi/sample.cc`.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use bytes::Bytes;

use crate::sample::{HGT_BYTES, TILE_COUNT, get_hgt_file_name, parse_hgt_name};

/// Encoding of an elevation tile's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HgtFormat {
    /// Uncompressed big-endian `i16` samples, exactly [`HGT_BYTES`] long.
    Raw,
    /// gzip (or zlib) compressed raw tile, `.hgt.gz`.
    Gzip,
    /// LZ4 frame compressed raw tile, `.hgt.lz4`.
    Lz4,
}

/// Bytes of one elevation tile and how they are encoded.
#[derive(Clone, Debug)]
pub struct HgtBlob {
    pub format: HgtFormat,
    pub bytes: Bytes,
}

/// A provider of elevation tiles keyed by the integer degrees of their south-west corner.
///
/// `Ok(None)` means the tile is absent; the cache asks again on the next miss, exactly like the
/// C++ lazy load which re-checks the file system each time. `Err` is logged and treated as absent.
pub trait HgtSource: Send + Sync {
    /// # Errors
    /// Any I/O failure while reading the tile.
    fn get(&self, lat: i16, lon: i16) -> io::Result<Option<HgtBlob>>;
}

impl<T: HgtSource + ?Sized> HgtSource for Arc<T> {
    fn get(&self, lat: i16, lon: i16) -> io::Result<Option<HgtBlob>> {
        (**self).get(lat, lon)
    }
}

impl<T: HgtSource + ?Sized> HgtSource for Box<T> {
    fn get(&self, lat: i16, lon: i16) -> io::Result<Option<HgtBlob>> {
        (**self).get(lat, lon)
    }
}

/// Tile index of the tile whose south-west corner is at `lat`, `lon`, if in range.
pub(crate) fn tile_index(lat: i16, lon: i16) -> Option<u16> {
    let lat = i32::from(lat) + 90;
    let lon = i32::from(lon) + 180;
    if (0..180).contains(&lat) && (0..360).contains(&lon) {
        u16::try_from(lat * 360 + lon).ok()
    } else {
        None
    }
}

/// Integer degrees of the south-west corner of tile `index`.
#[allow(clippy::cast_possible_truncation)] // index < 65536, so both fit in i16
pub(crate) fn tile_corner(index: u16) -> (i16, i16) {
    let index = i32::from(index);
    ((index / 360 - 90) as i16, (index % 360 - 180) as i16)
}

/// Memory maps `path`. An empty file yields empty bytes (C++ `mem_map::map` maps nothing).
fn map_file(path: &Path, len: u64) -> io::Result<Bytes> {
    if len == 0 {
        return Ok(Bytes::new());
    }
    let file = fs::File::open(path)?;
    // SAFETY: elevation tiles are treated as immutable while mapped, as in C++ which maps them
    // read-only with MAP_SHARED for the lifetime of the cache.
    let map = unsafe { memmap2::Mmap::map(&file)? };
    #[cfg(unix)]
    {
        // advisory only, as posix_madvise in C++
        let _ = map.advise(memmap2::Advice::Sequential);
    }
    Ok(Bytes::from_owner(map))
}

/// `.hgt` tiles in a local directory tree.
///
/// Construction scans the tree recursively and maps every file whose name parses as an
/// elevation tile. Tiles not found by the scan are looked up lazily, as raw tiles only, at
/// `<data_source>/N37/N37W122.hgt`.
#[derive(Debug)]
pub struct DirHgtSource {
    data_source: String,
    entries: RwLock<HashMap<u16, HgtBlob>>,
}

impl DirHgtSource {
    /// Mirrors `sample::cache_initialisation`.
    #[must_use]
    pub fn new(data_source: &str) -> Self {
        let mut data_source = data_source.to_owned();
        while data_source.ends_with(std::path::MAIN_SEPARATOR) {
            data_source.pop();
        }
        let source = Self {
            data_source,
            entries: RwLock::new(HashMap::new()),
        };

        let data_path = Path::new(&source.data_source);
        if source.data_source.is_empty() || !data_path.is_dir() {
            tracing::debug!("No elevation data_source was provided");
            return source;
        }

        let mut files = Vec::new();
        walk(data_path, &mut files);
        for path in files {
            let Some(fp_str) = path.to_str() else {
                continue;
            };
            if let Some((index, format)) = parse_hgt_name(fp_str)
                && !source.insert(usize::from(index), fp_str, format)
            {
                tracing::warn!("Corrupt elevation data: {fp_str}");
            }
        }
        source
    }

    /// The directory tiles are read from, without trailing separators.
    #[must_use]
    pub fn data_source(&self) -> &str {
        &self.data_source
    }

    /// Mirrors `cache_t::insert`: registers the file at `path` as tile `pos`.
    ///
    /// Returns false if `pos` is out of range, or the tile is raw and not exactly
    /// [`HGT_BYTES`] long, or it cannot be mapped.
    pub fn insert(&self, pos: usize, path: &str, format: HgtFormat) -> bool {
        if pos >= TILE_COUNT {
            return false;
        }
        let Ok(index) = u16::try_from(pos) else {
            return false;
        };
        // C++ file_size() yields -1 on stat failure, which never equals HGT_BYTES
        let size = fs::metadata(path).map_or(u64::MAX, |m| m.len());
        if format == HgtFormat::Raw && size != HGT_BYTES as u64 {
            return false;
        }
        // C++ throws from mem_map::map here; we report failure instead
        let bytes = match map_file(Path::new(path), size) {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::warn!("Failed to map elevation data {path}: {e}");
                return false;
            }
        };
        self.entries
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(index, HgtBlob { format, bytes });
        true
    }

    /// Mirrors `sample::store`: saves `raw_data` as `<data_source><elev>` and registers it.
    ///
    /// `elev` is a name like `/N00/N00E005.hgt.gz`. Returns true if the file already exists.
    pub fn store(&self, elev: &str, raw_data: &[u8]) -> bool {
        self.store_tile(elev, raw_data).0
    }

    /// Like [`Self::store`], also returning the tile index if a tile was (re)registered.
    pub(crate) fn store_tile(&self, elev: &str, raw_data: &[u8]) -> (bool, Option<u16>) {
        let fpath = PathBuf::from(format!("{}{elev}", self.data_source));
        if fpath.exists() {
            return (true, None);
        }

        let Some((index, format)) = parse_hgt_name(elev) else {
            return (false, None);
        };
        if usize::from(index) >= TILE_COUNT {
            return (false, None);
        }
        if !save(&fpath, raw_data) {
            return (false, None);
        }
        let Some(path) = fpath.to_str() else {
            return (false, None);
        };
        let inserted = self.insert(usize::from(index), path, format);
        (inserted, inserted.then_some(index))
    }
}

impl HgtSource for DirHgtSource {
    fn get(&self, lat: i16, lon: i16) -> io::Result<Option<HgtBlob>> {
        let Some(index) = tile_index(lat, lon) else {
            return Ok(None);
        };
        let indexed = self
            .entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&index)
            .cloned();
        // C++ only lazy loads when nothing was mapped; an empty file maps nothing
        if let Some(blob) = &indexed
            && !blob.bytes.is_empty()
        {
            return Ok(indexed);
        }

        let path = PathBuf::from(format!("{}{}", self.data_source, get_hgt_file_name(index)));
        let size = fs::metadata(&path).map_or(u64::MAX, |m| m.len());
        if size != HGT_BYTES as u64 {
            return Ok(indexed);
        }
        let blob = HgtBlob {
            format: HgtFormat::Raw,
            bytes: map_file(&path, size)?,
        };
        self.entries
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(index, blob.clone());
        Ok(Some(blob))
    }
}

/// Collects regular files below `dir`, like `std::filesystem::recursive_directory_iterator`
/// with default options: directory symlinks are not followed, file symlinks are.
fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            tracing::warn!("Cannot read elevation directory {}: {e}", dir.display());
            return;
        }
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            walk(&path, files);
        } else if fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            files.push(path);
        }
    }
}

/// Mirrors `filesystem_utils::save`: writes to a temporary sibling, then renames into place.
fn save(fpath: &Path, data: &[u8]) -> bool {
    if fpath.as_os_str().is_empty() {
        return false;
    }
    let Some(dir) = fpath.parent() else {
        return false;
    };
    if (!dir.exists() && fs::create_dir_all(dir).is_err()) || !dir.is_dir() {
        return false;
    }

    let mut tmp = fpath.as_os_str().to_owned();
    loop {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let mut candidate = tmp.clone();
        candidate.push(format!(".tmp_{:?}_{nanos}", std::thread::current().id()));
        if !Path::new(&candidate).exists() {
            tmp = candidate;
            break;
        }
    }
    let tmp = PathBuf::from(tmp);
    if fs::write(&tmp, data).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    if fs::rename(&tmp, fpath).is_err() {
        let _ = fs::remove_file(&tmp);
        return false;
    }
    true
}
