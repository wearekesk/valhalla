//! Port of `valhalla/midgard/tiles.h` and `src/midgard/tiles.cc`.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use crate::aabb2::AABB2;
use crate::coord::Coord;
use crate::distanceapproximator::DistanceApproximator;
use crate::ellipse::{Ellipse, IntersectCase};
use crate::error::MidgardError;
use crate::polyline2::Polyline2;
use crate::precision::Precision;
use crate::util::resample_spherical_polyline;

/// Direction of a neighboring bin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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

impl Neighbor {
    const ALL: [Neighbor; 8] = [
        Neighbor::BottomLeft,
        Neighbor::Left,
        Neighbor::TopLeft,
        Neighbor::Top,
        Neighbor::TopRight,
        Neighbor::Right,
        Neighbor::BottomRight,
        Neighbor::Bottom,
    ];
}

/// Regular grid of square tiles over a bounding box, row-major from the bottom left,
/// each optionally split into `nsubdivisions`² bins.
#[derive(Debug, Clone)]
pub struct Tiles<C: Coord> {
    wrapx: bool,
    tilebounds: AABB2<C>,
    tilesize: f32,
    nrows: i32,
    ncolumns: i32,
    nsubdivisions: u16,
    subdivision_size: f32,
}

impl<C: Coord> Tiles<C> {
    /// C++ defaults: `subdivisions = 1`, `wrapx = true`. Rows and columns are rounded so
    /// `tilesize` should divide the bounds evenly.
    pub fn new(bounds: &AABB2<C>, tilesize: f32, subdivisions: u16, wrapx: bool) -> Self {
        let ts = C::Value::from_f32(tilesize);
        let columns = bounds.width() / ts;
        let rows = bounds.height() / ts;
        Self {
            wrapx,
            tilebounds: *bounds,
            tilesize,
            nrows: rows.round().to_i32(),
            ncolumns: columns.round().to_i32(),
            nsubdivisions: subdivisions,
            subdivision_size: tilesize / f32::from(subdivisions),
        }
    }

    /// Tileset with an exact number of columns and rows starting at `min_pt`.
    pub fn from_min_pt(
        min_pt: &C,
        tile_size: f32,
        columns: i32,
        rows: i32,
        subdivisions: u16,
        wrapx: bool,
    ) -> Self {
        let maxpt = C::new(
            min_pt.x() + C::Value::from_f32(columns as f32 * tile_size),
            min_pt.y() + C::Value::from_f32(rows as f32 * tile_size),
        );
        Self {
            wrapx,
            tilebounds: AABB2::from_points(min_pt, &maxpt),
            tilesize: tile_size,
            nrows: rows,
            ncolumns: columns,
            nsubdivisions: subdivisions,
            subdivision_size: tile_size / f32::from(subdivisions),
        }
    }

    pub fn tile_size(&self) -> f32 {
        self.tilesize
    }
    pub fn subdivision_size(&self) -> f32 {
        self.subdivision_size
    }
    pub fn nrows(&self) -> i32 {
        self.nrows
    }
    pub fn ncolumns(&self) -> i32 {
        self.ncolumns
    }
    pub fn nsubdivisions(&self) -> u16 {
        self.nsubdivisions
    }
    pub fn wrapx(&self) -> bool {
        self.wrapx
    }

    /// Bounds of the whole tileset.
    pub fn tile_bounds(&self) -> AABB2<C> {
        self.tilebounds
    }

    pub fn shift_tile_bounds(&mut self, shift: &C) {
        self.tilebounds = AABB2::new(
            self.tilebounds.minx() - shift.x(),
            self.tilebounds.miny() - shift.y(),
            self.tilebounds.maxx() - shift.x(),
            self.tilebounds.maxy() - shift.y(),
        );
    }

    /// Row containing `y`, -1 when outside.
    pub fn row(&self, y: C::Value) -> i32 {
        if y < self.tilebounds.miny() || y > self.tilebounds.maxy() {
            return -1;
        }
        if y == self.tilebounds.maxy() {
            self.nrows - 1
        } else {
            ((y - self.tilebounds.miny()) / C::Value::from_f32(self.tilesize)).to_i32()
        }
    }

    /// Column containing `x`, -1 when outside.
    pub fn col(&self, x: C::Value) -> i32 {
        if x < self.tilebounds.minx() || x > self.tilebounds.maxx() {
            return -1;
        }
        let col = (x - self.tilebounds.minx()) / C::Value::from_f32(self.tilesize);
        if col >= C::Value::from_i32(self.ncolumns) {
            return self.ncolumns - 1;
        }
        if col >= C::Value::ZERO {
            col.to_i32()
        } else {
            (col - C::Value::ONE).to_i32()
        }
    }

