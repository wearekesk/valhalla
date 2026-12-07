//! Pluggable graph tile storage (`rust/docs/PLAN.md` §2.4).
//!
//! A [`TileSource`] returns the raw (uncompressed) bytes of a tile; turning them into a
//! `baldr::GraphTile`, validating and caching them is the reader's job.

use std::path::{Path, PathBuf};

pub use baldr::GraphId;
use baldr::graph_tile::{GraphTile, SUFFIX_COMPRESSED, SUFFIX_NON_COMPRESSED, decompress};
use bytes::Bytes;

/// Uncompressed tile bytes, shared without copying.
pub type TileBytes = Bytes;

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
    #[error("I/O error on {path}: {source}")]
    Io { path: String, source: std::io::Error },
    #[error("HTTP {code} fetching {url}")]
    Http { code: u16, url: String },
    /// The bytes are not a valid tile (bad gzip, wrong length, `end_offset` mismatch...).
    #[error("integrity error: {0}")]
    Integrity(String),
    /// C++ error 446: the remote tileset's build id changed under us.
    #[error("Remote tar file has changed")]
    TilesetChanged,
    #[error("configuration error: {0}")]
    Config(String),
    /// The backend does not serve this kind of key.
    #[error("unsupported: {0}")]
    Unsupported(String),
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

/// Tiles stored as individual files under `mjolnir.tile_dir`: `2/000/756/425.gph`, with a
/// `.gph.gz` fallback, as `GraphTile::Create(tile_dir, graphid)` reads them.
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

    fn graph_path(&self, id: GraphId, suffix: &str) -> Result<PathBuf, StoreError> {
        let rel = GraphTile::file_suffix(id.tile_base(), suffix, None)
            .map_err(|e| StoreError::Unsupported(e.to_string()))?;
        Ok(self.root.join(rel))
    }

    fn read(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
        match std::fs::read(path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(source) => Err(StoreError::Io { path: path.display().to_string(), source }),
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

fn valid_graph_id(id: GraphId) -> bool {
    id.is_valid() && id.level() <= u32::from(baldr::TileHierarchy::get_max_level())
}

impl TileSource for DirSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        let TileKey::Graph(id) = key else {
            return Err(StoreError::Unsupported(format!("{key:?} is not served from a tile directory")));
        };
        if !valid_graph_id(id) {
            return Ok(None);
        }
        if let Some(raw) = Self::read(&self.graph_path(id, SUFFIX_NON_COMPRESSED)?)? {
            return Ok(Some(Bytes::from(raw)));
        }
        let gz_path = self.graph_path(id, SUFFIX_COMPRESSED)?;
        match Self::read(&gz_path)? {
            Some(gz) => decompress(&gz)
                .map(|b| Some(Bytes::from(b)))
                .map_err(|e| StoreError::Integrity(format!("{}: {e}", gz_path.display()))),
            None => Ok(None),
        }
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        let TileKey::Graph(id) = key else { return Some(false) };
        if !valid_graph_id(id) {
            return Some(false);
        }
        let plain = self.graph_path(id, SUFFIX_NON_COMPRESSED).ok()?;
        let gz = self.graph_path(id, SUFFIX_COMPRESSED).ok()?;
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
        ids.sort();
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
