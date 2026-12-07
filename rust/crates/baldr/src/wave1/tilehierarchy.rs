//! Port of `valhalla/baldr/tilehierarchy.h` and `src/baldr/tilehierarchy.cc`.
//!
//! The per-level tiling is the subset of `midgard::Tiles<PointLL>` the hierarchy uses
//! ([`LevelTiles`]), ported here with the C++ float/double mix so tile ids match exactly. It can be
//! swapped for midgard's `Tiles` once that port lands.

use std::sync::OnceLock;

use midgard::{PointLL, AABB2};

use crate::constants::RoadClass;
use crate::graph_id::GraphId;

/// `kBinsDim` (graphtileheader.h)
const K_BINS_DIM: u16 = 5;

/// An axis aligned box in degrees (`AABB2<PointLL>`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BBox {
    pub minx: f64,
    pub miny: f64,
    pub maxx: f64,
    pub maxy: f64,
}

impl BBox {
    #[must_use]
    pub fn new(minx: f64, miny: f64, maxx: f64, maxy: f64) -> Self {
        Self {
            minx,
            miny,
            maxx,
            maxy,
        }
    }

    #[must_use]
    pub fn width(&self) -> f64 {
        self.maxx - self.minx
    }

    #[must_use]
    pub fn height(&self) -> f64 {
        self.maxy - self.miny
    }

    fn intersects(&self, r2: &BBox) -> bool {
        !((r2.minx < self.minx && r2.maxx < self.minx)
            || (r2.miny < self.miny && r2.maxy < self.miny)
            || (r2.minx > self.maxx && r2.maxx > self.maxx)
            || (r2.miny > self.maxy && r2.maxy > self.maxy))
    }

    /// `AABB2::Intersection`: all zero if the boxes do not intersect.
    #[must_use]
    pub fn intersection(&self, b: &BBox) -> BBox {
        if !self.intersects(b) {
            return BBox::default();
        }
        BBox::new(
            self.minx.max(b.minx),
            self.miny.max(b.miny),
            self.maxx.min(b.maxx),
            self.maxy.min(b.maxy),
        )
    }
}

impl From<&AABB2<f64>> for BBox {
    fn from(b: &AABB2<f64>) -> Self {
        BBox::new(b.minx(), b.miny(), b.maxx(), b.maxy())
    }
}

impl From<BBox> for AABB2<f64> {
    fn from(b: BBox) -> Self {
        AABB2::from_bounds(b.minx, b.miny, b.maxx, b.maxy)
    }
}

/// `midgard::Tiles<PointLL>` as used by the hierarchy (bounds/tile size constructor, wrap x).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelTiles {
    wrapx: bool,
    tilebounds: BBox,
    tilesize: f32,
    nsubdivisions: u16,
    subdivision_size: f32,
    ncolumns: i32,
    nrows: i32,
}

impl LevelTiles {
    #[must_use]
    pub fn new(bounds: BBox, tilesize: f32, subdivisions: u16, wrapx: bool) -> Self {
        let columns = bounds.width() / f64::from(tilesize);
        let rows = bounds.height() / f64::from(tilesize);
        Self {
            wrapx,
            tilebounds: bounds,
            tilesize,
            nsubdivisions: subdivisions,
            subdivision_size: tilesize / f32::from(subdivisions),
            ncolumns: columns.round() as i32,
            nrows: rows.round() as i32,
        }
    }

    #[must_use]
    pub fn tile_size(&self) -> f32 {
        self.tilesize
    }

    #[must_use]
    pub fn subdivision_size(&self) -> f32 {
        self.subdivision_size
    }

    #[must_use]
    pub fn nsubdivisions(&self) -> u16 {
        self.nsubdivisions
    }

    #[must_use]
    pub fn nrows(&self) -> i32 {
        self.nrows
    }

    #[must_use]
    pub fn ncolumns(&self) -> i32 {
        self.ncolumns
    }

    #[must_use]
    pub fn tile_bounds(&self) -> BBox {
        self.tilebounds
    }