    pub fn tile_id(&self, c: &C) -> i32 {
        self.tile_id_yx(c.y(), c.x())
    }

    /// `TileId(y, x)`; -1 when outside.
    pub fn tile_id_yx(&self, y: C::Value, x: C::Value) -> i32 {
        if y < self.tilebounds.miny()
            || x < self.tilebounds.minx()
            || y > self.tilebounds.maxy()
            || x > self.tilebounds.maxx()
        {
            return -1;
        }
        (self.row(y) * self.ncolumns) + self.col(x)
    }

    /// `TileId(col, row)`.
    pub fn tile_id_col_row(&self, col: i32, row: i32) -> i32 {
        (row * self.ncolumns) + col
    }

    /// `(row, column)` of a tile.
    pub fn get_row_column(&self, tileid: i32) -> (i32, i32) {
        (tileid / self.ncolumns, tileid % self.ncolumns)
    }

    pub fn max_tile_id(bounds: &AABB2<C>, tile_size: f32) -> u32 {
        let ts = C::Value::from_f32(tile_size);
        let cols = (bounds.width() / ts).ceil().to_f64() as u32;
        let rows = (bounds.height() / ts).ceil().to_f64() as u32;
        cols.wrapping_mul(rows).wrapping_sub(1)
    }

    /// Bottom left corner of a tile.
    pub fn base(&self, tileid: i32) -> C {
        let row = tileid / self.ncolumns;
        let col = tileid - (row * self.ncolumns);
        C::new(
            self.tilebounds.minx() + C::Value::from_f32(col as f32 * self.tilesize),
            self.tilebounds.miny() + C::Value::from_f32(row as f32 * self.tilesize),
        )
    }

    /// `TileBounds(tileid)`.
    pub fn tile_bounds_id(&self, tileid: i32) -> AABB2<C> {
        let base = self.base(tileid);
        let ts = C::Value::from_f32(self.tilesize);
        AABB2::new(base.x(), base.y(), base.x() + ts, base.y() + ts)
    }

    /// `TileBounds(col, row)`.
    pub fn tile_bounds_col_row(&self, col: i32, row: i32) -> AABB2<C> {
        let basex = self.tilebounds.minx() + C::Value::from_f32(col as f32 * self.tilesize);
        let basey = self.tilebounds.miny() + C::Value::from_f32(row as f32 * self.tilesize);
        let ts = C::Value::from_f32(self.tilesize);
        AABB2::new(basex, basey, basex + ts, basey + ts)
    }

    pub fn center(&self, tileid: i32) -> C {
        let base = self.base(tileid);
        let half = f64::from(self.tilesize) * 0.5;
        C::new(
            C::Value::from_f64(base.x().to_f64() + half),
            C::Value::from_f64(base.y().to_f64() + half),
        )
    }

    /// `(delta_rows, delta_cols)` between two tiles.
    pub fn tile_offsets(&self, initial_tileid: i32, newtileid: i32) -> (i32, i32) {
        let delta_tile = newtileid - initial_tileid;
        let delta_rows = (newtileid / self.ncolumns) - (initial_tileid / self.ncolumns);
        let delta_cols = delta_tile - (delta_rows * self.ncolumns);
        (delta_rows, delta_cols)
    }

    pub fn tile_count(&self) -> u32 {
        let nrows = ((self.tilebounds.maxy() - self.tilebounds.miny())
            / C::Value::from_f32(self.tilesize))
        .to_f32();
        self.ncolumns.wrapping_mul(nrows.ceil() as i32) as u32
    }

    pub fn right_neighbor(&self, tileid: i32) -> i32 {
        if tileid - ((tileid / self.ncolumns) * self.ncolumns) < self.ncolumns - 1 {
            tileid + 1
        } else if self.wrapx {
            tileid - self.ncolumns + 1
        } else {
            tileid
        }
    }

    pub fn left_neighbor(&self, tileid: i32) -> i32 {
        if tileid - ((tileid / self.ncolumns) * self.ncolumns) > 0 {
            tileid - 1
        } else if self.wrapx {
            tileid + self.ncolumns - 1
        } else {
            tileid
        }
    }

