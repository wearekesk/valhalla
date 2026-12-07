// Valhalla meili — Spatial grid traversal for range queries.
//
// Ported from `valhalla/meili/grid_traversal.h`.
//
// Implements a Bresenham-like grid traversal algorithm to find all grid squares intersected by
// a line segment. Used by the candidate search to efficiently find edges near GPS points.

/// Traverses a 2D grid along a line from origin to destination, returning all intersected squares.
///
/// This is the Rust port of C++ `GridTraversal<coord_t>`. It uses a digital differential
/// analyzer (DDA) approach similar to Bresenham's line algorithm to step through grid cells.
#[derive(Debug)]
pub struct GridTraversal {
    /// Minimum X coordinate of the grid.
    minx: f64,
    /// Minimum Y coordinate of the grid.
    miny: f64,
    /// Maximum X coordinate of the grid.
    maxx: f64,
    /// Maximum Y coordinate of the grid.
    maxy: f64,
    /// Width of each grid square.
    square_width: f64,
    /// Height of each grid square.
    square_height: f64,
    /// Number of columns in the grid.
    ncols: usize,
    /// Number of rows in the grid.
    nrows: usize,
}

/// A 2D coordinate used for grid traversal.
pub trait GridCoord {
    fn x(&self) -> f64;
    fn y(&self) -> f64;
}

impl GridTraversal {
    /// Create a new grid traversal over the given bounding box.
    pub fn new(
        minx: f64,
        miny: f64,
        square_width: f64,
        square_height: f64,
        ncols: usize,
        nrows: usize,
    ) -> Self {
        Self {
            minx,
            miny,
            maxx: minx + square_width * ncols as f64,
            maxy: miny + square_height * nrows as f64,
            square_width,
            square_height,
            ncols,
            nrows,
        }
    }

    /// Find the grid square containing the given point.
    #[inline]
    pub fn square_at_point<C: GridCoord>(&self, pt: &C) -> Option<(i32, i32)> {
        let dx = pt.x() - self.minx;
        let dy = pt.y() - self.miny;
        let col = (dx / self.square_width) as i32;
        let row = (dy / self.square_height) as i32;
        if self.is_valid_square(col, row) {
            Some((col, row))
        } else {
            None
        }
    }

    /// Check if a square coordinate is within grid bounds.
    #[inline]
    pub fn is_valid_square(&self, col: i32, row: i32) -> bool {
        col >= 0 && col < self.ncols as i32 && row >= 0 && row < self.nrows as i32
    }

    /// Find all grid squares intersected by the line from origin to destination.
    ///
    /// Returns the list of (col, row) pairs in traversal order.
    pub fn traverse<C: GridCoord>(&self, origin: &C, dest: &C) -> Vec<(i32, i32)> {
        let height = dest.y() - origin.y();
        let width = dest.x() - origin.x();
        let tangent = if width == 0.0 {
            f64::INFINITY
        } else {
            height / width
        };
        let cotangent = if height == 0.0 {
            f64::INFINITY
        } else {
            width / height
        };

        let (col, row) = self.start_square(origin, dest, tangent, cotangent);
        let (dest_col, dest_row) = match self.square_at_point(dest) {
            Some(c) => c,
            None => return Vec::new(),
        };

        // If origin is already at destination
        if col == dest_col && row == dest_row {
            if self.is_valid_square(col, row) {
                return vec![(col, row)];
            }
            return Vec::new();
        }

        let mut squares = Vec::new();

        // Step through grid cells until we reach the destination
        let (mut cur_col, mut cur_row) = (col, row);
        while (cur_col != dest_col || cur_row != dest_row) && self.is_valid_square(cur_col, cur_row)
        {
            squares.push((cur_col, cur_row));

            // Calculate next intersecting square using DDA
            let next = self.next_square(
                cur_col, cur_row, dest_col, dest_row, origin, tangent, cotangent,
            );
            cur_col = next.0;
            cur_row = next.1;
        }

        // Append the last square if valid
        if self.is_valid_square(cur_col, cur_row) {
            squares.push((cur_col, cur_row));
        }

        squares
    }

