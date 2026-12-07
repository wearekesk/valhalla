//! Port of `valhalla/midgard/linesegment2.h` and `src/midgard/linesegment2.cc`.

use crate::constants::K_EPSILON;
use crate::coord::Coord;
use crate::precision::Precision;
use crate::vector2::VectorXY;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineSegment2<C: Coord> {
    a: C,
    b: C,
}

impl<C: Coord> Default for LineSegment2<C> {
    fn default() -> Self {
        let zero = C::Value::ZERO;
        Self {
            a: C::new(zero, zero),
            b: C::new(zero, zero),
        }
    }
}

impl<C: Coord> LineSegment2<C> {
    pub fn new(p1: C, p2: C) -> Self {
        Self { a: p1, b: p2 }
    }

    pub fn a(&self) -> C {
        self.a
    }

    pub fn b(&self) -> C {
        self.b
    }

    /// Squared distance from `p` to the segment (in `C`'s own distance metric) and the
    /// closest point on the segment.
    pub fn distance_squared(&self, p: &C) -> (C::Value, C) {
        let zero = C::Value::ZERO;
        let v = VectorXY::from_points(&self.a, &self.b);
        let w = VectorXY::from_points(&self.a, p);
        let n = w.dot(&v);
        let closest = if n <= zero {
            self.a
        } else {
            let d = v.dot(&v);
            if d <= n {
                self.b
            } else {
                self.a.add_vector(&(v * (n / d)))
            }
        };
        (closest.distance_squared(p), closest)
    }

    /// Distance from `p` to the segment and the closest point; C++ uses `sqrtf`.
    pub fn distance(&self, p: &C) -> (C::Value, C) {
        let (d, closest) = self.distance_squared(p);
        (C::Value::from_f32(d.to_f32().sqrt()), closest)
    }

    /// Intersection point with another segment, if any.
    pub fn intersect(&self, segment: &LineSegment2<C>) -> Option<C> {
        let zero = C::Value::ZERO;
        let one = C::Value::ONE;
        let b = self.b.sub_point(&self.a);
        let d = segment.b().sub_point(&segment.a());

        let dp = d.get_perpendicular(false);
        let dtb = dp.dot(&b);
        if dtb == zero {
            return None;
        }

        let c = segment.a().sub_point(&self.a);
        let t = dp.dot(&c) / dtb;
        if t < zero || t > one {
            return None;
        }

        let bp = b.get_perpendicular(false);
        let u = bp.dot(&c) / dtb;
        if u < zero || u > one {
            return None;
        }

        Some(self.a.add_vector(&(b * t)))
    }

    /// Whether the segment intersects the convex polygon (Cyrus-Beck).
    pub fn intersect_polygon(&self, poly: &[C]) -> bool {
        self.cyrus_beck(poly).is_some()
    }

    /// Clip the segment to a convex polygon (Cyrus-Beck).
    pub fn clip_to_polygon(&self, poly: &[C]) -> Option<LineSegment2<C>> {
        let (t_in, t_out) = self.cyrus_beck(poly)?;
        let c = self.b.sub_point(&self.a);
        Some(LineSegment2::new(
            self.a.add_vector(&(c * t_in)),
            self.a.add_vector(&(c * t_out)),
        ))
    }

    fn cyrus_beck(&self, poly: &[C]) -> Option<(C::Value, C::Value)> {
        let zero = C::Value::ZERO;
        let mut t_out = C::Value::ONE;
        let mut t_in = zero;
        let c = self.b.sub_point(&self.a);
        if poly.is_empty() {
            return Some((t_in, t_out));
        }
        let mut pt1 = poly.len() - 1;
        for pt2 in 0..poly.len() {
            let p1 = &poly[pt1];
            let p2 = &poly[pt2];
            let n = VectorXY::new(p2.y() - p1.y(), p1.x() - p2.x());
            let n_dot_c = n.dot(&c);
            let num = n.dot(&p1.sub_point(&self.a));
            pt1 = pt2;
            if n_dot_c.abs() < C::Value::from_f32(K_EPSILON) {
                if num < zero {
                    return None;
                }
                continue;
            }

            let t = num / n_dot_c;
            if n_dot_c > zero {
                if t < t_out {
                    t_out = t;
                }
            } else if t > t_in {
                t_in = t;
            }

            if t_in > t_out {
                return None;
            }
        }
        Some((t_in, t_out))
    }

    #[inline]
    pub fn is_left(&self, p: &C) -> C::Value {
        (self.b.x() - self.a.x()) * (p.y() - self.a.y())
            - (p.x() - self.a.x()) * (self.b.y() - self.a.y())
    }

    pub fn approximately_equal(&self, other: &LineSegment2<C>) -> bool {
        self.a.approximately_equal(&other.a()) && self.b.approximately_equal(&other.b())
    }
}
