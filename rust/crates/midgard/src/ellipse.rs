//! Port of `valhalla/midgard/ellipse.h` and `src/midgard/ellipse.cc`.

use crate::aabb2::AABB2;
use crate::constants::{K_EPSILON, K_RAD_PER_DEG};
use crate::coord::Coord;
use crate::linesegment2::LineSegment2;
use crate::precision::Precision;
use crate::util::sqr;

/// Relationship of an ellipse to a bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntersectCase {
    Within,
    Contains,
    Outside,
    Intersects,
}

/// Rotated ellipse, stored as the coefficients of its implicit equation (single precision).
#[derive(Debug, Clone, Copy)]
pub struct Ellipse<C: Coord> {
    center: C,
    a: f32,
    b: f32,
    k1: f32,
    k2: f32,
    k3: f32,
    s: f32,
    c: f32,
}

impl<C: Coord> Default for Ellipse<C> {
    fn default() -> Self {
        let zero = C::Value::ZERO;
        Self {
            center: C::new(zero, zero),
            a: 0.0,
            b: 0.0,
            k1: 0.0,
            k2: 0.0,
            k3: 0.0,
            s: 0.0,
            c: 0.0,
        }
    }
}

impl<C: Coord> Ellipse<C> {
    /// Ellipse inscribed in the box with corners `p1` and `p2`, rotated by `angle` degrees.
    pub fn new(p1: &C, p2: &C, angle: f32) -> Self {
        let half = C::Value::from_f32(0.5);
        let center = C::new((p1.x() + p2.x()) * half, (p1.y() + p2.y()) * half);

        let angle_rad = angle * K_RAD_PER_DEG;
        let c = angle_rad.cos();
        let s = angle_rad.sin();

        let dx = ((p2.x() - p1.x()).abs().to_f64() * 0.5) as f32;
        let dy = ((p2.y() - p1.y()).abs().to_f64() * 0.5) as f32;
        let (a, b) = if dx >= dy { (dx, dy) } else { (dy, dx) };

        let k1 = sqr(c / a) + sqr(s / b);
        let k2 = 2.0 * s * c * ((1.0 / sqr(a)) - (1.0 / sqr(b)));
        let k3 = sqr(s / a) + sqr(c / b);
        Self {
            center,
            a,
            b,
            k1,
            k2,
            k3,
            s,
            c,
        }
    }

    /// Intersections of the segment with the ellipse (0, 1 or 2 points).
    pub fn intersect(&self, seg: &LineSegment2<C>) -> Vec<C> {
        let x1 = self.center.x().to_f32();
        let y1 = self.center.y().to_f32();
        let u1 = seg.a().x().to_f32();
        let v1 = seg.a().y().to_f32();
        let u2 = seg.b().x().to_f32();
        let v2 = seg.b().y().to_f32();
        let dx = u2 - u1;
        let dy = v2 - v1;
        let (k1, k2, k3) = (self.k1, self.k2, self.k3);
        let q0 = k1 * sqr(u1 - x1) + k2 * (u1 - x1) * (v1 - y1) + k3 * sqr(v1 - y1) - 1.0;
        let q1 = (2.0 * k1 * dx * (u1 - x1))
            + (k2 * dx * (v1 - y1))
            + (k2 * dy * (u1 - x1))
            + (2.0 * k3 * dy * (v1 - y1));
        let q2 = (k1 * sqr(dx)) + (k2 * dx * dy) + (k3 * sqr(dy));

        let d = sqr(q1) - (4.0 * q0 * q2);
        let pt = |t: f32| {
            C::new(
                C::Value::from_f32(u1 + t * dx),
                C::Value::from_f32(v1 + t * dy),
            )
        };
        let mut out = Vec::new();
        if d < 0.0 {
            return out;
        }
        if d == 0.0 {
            let t = -q1 / (2.0 * q2);
            if (0.0..=1.0).contains(&t) {
                out.push(pt(t));
            }
            return out;
        }
        let q = d.sqrt();
        let t = (-q1 - q) / (2.0 * q2);
        if (0.0..=1.0).contains(&t) {
            out.push(pt(t));
        }
        let t = (-q1 + q) / (2.0 * q2);
        if (0.0..=1.0).contains(&t) {
            out.push(pt(t));
        }
        out
    }

    pub fn does_intersect(&self, r: &AABB2<C>) -> IntersectCase {
        let ul = C::new(r.minx(), r.maxy());
        let ur = C::new(r.maxx(), r.maxy());
        let ll = C::new(r.minx(), r.miny());
        let lr = C::new(r.maxx(), r.miny());
        if self.contains(&ul) && self.contains(&ur) && self.contains(&ll) && self.contains(&lr) {
            return IntersectCase::Contains;
        }

        for seg in [
            LineSegment2::new(ll, lr),
            LineSegment2::new(ul, ur),
            LineSegment2::new(ll, ul),
            LineSegment2::new(lr, ur),
        ] {
            if !self.intersect(&seg).is_empty() {
                return IntersectCase::Intersects;
            }
        }

        if r.contains(&self.center) {
            IntersectCase::Within
        } else {
            IntersectCase::Outside
        }
    }

    pub fn contains(&self, pt: &C) -> bool {
        let dx = (pt.x() - self.center.x()).to_f32();
        let dy = (pt.y() - self.center.y()).to_f32();
        ((self.k1 * sqr(dx)) + (self.k2 * dx * dy) + (self.k3 * sqr(dy)) - 1.0) < K_EPSILON
    }

    pub fn center(&self) -> C {
        self.center
    }

    /// Half length of the major axis.
    pub fn a(&self) -> f32 {
        self.a
    }

    /// Half length of the minor axis.
    pub fn b(&self) -> f32 {
        self.b
    }

    /// Sine and cosine of the rotation angle.
    pub fn rotation(&self) -> (f32, f32) {
        (self.s, self.c)
    }
}
