//! `valhalla/meili/grid_traversal.h`: the grid squares a line segment passes through.

use midgard::{Coord, Precision};

/// `GridTraversal<coord_t>`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridTraversal {
    minx: f64,
    miny: f64,
    maxx: f64,
    maxy: f64,
    square_width: f64,
    square_height: f64,
    ncols: i32,
    nrows: i32,
}

fn x<C: Coord>(p: &C) -> f64 {
    p.x().to_f64()
}

fn y<C: Coord>(p: &C) -> f64 {
    p.y().to_f64()
}

impl GridTraversal {
    pub fn new(
        minx: f64,
        miny: f64,
        square_width: f64,
        square_height: f64,
        ncols: i32,
        nrows: i32,
    ) -> Self {
        Self {
            minx,
            miny,
            maxx: minx + square_width * f64::from(ncols),
            maxy: miny + square_height * f64::from(nrows),
            square_width,
            square_height,
            ncols,
            nrows,
        }
    }

    /// `SquareAtPoint`: `(col, row)`, possibly outside the grid.
    pub fn square_at_point<C: Coord>(&self, pt: &C) -> (i32, i32) {
        let dx = x(pt) - self.minx;
        let dy = y(pt) - self.miny;
        (
            (dx / self.square_width).floor() as i32,
            (dy / self.square_height).floor() as i32,
        )
    }

    pub fn is_valid_square(&self, col: i32, row: i32) -> bool {
        0 <= col && col < self.ncols && 0 <= row && row < self.nrows
    }

    /// `Traverse`: the squares from `origin` to `dest`, in order.
    pub fn traverse<C: Coord>(&self, origin: &C, dest: &C) -> Vec<(i32, i32)> {
        let height = y(dest) - y(origin);
        let width = x(dest) - x(origin);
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

        let (mut col, mut row) = self.start_square(origin, dest, tangent, cotangent);
        let (dest_col, dest_row) = self.square_at_point(dest);

        let mut squares = Vec::new();
        while !(col == dest_col && row == dest_row) && self.is_valid_square(col, row) {
            squares.push((col, row));

            if col < dest_col && self.intersects_row(origin, tangent, col + 1) == row {
                col += 1;
                continue;
            }
            if dest_col < col && self.intersects_row(origin, tangent, col) == row {
                col -= 1;
                continue;
            }
            if row < dest_row && self.intersects_column(origin, cotangent, row + 1) == col {
                row += 1;
                continue;
            }
            if dest_row < row && self.intersects_column(origin, cotangent, row) == col {
                row -= 1;
                continue;
            }

            if col < dest_col {
                col += 1;
            } else if dest_col < col {
                col -= 1;
            }
            if row < dest_row {
                row += 1;
            } else if dest_row < row {
                row -= 1;
            }
        }

        if self.is_valid_square(col, row) {
            squares.push((col, row));
        }
        squares
    }

    fn intersects_column<C: Coord>(&self, origin: &C, cotangent: f64, row: i32) -> i32 {
        if cotangent.is_infinite() {
            return -1;
        }
        let intersect_y = self.miny + f64::from(row) * self.square_height;
        let intersect_x = (intersect_y - y(origin)) * cotangent + x(origin);
        ((intersect_x - self.minx) / self.square_width).floor() as i32
    }

    fn intersects_row<C: Coord>(&self, origin: &C, tangent: f64, col: i32) -> i32 {
        if tangent.is_infinite() {
            return -1;
        }
        let intersect_x = self.minx + f64::from(col) * self.square_width;
        let intersect_y = (intersect_x - x(origin)) * tangent + y(origin);
        ((intersect_y - self.miny) / self.square_height).floor() as i32
    }

    fn start_square<C: Coord>(
        &self,
        origin: &C,
        dest: &C,
        tangent: f64,
        cotangent: f64,
    ) -> (i32, i32) {
        let (col, row) = self.square_at_point(origin);
        if self.is_valid_square(col, row) {
            return (col, row);
        }

        if x(origin) < self.minx {
            let left_row = self.intersects_row(origin, tangent, 0);
            if self.minx <= x(dest) && self.is_valid_square(0, left_row) {
                return (0, left_row);
            }
        } else if x(origin) >= self.maxx {
            let right_row = self.intersects_row(origin, tangent, self.ncols - 1);
            if x(dest) < self.maxx && self.is_valid_square(self.ncols - 1, right_row) {
                return (self.ncols - 1, right_row);
            }
        }

        if y(origin) < self.miny {
            let bottom_col = self.intersects_column(origin, cotangent, 0);
            if self.miny <= y(dest) && self.is_valid_square(bottom_col, 0) {
                return (bottom_col, 0);
            }
        } else if y(origin) >= self.maxy {
            let top_col = self.intersects_column(origin, cotangent, self.nrows - 1);
            if y(dest) < self.maxy && self.is_valid_square(top_col, self.nrows - 1) {
                return (top_col, self.nrows - 1);
            }
        }

        (-1, -1)
    }
}
