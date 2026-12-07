//! Port of `valhalla/midgard/obb2.h` and `src/midgard/obb2.cc`.

use crate::coord::Coord;
use crate::point2::Point2;
use crate::precision::Precision;
use crate::vector2::Vector2;

/// Oriented bounding box. Axes and extents are single precision as in C++.
#[derive(Debug, Clone, Copy)]
pub struct OBB2<C: Coord> {
    center: C,
    extent0: f32,
    extent1: f32,
    basis0: Vector2,
    basis1: Vector2,
}

impl<C: Coord> Default for OBB2<C> {
    fn default() -> Self {
        Self {
            center: C::default(),
            extent0: 0.0,
            extent1: 0.0,
            basis0: Vector2::default(),
            basis1: Vector2::default(),
        }
    }
}

// C++ builds Vector2 (float) from coord_t points, narrowing each coordinate first
fn to_point2<C: Coord>(c: &C) -> Point2 {
    Point2::new(c.x().to_f32(), c.y().to_f32())
}

impl<C: Coord> OBB2<C> {
    /// Box from 4 corners in order around it.
    pub fn new(a0: &C, a1: &C, a2: &C, a3: &C) -> Self {
        let mut b = Self::default();
        b.set(a0, a1, a2, a3);
        b
    }

    pub fn set(&mut self, a0: &C, a1: &C, a2: &C, a3: &C) {
        let q = C::Value::from_f32(0.25);
        self.center = C::new(
            (a0.x() + a1.x() + a2.x() + a3.x()) * q,
            (a0.y() + a1.y() + a2.y() + a3.y()) * q,
        );

        let v1 = Vector2::from_points(&to_point2(a0), &to_point2(a1));
        let mut norm = v1.norm();
        self.extent0 = norm * 0.5;
        self.basis0.set(v1.x() / norm, v1.y() / norm);

        let v2 = Vector2::from_points(&to_point2(a1), &to_point2(a2));
        norm = v2.norm();
        self.extent1 = norm * 0.5;
        self.basis1.set(v2.x() / norm, v2.y() / norm);
    }

    /// Separating axis overlap test.
    pub fn overlap(&self, b: &OBB2<C>) -> bool {
        let v = Vector2::from_points(&to_point2(&self.center), &to_point2(&b.center));
        let t = Vector2::new(v.dot(&self.basis0), v.dot(&self.basis1));

        let r00 = self.basis0.dot(&b.basis0);
        let r01 = self.basis0.dot(&b.basis1);
        let mut rb = b.extent0 * r00.abs() + b.extent1 * r01.abs();
        if t.x().abs() > (self.extent0 + rb) {
            return false;
        }

        let r10 = self.basis1.dot(&b.basis0);
        let r11 = self.basis1.dot(&b.basis1);
        rb = b.extent0 * r10.abs() + b.extent1 * r11.abs();
        if t.y().abs() > (self.extent1 + rb) {
            return false;
        }

        let mut ra = self.extent0 * r00.abs() + self.extent1 * r10.abs();
        if (t.x() * r00 + t.y() * r10).abs() > (ra + b.extent0) {
            return false;
        }

        ra = self.extent0 * r01.abs() + self.extent1 * r11.abs();
        if (t.x() * r01 + t.y() * r11).abs() > (ra + b.extent1) {
            return false;
        }
        true
    }
}
