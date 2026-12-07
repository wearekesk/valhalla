//! `TarSource`: `GraphReader::tile_extract_t` (`src/baldr/graphreader.cc`) as a `TileSource`.

use std::collections::HashMap;
use std::path::Path;

use tracing::{info, warn};

use crate::header;
use crate::integrity;
use crate::{
    GraphId, SourceInfo, SourceKind, StoreError, TileBytes, TileKey, TileSource,
};
use crate::tar::reader::{LoadedTiles, TarArchive};

struct Extract {
    archive: TarArchive,
    tiles: HashMap<GraphId, (u64, u64)>,
}

impl Extract {
    fn load(path: &Path, what: &str) -> Result<Option<(Self, LoadedTiles)>, StoreError> {
        let archive = TarArchive::open(path)?;
        let mut loaded = archive.load_tiles();
        if loaded.tiles.is_empty() {
            warn!("{what} extract contained no usable tiles");
            return Ok(None);
        }
        info!(
            "{what} extract successfully loaded with tile count: {}",
            loaded.tiles.len()
        );
        if loaded.corrupt_blocks > 0 {
            warn!(
                "{what} extract had {} corrupt blocks",
                loaded.corrupt_blocks
            );
        }
        if loaded.bad_index_entries > 0 {
            warn!(
                "{what} extract index had {} entries past the end of the archive",
                loaded.bad_index_entries
            );
        }
        let tiles = std::mem::take(&mut loaded.tiles);
        Ok(Some((Self { archive, tiles }, loaded)))
    }

    fn get(&self, id: GraphId) -> Option<TileBytes> {
        let (off, size) = *self.tiles.get(&id)?;
        self.archive.slice(off, size)
    }
}

/// mmap tile extract (`mjolnir.tile_extract`) plus optional traffic extract
/// (`mjolnir.traffic_extract`).
pub struct TarSource {
    tiles: Extract,
    traffic: Option<Extract>,
    corrupt_blocks: usize,
    used_index: bool,
    checksum: Option<u64>,
    tileset_id: Option<u16>,
}

impl std::fmt::Debug for TarSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TarSource")
            .field("path", &self.tiles.archive.path())
            .field("tiles", &self.tiles.tiles.len())
            .finish_non_exhaustive()
    }
}

impl TarSource {
    /// Opens the extract. `Ok(None)` mirrors C++ when the extract holds no usable tiles (the
    /// caller then falls back to `tile_dir`). A broken traffic extract is only logged.
    ///
    /// # Errors
    /// The tile extract cannot be opened.
    pub fn open(
        tile_extract: &Path,
        traffic_extract: Option<&Path>,
        scan_tar: bool,
    ) -> Result<Option<Self>, StoreError> {
        let Some((tiles, loaded)) = Extract::load(tile_extract, "Tile")? else {
            return Ok(None);
        };
        let traffic = match traffic_extract {
            Some(p) => match Extract::load(p, "Traffic tile") {
                Ok(t) => t.map(|(e, _)| e),
                Err(e) => {
                    warn!("{e}");
                    warn!("Traffic tile extract could not be loaded");
                    None
                }
            },
            None => None,
        };
        let tileset_id = tiles
            .tiles
            .keys()
            .min()
            .and_then(|id| tiles.get(*id))
            .and_then(|b| header::build_id(&b));
        let mut s = Self {
            tiles,
            traffic,
            corrupt_blocks: loaded.corrupt_blocks,
            used_index: loaded.used_index,
            checksum: None,
            tileset_id,
        };
        if scan_tar {
            s.checksum = Some(s.scan());
        }
        Ok(Some(s))
    }

