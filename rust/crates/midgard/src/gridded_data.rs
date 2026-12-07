//! Port of `valhalla/midgard/gridded_data.h` (isochrone grids and CONREC contouring).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Deref;

use crate::aabb2::AABB2;
use crate::constants::K_METERS_PER_DEGREE_LAT;
use crate::pointll::PointLL;
use crate::polyline2::Polyline2;
use crate::tiles::Tiles;
use crate::util::polygon_area;

/// Ask `generate_contours` to pick a generalization factor from the grid size.
pub const K_OPTIMAL_GENERALIZATION: f32 = f32::MAX;
pub const NODATA_VALUE: f32 = u16::MAX as f32;

/// `(dimension, value, name, color)`
pub type ContourInterval = (usize, f32, String, String);
/// One contour line or ring.
pub type Contour = Vec<PointLL>;
/// A feature: one or more contours.
pub type Feature = Vec<Contour>;
/// Per interval, its features.
pub type Contours = Vec<Vec<Feature>>;

/// A tiled grid of `DIMENSIONS` float metrics per cell.
#[derive(Debug, Clone)]
pub struct GriddedData<const DIMENSIONS: usize> {
    tiles: Tiles<PointLL>,
    max_value: [f32; DIMENSIONS],
    data: Vec<[f32; DIMENSIONS]>,
}

