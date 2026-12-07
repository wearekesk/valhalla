//! `valhalla/meili/grid_range_query.h`: items indexed by the grid squares their line segments
//! pass through.

use std::collections::{BTreeSet, HashMap};

use midgard::{AABB2, Coord, LineSegment2, Precision};

use crate::error::{Error, Result};
use crate::grid_traversal::GridTraversal;

/// `GridRangeQuery<item_t, coord_t>`
#[derive(Debug, Clone)]
pub struct GridRangeQuery<T, C: Coord> {
    bbox: AABB2<C>,
    square_width: f32,
    square_height: f32,
    ncols: i32,
    nrows: i32,
    grid: GridTraversal,
    items: HashMap<u32, Vec<T>>,
    empty_item: Vec<T>,
}

impl<T: Clone + Ord, C: Coord> GridRangeQuery<T, C> {
    pub fn new(bbox: AABB2<C>, square_width: f32, square_height: f32) -> Self {
        let width = bbox.maxx().to_f64() - bbox.minx().to_f64();
        let height = bbox.maxy().to_f64() - bbox.miny().to_f64();
        let ncols = (width / f64::from(square_width)).ceil() as i32;
        let nrows = (height / f64::from(square_height)).ceil() as i32;
        let grid = GridTraversal::new(
            bbox.minx().to_f64(),
            bbox.miny().to_f64(),
            f64::from(square_width),
            f64::from(square_height),
            ncols,
            nrows,
        );
        let mut items = HashMap::new();
        items.reserve(i32::midpoint(ncols, nrows).max(0) as usize);
        Self {
            bbox,
            square_width,
            square_height,
            ncols,
            nrows,
            grid,
            items,
            empty_item: Vec::new(),
        }
    }

    pub fn bbox(&self) -> &AABB2<C> {
        &self.bbox
    }

    pub fn nrows(&self) -> i32 {
        self.nrows
    }

    pub fn ncols(&self) -> i32 {
        self.ncols
    }

    pub fn square_width(&self) -> f32 {
        self.square_width
    }

    pub fn square_height(&self) -> f32 {
        self.square_height
    }

    fn out_of_bounds(&self, col: i32, row: i32) -> Error {
        Error::Runtime(format!(
            "SQUARE({col} {row}) is out of the grid bounds ({}x{} squares)",
            self.ncols, self.nrows
        ))
    }

    fn in_bounds(&self, col: i32, row: i32) -> bool {
        0 <= col && col < self.ncols && 0 <= row && row < self.nrows
    }

    /// `GetItemsInSquare`
    ///
    /// # Errors
    /// The square is outside the grid.
    pub fn get_items_in_square(&self, col: i32, row: i32) -> Result<&[T]> {
        if !self.in_bounds(col, row) {
            return Err(self.out_of_bounds(col, row));
        }
        let key = (col + row * self.ncols) as u32;
        Ok(self
            .items
            .get(&key)
            .map_or(&self.empty_item[..], Vec::as_slice))
    }

    /// `AddLineSegment(item, origin, dest)`
    pub fn add_line_segment_points(&mut self, item: &T, origin: &C, dest: &C) {
        for (col, row) in self.grid.traverse(origin, dest) {
            // Traverse only yields valid squares
            debug_assert!(self.in_bounds(col, row));
            let key = (col + row * self.ncols) as u32;
            self.items.entry(key).or_default().push(item.clone());
        }
    }

    /// `AddLineSegment(item, segment)`
    pub fn add_line_segment(&mut self, item: &T, segment: &LineSegment2<C>) {
        self.add_line_segment_points(item, &segment.a(), &segment.b());
    }

    /// `Query`: the items of every square the range touches. C++ returns an
    /// `unordered_set`; this set is ordered so callers iterate deterministically.
    pub fn query(&self, range: &AABB2<C>) -> BTreeSet<T> {
        let (mincol, minrow) = self.grid.square_at_point(&range.minpt());
        let (maxcol, maxrow) = self.grid.square_at_point(&range.maxpt());
        let mincol = 0.max(mincol.min(self.ncols - 1));
        let maxcol = 0.max(maxcol.min(self.ncols - 1));
        let minrow = 0.max(minrow.min(self.nrows - 1));
        let maxrow = 0.max(maxrow.min(self.nrows - 1));

        let mut items = BTreeSet::new();
        for row in minrow..=maxrow {
            for col in mincol..=maxcol {
                if let Ok(squared) = self.get_items_in_square(col, row) {
                    items.extend(squared.iter().cloned());
                }
            }
        }
        items
    }
}
