// Tile index math and spatial binning. Migrated from valhalla/midgard/tiles.h and valhalla/midgard/point_tile_index.h.
//
/// Coordinate-to-tile-index conversion and spatial binning for
/// fast proximity queries on lat/lng point sets.
use std::collections::{HashMap, HashSet};

use crate::constants::{K_RAD_EARTH_METERS_D, K_RAD_PER_DEG_D};
use crate::geometry::aabb2::AABB2;
use crate::geometry::linesegment2::LineSegment2;
use crate::geometry::point2::{FloatCoord, PointXY};
use crate::geometry::pointll::GeoPoint;

/// Neighbor positions around a tile (8 directions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Neighbor {
    BottomLeft = 0,
    Left = 1,
    TopLeft = 2,
    Top = 3,
    TopRight = 4,
    Right = 5,
    BottomRight = 6,
    Bottom = 7,
}

/// Tile-based spatial binning for geographic coordinates.
///
/// Ported from `Tiles<coord_t>`. Subdivides the Earth into a grid of
/// tiles and supports querying neighbors, tile bounds, and tile lists.
///
/// Three hierarchy levels:
/// - Level 0: 4° tiles (highways + shortcuts)
/// - Level 1: 1° tiles (arterials + shortcuts)
/// - Level 2: 0.25° tiles (local roads)
#[derive(Debug, Clone)]
pub struct Tiles<C> {
    _marker: std::marker::PhantomData<C>,
    wrap_x: bool,
    tile_bounds: AABB2<f64>,
    tile_size: f64,
    nrows: i32,
    ncolumns: i32,
    n_subdivisions: u16,
    subdivision_size: f64,
}

impl<C: TileCoord> Tiles<C> {
    /// Create a new tile grid.
    pub fn new(tile_bounds: AABB2<f64>, tile_size: f64, wrap_x: bool) -> Self {
        let tile_size_deg = tile_size;
        let nrows = if tile_size_deg > 0.0 {
            (tile_bounds.maxy() - tile_bounds.miny()) / tile_size_deg
        } else {
            1.0
        };
        let ncolumns = if tile_size_deg > 0.0 {
            (tile_bounds.maxx() - tile_bounds.minx()) / tile_size_deg
        } else {
            1.0
        };

        Self {
            _marker: std::marker::PhantomData,
            wrap_x,
            tile_bounds,
            tile_size: tile_size_deg,
            nrows: nrows as i32,
            ncolumns: ncolumns as i32,
            n_subdivisions: 1,
            subdivision_size: tile_size_deg,
        }
    }

    /// Tile size in degrees.
    pub fn tile_size(&self) -> f64 {
        self.subdivision_size
    }

    /// Number of rows.
    pub fn nrows(&self) -> i32 {
        self.nrows
    }

    /// Number of columns.
    pub fn ncolumns(&self) -> i32 {
        self.ncolumns
    }

    /// Number of subdivisions.
    pub fn n_subdivisions(&self) -> u16 {
        self.n_subdivisions
    }

    /// Tile bounds (the full extent).
    pub fn tile_bounds(&self) -> &AABB2<f64> {
        &self.tile_bounds
    }

    /// Get the row index for a point.
    pub fn row(&self, point: &C) -> i32 {
        let y = point.y();
        let row = ((y - self.tile_bounds.miny()) / self.subdivision_size) as i32;
        row.clamp(0, self.nrows - 1)
    }

    /// Get the column index for a point.
    pub fn col(&self, point: &C) -> i32 {
        let x = point.x();
        let col = ((x - self.tile_bounds.minx()) / self.subdivision_size) as i32;
        if self.wrap_x {
            let wrapped = col.rem_euclid(self.ncolumns);
            wrapped as i32
        } else {
            col.clamp(0, self.ncolumns - 1)
        }
    }