    /// Tile and bin next to the global bin `(global_x, global_y)`.
    pub fn get_neighboring_bin(&self, global_x: i32, global_y: i32, which: Neighbor) -> (u32, u16) {
        const DX: [i32; 8] = [-1, -1, -1, 0, 1, 1, 1, 0];
        const DY: [i32; 8] = [-1, 0, 1, 1, 1, 0, -1, -1];
        let nsub = i32::from(self.nsubdivisions);
        let w = which as usize;
        let nx = if self.wrapx && ((global_x == self.ncolumns * nsub) || global_x == 0) {
            global_x
        } else {
            global_x + DX[w]
        };
        let ny = global_y + DY[w];
        let new_tileid = (nx / nsub) + (ny / nsub) * self.ncolumns;
        let new_binid = (nx % nsub) + (ny % nsub) * nsub;
        (new_tileid as u32, new_binid as u16)
    }

    /// The 4 (edge) or 8 (edge and corner) neighboring bins of a bin.
    pub fn get_neighboring_bins(&self, tileid: u32, binid: i16, four_way: bool) -> Vec<(u32, u16)> {
        let ncol = self.ncolumns as u32;
        let nsub = i32::from(self.nsubdivisions);
        let tx = (tileid % ncol) as i32;
        let ty = (tileid / ncol) as i32;
        let bx = i32::from(binid) % nsub;
        let by = i32::from(binid) / nsub;
        let global_x = tx * nsub + bx;
        let global_y = ty * nsub + by;
        let (start, step) = if four_way { (1, 2) } else { (0, 1) };
        Neighbor::ALL[start..]
            .iter()
            .step_by(step)
            .map(|n| self.get_neighboring_bin(global_x, global_y, *n))
            .collect()
    }

    pub fn top_neighbor(&self, tileid: i32) -> i32 {
        if tileid < self.tile_count().wrapping_sub(self.ncolumns as u32) as i32 {
            tileid + self.ncolumns
        } else {
            tileid
        }
    }

    pub fn bottom_neighbor(&self, tileid: i32) -> i32 {
        if tileid < self.ncolumns {
            tileid
        } else {
            tileid - self.ncolumns
        }
    }

    pub fn are_neighbors(&self, id1: u32, id2: u32) -> bool {
        let nc = self.ncolumns as u32;
        id2 == id1.wrapping_sub(1)
            || id2 == id1.wrapping_add(1)
            || id2 == id1.wrapping_add(nc)
            || id2 == id1.wrapping_sub(nc)
    }

    /// Tiles intersecting the bounding box, splitting it at the x wrap if needed.
    pub fn tile_list(&self, bbox: &AABB2<C>) -> Vec<i32> {
        let mut bboxes = Vec::new();
        let tb = &self.tilebounds;
        if self.wrapx {
            if bbox.minx() < tb.minx() && bbox.maxx() > tb.minx() {
                bboxes.push(AABB2::new(tb.minx(), bbox.miny(), bbox.maxx(), bbox.maxy()));
                bboxes.push(AABB2::new(
                    bbox.minx() + tb.width(),
                    bbox.miny(),
                    tb.maxx(),
                    bbox.maxy(),
                ));
            } else if bbox.minx() < tb.maxx() && bbox.maxx() > tb.maxx() {
                bboxes.push(AABB2::new(bbox.minx(), bbox.miny(), tb.maxx(), bbox.maxy()));
                bboxes.push(AABB2::new(
                    tb.minx(),
                    bbox.miny(),
                    bbox.maxx() - tb.width(),
                    bbox.maxy(),
                ));
            } else {
                bboxes.push(bbox.intersection(tb));
            }
        } else {
            bboxes.push(bbox.intersection(tb));
        }

        let mut tilelist = Vec::new();
        for bb in &bboxes {
            let minrow = self.row(bb.miny()).max(0);
            let maxrow = self.row(bb.maxy()).max(0);
            let mincol = self.col(bb.minx()).max(0);
            let maxcol = self.col(bb.maxx()).max(0);
            for row in minrow..=maxrow {
                let first = self.tile_id_col_row(mincol, row);
                tilelist.extend((0..=maxcol - mincol).map(|k| first + k));
            }
        }
        tilelist
    }

