//! The `coord_t` template parameter of midgard's geometry templates.
//!
//! Implemented by [`PointXY`](crate::PointXY) (planar) and [`GeoPoint`](crate::GeoPoint)
//! (spherical). Each implementation forwards to its own `Distance`/`DistanceSquared` so
//! generic code picks the same overload C++ does.

use std::fmt::Debug;

use crate::precision::Precision;
use crate::vector2::VectorXY;

pub trait Coord: Copy + PartialEq + Debug + Default {
    type Value: Precision;

    fn new(x: Self::Value, y: Self::Value) -> Self;
    fn x(&self) -> Self::Value;
    fn y(&self) -> Self::Value;
    fn distance(&self, other: &Self) -> Self::Value;
    fn distance_squared(&self, other: &Self) -> Self::Value;
    fn point_along_segment(&self, other: &Self, distance: Self::Value) -> Self;
    /// Closest point on a polyline: `(point, distance, segment index)`.
    fn closest_point(&self, pts: &[Self]) -> (Self, Self::Value, i32);
    fn is_spherical() -> bool;

    #[inline]
    fn set(&mut self, x: Self::Value, y: Self::Value) {
        *self = Self::new(x, y);
    }

    /// `PointXY::operator+(VectorXY)`, converted back to `Self`.
    #[inline]
    fn add_vector(&self, v: &VectorXY<Self::Value>) -> Self {
        Self::new(self.x() + v.x(), self.y() + v.y())
    }

    /// `PointXY::operator-(PointXY)`.
    #[inline]
    fn sub_point(&self, p: &Self) -> VectorXY<Self::Value> {
        VectorXY::new(self.x() - p.x(), self.y() - p.y())
    }

    /// `PointXY::ApproximatelyEqual` with `LL_EPSILON`.
    fn approximately_equal(&self, p: &Self) -> bool {
        let e = Self::Value::from_f32(crate::point2::LL_EPSILON);
        crate::util_core::equal(self.x(), p.x(), e) && crate::util_core::equal(self.y(), p.y(), e)
    }
}