    /// Get the tile ID for a row/column pair.
    pub fn tile_id(&self, row: i32, col: i32) -> u32 {
        ((row as u32) << 16) | (col as u32 & 0xFFFF)
    }

    /// Get the tile ID for a point.
    pub fn tile_id_for_point(&self, point: &C) -> u32 {
        self.tile_id(self.row(point), self.col(point))
    }

    /// Get row and column for a point.
    pub fn get_row_col(&self, point: &C) -> (i32, i32) {
        (self.row(point), self.col(point))
    }

    /// Get the base (top-left) point for a tile ID.
    pub fn base(&self, tile_id: u32) -> C {
        let row = (tile_id >> 16) as i32;
        let col = (tile_id & 0xFFFF) as i32;
        let x = self.tile_bounds.minx() + col as f64 * self.subdivision_size;
        let y = self.tile_bounds.miny() + row as f64 * self.subdivision_size;
        C::from_xy(x, y)
    }

    /// Get the bounds of a tile.
    pub fn tile_bounds_at(&self, tile_id: u32) -> AABB2<f64> {
        let base = self.base(tile_id);
        let max_x = base.x() + self.subdivision_size;
        let max_y = base.y() + self.subdivision_size;
        AABB2::from_bounds(base.x(), base.y(), max_x, max_y)
    }

    /// Get the center of a tile.
    pub fn tile_center(&self, tile_id: u32) -> C {
        let bounds = self.tile_bounds_at(tile_id);
        C::from_xy(
            (bounds.minx() + bounds.maxx()) * 0.5,
            (bounds.miny() + bounds.maxy()) * 0.5,
        )
    }

    /// Get neighboring tile IDs.
    ///
    /// Returns a tuple of (tile_id, subdivision_level) for each neighbor.
    pub fn get_neighbors(&self, tile_id: u32) -> Vec<(u32, u16)> {
        let row = (tile_id >> 16) as i32;
        let col = (tile_id & 0xFFFF) as i32;

        // Direction vectors: BL, L, TL, T, TR, R, BR, B
        let dx = [-1, 0, 1, -1, 1, 0, -1, 0];
        let dy = [-1, -1, -1, 0, 0, 1, 1, 1];

        let mut neighbors = Vec::with_capacity(8);
        for i in 0..8 {
            let nx = col + dx[i];
            let ny = row + dy[i];

            if self.wrap_x {
                let wrapped_col = nx.rem_euclid(self.ncolumns);
                let new_id = ((ny as u32) << 16) | (wrapped_col as u32 & 0xFFFF);
                neighbors.push((new_id, 0));
            } else if nx >= 0 && nx < self.ncolumns && ny >= 0 && ny < self.nrows {
                let new_id = ((ny as u32) << 16) | (nx as u32 & 0xFFFF);
                neighbors.push((new_id, 0));
            }
        }

        neighbors
    }

    /// Get the top neighbor tile ID.
    pub fn top_neighbor(&self, tile_id: u32) -> Option<u32> {
        let row = (tile_id >> 16) as i32;
        let col = (tile_id & 0xFFFF) as i32;
        let new_row = row - 1;
        if new_row >= 0 {
            Some(((new_row as u32) << 16) | (col as u32 & 0xFFFF))
        } else {
            None
        }
    }

    /// Get the bottom neighbor tile ID.
    pub fn bottom_neighbor(&self, tile_id: u32) -> Option<u32> {
        let row = (tile_id >> 16) as i32;
        let col = (tile_id & 0xFFFF) as i32;
        let new_row = row + 1;
        if new_row < self.nrows {
            Some(((new_row as u32) << 16) | (col as u32 & 0xFFFF))
        } else {
            None
        }
    }

    /// Check if two tiles are neighbors.
    pub fn are_neighbors(&self, a: u32, b: u32) -> bool {
        let neighbors = self.get_neighbors(a);
        neighbors.iter().any(|&(tid, _)| tid == b)
    }