    /// Tiles not outside the ellipse, found by flood fill from its centre.
    pub fn tile_list_ellipse(&self, e: &Ellipse<C>) -> Vec<i32> {
        let mut tileid = self.tile_id(&e.center());
        let mut check_queue = VecDeque::new();
        check_queue.push_back(tileid);
        let mut checked_tiles = HashSet::new();
        checked_tiles.insert(tileid);

        let mut tile_list = Vec::new();
        while let Some(t) = check_queue.pop_front() {
            tileid = t;
            if e.does_intersect(&self.tile_bounds_id(tileid)) != IntersectCase::Outside {
                tile_list.push(tileid);
                let neighbors = [
                    self.bottom_neighbor(tileid),
                    self.top_neighbor(tileid),
                    self.left_neighbor(tileid),
                    self.right_neighbor(tileid),
                ];
                for nb in neighbors {
                    if checked_tiles.insert(nb) {
                        check_queue.push_back(nb);
                    }
                }
            }
        }
        tile_list
    }

    /// Give every connected group of tiles in the map the same non-zero color. Tiles
    /// paired in `not_neighbors` are never joined directly.
    pub fn color_map(
        &self,
        connectivity_map: &mut HashMap<u32, usize>,
        not_neighbors: &HashMap<u32, u32>,
    ) {
        let are_feuding = |a: u32, b: u32| {
            if not_neighbors.get(&a) == Some(&b) {
                return true;
            }
            not_neighbors.get(&b) == Some(&a)
        };

        let mut color = 1usize;
        let keys: Vec<u32> = connectivity_map.keys().copied().collect();
        for tile in keys {
            if connectivity_map[&tile] > 0 {
                continue;
            }
            connectivity_map.insert(tile, color);
            let mut checklist: HashSet<u32> = HashSet::from([tile]);
            while let Some(&next_tile) = checklist.iter().next() {
                checklist.remove(&next_tile);
                let next = next_tile as i32;
                for neighbor in [
                    self.left_neighbor(next),
                    self.right_neighbor(next),
                    self.top_neighbor(next),
                    self.bottom_neighbor(next),
                ] {
                    let neighbor = neighbor as u32;
                    if let Some(v) = connectivity_map.get_mut(&neighbor)
                        && *v == 0
                        && !are_feuding(next_tile, neighbor)
                    {
                        checklist.insert(neighbor);
                        *v = color;
                    }
                }
            }
            color += 1;
        }
    }