impl<const DIMENSIONS: usize> Deref for GriddedData<DIMENSIONS> {
    type Target = Tiles<PointLL>;
    fn deref(&self) -> &Tiles<PointLL> {
        &self.tiles
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct PtKey(u64, u64);

impl PtKey {
    // std::map compares with <, so -0.0 and 0.0 are the same key
    fn new(p: &PointLL) -> Self {
        Self((p.first + 0.0).to_bits(), (p.second + 0.0).to_bits())
    }
}

#[inline]
fn sign(v: f64) -> i32 {
    i32::from(v > 0.0) - i32::from(v < 0.0)
}

impl<const DIMENSIONS: usize> GriddedData<DIMENSIONS> {
    /// Grid over `bounds` with every cell set to `value` (also the "no data" max).
    pub fn new(bounds: &AABB2<PointLL>, tilesize: f32, value: [f32; DIMENSIONS]) -> Self {
        let tiles = Tiles::new(bounds, tilesize, 1, true);
        let n = (tiles.nrows() * tiles.ncolumns()) as usize;
        Self {
            tiles,
            max_value: value,
            data: vec![value; n],
        }
    }

    pub fn tiles(&self) -> &Tiles<PointLL> {
        &self.tiles
    }

    /// Lower each dimension of a valid cell to `value` where it is smaller.
    #[inline]
    pub fn set_if_less_than(&mut self, tile_id: i32, value: &[f32; DIMENSIONS]) {
        if tile_id >= 0 && (tile_id as usize) < self.data.len() {
            let current_value = &mut self.data[tile_id as usize];
            for i in 0..DIMENSIONS {
                if current_value[i] < value[i] {
                    continue;
                }
                current_value[i] = value[i];
            }
        }
    }

    pub fn data_at(&self, tileid: usize, metricid: usize) -> f32 {
        self.data[tileid][metricid]
    }

    pub fn max_value(&self, metricidx: usize) -> f32 {
        self.max_value[metricidx]
    }

    /// Contours (CONREC, after Paul Bourke) for each interval, larger intervals first.
    /// `intervals` is sorted in place. C++ defaults: `rings_only = false`, `denoise = 1`,
    /// `generalize = 200`.
    pub fn generate_contours(
        &self,
        intervals: &mut [ContourInterval],
        rings_only: bool,
        denoise: f32,
        generalize: f32,
    ) -> Contours {
        // std::greater<> on the tuples
        intervals.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal))
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.cmp(&a.3))
        });
        if intervals.is_empty() {
            return Vec::new();
        }

        let ncolumns = self.tiles.ncolumns();
        let nrows = self.tiles.nrows();
        let tile_inc = [0, 1, ncolumns + 1, ncolumns];
        let case_table: [[[u8; 3]; 3]; 3] = [
            [[0, 0, 8], [0, 2, 5], [7, 6, 9]],
            [[0, 3, 4], [1, 0, 1], [4, 3, 0]],
            [[9, 6, 7], [5, 2, 0], [8, 0, 0]],
        ];
        // keeps the segments oriented by the right-hand rule (RFC 7946 3.1.6)
        let swap_table: [[[bool; 3]; 3]; 3] = [
            [
                [false, false, true],
                [false, true, true],
                [true, false, false],
            ],
            [
                [false, true, false],
                [true, false, false],
                [true, false, false],
            ],
            [
                [true, true, false],
                [false, false, false],
                [false, false, false],
            ],
        ];

        // consecutive ranges of intervals sharing a metric
        let mut metrics: Vec<(usize, usize)> = vec![(0, intervals.len())];
        for (i, interval) in intervals.iter().enumerate() {
            let last = metrics.len() - 1;
            if interval.0 != intervals[metrics[last].0].0 {
                metrics[last].1 = i;
                metrics.push((i, intervals.len()));
            }
        }

        // lines per interval: an arena plus begin/end lookups keyed by endpoint
        let mut lines: Vec<Vec<Option<VecDeque<PointLL>>>> = vec![Vec::new(); intervals.len()];
        let mut begin_lookups: Vec<HashMap<PtKey, usize>> = vec![HashMap::new(); intervals.len()];
        let mut end_lookups: Vec<HashMap<PtKey, usize>> = vec![HashMap::new(); intervals.len()];

        let mut s = [0.0f64; 5];
        let mut sh = [0i32; 5];
        let mut tile_corners = [PointLL::default(); 5];

        for &(mstart, mend) in &metrics {
            let metric_index = intervals[mstart].0;
            let max_contour = intervals[mstart].1;
            let min_contour = intervals[mend - 1].1;
            for row in 1..nrows - 1 {
                for col in 1..ncolumns - 1 {
                    let tileid = self.tiles.tile_id_col_row(col, row);
                    let t = tileid as usize;
                    let nc = ncolumns as usize;
                    let cell1 = self.data[t][metric_index];
                    let cell2 = self.data[t + nc][metric_index];
                    let cell3 = self.data[t + 1][metric_index];
                    let cell4 = self.data[t + nc + 1][metric_index];
                    let dmin = fmin(fmin(cell1, cell2), fmin(cell3, cell4));
                    let dmax = fmax(fmax(cell1, cell2), fmax(cell3, cell4));

                    if dmax < min_contour || dmin > max_contour {
                        continue;
                    }

                    for i in 0..intervals.len() {
                        let contour_value = intervals[i].1;
                        if intervals[i].0 != metric_index
                            || contour_value < dmin
                            || contour_value > dmax
                        {
                            continue;
                        }

                        for m in (1..=4).rev() {
                            let newtileid = tileid + tile_inc[m - 1];
                            let nd = self.data[newtileid as usize][metric_index];
                            // a max value corner would break the intersection, pretend it is
                            // just above the contour
                            s[m] = f64::from(if nd < self.max_value[metric_index] {
                                nd - contour_value
                            } else {
                                1.0f32
                            });
                            tile_corners[m] = self.tiles.base(newtileid);
                            sh[m] = sign(s[m]);
                        }
                        s[0] = 0.25 * (s[1] + s[2] + s[3] + s[4]);
                        tile_corners[0] = self.tiles.center(tileid);
                        sh[0] = sign(s[0]);

                        let intersect = |p1: usize, p2: usize| {
                            let ds = s[p2] - s[p1];
                            let x = (s[p2] * tile_corners[p1].first
                                - s[p1] * tile_corners[p2].first)
                                / ds;
                            let y = (s[p2] * tile_corners[p1].second
                                - s[p1] * tile_corners[p2].second)
                                / ds;
                            // snap so cells sharing an edge produce identical points on every platform
                            PointLL::new((x * 1e7).round() / 1e7, (y * 1e7).round() / 1e7)
                        };

                        for m in 1..=4usize {
                            let m1 = m;
                            let m2 = 0usize;
                            let m3 = if m != 4 { m + 1 } else { 1 };
                            let ci = [
                                (sh[m1] + 1) as usize,
                                (sh[m2] + 1) as usize,
                                (sh[m3] + 1) as usize,
                            ];
                            let case_index = case_table[ci[0]][ci[1]][ci[2]];
                            let swap_points = swap_table[ci[0]][ci[1]][ci[2]];
                            if case_index == 0 {
                                continue;
                            }
                            let (mut from_pt, mut to_pt) = match case_index {
                                1 => (tile_corners[m1], tile_corners[m2]),
                                2 => (tile_corners[m2], tile_corners[m3]),
                                3 => (tile_corners[m3], tile_corners[m1]),
                                4 => (tile_corners[m1], intersect(m2, m3)),
                                5 => (tile_corners[m2], intersect(m3, m1)),
                                6 => (tile_corners[m3], intersect(m1, m2)),
                                7 => (intersect(m1, m2), intersect(m2, m3)),
                                8 => (intersect(m2, m3), intersect(m3, m1)),
                                _ => (intersect(m3, m1), intersect(m1, m2)),
                            };
                            if from_pt == to_pt {
                                continue;
                            }
                            if swap_points {
                                std::mem::swap(&mut from_pt, &mut to_pt);
                            }

                            let contour = &mut lines[i];
                            let begin_lookup = &mut begin_lookups[i];
                            let end_lookup = &mut end_lookups[i];
                            let from_key = PtKey::new(&from_pt);
                            let to_key = PtKey::new(&to_pt);
                            let end_found = end_lookup.get(&from_key).copied();
                            let begin_found = begin_lookup.get(&to_key).copied();
                            match (end_found, begin_found) {
                                (Some(first_segment), Some(second_segment)) => {
                                    end_lookup.remove(&from_key);
                                    begin_lookup.remove(&to_key);
                                    if first_segment == second_segment {
                                        let line =
                                            contour[first_segment].as_mut().expect("live line");
                                        let front = line[0];
                                        line.push_back(front);
                                        continue;
                                    }
                                    let second = contour[second_segment].take().expect("live line");
                                    let back = *second.back().expect("non-empty line");
                                    end_lookup.insert(PtKey::new(&back), first_segment);
                                    contour[first_segment]
                                        .as_mut()
                                        .expect("live line")
                                        .extend(second);
                                }
                                (Some(seg), None) => {
                                    contour[seg].as_mut().expect("live line").push_back(to_pt);
                                    end_lookup.entry(to_key).or_insert(seg);
                                    end_lookup.remove(&from_key);
                                }
                                (None, Some(seg)) => {
                                    contour[seg]
                                        .as_mut()
                                        .expect("live line")
                                        .push_front(from_pt);
                                    begin_lookup.entry(from_key).or_insert(seg);
                                    begin_lookup.remove(&to_key);
                                }
                                (None, None) => {
                                    let id = contour.len();
                                    contour.push(Some(VecDeque::from([from_pt, to_pt])));
                                    begin_lookup.entry(from_key).or_insert(id);
                                    end_lookup.entry(to_key).or_insert(id);
                                }
                            }
                        }
                    }
                }
            }
        }

        let gen_factor = if generalize == K_OPTIMAL_GENERALIZATION {
            (f64::from(self.tiles.tile_size() * 0.25) * K_METERS_PER_DEGREE_LAT) as f32
        } else {
            generalize
        };
        let h = self.tiles.tile_size() / 2.0;

        let mut contours: Contours = Vec::with_capacity(intervals.len());
        for arena in lines {
            // new lines were pushed to the front of a std::list
            let mut contour: Vec<Contour> = arena
                .into_iter()
                .rev()
                .flatten()
                .map(|l| l.into_iter().collect())
                .collect();

            if rings_only {
                contour.retain(|line| line.first() == line.last());
            }

            // biggest area first; std::list::sort is stable
            let mut keyed: Vec<(f64, Contour)> =
                contour.into_iter().map(|c| (polygon_area(&c), c)).collect();
            keyed.sort_by(|a, b| b.0.abs().partial_cmp(&a.0.abs()).unwrap_or(Ordering::Equal));

            if denoise > 0.0 && !keyed.is_empty() {
                let front_area = keyed[0].0;
                let denoise = f64::from(denoise);
                keyed.retain(|(area, _)| !((area / front_area).abs() < denoise));
            }

            let mut contour: Vec<Contour> = keyed.into_iter().map(|(_, c)| c).collect();
            for line in &mut contour {
                if gen_factor > 0.0 {
                    Polyline2::<PointLL>::generalize_points(
                        line,
                        f64::from(gen_factor),
                        &HashSet::new(),
                        true,
                    );
                }
                // the grid samples bottom left corners, shift back to the cell centres
                for coord in line.iter_mut() {
                    coord.first += f64::from(h);
                    coord.second += f64::from(h);
                }
            }

            contour.retain(|line| line.len() >= 4);

            if rings_only {
                contours.push(vec![contour]);
            } else {
                contours.push(contour.into_iter().map(|l| vec![l]).collect());
            }
        }
        contours
    }

    /// Smallest `[mincol, minrow, maxcol, maxrow]` sub grid holding every non-max value.
    pub fn min_extent(&self) -> [i32; 4] {
        let ncolumns = self.tiles.ncolumns();
        let nrows = self.tiles.nrows();
        let mut bbox = [ncolumns / 2, nrows / 2, ncolumns / 2, nrows / 2];
        for i in 0..nrows {
            for j in 0..ncolumns {
                let cell = &self.data[self.tiles.tile_id_col_row(j, i) as usize];
                let valid =
                    cell[0] < self.max_value[0] || (DIMENSIONS > 1 && cell[1] < self.max_value[1]);
                if valid {
                    // pad by 1 row/column as a sanity check
                    bbox[0] = (j - 1).max(0).min(bbox[0]);
                    bbox[1] = (i - 1).max(0).min(bbox[1]);
                    // +1 extra because the range is exclusive
                    bbox[2] = (j + 2).min(ncolumns - 1).max(bbox[2]);
                    bbox[3] = (i + 2).min(nrows - 1).max(bbox[3]);
                }
            }
        }
        bbox
    }
}

// std::min / std::max argument order
#[inline]
fn fmin(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}
#[inline]
fn fmax(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}
