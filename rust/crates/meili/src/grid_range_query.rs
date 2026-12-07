// Valhalla meili — Grid-based spatial index for range queries.
//
// Ported from `valhalla/meili/grid_range_query.h`.
//
// Indexes line segments (edges) into a spatial grid for efficient range queries. Used by the
// candidate search to quickly find edges near GPS points.

use midgard::{LineSegment2, AABB2};
use std::collections::{HashMap, HashSet};

use crate::grid_traversal::{GridCoord, GridTraversal};

/// A spatial grid that indexes line segments for efficient range queries.
///
/// Line segments are distributed across grid cells they intersect. Range queries return all
/// items stored in cells intersected by the query box.
#[derive(Debug)]
pub struct GridRangeQuery<Item: Clone + Eq + std::hash::Hash, Coord: GridCoord> {
    /// Bounding box of the grid.
    bbox: AABB2<Coord>,
    /// Width of each grid cell.
    square_width: f32,
    /// Height of each grid cell.
    square_height: f32,
    /// Number of columns.
    ncols: usize,
    /// Number of rows.
    nrows: usize,
    /// Grid traversal helper.
    traversal: GridTraversal,
    /// Items indexed by grid cell (col + row * ncols).
    items: HashMap<usize, Vec<Item>>,
}

impl<Item: Clone + Eq + std::hash::Hash, Coord: GridCoord> GridRangeQuery<Item, Coord> {
    /// Create a new grid range query indexer.
    ///
    /// # Arguments
    /// * `bbox` — Bounding box covering all indexed segments.
    /// * `square_width` — Width of each grid cell.
    /// * `square_height` — Height of each grid cell.
    pub fn new(bbox: AABB2<Coord>, square_width: f32, square_height: f32) -> Self {
        let ncols = ((bbox.max_x() - bbox.min_x()) / square_width as f64).ceil() as usize;
        let nrows = ((bbox.max_y() - bbox.min_y()) / square_height as f64).ceil() as usize;

        Self {
            bbox,
            square_width,
            square_height,
            ncols: ncols.max(1),
            nrows: nrows.max(1),
            traversal: GridTraversal::new(
                bbox.min_x(),
                bbox.min_y(),
                square_width as f64,
                square_height as f64,
                ncols.max(1),
                nrows.max(1),
            ),
            items: HashMap::new(),
        }
    }

    /// Bounding box of the grid.
    pub fn bbox(&self) -> &AABB2<Coord> {
        &self.bbox
    }

    /// Number of rows.
    pub fn nrows(&self) -> usize {
        self.nrows
    }

    /// Number of columns.
    pub fn ncols(&self) -> usize {
        self.ncols
    }

    /// Grid cell width.
    pub fn square_width(&self) -> f32 {
        self.square_width
    }

    /// Grid cell height.
    pub fn square_height(&self) -> f32 {
        self.square_height
    }

    /// Get items in a specific grid cell.
    pub fn get_items_in_square(&self, col: i32, row: i32) -> Option<&Vec<Item>> {
        if col < 0 || col >= self.ncols as i32 || row < 0 || row >= self.nrows as i32 {
            return None;
        }
        self.items.get(&(col as usize + row as usize * self.ncols))
    }

    /// Add a line segment to the grid.
    pub fn add_line_segment(&mut self, item: Item, origin: &Coord, dest: &Coord) {
        for (col, row) in self.traversal.traverse(origin, dest) {
            if col >= 0 && col < self.ncols as i32 && row >= 0 && row < self.nrows as i32 {
                let key = (col as usize) + (row as usize) * self.ncols;
                self.items.entry(key).or_default().push(item.clone());
            }
        }
    }

    /// Add a line segment to the grid.
    pub fn add_line_segment_seg(&mut self, item: Item, segment: &LineSegment2<Coord>) {
        self.add_line_segment(item, segment.a(), segment.b());
    }

    /// Query all items intersecting the given range box.
    pub fn query(&self, range: &AABB2<Coord>) -> HashSet<Item>
    where
        Item: Clone,
    {
        let mut items = HashSet::new();

        let (min_col, min_row) = match self.traversal.square_at_point(range.min_pt()) {
            Some(s) => s,
            None => return items,
        };
        let (max_col, max_row) = match self.traversal.square_at_point(range.max_pt()) {
            Some(s) => s,
            None => return items,
        };

        let min_col = (0..=self.ncols as i32)
            .max(min_col)
            .min(self.ncols as i32 - 1);
        let max_col = (0..=self.ncols as i32)
            .max(min_col)
            .min(self.ncols as i32 - 1);
        let min_row = (0..=self.nrows as i32)
            .max(min_row)
            .min(self.nrows as i32 - 1);
        let max_row = (0..=self.nrows as i32)
            .max(min_row)
            .min(self.nrows as i32 - 1);

        for row in min_row..=max_row {
            for col in min_col..=max_col {
                if let Some(cell_items) = self.get_items_in_square(col, row) {
                    for item in cell_items {
                        items.insert(item.clone());
                    }
                }
            }
        }

        items
    }
}