    /// Get all tile IDs that a bounding box intersects.
    pub fn tile_list_for_bbox(&self, bbox: &AABB2<f64>) -> Vec<u32> {
        let min_row = self.row_geo(bbox.minx(), bbox.miny());
        let max_row = self.row_geo(bbox.maxx(), bbox.maxy());
        let min_col = self.col_geo(bbox.minx(), bbox.miny());
        let max_col = self.col_geo(bbox.maxx(), bbox.maxy());

        let mut tiles = Vec::new();
        for row in min_row..=max_row {
            for col in min_col..=max_col {
                tiles.push(self.tile_id(row, col));
            }
        }
        tiles
    }

    /// Get the bin bounding box for a tile ID.
    pub fn bin_bbox(&self, tile_id: u32) -> AABB2<f64> {
        self.tile_bounds_at(tile_id)
    }

    // Internal helpers for f64-based coordinate queries
    fn row_geo(&self, x: f64, y: f64) -> i32 {
        let row = ((y - self.tile_bounds.miny()) / self.subdivision_size) as i32;
        row.clamp(0, self.nrows - 1)
    }

    fn col_geo(&self, x: f64, y: f64) -> i32 {
        let col = ((x - self.tile_bounds.minx()) / self.subdivision_size) as i32;
        if self.wrap_x {
            let wrapped = col.rem_euclid(self.ncolumns);
            wrapped as i32
        } else {
            col.clamp(0, self.ncolumns - 1)
        }
    }

    /// Total tile count.
    pub fn tile_count(&self) -> u32 {
        (self.nrows as u32) * (self.ncolumns as u32)
    }
}

/// Trait for coordinates used in tiling.
pub trait TileCoord: Copy + PartialOrd + std::fmt::Debug {
    fn x(&self) -> f64;
    fn y(&self) -> f64;
    fn from_xy(x: f64, y: f64) -> Self;
}

impl TileCoord for PointXY<f32> {
    fn x(&self) -> f64 {
        self.x as f64
    }
    fn y(&self) -> f64 {
        self.y as f64
    }
    fn from_xy(x: f64, y: f64) -> Self {
        PointXY::new(x as f32, y as f32)
    }
}

impl TileCoord for GeoPoint {
    fn x(&self) -> f64 {
        self.lng()
    }
    fn y(&self) -> f64 {
        self.lat()
    }
    fn from_xy(x: f64, y: f64) -> Self {
        GeoPoint::new(x, y)
    }
}

/// Spatial index for fast nearest-neighbor queries on polylines.
///
/// Ported from `PointTileIndex`. Bins points into tiles at a configurable
/// resolution, then answers "points near me" queries in O(1) average time
/// (hash lookup + distance verification).
///
/// Important: points returned by `get_points_near` may be up to
/// 2× the tile width away. Always verify with a more accurate distance
/// calculation.
#[derive(Debug, Clone)]
pub struct PointTileIndex {
    tiles: Tiles<GeoPoint>,
    tiled_space: HashMap<u32, HashSet<usize>>,
    pub points: Vec<GeoPoint>,
}

impl PointTileIndex {
    /// Create a spatial index from a polyline.
    ///
    /// `tile_width_degrees` determines the bin size. All "near" queries
    /// will be based on this distance.
    pub fn new<C>(tile_width_degrees: f64, polyline: &[C]) -> Self
    where
        C: TileCoord,
    {
        // Compute bounds as f64 directly since TileCoord provides x()/y() as f64
        let min_x = polyline.iter().map(|p| p.x()).fold(f64::INFINITY, f64::min);
        let min_y = polyline.iter().map(|p| p.y()).fold(f64::INFINITY, f64::min);
        let max_x = polyline
            .iter()
            .map(|p| p.x())
            .fold(f64::NEG_INFINITY, f64::max);
        let max_y = polyline
            .iter()
            .map(|p| p.y())
            .fold(f64::NEG_INFINITY, f64::max);
        let geo_bounds = AABB2::<f64>::from_bounds(min_x, min_y, max_x, max_y);
        let tiles = Tiles::new(geo_bounds, tile_width_degrees, false);

        let mut index = Self {
            tiles,
            tiled_space: HashMap::new(),
            points: Vec::new(),
        };

        // Convert polyline points to GeoPoint and bin them
        for (i, pt) in polyline.iter().enumerate() {
            let geo_pt = GeoPoint::new(pt.x(), pt.y());
            index.points.push(geo_pt);
            let tile_id = index.tiles.tile_id_for_point(&geo_pt);
            index
                .tiled_space
                .entry(tile_id)
                .or_insert_with(HashSet::new)
                .insert(i);
        }

        index
    }

