//! Port of `valhalla/midgard/polyline2.h` and `src/midgard/polyline2.cc`.

use std::collections::HashSet;

use crate::aabb2::AABB2;
use crate::coord::Coord;
use crate::distanceapproximator::DistanceApproximator;
use crate::linesegment2::LineSegment2;
use crate::point_tile_index::PointTileIndex;
use crate::pointll::PointLL;
use crate::precision::Precision;
use crate::util::triangle_contains;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Polyline2<C: Coord> {
    pts: Vec<C>,
}

impl<C: Coord> Polyline2<C> {
    pub fn new(pts: Vec<C>) -> Self {
        Self { pts }
    }

    pub fn pts(&self) -> &Vec<C> {
        &self.pts
    }

    pub fn pts_mut(&mut self) -> &mut Vec<C> {
        &mut self.pts
    }

    /// Append unless equal to the last point.
    pub fn add(&mut self, p: C) {
        if self.pts.last() != Some(&p) {
            self.pts.push(p);
        }
    }

    pub fn length(&self) -> C::Value {
        Self::length_of(&self.pts)
    }

    /// Static `Length(container)`.
    pub fn length_of(pts: &[C]) -> C::Value {
        let mut length = C::Value::ZERO;
        if pts.len() < 2 {
            return length;
        }
        for i in 1..pts.len() {
            length += pts[i - 1].distance(&pts[i]);
        }
        length
    }

    /// Intersections between non-adjacent segments.
    pub fn get_self_intersections(&self) -> Vec<C> {
        let mut intersections = Vec::new();
        let points = &self.pts;
        if points.len() < 3 {
            return intersections;
        }
        for i in 1..points.len() - 2 {
            let segmenti = LineSegment2::new(points[i - 1], points[i]);
            for j in i + 2..points.len() - 1 {
                let segmentj = LineSegment2::new(points[j - 1], points[j]);
                if let Some(p) = segmenti.intersect(&segmentj) {
                    intersections.push(p);
                }
            }
        }
        intersections
    }

    pub fn closest_point(&self, pt: &C) -> (C, C::Value, i32) {
        pt.closest_point(&self.pts)
    }

    /// Douglas-Peucker generalization in place; returns the new number of points.
    pub fn generalize(
        &mut self,
        t: C::Value,
        indices: &HashSet<usize>,
        avoid_self_intersection: bool,
    ) -> u32 {
        Self::generalize_points(&mut self.pts, t, indices, avoid_self_intersection);
        self.pts.len() as u32
    }

    pub fn generalized_polyline(
        &self,
        t: C::Value,
        indices: &HashSet<usize>,
        avoid_self_intersection: bool,
    ) -> Polyline2<C> {
        let mut generalized = self.clone();
        generalized.generalize(t, indices, avoid_self_intersection);
        generalized
    }

    /// Static `Generalize(container, epsilon_m, exclusions, avoid_self_intersection)`.
    /// Points at indices in `exclusions` are never removed.
    pub fn generalize_points(
        polyline: &mut Vec<C>,
        epsilon_m: C::Value,
        exclusions: &HashSet<usize>,
        avoid_self_intersection: bool,
    ) {
        if epsilon_m <= C::Value::ZERO || polyline.len() < 3 {
            return;
        }
        if avoid_self_intersection {
            douglas_peucker_avoid_self_intersection(polyline, epsilon_m, exclusions);
        } else {
            douglas_peucker(polyline, epsilon_m, exclusions);
        }
    }

    pub fn clip(&mut self, bbox: &AABB2<C>) -> u32 {
        bbox.clip(&mut self.pts, false)
    }

    pub fn clipped_polyline(&self, bbox: &AABB2<C>) -> Polyline2<C> {
        let mut pts = self.pts.clone();
        bbox.clip(&mut pts, false);
        Polyline2::new(pts)
    }

    /// Hausdorff distance between two polylines.
    pub fn hausdorff_distance(l1: &[C], l2: &[C]) -> C::Value {
        let mut hausdorff = C::Value::ZERO;
        for p in l1 {
            let closest = p.closest_point(l2);
            let min_distance = p.distance(&closest.0);
            if min_distance > hausdorff {
                hausdorff = min_distance;
            }
        }
        for p in l2 {
            let closest = p.closest_point(l1);
            let min_distance = p.distance(&closest.0);
            if min_distance > hausdorff {
                hausdorff = min_distance;
            }
        }
        hausdorff
    }
}