    /// `data_processing.scan_tar`: touches every page of every tile to warm the page cache.
    /// Returns the C++ checksum (sum of each tile's first byte as signed char).
    fn scan(&self) -> u64 {
        let data = self.tiles.archive.bytes();
        let mut sum: u64 = 0;
        let mut touch: u8 = 0;
        for &(off, size) in self.tiles.tiles.values() {
            let Ok(start) = usize::try_from(off) else {
                continue;
            };
            let end = start
                .saturating_add(usize::try_from(size).unwrap_or(0))
                .min(data.len());
            if start >= end {
                continue;
            }
            sum = sum.wrapping_add_signed(i64::from(data[start].cast_signed()));
            for p in (start..end).step_by(4096) {
                touch ^= data[p];
            }
        }
        std::hint::black_box(touch);
        sum
    }

    #[must_use]
    pub fn checksum(&self) -> Option<u64> {
        self.checksum
    }

    #[must_use]
    pub fn corrupt_blocks(&self) -> usize {
        self.corrupt_blocks
    }

    #[must_use]
    pub fn used_index(&self) -> bool {
        self.used_index
    }

    #[must_use]
    pub fn tile_count(&self) -> usize {
        self.tiles.tiles.len()
    }

    /// Whether a traffic extract with usable tiles is attached.
    #[must_use]
    pub fn has_traffic(&self) -> bool {
        self.traffic.is_some()
    }
}

impl TileSource for TarSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        match key {
            TileKey::Graph(id) => {
                let Some(b) = self.tiles.get(id.tile_base()) else {
                    return Ok(None);
                };
                integrity::validate_graph_tile(&b)?;
                Ok(Some(b))
            }
            TileKey::Traffic(id) => Ok(self.traffic.as_ref().and_then(|t| t.get(id.tile_base()))),
            TileKey::Elevation { .. } => Err(StoreError::Unsupported(
                "elevation from a tile extract".into(),
            )),
        }
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        match key {
            TileKey::Graph(id) => Some(self.tiles.tiles.contains_key(&id.tile_base())),
            TileKey::Traffic(id) => Some(
                self.traffic
                    .as_ref()
                    .is_some_and(|t| t.tiles.contains_key(&id.tile_base())),
            ),
            TileKey::Elevation { .. } => None,
        }
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        let mut v: Vec<GraphId> = self
            .tiles
            .tiles
            .keys()
            .copied()
            .filter(|id| level.is_none_or(|l| id.level() == u32::from(l)))
            .collect();
        v.sort_unstable();
        Some(v)
    }

    fn tileset_id(&self) -> Option<u16> {
        self.tileset_id
    }

    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::Tar,
            location: self.tiles.archive.path().display().to_string(),
            tile_count: Some(self.tiles.tiles.len()),
            tileset_id: self.tileset_id,
        }
    }
}

/// A traffic extract on its own (`traffic_extract` without `tile_extract`): serves only
/// `TileKey::Traffic`, so it can be chained after any graph source.
pub struct TrafficTarSource {
    traffic: Extract,
}

impl std::fmt::Debug for TrafficTarSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrafficTarSource")
            .field("path", &self.traffic.archive.path())
            .finish_non_exhaustive()
    }
}

impl TrafficTarSource {
    /// `Ok(None)` when the extract holds no usable tiles.
    ///
    /// # Errors
    /// The extract cannot be opened.
    pub fn open(path: &Path) -> Result<Option<Self>, StoreError> {
        Ok(Extract::load(path, "Traffic tile")?.map(|(traffic, _)| Self { traffic }))
    }
}

impl TileSource for TrafficTarSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        match key {
            TileKey::Traffic(id) => Ok(self.traffic.get(id.tile_base())),
            _ => Err(StoreError::Unsupported(
                "a traffic extract only serves traffic tiles".into(),
            )),
        }
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        match key {
            TileKey::Traffic(id) => Some(self.traffic.tiles.contains_key(&id.tile_base())),
            _ => None,
        }
    }

    fn tileset_id(&self) -> Option<u16> {
        None
    }

    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::Tar,
            location: self.traffic.archive.path().display().to_string(),
            tile_count: Some(self.traffic.tiles.len()),
            tileset_id: None,
        }
    }
}