    /// Find the starting square, handling cases where origin is outside the grid.
    fn start_square<C: GridCoord>(
        &self,
        origin: &C,
        dest: &C,
        tangent: f64,
        cotangent: f64,
    ) -> (i32, i32) {
        // First try the square containing the origin
        if let Some(square) = self.square_at_point(origin) {
            return square;
        }

        // Origin is outside the grid — find the first intersecting square
        // Left side of the grid
        if origin.x() < self.minx {
            let left_row = self.intersects_row(origin, tangent, 0);
            if self.minx <= dest.x() && self.is_valid_square(0, left_row) {
                return (0, left_row);
            }
        }
        // Right side of the grid
        else if origin.x() >= self.maxx {
            let right_row = self.intersects_row(origin, tangent, (self.ncols - 1) as i32);
            if dest.x() < self.maxx && self.is_valid_square((self.ncols - 1) as i32, right_row) {
                return ((self.ncols - 1) as i32, right_row);
            }
        }

        // Bottom side of the grid
        if origin.y() < self.miny {
            let bottom_col = self.intersects_column(origin, cotangent, 0);
            if self.miny <= dest.y() && self.is_valid_square(bottom_col, 0) {
                return (bottom_col, 0);
            }
        }
        // Top side of the grid
        else if origin.y() >= self.maxy {
            let top_col = self.intersects_column(origin, cotangent, (self.nrows - 1) as i32);
            if dest.y() < self.maxy && self.is_valid_square(top_col, (self.nrows - 1) as i32) {
                return (top_col, (self.nrows - 1) as i32);
            }
        }

        // Not intersecting the grid
        (-1, -1)
    }

    /// Find which row a ray intersects at the given column boundary.
    fn intersects_row<C: GridCoord>(&self, origin: &C, tangent: f64, col: i32) -> i32 {
        if tangent.is_infinite() {
            return -1;
        }
        let intersect_x = self.minx + col as f64 * self.square_width;
        let intersect_y = (intersect_x - origin.x()) * tangent + origin.y();
        ((intersect_y - self.miny) / self.square_height) as i32
    }

    /// Find which column a ray intersects at the given row boundary.
    fn intersects_column<C: GridCoord>(&self, origin: &C, cotangent: f64, row: i32) -> i32 {
        if cotangent.is_infinite() {
            return -1;
        }
        let intersect_y = self.miny + row as f64 * self.square_height;
        let intersect_x = (intersect_y - origin.y()) * cotangent + origin.x();
        ((intersect_x - self.minx) / self.square_width) as i32
    }

    /// Determine the next square to visit when traversing from (col, row) toward (dest_col, dest_row).
    fn next_square(
        &self,
        col: i32,
        row: i32,
        dest_col: i32,
        dest_row: i32,
        origin: &impl GridCoord,
        tangent: f64,
        cotangent: f64,
    ) -> (i32, i32) {
        // Check if we cross a column boundary
        if col < dest_col && self.intersects_row(origin, tangent, col + 1) == row {
            return (col + 1, row);
        }
        if dest_col < col && self.intersects_row(origin, tangent, col) == row {
            return (col - 1, row);
        }
        // Check if we cross a row boundary
        if row < dest_row && self.intersects_column(origin, cotangent, row + 1) == col {
            return (col, row + 1);
        }
        if dest_row < row && self.intersects_column(origin, cotangent, row) == col {
            return (col, row - 1);
        }

        // Move along diagonal if no boundary crossing found
        let dc = if col < dest_col {
            1
        } else if dest_col < col {
            -1
        } else {
            0
        };
        let dr = if row < dest_row {
            1
        } else if dest_row < row {
            -1
        } else {
            0
        };
        (col + dc, row + dr)
    }
}