    /// Tiles and bins touched by a linestring.
    pub fn intersect(&self, linestring: &[C]) -> HashMap<i32, HashSet<u16>> {
        let mut intersection: HashMap<i32, HashSet<u16>> = HashMap::new();
        if linestring.is_empty() {
            return intersection;
        }

        let nsub = i32::from(self.nsubdivisions);
        let (ncolumns, nrows) = (self.ncolumns, self.nrows);
        let mut set_pixel = |x: i32, y: i32| -> bool {
            if x < 0 || y < 0 || x >= nsub * ncolumns || y >= nsub * nrows {
                return true;
            }
            let tile_column = x / nsub;
            let tile_row = y / nsub;
            let tile = tile_row * ncolumns + tile_column;
            let subdivision = ((y % nsub) * nsub + (x % nsub)) as u16;
            intersection.entry(tile).or_default().insert(subdivision);
            false
        };

        // long spherical segments are resampled so the piecewise linear approximation
        // follows the geodesic
        let mut resampled = Vec::new();
        let max_meters = f64::max(
            1.,
            f64::from(self.subdivision_size)
                * 0.25
                * DistanceApproximator::<C::Value>::meters_per_lng_degree(linestring[0].y())
                    .to_f64(),
        );
        if C::is_spherical() && Polyline2::<C>::length_of(linestring).to_f64() > max_meters {
            resampled = resample_spherical_polyline(linestring, max_meters, true);
        }

        let line: &[C] = if resampled.is_empty() {
            linestring
        } else {
            &resampled
        };
        let tb = self.tilebounds;
        let to_px = |v: C::Value, min: C::Value, extent: C::Value, n: i32| {
            (v - min) / extent * C::Value::from_i32(n) * C::Value::from_i32(nsub)
        };
        let mut ui = 0usize;
        let mut vi = 0usize;
        while vi != line.len() {
            let u = line[ui];
            let mut v = u;
            vi += 1;
            if vi != line.len() {
                v = line[vi];
            } else if line.len() > 1 {
                return intersection;
            }
            ui = vi;

            let x0 = to_px(u.x(), tb.minx(), tb.width(), ncolumns);
            let y0 = to_px(u.y(), tb.miny(), tb.height(), nrows);
            let x1 = to_px(v.x(), tb.minx(), tb.width(), ncolumns);
            let y1 = to_px(v.y(), tb.miny(), tb.height(), nrows);
            let ix0 = x0.floor().to_i32();
            let ix1 = x1.floor().to_i32();
            let iy0 = y0.floor().to_i32();
            let iy1 = y1.floor().to_i32();
            let dx = ix0.wrapping_sub(ix1);
            let dy = iy0.wrapping_sub(iy1);
            let ds = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy));
            if ds == 0 {
                set_pixel(ix0, iy0);
            } else if ds == 1 {
                set_pixel(ix0, iy0);
                set_pixel(ix1, iy1);
            } else {
                bresenham_line(
                    x0.to_f64(),
                    y0.to_f64(),
                    x1.to_f64(),
                    y1.to_f64(),
                    &mut set_pixel,
                );
            }
        }
        intersection
    }

    /// Tiles and bins covered by a bounding box.
    pub fn intersect_box(&self, bbox: &AABB2<C>) -> HashMap<i32, HashSet<u16>> {
        let mut intersection: HashMap<i32, HashSet<u16>> = HashMap::new();
        let nsub = i32::from(self.nsubdivisions);
        let x_pixels = self.ncolumns * nsub;
        let y_pixels = self.nrows * nsub;
        let tb = &self.tilebounds;

        // multiply before dividing to keep as much precision as possible
        let px = |v: C::Value, min: C::Value, n: i32, extent: C::Value| {
            (((v - min) * C::Value::from_i32(n)) / extent)
                .floor()
                .to_i32()
        };
        let mut x0 = px(bbox.minx(), tb.minx(), x_pixels, tb.width());
        let mut y0 = px(bbox.miny(), tb.miny(), y_pixels, tb.height());
        let mut x1 = px(bbox.maxx(), tb.minx(), x_pixels, tb.width());
        let mut y1 = px(bbox.maxy(), tb.miny(), y_pixels, tb.height());

        if x0 < 0 {
            x0 = 0;
        }
        if y0 < 0 {
            y0 = 0;
        }
        if x1 >= x_pixels {
            x1 = x_pixels - 1;
        }
        if y1 >= y_pixels {
            y1 = y_pixels - 1;
        }

        for y in y0..=y1 {
            for x in x0..=x1 {
                let tile_id = (y / nsub) * self.ncolumns + (x / nsub);
                let bin = (y % nsub) * nsub + (x % nsub);
                intersection.entry(tile_id).or_default().insert(bin as u16);
            }
        }
        intersection
    }

    /// Generator of `(tile, bin, distance)` ordered by distance from `seed`.
    pub fn closest_first(&self, seed: &C) -> ClosestFirstGenerator<C> {
        ClosestFirstGenerator::new(self, seed)
    }

    /// Bounding box of one bin of a tile.
    pub fn bin_bbox(&self, tile: i32, bin: u16) -> AABB2<C> {
        let bin_row = bin / self.nsubdivisions;
        let bin_col = bin % self.nsubdivisions;
        let tile_bounds = self.tile_bounds_id(tile);
        let ss = C::Value::from_f32(self.subdivision_size);
        let lower_left = C::new(
            tile_bounds.minx() + C::Value::from_i32(i32::from(bin_col)) * ss,
            tile_bounds.miny() + C::Value::from_i32(i32::from(bin_row)) * ss,
        );
        let upper_right = C::new(lower_left.x() + ss, lower_left.y() + ss);
        AABB2::from_points(&lower_left, &upper_right)
    }
}

