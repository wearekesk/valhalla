//! Port of `valhalla/midgard/point_tile_index.h` and `src/midgard/point_tile_index.cc`.

use std::collections::{HashMap, HashSet};

use crate::aabb2::AABB2;
use crate::linesegment2::LineSegment2;
use crate::pointll::PointLL;
use crate::tiles::Tiles;

/// Spatial bins over a polyline's points for "points near a segment" queries.
#[derive(Debug, Clone, Default)]
pub struct PointTileIndex {
    tiles: Option<Tiles<PointLL>>,
    tiled_space: HashMap<u32, HashSet<usize>>,
    /// All points; deleted ones are replaced by [`PointTileIndex::DELETED_POINT`].
    pub points: Vec<PointLL>,
}

impl PointTileIndex {
    /// An invalid lat/lon marking a removed point.
    pub const DELETED_POINT: PointLL = PointLL::new(1000.0, 1000.0);

    pub fn new(tile_width_degrees: f64, polyline: &[PointLL]) -> Self {
        let mut index = Self::default();
        if polyline.is_empty() || tile_width_degrees <= 0.0 {
            return index;
        }

        let mut min_lat = 1000.0f64;
        let mut max_lat = -1000.0f64;
        let mut min_lng = 1000.0f64;
        let mut max_lng = -1000.0f64;
        for p in polyline {
            if p.lat() < min_lat {
                min_lat = p.lat();
            }
            if p.lat() > max_lat {
                max_lat = p.lat();
            }
            if p.lng() < min_lng {
                min_lng = p.lng();
            }
            if p.lng() > max_lng {
                max_lng = p.lng();
            }
        }

        // a buffer of tiles on every side so neighbor queries never wrap
        const TILE_BUFFER: i32 = 2;
        min_lat -= f64::from(TILE_BUFFER) * tile_width_degrees;
        min_lng -= f64::from(TILE_BUFFER) * tile_width_degrees;
        max_lat += f64::from(2 * TILE_BUFFER) * tile_width_degrees;
        max_lng += f64::from(2 * TILE_BUFFER) * tile_width_degrees;
        let deltax = max_lng - min_lng;
        let deltay = max_lat - min_lat;
        let min_pt = PointLL::new(min_lng, min_lat);
        let num_x_divs = (deltax / tile_width_degrees).ceil() as i32;
        let num_y_divs = (deltay / tile_width_degrees).ceil() as i32;

        let mut num_divs = 2 * TILE_BUFFER + num_y_divs.max(num_x_divs);
        // tile ids are int32_t so cap the number of divisions
        let max_divs = f64::from(i32::MAX).sqrt().floor() as i32;
        num_divs = max_divs.min(num_divs);

        let tiles = Tiles::from_min_pt(
            &min_pt,
            tile_width_degrees as f32,
            num_divs,
            num_divs,
            1,
            true,
        );
        index.points.reserve(polyline.len());
        index.tiled_space.reserve(polyline.len());
        for (i, p) in polyline.iter().enumerate() {
            index.points.push(*p);
            let tid = tiles.tile_id(p);
            index.tiled_space.entry(tid as u32).or_default().insert(i);
        }
        index.tiles = Some(tiles);
        index
    }

    /// Points within roughly one tile width of `pt` (possibly up to two).
    pub fn get_points_near(&self, pt: &PointLL) -> HashSet<usize> {
        self.get_points_near_segment(&LineSegment2::new(*pt, *pt))
    }

    /// Points within roughly one tile width of `seg` (possibly up to two).
    pub fn get_points_near_segment(&self, seg: &LineSegment2<PointLL>) -> HashSet<usize> {
        let mut near_pts = HashSet::new();
        let Some(tiles) = &self.tiles else {
            return near_pts;
        };
        let a = seg.a();
        let b = seg.b();

        let minpt = PointLL::new(min(a.x(), b.x()), min(a.y(), b.y()));
        let mintid = tiles.left_neighbor(tiles.bottom_neighbor(tiles.tile_id(&minpt)));
        let mintidbox = tiles.tile_bounds_id(mintid);

        let maxpt = PointLL::new(max(a.x(), b.x()), max(a.y(), b.y()));
        let maxtid = tiles.right_neighbor(tiles.top_neighbor(tiles.tile_id(&maxpt)));
        let maxtidbox = tiles.tile_bounds_id(maxtid);

        let mut thebox: AABB2<PointLL> = mintidbox;
        thebox.expand(&maxtidbox);
        for tid in tiles.tile_list(&thebox) {
            if let Some(pts) = self.tiled_space.get(&(tid as u32)) {
                near_pts.extend(pts.iter().copied());
            }
        }
        near_pts
    }

    /// Mark a point deleted and drop it from its bin.
    pub fn remove_point(&mut self, idx: usize) {
        if let Some(tiles) = &self.tiles {
            let tid = tiles.tile_id(&self.points[idx]) as u32;
            if let Some(tile_points) = self.tiled_space.get_mut(&tid) {
                tile_points.remove(&idx);
            }
        }
        self.points[idx] = Self::DELETED_POINT;
    }

    /// Remove `[start_index, end_index)`.
    pub fn remove_points(&mut self, start_index: usize, end_index: usize) {
        for i in start_index..end_index {
            self.remove_point(i);
        }
    }
}

#[inline]
fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
#[inline]
fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}