    /// Row of a latitude, -1 outside.
    #[must_use]
    pub fn row(&self, y: f64) -> i32 {
        if y < self.tilebounds.miny || y > self.tilebounds.maxy {
            return -1;
        }
        if y == self.tilebounds.maxy {
            self.nrows - 1
        } else {
            ((y - self.tilebounds.miny) / f64::from(self.tilesize)) as i32
        }
    }

    /// Column of a longitude, -1 outside.
    #[must_use]
    pub fn col(&self, x: f64) -> i32 {
        if x < self.tilebounds.minx || x > self.tilebounds.maxx {
            return -1;
        }
        let col = (x - self.tilebounds.minx) / f64::from(self.tilesize);
        if col >= f64::from(self.ncolumns) {
            return self.ncolumns - 1;
        }
        if col >= 0.0 {
            col as i32
        } else {
            (col - 1.0) as i32
        }
    }

    /// Tile id of a point, -1 outside the extent.
    #[must_use]
    pub fn tile_id(&self, ll: &PointLL) -> i32 {
        let (y, x) = (ll.lat(), ll.lng());
        if y < self.tilebounds.miny
            || x < self.tilebounds.minx
            || y > self.tilebounds.maxy
            || x > self.tilebounds.maxx
        {
            return -1;
        }
        self.row(y) * self.ncolumns + self.col(x)
    }

    #[must_use]
    pub fn tile_id_col_row(&self, col: i32, row: i32) -> i32 {
        row * self.ncolumns + col
    }

    /// Lower-left corner of a tile.
    #[must_use]
    pub fn base(&self, tileid: i32) -> PointLL {
        let row = tileid / self.ncolumns;
        let col = tileid - row * self.ncolumns;
        PointLL::new(
            self.tilebounds.minx + f64::from(col as f32 * self.tilesize),
            self.tilebounds.miny + f64::from(row as f32 * self.tilesize),
        )
    }

    #[must_use]
    pub fn tile_bounds_of(&self, tileid: i32) -> BBox {
        let base = self.base(tileid);
        let ts = f64::from(self.tilesize);
        BBox::new(base.lng(), base.lat(), base.lng() + ts, base.lat() + ts)
    }

    /// Tiles intersecting a bounding box, row by row.
    #[must_use]
    pub fn tile_list(&self, bbox: &BBox) -> Vec<i32> {
        let tb = self.tilebounds;
        let mut bboxes = Vec::with_capacity(2);
        if self.wrapx {
            if bbox.minx < tb.minx && bbox.maxx > tb.minx {
                bboxes.push(BBox::new(tb.minx, bbox.miny, bbox.maxx, bbox.maxy));
                bboxes.push(BBox::new(
                    bbox.minx + tb.width(),
                    bbox.miny,
                    tb.maxx,
                    bbox.maxy,
                ));
            } else if bbox.minx < tb.maxx && bbox.maxx > tb.maxx {
                bboxes.push(BBox::new(bbox.minx, bbox.miny, tb.maxx, bbox.maxy));
                bboxes.push(BBox::new(
                    tb.minx,
                    bbox.miny,
                    bbox.maxx - tb.width(),
                    bbox.maxy,
                ));
            } else {
                bboxes.push(bbox.intersection(&tb));
            }
        } else {
            bboxes.push(bbox.intersection(&tb));
        }

        let mut tilelist = Vec::new();
        for bb in &bboxes {
            let minrow = self.row(bb.miny).max(0);
            let maxrow = self.row(bb.maxy).max(0);
            let mincol = self.col(bb.minx).max(0);
            let maxcol = self.col(bb.maxx).max(0);
            for row in minrow..=maxrow {
                let first = self.tile_id_col_row(mincol, row);
                tilelist.extend((0..=maxcol - mincol).map(|i| first + i));
            }
        }
        tilelist
    }
}

/// One level of the tile hierarchy.
#[derive(Debug, Clone, PartialEq)]
pub struct TileLevel {
    pub level: u8,
    pub importance: RoadClass,
    pub name: String,
    pub tiles: LevelTiles,
}