/// Rasterize the line, marking every pixel the real line passes through. `set_pixel`
/// returns true when the pixel is outside the drawable region, which stops the walk
/// once it leaves.
fn bresenham_line(
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    set_pixel: &mut impl FnMut(i32, i32) -> bool,
) {
    let mut outside = set_pixel(x0.floor() as i32, y0.floor() as i32);
    let sx = if x0 < x1 { 1.0 } else { -1.0 };
    let dx = x1 - x0;
    let mut x = x0.floor() + f64::from(0.5f32);
    let sy = if y0 < y1 { 1.0 } else { -1.0 };
    let dy = y1 - y0;
    let mut y = y0.floor() + f64::from(0.5f32);
    while x.floor() != x1.floor() || y.floor() != y1.floor() {
        let tx = (dx * (y - y0) - dy * ((x + sx) - x0)).abs();
        let ty = (dx * ((y + sy) - y0) - dy * (x - x0)).abs();
        if tx < ty || (tx == ty && y0 == y1) {
            x += sx;
        } else {
            y += sy;
        }
        let o = set_pixel(x.floor() as i32, y.floor() as i32);
        if !outside && o {
            return;
        }
        outside = o;
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Best(f64, i32);

impl Eq for Best {}

impl PartialOrd for Best {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Best {
    // reversed so BinaryHeap pops the smallest distance, then the smallest index
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .0
            .partial_cmp(&self.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| other.1.cmp(&self.1))
    }
}

/// `closest_first_generator_t`: yields bins closest first.
#[derive(Debug, Clone)]
pub struct ClosestFirstGenerator<C: Coord> {
    tiles: Tiles<C>,
    seed: C,
    queued: HashSet<i32>,
    subcols: i32,
    subrows: i32,
    queue: BinaryHeap<Best>,
    corners: Vec<C>,
}

impl<C: Coord> ClosestFirstGenerator<C> {
    fn new(tiles: &Tiles<C>, seed: &C) -> Self {
        let nsub = i32::from(tiles.nsubdivisions());
        let subcols = tiles.ncolumns() * nsub;
        let subrows = tiles.nrows() * nsub;
        let tb = tiles.tile_bounds();
        let x = (seed.x() - tb.minx()) / tb.width() * C::Value::from_i32(subcols);
        let y = (seed.y() - tb.miny()) / tb.height() * C::Value::from_i32(subrows);
        let subdivision = y.to_i32() * subcols + x.to_i32();
        let mut g = Self {
            tiles: tiles.clone(),
            seed: *seed,
            queued: HashSet::with_capacity(100),
            subcols,
            subrows,
            queue: BinaryHeap::new(),
            corners: Vec::with_capacity(8),
        };
        g.queued.insert(subdivision);
        g.queue.push(Best(0.0, subdivision));
        g.neighbors(subdivision);
        g
    }

    fn dist(&mut self, sub: i32) -> f64 {
        let tb = self.tiles.tile_bounds();
        let ss = self.tiles.subdivision_size();
        let x = sub % self.subcols;
        let x0 = tb.minx() + C::Value::from_f32(x as f32 * ss);
        let x1 = tb.minx() + C::Value::from_f32((x + 1) as f32 * ss);
        let y = sub / self.subcols;
        let y0 = tb.miny() + C::Value::from_f32(y as f32 * ss);
        let y1 = tb.miny() + C::Value::from_f32((y + 1) as f32 * ss);
        let mut distance = f64::MAX;
        self.corners.clear();
        self.corners.push(C::new(x0, y0));
        self.corners.push(C::new(x1, y0));
        self.corners.push(C::new(x0, y1));
        self.corners.push(C::new(x1, y1));
        let (sx, sy) = (self.seed.x(), self.seed.y());
        if x0 < sx && x1 > sx {
            self.corners.push(C::new(sx, y0));
            self.corners.push(C::new(sx, y1));
        }
        if y0 < sy && y1 > sy {
            self.corners.push(C::new(x0, sy));
            self.corners.push(C::new(x1, sy));
        }
        for c in &self.corners {
            let d = self.seed.distance(c).to_f64();
            if d < distance {
                distance = d;
            }
        }
        distance
    }

    fn neighbors(&mut self, s: i32) {
        const OFFSETS: [(i32, i32); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];
        let x = s % self.subcols;
        let y = s / self.subcols;
        for off in OFFSETS {
            let ny = y + off.1;
            if ny == -1 || ny == self.subrows {
                continue;
            }
            let mut nx = x + off.0;
            if nx == -1 || nx == self.subcols {
                if !C::is_spherical() {
                    continue;
                }
                nx = (nx + self.subcols) % self.subcols;
            }
            let neighbor = ny * self.subcols + nx;
            if !self.queued.contains(&neighbor) {
                self.queued.insert(neighbor);
                let d = self.dist(neighbor);
                self.queue.push(Best(d, neighbor));
            }
        }
    }

    /// Next closest `(tile, bin, distance)`; errors once every bin was returned.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<(i32, u16, f64), MidgardError> {
        let Some(best) = self.queue.pop() else {
            return Err(MidgardError::Runtime("Subdivisions were exhausted".into()));
        };
        self.neighbors(best.1);
        let nsub = i32::from(self.tiles.nsubdivisions());
        let sx = best.1 % self.subcols;
        let sy = best.1 / self.subcols;
        let tile_column = sx / nsub;
        let tile_row = sy / nsub;
        let tile = tile_row * self.tiles.ncolumns() + tile_column;
        let subdivision = ((sy - tile_row * nsub) * nsub + (sx - tile_column * nsub)) as u16;
        Ok((tile, subdivision, best.0))
    }
}
