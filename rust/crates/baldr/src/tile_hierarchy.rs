//! The tile hierarchy constants from `src/baldr/tilehierarchy.cc`.
//!
//! Only the regular world grid is needed here (tile ids, path naming, tile corners), so each level
//! carries its tile size instead of a full `midgard::Tiles`.

use crate::graph_id::GraphId;
use crate::graph_tile_header::K_BINS_DIM;
use crate::graphconstants::RoadClass;
use midgard::PointLL;

#[derive(Debug, Clone, PartialEq)]
pub struct TileLevel {
    pub level: u8,
    pub importance: RoadClass,
    pub name: &'static str,
    /// Tile edge length in degrees over the world bounds `[-180,-90]..[180,90]`.
    pub tile_size: f64,
    pub nsubdivisions: u16,
}

impl TileLevel {
    #[must_use]
    pub const fn new(level: u8, importance: RoadClass, name: &'static str, tile_size: f64) -> Self {
        Self { level, importance, name, tile_size, nsubdivisions: K_BINS_DIM as u16 }
    }

    /// `Tiles::ncolumns()`.
    #[must_use]
    pub fn ncolumns(&self) -> u32 {
        (360.0 / self.tile_size).ceil() as u32
    }

    /// `Tiles::nrows()`.
    #[must_use]
    pub fn nrows(&self) -> u32 {
        (180.0 / self.tile_size).ceil() as u32
    }

    #[must_use]
    pub fn max_tile_id(&self) -> u32 {
        self.ncolumns() * self.nrows() - 1
    }

    /// `Tiles::Base`: south-west corner of a tile.
    #[must_use]
    pub fn base(&self, tileid: u32) -> PointLL {
        let row = tileid / self.ncolumns();
        let col = tileid - row * self.ncolumns();
        PointLL::new(-180.0 + f64::from(col) * self.tile_size, -90.0 + f64::from(row) * self.tile_size)
    }
}

pub struct TileHierarchy;

static LEVELS: [TileLevel; 3] = [
    TileLevel::new(0, RoadClass::Primary, "highway", 4.0),
    TileLevel::new(1, RoadClass::Tertiary, "arterial", 1.0),
    TileLevel::new(2, RoadClass::ServiceOther, "local", 0.25),
];

static TRANSIT_LEVEL: TileLevel = TileLevel::new(3, RoadClass::ServiceOther, "transit", 0.25);

impl TileHierarchy {
    #[must_use]
    pub fn levels() -> &'static [TileLevel] {
        &LEVELS
    }

    #[must_use]
    pub fn transit_level() -> &'static TileLevel {
        &TRANSIT_LEVEL
    }

    /// `TileHierarchy::get_level`.
    #[must_use]
    pub fn get_level(roadclass: RoadClass) -> u8 {
        if roadclass <= LEVELS[0].importance {
            0
        } else if roadclass <= LEVELS[1].importance {
            1
        } else {
            2
        }
    }

    #[must_use]
    pub fn get_max_level() -> u8 {
        TRANSIT_LEVEL.level
    }

    /// The level description for a level id, including the transit level.
    #[must_use]
    pub fn get_tiling(level: u32) -> Option<&'static TileLevel> {
        if (level as usize) < LEVELS.len() {
            Some(&LEVELS[level as usize])
        } else if level == u32::from(TRANSIT_LEVEL.level) {
            Some(&TRANSIT_LEVEL)
        } else {
            None
        }
    }

    /// South-west corner of the tile that `id` belongs to.
    #[must_use]
    pub fn tile_base_ll(id: GraphId) -> Option<PointLL> {
        Self::get_tiling(id.level()).map(|t| t.base(id.tileid()))
    }
}
