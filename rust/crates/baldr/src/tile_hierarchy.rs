//! Port of `valhalla/baldr/tilehierarchy.h` and `src/baldr/tilehierarchy.cc`.

use std::sync::OnceLock;

use midgard::{AABB2, PointLL, Tiles};

use crate::graph_id::GraphId;
use crate::graph_tile_header::K_BINS_DIM;
use crate::graphconstants::RoadClass;

/// One level of the tile hierarchy.
#[derive(Debug, Clone)]
pub struct TileLevel {
    pub level: u8,
    pub importance: RoadClass,
    pub name: &'static str,
    pub tiles: Tiles<PointLL>,
}

/// `get_tiling` was asked for a level that does not exist.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Invalid level Id for TileHierarchy::get_tiling")]
pub struct InvalidLevel;

fn world_tiles(tile_size: f32) -> Tiles<PointLL> {
    Tiles::new(
        &AABB2::new(-180.0, -90.0, 180.0, 90.0),
        tile_size,
        K_BINS_DIM as u16,
        true,
    )
}

/// `baldr::TileHierarchy`
pub struct TileHierarchy;

impl TileHierarchy {
    /// The three routing levels: highway (4°), arterial (1°), local (0.25°).
    pub fn levels() -> &'static [TileLevel] {
        static LEVELS: OnceLock<Vec<TileLevel>> = OnceLock::new();
        LEVELS.get_or_init(|| {
            vec![
                TileLevel {
                    level: 0,
                    importance: RoadClass::Primary,
                    name: "highway",
                    tiles: world_tiles(4.0),
                },
                TileLevel {
                    level: 1,
                    importance: RoadClass::Tertiary,
                    name: "arterial",
                    tiles: world_tiles(1.0),
                },
                TileLevel {
                    level: 2,
                    importance: RoadClass::ServiceOther,
                    name: "local",
                    tiles: world_tiles(0.25),
                },
            ]
        })
    }

    /// The transit level (3, 0.25°).
    pub fn get_transit_level() -> &'static TileLevel {
        static TRANSIT: OnceLock<TileLevel> = OnceLock::new();
        TRANSIT.get_or_init(|| TileLevel {
            level: 3,
            importance: RoadClass::ServiceOther,
            name: "transit",
            tiles: world_tiles(0.25),
        })
    }

    /// Tile id of a point at a level; invalid if the level does not exist or the point is outside.
    #[must_use]
    pub fn get_graph_id(pointll: &PointLL, level: u8) -> GraphId {
        let levels = Self::levels();
        if usize::from(level) < levels.len() {
            let tile_id = levels[usize::from(level)].tiles.tile_id(pointll);
            if tile_id >= 0 {
                return GraphId::new(tile_id as u32, u32::from(level), 0);
            }
        }
        GraphId::INVALID
    }

    /// Bounding box of the tile an id belongs to (routing levels only).
    #[must_use]
    pub fn get_graph_id_bounding_box(id: &GraphId) -> Option<AABB2<PointLL>> {
        Self::levels()
            .get(id.level() as usize)
            .map(|l| l.tiles.tile_bounds_id(id.tileid() as i32))
    }

    /// Tiles at a level intersecting the box.
    #[must_use]
    pub fn get_graph_ids_at(bbox: &AABB2<PointLL>, level: u8) -> Vec<GraphId> {
        let levels = Self::levels();
        if usize::from(level) >= levels.len() {
            return Vec::new();
        }
        levels[usize::from(level)]
            .tiles
            .tile_list(bbox)
            .into_iter()
            .map(|t| GraphId::new(t as u32, u32::from(level), 0))
            .collect()
    }

    /// Tiles at every routing level intersecting the box.
    #[must_use]
    pub fn get_graph_ids(bbox: &AABB2<PointLL>) -> Vec<GraphId> {
        Self::levels()
            .iter()
            .flat_map(|l| Self::get_graph_ids_at(bbox, l.level))
            .collect()
    }

    /// Hierarchy level of a road class.
    #[must_use]
    pub fn get_level(roadclass: RoadClass) -> u8 {
        let levels = Self::levels();
        if roadclass <= levels[0].importance {
            0
        } else if roadclass <= levels[1].importance {
            1
        } else {
            2
        }
    }

    /// The highest level (transit).
    #[must_use]
    pub fn get_max_level() -> u8 {
        Self::get_transit_level().level
    }

    /// Tiling of a level, including the transit level.
    ///
    /// # Errors
    /// Unknown level.
    pub fn get_tiling(level: u8) -> Result<&'static Tiles<PointLL>, InvalidLevel> {
        let levels = Self::levels();
        let transit = Self::get_transit_level();
        if usize::from(level) < levels.len() {
            Ok(&levels[usize::from(level)].tiles)
        } else if level == transit.level {
            Ok(&transit.tiles)
        } else {
            Err(InvalidLevel)
        }
    }

    /// The tile one level up that contains a tile; invalid for level 0.
    ///
    /// # Errors
    /// The child level is unknown.
    pub fn parent(child_tile_id: &GraphId) -> Result<GraphId, InvalidLevel> {
        if child_tile_id.level() == 0 {
            return Ok(GraphId::INVALID);
        }
        let parent_level = (child_tile_id.level() - 1) as u8;
        let parent_tiling = Self::get_tiling(parent_level)?;
        let child_tiling = Self::get_tiling(child_tile_id.level() as u8)?;
        // grab just off of the child's corner to avoid edge cases
        let base = child_tiling.base(child_tile_id.tileid() as i32);
        let half = f64::from(parent_tiling.tile_size() / 2.0);
        let corner = PointLL::new(base.lng() + half, base.lat() + half);
        let parent_tile_index = parent_tiling.tile_id(&corner);
        Ok(GraphId::new(
            parent_tile_index as u32,
            u32::from(parent_level),
            0,
        ))
    }
}
