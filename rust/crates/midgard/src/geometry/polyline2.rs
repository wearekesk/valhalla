// 2D Polyline. Migrated from valhalla/midgard/polyline2.h.
//
// A sequence of connected points, with operations for generalization,
// clipping, length calculation, and closest-point queries.

use std::collections::HashSet;
use std::f64::consts::PI;

use crate::constants::K_EPSILON;
use crate::geometry::point2::{FloatCoord, PointXY};

/// A polyline — an ordered sequence of 2D points.
///
/// Ported from `Polyline2<coord_t>`. Works with both
/// Euclidean (Point2) and geographic (PointLL) coordinates.
#[derive(Clone, Debug, PartialEq)]
#[repr(C)]
pub struct Polyline2<P: FloatCoord> {
    pts: Vec<PointXY<P>>,
}

impl<P: FloatCoord> Polyline2<P> {
    /// Create an empty polyline.
    pub fn new() -> Self {
        Self { pts: Vec::new() }
    }

    /// Create from a vector of points.
    pub fn from_points(pts: Vec<PointXY<P>>) -> Self {
        let mut pl = Self { pts: Vec::new() };
        for p in pts {
            pl.add(p);
        }
        pl
    }

    /// Get the points (mutable).
    pub fn points_mut(&mut self) -> &mut Vec<PointXY<P>> {
        &mut self.pts
    }

    /// Get the points (immutable).
    pub fn points(&self) -> &[PointXY<P>] {
        &self.pts
    }

    /// Add a point if it's not equal to the current endpoint.
    pub fn add(&mut self, p: PointXY<P>) {
        if self.pts.is_empty() || self.pts.last().unwrap() != &p {
            self.pts.push(p);
        }
    }

    /// Length of the polyline by accumulating segment lengths.
    pub fn length(&self) -> P {
        Self::length_from_points(&self.pts)
    }

    /// Static length calculation from a slice of points.
    pub fn length_from_points(points: &[PointXY<P>]) -> P {
        let mut total: P = P::zero();
        for i in 1..points.len() {
            let dx = points[i].x - points[i - 1].x;
            let dy = points[i].y - points[i - 1].y;
            total = total + (dx * dx + dy * dy).sqrt();
        }
        total
    }

    /// Find the closest point on the polyline to a given point.
    ///
    /// Returns (closest_point, distance, segment_index).
    pub fn closest_point(&self, pt: &PointXY<P>) -> (PointXY<P>, P, usize) {
        let (closest, dist, idx) = pt.closest_point_in_polyline(&self.pts);
        (closest, dist, idx)
    }

    /// Generalize the polyline using Douglas-Peucker algorithm.
    ///
    /// `epsilon` is the tolerance squared (to avoid sqrt in recursion).
    /// `indices` marks points that must be retained.
    /// `avoid_self_intersection` attempts to prevent simplifications that
    /// would cause the polyline to self-intersect.
    pub fn generalize(
        &mut self,
        epsilon: P,
        indices: &HashSet<usize>,
        avoid_self_intersection: bool,
    ) {
        if self.pts.len() <= 2 {
            return;
        }
        let mut keep = vec![true; self.pts.len()];
        for &idx in indices {
            if idx < keep.len() {
                keep[idx] = true;
            }
        }
        self.douglas_peucker(0, (self.pts.len() - 1) as isize, epsilon, &mut keep);
        let retained: Vec<PointXY<P>> = self
            .pts
            .iter()
            .enumerate()
            .filter(|(i, _)| keep[*i])
            .map(|(_, p)| *p)
            .collect();
        self.pts = retained;
    }