fn douglas_peucker<C: Coord>(
    polyline: &mut Vec<C>,
    epsilon: C::Value,
    exclusions: &HashSet<usize>,
) {
    if epsilon <= C::Value::ZERO || polyline.len() < 3 {
        return;
    }
    let epsilon = epsilon * epsilon;
    // ranges only ever erase their own interior, so a keep mask over original indices
    // gives the same result as the C++ in-place erases
    let mut keep = vec![true; polyline.len()];
    let mut stack = vec![(0usize, polyline.len() - 1)];
    while let Some((s, e)) = stack.pop() {
        let mut dmax = C::Value::LOWEST;
        let l = LineSegment2::new(polyline[s], polyline[e]);
        let mut k = 0usize;
        let mut i = e - 1;
        while i != s {
            if exclusions.contains(&i) {
                dmax = epsilon;
                k = i;
                break;
            }
            let (d, _) = l.distance_squared(&polyline[i]);
            if d > dmax {
                dmax = d;
                k = i;
            }
            i -= 1;
        }

        if dmax >= epsilon {
            // C++ recurses into (k, e) before (s, k)
            if k - s > 1 {
                stack.push((s, k));
            }
            if e - k > 1 {
                stack.push((k, e));
            }
        } else {
            for flag in &mut keep[s + 1..e] {
                *flag = false;
            }
        }
    }
    let mut idx = 0;
    polyline.retain(|_| {
        let k = keep[idx];
        idx += 1;
        k
    });
}

fn to_pointll<C: Coord>(c: &C) -> PointLL {
    PointLL::new(c.x().to_f64(), c.y().to_f64())
}

fn douglas_peucker_avoid_self_intersection<C: Coord>(
    polyline: &mut Vec<C>,
    epsilon_m: C::Value,
    exclusions: &HashSet<usize>,
) {
    let first_point = to_pointll(&polyline[0]);
    let meters_per_deg = DistanceApproximator::<f64>::meters_per_lng_degree(first_point.lat());
    let epsilon_deg = epsilon_m.to_f64() / meters_per_deg;
    let as_ll: Vec<PointLL> = polyline.iter().map(to_pointll).collect();
    let mut point_tile_index = PointTileIndex::new(epsilon_deg, &as_ll);

    peucker_avoid_self_intersections(
        &mut point_tile_index,
        (epsilon_m * epsilon_m).to_f64(),
        exclusions,
        0,
        polyline.len() - 1,
    );

    polyline.clear();
    for pt in &point_tile_index.points {
        if *pt != PointTileIndex::DELETED_POINT {
            polyline.push(C::new(
                C::Value::from_f64(pt.first),
                C::Value::from_f64(pt.second),
            ));
        }
    }
}

/// Douglas-Peucker that only removes points when no other polyline point falls inside
/// the triangle swept by the simplification.
pub fn peucker_avoid_self_intersections(
    point_tile_index: &mut PointTileIndex,
    epsilon_sq: f64,
    exclusions: &HashSet<usize>,
    sidx: usize,
    eidx: usize,
) {
    let mut stack = vec![(sidx, eidx)];
    while let Some((mut sidx, mut eidx)) = stack.pop() {
        while exclusions.contains(&sidx) && sidx < eidx {
            sidx += 1;
        }
        while exclusions.contains(&eidx) && eidx > sidx {
            eidx -= 1;
        }
        if sidx >= eidx {
            continue;
        }

        let start = point_tile_index.points[sidx];
        let end = point_tile_index.points[eidx];
        let mut dmax = f64::MIN;
        let line_segment = LineSegment2::new(start, end);
        let mut hfidx = sidx;
        for idx in sidx + 1..eidx {
            if exclusions.contains(&idx) {
                dmax = epsilon_sq;
                hfidx = idx;
                break;
            }
            let c = point_tile_index.points[idx];
            let (d, _) = line_segment.distance_squared(&c);
            if d > dmax {
                dmax = d;
                hfidx = idx;
            }
        }

        if dmax < epsilon_sq {
            let mut line_buffer_points =
                point_tile_index.get_points_near_segment(&LineSegment2::new(start, end));
            for i in sidx..=eidx {
                line_buffer_points.remove(&i);
            }
            let mut can_simplify = true;
            'outer: for cidx in sidx + 1..eidx {
                let c = point_tile_index.points[cidx];
                for &point_idx in &line_buffer_points {
                    let p = point_tile_index.points[point_idx];
                    if triangle_contains(&start, &c, &end, &p) {
                        can_simplify = false;
                        break 'outer;
                    }
                }
            }
            if can_simplify {
                point_tile_index.remove_points(sidx + 1, eidx);
            } else {
                dmax = epsilon_sq;
            }
        }

        if dmax >= epsilon_sq {
            // C++ recurses into (hfidx, eidx) before (sidx, hfidx)
            if hfidx - sidx > 1 {
                stack.push((sidx, hfidx));
            }
            if eidx - hfidx > 1 {
                stack.push((hfidx, eidx));
            }
        }
    }
}