/// `get_tiling` was asked for a level that does not exist.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Invalid level Id for TileHierarchy::get_tiling")]
pub struct InvalidLevel;

fn world() -> BBox {
    BBox::new(-180.0, -90.0, 180.0, 90.0)
}

fn graph_id(tileid: u32, level: u32, id: u32) -> GraphId {
    GraphId::from_parts(tileid, level, id)
}

fn invalid_graph_id() -> GraphId {
    GraphId::new()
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
                    name: "highway".into(),
                    tiles: LevelTiles::new(world(), 4.0, K_BINS_DIM, true),
                },
                TileLevel {
                    level: 1,
                    importance: RoadClass::Tertiary,
                    name: "arterial".into(),
                    tiles: LevelTiles::new(world(), 1.0, K_BINS_DIM, true),
                },
                TileLevel {
                    level: 2,
                    importance: RoadClass::ServiceOther,
                    name: "local".into(),
                    tiles: LevelTiles::new(world(), 0.25, K_BINS_DIM, true),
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
            name: "transit".into(),
            tiles: LevelTiles::new(world(), 0.25, K_BINS_DIM, true),
        })
    }

    /// Tile id of a point at a level; invalid if the level does not exist or the point is outside.
    #[must_use]
    pub fn get_graph_id(pointll: &PointLL, level: u8) -> GraphId {
        let levels = Self::levels();
        if usize::from(level) < levels.len() {
            let tile_id = levels[usize::from(level)].tiles.tile_id(pointll);
            if tile_id >= 0 {
                return graph_id(tile_id as u32, u32::from(level), 0);
            }
        }
        invalid_graph_id()
    }

    /// Bounding box of the tile an id belongs to (routing levels only).
    #[must_use]
    pub fn get_graph_id_bounding_box(id: &GraphId) -> Option<BBox> {
        Self::levels()
            .get(id.level() as usize)
            .map(|l| l.tiles.tile_bounds_of(id.tileid() as i32))
    }

    /// Tiles at a level intersecting the box.
    #[must_use]
    pub fn get_graph_ids_at(bbox: &BBox, level: u8) -> Vec<GraphId> {
        let levels = Self::levels();
        if usize::from(level) >= levels.len() {
            return Vec::new();
        }
        levels[usize::from(level)]
            .tiles
            .tile_list(bbox)
            .into_iter()
            .map(|t| graph_id(t as u32, u32::from(level), 0))
            .collect()
    }

    /// Tiles at every routing level intersecting the box.
    #[must_use]
    pub fn get_graph_ids(bbox: &BBox) -> Vec<GraphId> {
        Self::levels()
            .iter()
            .flat_map(|l| Self::get_graph_ids_at(bbox, l.level))
            .collect()
    }

    /// Hierarchy level of a road class.
    #[must_use]
    pub fn get_level(roadclass: RoadClass) -> u8 {
        let levels = Self::levels();
        if roadclass as u8 <= levels[0].importance as u8 {
            0
        } else if roadclass as u8 <= levels[1].importance as u8 {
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
    pub fn get_tiling(level: u8) -> Result<&'static LevelTiles, InvalidLevel> {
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
            return Ok(invalid_graph_id());
        }
        let parent_level = (child_tile_id.level() - 1) as u8;
        let parent_tiling = Self::get_tiling(parent_level)?;
        let child_tiling = Self::get_tiling(child_tile_id.level() as u8)?;
        // grab just off of the child's corner to avoid edge cases
        let base = child_tiling.base(child_tile_id.tileid() as i32);
        let half = f64::from(parent_tiling.tile_size() / 2.0);
        let corner = PointLL::new(base.lng() + half, base.lat() + half);
        let parent_tile_index = parent_tiling.tile_id(&corner);
        Ok(graph_id(
            parent_tile_index as u32,
            u32::from(parent_level),
            0,
        ))
    }
}
