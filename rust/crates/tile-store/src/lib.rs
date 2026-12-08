//! Pluggable graph tile storage (`rust/docs/PLAN.md` §2.4): tile directories, tar extracts,
//! HTTP (`tile_url`), object stores (S3/R2/GCS/Azure), a layered memory → disk → remote source,
//! tile caches with the C++ `GraphReader` semantics, `mjolnir.*` config resolution and tileset
//! upload.
//!
//! A [`TileSource`] returns the raw (uncompressed) bytes of a tile; turning them into a
//! `baldr::GraphTile` is the reader's job.
//!
//! The default build is local-only (directory and tar). Remote backends are cargo features:
//! `http` for `tile_url`, `s3` (also R2), `gcs` and `azure` for `mjolnir.tile_store`.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

pub use baldr::GraphId;
use baldr::TileHierarchy;
use baldr::graph_tile::{GraphTile, SUFFIX_COMPRESSED, SUFFIX_NON_COMPRESSED};
use bytes::Bytes;

pub mod blocking;
pub mod cache;
pub mod config;
pub mod failures;
pub mod header;
#[cfg(feature = "http")]
pub mod http;
pub mod integrity;
pub mod interrupt;
pub mod layered;
pub mod object;
pub mod prefetch;
pub mod remote_tar;
pub mod tar;
pub mod tilepath;
pub mod tileset;
#[cfg(any(feature = "http", feature = "object-store"))]
pub mod tls;
#[cfg(feature = "object-store")]
pub mod upload;

/// Uncompressed tile bytes, shared without copying.
pub type TileBytes = Bytes;

/// Boxed future returned by [`AsyncTileSource`].
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What to fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TileKey {
    /// A graph tile (only the tile base of the id is used).
    Graph(GraphId),
    /// The live traffic tile matching a graph tile.
    Traffic(GraphId),
    /// A 1x1 degree elevation tile named by its south-west corner.
    Elevation { lat: i16, lon: i16 },
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("Couldn't read from {url} with HTTP status {code}")]
    Http { code: u16, url: String },
    /// The bytes are not a valid tile (bad gzip, wrong length, `end_offset` mismatch...).
    #[error("integrity check failed: {0}")]
    Integrity(String),
    /// C++ error 446: the remote tileset's build id changed under us.
    #[error("Remote tar file has changed, service is unavailable")]
    TilesetChanged,
    #[error("configuration error: {0}")]
    Config(String),
    /// The backend does not serve this kind of key.
    #[error("unsupported: {0}")]
    Unsupported(String),
}

impl Clone for StoreError {
    fn clone(&self) -> Self {
        match self {
            Self::Io { path, source } => Self::Io {
                path: path.clone(),
                source: std::io::Error::new(source.kind(), source.to_string()),
            },
            Self::Http { code, url } => Self::Http {
                code: *code,
                url: url.clone(),
            },
            Self::Integrity(s) => Self::Integrity(s.clone()),
            Self::TilesetChanged => Self::TilesetChanged,
            Self::Config(s) => Self::Config(s.clone()),
            Self::Unsupported(s) => Self::Unsupported(s.clone()),
        }
    }
}

impl StoreError {
    /// Valhalla error code (`src/exceptions.cc`), when this error maps to one.
    #[must_use]
    pub fn valhalla_code(&self) -> Option<u16> {
        matches!(self, Self::TilesetChanged).then_some(446)
    }

    pub(crate) fn io(path: impl Into<String>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SourceKind {
    Dir,
    Tar,
    Http,
    ObjectTar,
    ObjectDir,
    Layered,
}

/// Description of a source for `/status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    pub kind: SourceKind,
    /// Directory, file path or URL (credentials removed).
    pub location: String,
    pub tile_count: Option<usize>,
    pub tileset_id: Option<u16>,
}

/// A store of tiles.
pub trait TileSource: Send + Sync + 'static {
    /// `Ok(None)`: the tile does not exist (ocean, not in the index). `Err`: a transient or
    /// integrity failure, which callers must not cache.
    ///
    /// # Errors
    /// Transport, integrity or tileset-change failures.
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError>;

    fn get_many(&self, keys: &[TileKey]) -> Vec<Result<Option<TileBytes>, StoreError>> {
        keys.iter().map(|&k| self.get(k)).collect()
    }

    /// Whether the tile exists, when the source knows without fetching it.
    fn contains(&self, _key: TileKey) -> Option<bool> {
        None
    }

    /// All graph tile ids (optionally of one level), when the source can enumerate them
    /// (`GetTileSet`).
    fn list(&self, _level: Option<u8>) -> Option<Vec<GraphId>> {
        None
    }

    /// The tileset build id, when known.
    fn tileset_id(&self) -> Option<u16>;

    fn describe(&self) -> SourceInfo;
}

