//! A [`TileSource`] over tiles held in memory, for tests and tools that build tiles themselves
//! (the C++ tests inject a `tile_getter` or write a tile dir for the same purpose).

use std::collections::BTreeMap;
use std::sync::Arc;

use baldr::GraphId;
use tile_store::{SourceInfo, SourceKind, StoreError, TileBytes, TileKey, TileSource};

use crate::error::ReaderError;
use crate::reader::GraphReader;

/// Graph tiles keyed by tile base. There is no traffic or elevation.
#[derive(Debug, Default, Clone)]
pub struct MemorySource {
    tiles: BTreeMap<GraphId, TileBytes>,
}

impl MemorySource {
    pub fn new(tiles: impl IntoIterator<Item = (GraphId, TileBytes)>) -> Self {
        Self {
            tiles: tiles
                .into_iter()
                .map(|(id, bytes)| (id.tile_base(), bytes))
                .collect(),
        }
    }
}

impl TileSource for MemorySource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        match key {
            TileKey::Graph(id) => Ok(self.tiles.get(&id.tile_base()).cloned()),
            TileKey::Traffic(_) | TileKey::Elevation { .. } => Ok(None),
        }
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        match key {
            TileKey::Graph(id) => Some(self.tiles.contains_key(&id.tile_base())),
            TileKey::Traffic(_) | TileKey::Elevation { .. } => Some(false),
        }
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        Some(
            self.tiles
                .keys()
                .filter(|id| level.is_none_or(|l| id.level() == u32::from(l)))
                .copied()
                .collect(),
        )
    }

    fn tileset_id(&self) -> Option<u16> {
        None
    }

    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::Dir,
            location: String::new(),
            tile_count: Some(self.tiles.len()),
            tileset_id: None,
        }
    }
}

impl GraphReader {
    /// A reader with the default cache over `tiles`.
    ///
    /// # Errors
    /// See [`GraphReader::with_source`].
    pub fn in_memory(
        tiles: impl IntoIterator<Item = (GraphId, TileBytes)>,
    ) -> Result<Self, ReaderError> {
        Self::with_source(
            &config::Config::from_value(serde_json::json!({}))?,
            Arc::new(MemorySource::new(tiles)),
        )
    }
}
