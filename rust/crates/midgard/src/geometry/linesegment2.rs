// Line segment in 2D. Migrated from valhalla/midgard/linesegment2.h.

use crate::geometry::point2::{FloatCoord, PointXY};

/// A line segment between two points in 2D.
///
/// Ported from `LineSegment2<coord_t>`. Works with both
/// Euclidean (Point2) and geographic (PointLL) coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct LineSegment2<P: FloatCoord> {
    a: PointXY<P>,
    b: PointXY<P>,
}

impl<P: FloatCoord> LineSegment2<P> {
    /// Default constructor — both endpoints at origin.
    pub fn new() -> Self {
        Self {
            a: PointXY::new(P::zero(), P::zero()),
            b: PointXY::new(P::zero(), P::zero()),
        }
    }

    /// Create from two endpoints.
    pub fn from_endpoints(a: PointXY<P>, b: PointXY<P>) -> Self {
        Self { a, b }
    }

    /// Get first endpoint.
    pub fn a(&self) -> PointXY<P> {
        self.a
    }

    /// Get second endpoint.
    pub fn b(&self) -> PointXY<P> {
        self.b
    }

    /// Distance squared from point `p` to the segment, plus closest point.
    pub fn distance_squared_to_point(&self, p: &PointXY<P>) -> (P, PointXY<P>) {
        let ab_x = self.b.x - self.a.x;
        let ab_y = self.b.y - self.a.y;
        let len_sq = ab_x * ab_x + ab_y * ab_y;

        if len_sq == P::zero() {
            // Segment is a point
            let dx = p.x - self.a.x;
            let dy = p.y - self.a.y;
            return (dx * dx + dy * dy, self.a);
        }

        // Project p onto the line, parameterized by t along the segment
        let t = ((p.x - self.a.x) * ab_x + (p.y - self.a.y) * ab_y) / len_sq;

        // Clamp to [0, 1] to stay on the segment
        let t_clamped = P::max_val(P::min_val(t, P::one()), P::zero());

        let closest = PointXY::new(self.a.x + t_clamped * ab_x, self.a.y + t_clamped * ab_y);

        let dx = p.x - closest.x;
        let dy = p.y - closest.y;
        let dist_sq = dx * dx + dy * dy;

        (dist_sq, closest)
    }

    /// Distance from point `p` to the segment.
    pub fn distance_to_point(&self, p: &PointXY<P>) -> P {
        let (dist_sq, _closest) = self.distance_squared_to_point(p);
        dist_sq.sqrt()
    }

    /// Test whether this segment intersects another segment.
    ///
    /// Returns (intersection_exists, intersection_point).
    /// Note: overlapping segments are not detected.
    pub fn intersects_segment(&self, other: &Self) -> Option<PointXY<P>> {
        // Use the cross-product method
        let denominator = (other.b.x - other.a.x) * (self.b.y - self.a.y)
            - (other.b.y - other.a.y) * (self.b.x - self.a.x);

        if denominator == P::zero() {
            // Parallel lines — no intersection (or overlapping, not handled)
            return None;
        }

        let ua = ((other.a.x - self.a.x) * (self.b.y - self.a.y)
            - (other.a.y - self.a.y) * (self.b.x - self.a.x))
            / denominator;
        let ub = ((other.a.x - self.a.x) * (other.b.y - other.a.y)
            - (other.a.y - self.a.y) * (other.b.x - other.a.x))
            / denominator;

        if ua >= P::zero() && ua <= P::one() && ub >= P::zero() && ub <= P::one() {
            Some(PointXY::new(
                self.a.x + ua * (self.b.x - self.a.x),
                self.a.y + ua * (self.b.y - self.a.y),
            ))
        } else {
            None
        }
    }

    /// Test whether a point is to the left of the segment.
    ///
    /// Returns > 0 for left, < 0 for right, 0 for on the line.
    pub fn is_left(&self, p: &PointXY<P>) -> P {
        (self.b.x - self.a.x) * (p.y - self.a.y) - (p.x - self.a.x) * (self.b.y - self.a.y)
    }
}

impl<P: FloatCoord> Default for LineSegment2<P> {
    fn default() -> Self {
        Self::new()
    }
}
