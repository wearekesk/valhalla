//! Stand-ins for the Wave 0 `tile-store` crate (PLAN.md §2.4) and the few `baldr` items it
//! re-exports. Everything else in this crate only uses the names defined here, so the integrator
//! can delete this module and `pub use tile_store::{...}` instead.

use std::future::Future;
use std::pin::Pin;

/// Raw tile bytes (mmap slice, range buffer or decompressed Vec).
pub type TileBytes = bytes::Bytes;

/// Boxed future returned by [`AsyncTileSource`].
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub const SUFFIX_NON_COMPRESSED: &str = ".gph";
pub const SUFFIX_COMPRESSED: &str = ".gph.gz";

const K_INVALID_GRAPH_ID: u64 = 0x3fff_ffff_ffff;
/// Highest tile hierarchy level (transit).
pub const MAX_LEVEL: u8 = 3;
/// Tile counts per level: 4°, 1°, 0.25°, 0.25° (transit) grids over the world.
pub const LEVEL_TILE_COUNTS: [u32; 4] = [90 * 45, 360 * 180, 1440 * 720, 1440 * 720];

/// Mirror of `baldr::GraphId` (`valhalla/baldr/graphid.h`).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GraphId {
    pub value: u64,
}

impl Default for GraphId {
    fn default() -> Self {
        Self {
            value: K_INVALID_GRAPH_ID,
        }
    }
}

impl GraphId {
    #[must_use]
    pub const fn from_value(value: u64) -> Self {
        Self { value }
    }

    /// `GraphId(tileid, level, id)`; out-of-range parts are masked (C++ throws).
    #[must_use]
    pub const fn new(tileid: u32, level: u32, id: u32) -> Self {
        Self {
            value: (level as u64 & 0x7)
                | ((tileid as u64 & 0x3f_ffff) << 3)
                | ((id as u64 & 0x1f_ffff) << 25),
        }
    }

    #[must_use]
    pub const fn tileid(self) -> u32 {
        ((self.value & 0x1ff_fff8) >> 3) as u32
    }

    #[must_use]
    pub const fn level(self) -> u32 {
        (self.value & 0x7) as u32
    }

    #[must_use]
    pub const fn id(self) -> u32 {
        ((self.value & 0x3fff_fe00_0000) >> 25) as u32
    }

    #[must_use]
    pub const fn tile_base(self) -> Self {
        Self {
            value: self.value & 0x1ff_ffff,
        }
    }

    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.value != K_INVALID_GRAPH_ID
    }

    /// Port of `GraphId::FromTilePath` (`src/baldr/graphid.cc`).
    ///
    /// # Errors
    /// `StoreError::Config` when the path is not a valid tile path.
    pub fn from_tile_path(path: &str) -> Result<Self, StoreError> {
        crate::tilepath::from_tile_path(path)
    }
}

impl std::fmt::Display for GraphId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}/{}", self.level(), self.tileid(), self.id())
    }
}

/// Mirror of `GraphTile::FileSuffix(id, suffix)`.
///
/// # Errors
/// `StoreError::Config` for an invalid level or tile id.
pub fn file_suffix(id: GraphId, suffix: &str) -> Result<String, StoreError> {
    crate::tilepath::file_suffix(id, suffix)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TileKey {
    Graph(GraphId),
    Traffic(GraphId),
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
    #[error("integrity check failed: {0}")]
    Integrity(String),
    /// C++ error 446.
    #[error("Remote tar file has changed, service is unavailable")]
    TilesetChanged,
    #[error("configuration error: {0}")]
    Config(String),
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

#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    Dir,
    Tar,
    Http,
    ObjectTar,
    ObjectDir,
    Layered,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    pub kind: SourceKind,
    pub location: String,
    pub tile_count: Option<usize>,
    pub tileset_id: Option<u16>,
}

pub trait TileSource: Send + Sync + 'static {
    /// Ok(None) = absent (ocean / not in index). Err = transient or integrity failure (never cached).
    ///
    /// # Errors
    /// Transport, integrity or tileset-change failures.
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError>;
    fn get_many(&self, keys: &[TileKey]) -> Vec<Result<Option<TileBytes>, StoreError>> {
        keys.iter().map(|k| self.get(*k)).collect()
    }
    fn contains(&self, _key: TileKey) -> Option<bool> {
        None
    }
    fn list(&self, _level: Option<u8>) -> Option<Vec<GraphId>> {
        None
    }
    fn tileset_id(&self) -> Option<u16>;
    fn describe(&self) -> SourceInfo;
}

/// Async twin of [`TileSource`]; run it through [`crate::blocking::BlockingAdapter`].
pub trait AsyncTileSource: Send + Sync + 'static {
    fn get(&self, key: TileKey) -> BoxFuture<'_, Result<Option<TileBytes>, StoreError>>;
    fn contains(&self, _key: TileKey) -> Option<bool> {
        None
    }
    fn list(&self, _level: Option<u8>) -> Option<Vec<GraphId>> {
        None
    }
    fn tileset_id(&self) -> Option<u16>;
    fn describe(&self) -> SourceInfo;
}

/// `mjolnir.tile_dir` source: `GraphTile::FileSuffix` paths with a `.gph.gz` fallback.
#[derive(Debug, Clone)]
pub struct DirSource {
    root: std::path::PathBuf,
}

impl DirSource {
    #[must_use]
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self {
        Self { root: root.into() }
    }

    #[must_use]
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    fn read_opt(path: &std::path::Path) -> Result<Option<Vec<u8>>, StoreError> {
        match std::fs::read(path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(StoreError::io(path.display().to_string(), e)),
        }
    }
}

impl TileSource for DirSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        match key {
            TileKey::Graph(id) => {
                if !id.is_valid() || id.level() > u32::from(MAX_LEVEL) {
                    return Ok(None);
                }
                let path = self
                    .root
                    .join(file_suffix(id.tile_base(), SUFFIX_NON_COMPRESSED)?);
                if let Some(b) = Self::read_opt(&path)? {
                    return Ok(Some(crate::integrity::aligned(&b)));
                }
                let gz = self
                    .root
                    .join(file_suffix(id.tile_base(), SUFFIX_COMPRESSED)?);
                match Self::read_opt(&gz)? {
                    Some(b) => crate::integrity::gunzip(&b).map(Some),
                    None => Ok(None),
                }
            }
            TileKey::Elevation { lat, lon } => {
                let name = crate::tilepath::hgt_file_name(lat, lon);
                let path = self.root.join(name.trim_start_matches('/'));
                Ok(Self::read_opt(&path)?.map(TileBytes::from))
            }
            TileKey::Traffic(_) => Ok(None),
        }
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        let TileKey::Graph(id) = key else { return None };
        let a = self
            .root
            .join(file_suffix(id.tile_base(), SUFFIX_NON_COMPRESSED).ok()?);
        let b = self
            .root
            .join(file_suffix(id.tile_base(), SUFFIX_COMPRESSED).ok()?);
        Some(a.exists() || b.exists())
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        let mut out = Vec::new();
        for l in 0..=MAX_LEVEL {
            if level.is_some_and(|want| want != l) {
                continue;
            }
            let dir = self.root.join(l.to_string());
            if dir.is_dir() {
                walk(&dir, &self.root, &mut out);
            }
        }
        out.sort_unstable();
        out.dedup();
        Some(out)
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

fn walk(dir: &std::path::Path, root: &std::path::Path, out: &mut Vec<GraphId>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            walk(&p, root, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if let Ok(id) = GraphId::from_tile_path(&rel) {
                out.push(id);
            }
        }
    }
}