    /// Get all points roughly within the tile width of a given point.
    ///
    /// Some returned points may be up to 2× the tile width away.
    pub fn get_points_near(&self, pt: &GeoPoint) -> HashSet<usize> {
        let tile_id = self.tiles.tile_id_for_point(pt);
        let mut result = HashSet::new();

        // Check the tile itself
        if let Some(indices) = self.tiled_space.get(&tile_id) {
            result.extend(indices);
        }

        // Check neighboring tiles
        let neighbors = self.tiles.get_neighbors(tile_id);
        for (n_tile_id, _) in neighbors {
            if let Some(indices) = self.tiled_space.get(&n_tile_id) {
                result.extend(indices);
            }
        }

        result
    }

    /// Get all points roughly within the tile width of a line segment.
    pub fn get_points_near_segment(&self, seg: &LineSegment2<f64>) -> HashSet<usize> {
        let mut result = HashSet::new();

        // Check tiles at both endpoints and their neighbors
        let endpoints = [seg.a(), seg.b()];
        for pt in &endpoints {
            let geo_pt = GeoPoint::new(pt.x(), pt.y());
            let tile_id = self.tiles.tile_id_for_point(&geo_pt);
            if let Some(indices) = self.tiled_space.get(&tile_id) {
                result.extend(indices);
            }
            let neighbors = self.tiles.get_neighbors(tile_id);
            for (n_tile_id, _) in neighbors {
                if let Some(indices) = self.tiled_space.get(&n_tile_id) {
                    result.extend(indices);
                }
            }
        }

        result
    }

    /// Remove a point by index.
    pub fn remove_point(&mut self, idx: usize) {
        if idx < self.points.len() {
            let pt = self.points[idx];
            let tile_id = self.tiles.tile_id_for_point(&pt);
            if let Some(indices) = self.tiled_space.get_mut(&tile_id) {
                indices.remove(&idx);
                if indices.is_empty() {
                    self.tiled_space.remove(&tile_id);
                }
            }
        }
    }

    /// Remove a range of points by index.
    pub fn remove_points(&mut self, start: usize, end: usize) {
        for i in start..end {
            self.remove_point(i);
        }
    }

    /// Compute bounding box of a set of coordinates.
    fn compute_bounds<C: TileCoord + FloatCoord>(points: &[C]) -> AABB2<C> {
        if points.is_empty() {
            return AABB2::new();
        }
        let min_x = points.iter().map(|p| p.x()).fold(f64::INFINITY, f64::min);
        let min_y = points.iter().map(|p| p.y()).fold(f64::INFINITY, f64::min);
        let max_x = points
            .iter()
            .map(|p| p.x())
            .fold(f64::NEG_INFINITY, f64::max);
        let max_y = points
            .iter()
            .map(|p| p.y())
            .fold(f64::NEG_INFINITY, f64::max);
        AABB2::from_bounds(
            C::from_f64(min_x).unwrap_or_default(),
            C::from_f64(min_y).unwrap_or_default(),
            C::from_f64(max_x).unwrap_or_default(),
            C::from_f64(max_y).unwrap_or_default(),
        )
    }
}