/// Async twin of [`TileSource`]; run it through [`blocking::BlockingAdapter`].
pub trait AsyncTileSource: Send + Sync + 'static {
    fn get(&self, key: TileKey) -> BoxFuture<'_, Result<Option<TileBytes>, StoreError>>;
    /// Whether [`prefetch`](Self::prefetch) of `key` is worthwhile: the remote index lists it, it
    /// has not failed before and no local copy exists.
    fn prefetchable(&self, _key: TileKey) -> bool {
        false
    }
    /// Fetches `key` for neighbour prefetch: like `get`, but a failure is not remembered and
    /// nothing is written to local caches.
    fn prefetch(&self, key: TileKey) -> BoxFuture<'_, Result<Option<TileBytes>, StoreError>> {
        Box::pin(async move { Err(StoreError::Unsupported(format!("prefetch of {key:?}"))) })
    }
    /// A prefetched tile was handed to a request: do what `get` does with a downloaded tile
    /// besides returning it (write-through caches).
    fn adopt(&self, _key: TileKey, _tile: &TileBytes) {}
    fn contains(&self, _key: TileKey) -> Option<bool> {
        None
    }
    fn list(&self, _level: Option<u8>) -> Option<Vec<GraphId>> {
        None
    }
    fn tileset_id(&self) -> Option<u16>;
    fn describe(&self) -> SourceInfo;
}

/// Whether `id` names a tile of an existing hierarchy level.
pub(crate) fn valid_graph_id(id: GraphId) -> bool {
    id.is_valid() && id.level() <= u32::from(TileHierarchy::get_max_level())
}

/// `GraphTile::FileSuffix(id.Tile_Base(), suffix)` as a [`StoreError`] result.
pub(crate) fn file_suffix(id: GraphId, suffix: &str) -> Result<String, StoreError> {
    GraphTile::file_suffix(id.tile_base(), suffix, None)
        .map_err(|e| StoreError::Config(e.to_string()))
}

/// Tiles stored as individual files under `mjolnir.tile_dir`: `2/000/756/425.gph`, with a
/// `.gph.gz` fallback, as `GraphTile::Create(tile_dir, graphid)` reads them. Elevation keys are
/// served from `N40/N40W074.hgt` style paths under the same root.
#[derive(Debug, Clone)]
pub struct DirSource {
    root: PathBuf,
}

impl DirSource {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    fn read(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
        match std::fs::read(path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(StoreError::io(path.display().to_string(), source)),
        }
    }

    fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let ft = entry.file_type()?;
            if ft.is_dir() {
                Self::walk(&entry.path(), out)?;
            } else if ft.is_file() {
                out.push(entry.path());
            }
        }
        Ok(())
    }
}

impl TileSource for DirSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        match key {
            TileKey::Graph(id) => {
                if !valid_graph_id(id) {
                    return Ok(None);
                }
                if let Some(raw) =
                    Self::read(&self.root.join(file_suffix(id, SUFFIX_NON_COMPRESSED)?))?
                {
                    return Ok(Some(baldr::graph_tile::aligned_copy(&raw)));
                }
                match Self::read(&self.root.join(file_suffix(id, SUFFIX_COMPRESSED)?))? {
                    Some(gz) => integrity::gunzip(&gz).map(Some),
                    None => Ok(None),
                }
            }
            TileKey::Elevation { lat, lon } => {
                let name = tilepath::hgt_file_name(lat, lon);
                let path = self.root.join(name.trim_start_matches('/'));
                Ok(Self::read(&path)?.map(TileBytes::from))
            }
            TileKey::Traffic(_) => Err(StoreError::Unsupported(format!(
                "{key:?} is not served from a tile directory"
            ))),
        }
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        let TileKey::Graph(id) = key else { return None };
        if !valid_graph_id(id) {
            return Some(false);
        }
        let plain = self.root.join(file_suffix(id, SUFFIX_NON_COMPRESSED).ok()?);
        let gz = self.root.join(file_suffix(id, SUFFIX_COMPRESSED).ok()?);
        Some(plain.is_file() || gz.is_file())
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        let mut files = Vec::new();
        Self::walk(&self.root, &mut files).ok()?;
        let mut ids: Vec<GraphId> = files
            .iter()
            .filter_map(|p| {
                let rel = p.strip_prefix(&self.root).ok()?;
                let s = rel.to_str()?.replace(std::path::MAIN_SEPARATOR, "/");
                if !(s.ends_with(SUFFIX_NON_COMPRESSED) || s.ends_with(SUFFIX_COMPRESSED)) {
                    return None;
                }
                GraphId::from_tile_path(&format!("/{s}")).ok()
            })
            .filter(|id| level.is_none_or(|l| id.level() == u32::from(l)))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        Some(ids)
    }

    fn tileset_id(&self) -> Option<u16> {
        None
    }

    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::Dir,
            location: self.root.display().to_string(),
            tile_count: None,
            tileset_id: None,
        }
    }
}