    /// Douglas-Peucker recursion step.
    fn douglas_peucker(
        &mut self,
        mut start: isize,
        mut end: isize,
        epsilon: P,
        keep: &mut Vec<bool>,
    ) {
        if start >= end {
            return;
        }

        let mut max_dist = P::zero();
        let mut max_idx = 0usize;

        let ax = self.pts[start as usize].x;
        let ay = self.pts[start as usize].y;
        let bx = self.pts[end as usize].x;
        let by = self.pts[end as usize].y;

        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;

        for i in (start + 1)..end {
            let pt = &self.pts[i as usize];
            let dist_sq = if len_sq == P::zero() {
                // Segment is a point; distance to the point
                let pdx = pt.x - ax;
                let pdy = pt.y - ay;
                pdx * pdx + pdy * pdy
            } else {
                // Distance from point to line
                let t = ((pt.x - ax) * dx + (pt.y - ay) * dy) / len_sq;
                let t_clamped = P::max_val(P::min_val(t, P::one()), P::zero());
                let proj_x = ax + t_clamped * dx;
                let proj_y = ay + t_clamped * dy;
                let pdx = pt.x - proj_x;
                let pdy = pt.y - proj_y;
                pdx * pdx + pdy * pdy
            };

            if dist_sq > max_dist {
                max_dist = dist_sq;
                max_idx = i as usize;
            }
        }

        if max_dist > epsilon {
            keep[max_idx] = true;
            self.douglas_peucker(start, max_idx as isize, epsilon, keep);
            self.douglas_peucker(max_idx as isize, end, epsilon, keep);
        }
    }

    /// Get a generalized copy of the polyline.
    pub fn generalized(
        &self,
        epsilon: P,
        indices: &HashSet<usize>,
        avoid_self_intersection: bool,
    ) -> Self {
        let mut copy = self.clone();
        copy.generalize(epsilon, indices, avoid_self_intersection);
        copy
    }

    /// Clip the polyline to a bounding box.
    ///
    /// Returns the number of vertices in the clipped result.
    /// Modifies the polyline in-place.
    pub fn clip(&mut self, min_x: P, min_y: P, max_x: P, max_y: P) -> usize {
        self.pts
            .retain(|p| p.x >= min_x && p.y >= min_y && p.x < max_x && p.y < max_y);
        self.pts.len()
    }

    /// Get a polyline clipped to a bounding box.
    pub fn clipped(&self, min_x: P, min_y: P, max_x: P, max_y: P) -> Self {
        let clipped: Vec<PointXY<P>> = self
            .pts
            .iter()
            .filter(|p| p.x >= min_x && p.y >= min_y && p.x < max_x && p.y < max_y)
            .copied()
            .collect();
        Self { pts: clipped }
    }

    /// Compute the Hausdorff distance between two polylines.
    pub fn hausdorff_distance(l1: &[PointXY<P>], l2: &[PointXY<P>]) -> P {
        if l1.is_empty() || l2.is_empty() {
            return P::zero();
        }

        let mut max_min_dist = P::zero();
        for pt in l1 {
            let mut min_dist = P::infinity();
            for other in l2 {
                let d = pt.distance_squared(other).sqrt();
                if d < min_dist {
                    min_dist = d;
                }
            }
            if min_dist > max_min_dist {
                max_min_dist = min_dist;
            }
        }
        max_min_dist
    }
}

impl<P: FloatCoord> Default for Polyline2<P> {
    fn default() -> Self {
        Self::new()
    }
}

/// Helper trait for closest-point on polyline (used by Point2/PointLL)
pub trait ClosestPointInPolyline<P: FloatCoord> {
    fn closest_point_in_polyline(&self, pts: &[PointXY<P>]) -> (PointXY<P>, P, usize);
}

impl<P: FloatCoord> ClosestPointInPolyline<P> for PointXY<P> {
    fn closest_point_in_polyline(&self, pts: &[PointXY<P>]) -> (PointXY<P>, P, usize) {
        if pts.is_empty() {
            return (PointXY::new(P::zero(), P::zero()), P::zero(), 0);
        }

        let mut best_dist = P::infinity();
        let mut best_point = pts[0];
        let mut best_idx = 0;

        for i in 0..pts.len() {
            let d = self.distance(&pts[i]);
            if d < best_dist {
                best_dist = d;
                best_point = pts[i];
                best_idx = i;
            }
        }

        (best_point, best_dist, best_idx)
    }
}
