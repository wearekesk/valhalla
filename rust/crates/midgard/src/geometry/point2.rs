// 2D Cartesian point (float). Migrated from valhalla/midgard/point2.h.
//
// Point2 is the workhorse for all in-plane/euclidean coordinates.
// PointLL (in geometry/pointll.rs) extends it conceptually for spherical geo coordinates.

use std::fmt;

use crate::constants::{K_EPSILON, LL_EPSILON};
use crate::util::equal;

/// 2D Point with float components (Euclidean x, y).
///
/// Inherits the semantics of `std::pair` from the C++ original:
/// `first`/`second` map to `x`/`y` respectively.
#[derive(Clone, Copy, PartialEq, Default, PartialOrd)]
#[repr(C)]
pub struct Point2 {
    pub x: f32,
    pub y: f32,
}

/// 2D Point with double components.
pub type Point2d = PointXY<f64>;

impl Point2 {
    /// Create a new Point2.
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl fmt::Debug for Point2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Point2")
            .field("x", &self.x)
            .field("y", &self.y)
            .finish()
    }
}

impl fmt::Display for Point2 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.x, self.y)
    }
}

/// Generic N-D Cartesian point template.
///
/// Ported from `PointXY<PrecisionT>` in the C++ codebase.
/// Works with either `f32` (Point2) or `f64` (Point2d).
#[derive(Clone, Copy, PartialEq, Default, PartialOrd)]
#[repr(C)]
pub struct PointXY<P: FloatCoord> {
    pub x: P,
    pub y: P,
}

impl<P: FloatCoord> PointXY<P> {
    /// Create a new point.
    #[inline]
    pub const fn new(x: P, y: P) -> Self {
        Self { x, y }
    }

    /// Get the x component.
    #[inline]
    pub fn x(&self) -> P {
        self.x
    }

    /// Get the y component.
    #[inline]
    pub fn y(&self) -> P {
        self.y
    }

    /// Set the x component.
    #[inline]
    pub fn set_x(&mut self, x: P) {
        self.x = x;
    }

    /// Set the y component.
    #[inline]
    pub fn set_y(&mut self, y: P) {
        self.y = y;
    }

    /// Set both coordinates.
    #[inline]
    pub fn set(&mut self, x: P, y: P) {
        self.x = x;
        self.y = y;
    }

    /// Approximate equality with epsilon tolerance.
    pub fn approximately_equal(&self, other: &Self, epsilon: P) -> bool {
        equal(self.x, other.x, epsilon) && equal(self.y, other.y, epsilon)
    }

    /// Approximate equality with default epsilon (LL_EPSILON cast to P).
    pub fn approximately_equal_default(&self, other: &Self) -> bool {
        let eps = P::from_f32(LL_EPSILON).unwrap_or_default();
        self.approximately_equal(other, eps)
    }

    /// Squared distance to another point.
    #[inline]
    pub fn distance_squared(&self, other: &Self) -> P {
        let a = self.x - other.x;
        let b = self.y - other.y;
        a * a + b * b
    }

    /// Distance to another point.
    #[inline]
    pub fn distance(&self, other: &Self) -> P {
        self.distance_squared(other).sqrt()
    }

    /// Point along the segment between this and another point.
    ///
    /// `distance` is the fraction along the segment (0.0 = this point,
    /// 0.5 = midpoint, 1.0 = other point).
    #[inline]
    pub fn point_along_segment(&self, other: &Self, distance: P) -> Self {
        Self::new(
            self.x + distance * (other.x - self.x),
            self.y + distance * (other.y - self.y),
        )
    }

    /// Add a vector to this point, returning a new point.
    #[inline]
    pub fn add<V: Vector2Like<P>>(&self, v: &V) -> Self {
        Self::new(self.x + v.x(), self.y + v.y())
    }

    /// Subtract a vector from this point.
    #[inline]
    pub fn sub_vec<V: Vector2Like<P>>(&self, v: &V) -> Self {
        Self::new(self.x - v.x(), self.y - v.y())
    }

    /// Subtract another point, returning a vector.
    #[inline]
    pub fn sub_point(&self, other: &Self) -> Vector2<P> {
        Vector2::new(self.x - other.x, self.y - other.y)
    }

    /// Test whether this point is to the left of the segment from p1 to p2.
    ///
    /// Returns a positive value if left, negative if right, zero if collinear.
    #[inline]
    pub fn is_left(&self, p1: &Self, p2: &Self) -> P {
        (p2.x - p1.x) * (self.y - p1.y) - (self.x - p1.x) * (p2.y - p1.y)
    }

    /// Test whether this point is within a polygon.
    ///
    /// Uses the ray-casting algorithm. The polygon is assumed to have
    /// only the first and last vertices possibly duplicated (closed loop).
    pub fn within_polygon(&self, poly: &[Self]) -> bool {
        if poly.is_empty() {
            return false;
        }
        let mut inside = false;
        let n = poly.len();
        // Handle possible duplicate last vertex
        let last = if poly.first() == poly.last() && n > 1 {
            n - 1
        } else {
            n
        };

        let mut j = last - 1;
        for i in 0..last {
            if (poly[i].y > self.y) != (poly[j].y > self.y)
                && self.x
                    < poly[j].x
                        + (poly[i].x - poly[j].x) * (self.y - poly[j].y) / (poly[i].y - poly[j].y)
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// Returns true — this coordinate system is planar/Euclidean, not spherical.
    #[inline]
    pub const fn is_spherical() -> bool {
        false
    }

    /// Alias for x() — longitude, for compatibility with GeoPoint.
    #[inline]
    pub const fn lng(&self) -> P {
        self.x
    }

    /// Alias for y() — latitude, for compatibility with GeoPoint.
    #[inline]
    pub const fn lat(&self) -> P {
        self.y
    }

    /// String representation: "x,y".
    pub fn to_string(&self) -> String {
        format!("{},{}", self.x, self.y)
    }
}

impl<P: FloatCoord> From<(P, P)> for PointXY<P> {
    fn from((x, y): (P, P)) -> Self {
        Self::new(x, y)
    }
}

impl<P: FloatCoord> fmt::Debug for PointXY<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PointXY")
            .field("x", &self.x)
            .field("y", &self.y)
            .finish()
    }
}

impl<P: FloatCoord> fmt::Display for PointXY<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.x, self.y)
    }
}

impl<P: FloatCoord> std::ops::Add<Vector2<P>> for &PointXY<P> {
    type Output = PointXY<P>;
    fn add(self, v: Vector2<P>) -> PointXY<P> {
        self.add(&v)
    }
}

impl<P: FloatCoord> std::ops::Sub<Vector2<P>> for &PointXY<P> {
    type Output = PointXY<P>;
    fn sub(self, v: Vector2<P>) -> PointXY<P> {
        self.sub_vec(&v)
    }
}

impl<P: FloatCoord> std::ops::Sub<&PointXY<P>> for &PointXY<P> {
    type Output = Vector2<P>;
    fn sub(self, other: &PointXY<P>) -> Vector2<P> {
        self.sub_point(other)
    }
}

impl<P: FloatCoord> std::ops::Sub<Vector2<P>> for PointXY<P> {
    type Output = PointXY<P>;
    fn sub(self, v: Vector2<P>) -> PointXY<P> {
        PointXY::new(self.x - v.x(), self.y - v.y())
    }
}

impl<P: FloatCoord> std::ops::Sub for Vector2<P> {
    type Output = Vector2<P>;
    fn sub(self, other: Self) -> Self {
        Vector2::new(self.x - other.x, self.y - other.y)
    }
}

/// Trait for 2D vector-like types (dot and cross products).
/// Trait for coordinate types used in geometry (f32/f64).
pub trait FloatCoord:
    Copy
    + Clone
    + PartialOrd
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::Mul<Output = Self>
    + std::ops::Div<Output = Self>
    + std::ops::DivAssign
    + std::ops::Neg<Output = Self>
    + std::cmp::PartialEq
    + std::default::Default
    + std::fmt::Debug
    + std::fmt::Display
{
    fn from_f32(val: f32) -> Option<Self>;
    fn from_f64(val: f64) -> Option<Self>;
    fn zero() -> Self;
    fn one() -> Self;
    fn infinity() -> Self;
    fn nan() -> Self;
    fn sqrt(self) -> Self;
    fn abs(self) -> Self;
    fn max_val(a: Self, b: Self) -> Self;
    fn min_val(a: Self, b: Self) -> Self;
    fn as_f64(self) -> f64;
    fn acos(self) -> Self;
    fn asin(self) -> Self;
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn tan(self) -> Self;
    fn atan2(self, other: Self) -> Self;
}

impl FloatCoord for f32 {
    #[inline]
    fn from_f32(val: f32) -> Option<Self> {
        Some(val)
    }
    #[inline]
    fn from_f64(val: f64) -> Option<Self> {
        Some(val as f32)
    }
    #[inline]
    fn zero() -> Self {
        0.0
    }
    #[inline]
    fn one() -> Self {
        1.0
    }
    #[inline]
    fn infinity() -> Self {
        f32::INFINITY
    }
    #[inline]
    fn nan() -> Self {
        f32::NAN
    }
    #[inline]
    fn sqrt(self) -> Self {
        f32::sqrt(self)
    }
    #[inline]
    fn abs(self) -> Self {
        f32::abs(self)
    }
    #[inline]
    fn max_val(a: Self, b: Self) -> Self {
        if a > b {
            a
        } else {
            b
        }
    }
    #[inline]
    fn min_val(a: Self, b: Self) -> Self {
        if a < b {
            a
        } else {
            b
        }
    }
    #[inline]
    fn as_f64(self) -> f64 {
        self as f64
    }
    #[inline]
    fn acos(self) -> Self {
        f32::acos(self)
    }
    #[inline]
    fn asin(self) -> Self {
        f32::asin(self)
    }
    #[inline]
    fn sin(self) -> Self {
        f32::sin(self)
    }
    #[inline]
    fn cos(self) -> Self {
        f32::cos(self)
    }
    #[inline]
    fn tan(self) -> Self {
        f32::tan(self)
    }
    #[inline]
    fn atan2(self, other: Self) -> Self {
        f32::atan2(self, other)
    }
}

impl FloatCoord for f64 {
    #[inline]
    fn from_f32(val: f32) -> Option<Self> {
        Some(val as f64)
    }
    #[inline]
    fn from_f64(val: f64) -> Option<Self> {
        Some(val)
    }
    #[inline]
    fn zero() -> Self {
        0.0
    }
    #[inline]
    fn one() -> Self {
        1.0
    }
    #[inline]
    fn infinity() -> Self {
        f64::INFINITY
    }
    #[inline]
    fn nan() -> Self {
        f64::NAN
    }
    #[inline]
    fn sqrt(self) -> Self {
        f64::sqrt(self)
    }
    #[inline]
    fn abs(self) -> Self {
        f64::abs(self)
    }
    #[inline]
    fn max_val(a: Self, b: Self) -> Self {
        if a > b {
            a
        } else {
            b
        }
    }
    #[inline]
    fn min_val(a: Self, b: Self) -> Self {
        if a < b {
            a
        } else {
            b
        }
    }
    #[inline]
    fn as_f64(self) -> f64 {
        self
    }
    #[inline]
    fn acos(self) -> Self {
        f64::acos(self)
    }
    #[inline]
    fn asin(self) -> Self {
        f64::asin(self)
    }
    #[inline]
    fn sin(self) -> Self {
        f64::sin(self)
    }
    #[inline]
    fn cos(self) -> Self {
        f64::cos(self)
    }
    #[inline]
    fn tan(self) -> Self {
        f64::tan(self)
    }
    #[inline]
    fn atan2(self, other: Self) -> Self {
        f64::atan2(self, other)
    }
}

/// A 2D vector.
///
/// Ported from `VectorXY<PrecisionT>`. Represents a directed displacement
/// in the plane, with x and y components.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
#[repr(C)]
pub struct Vector2<P: FloatCoord = f32> {
    x: P,
    y: P,
}

impl<P: FloatCoord> Vector2<P> {
    /// Create a new vector.
    #[inline]
    pub const fn new(x: P, y: P) -> Self {
        Self { x, y }
    }

    /// Create from a point (treats the point as a vector from origin).
    #[inline]
    pub fn from_point(point: &PointXY<P>) -> Self {
        Self::new(point.x, point.y)
    }

    /// Create from a from→to pair of points.
    #[inline]
    pub fn from_points(from: &PointXY<P>, to: &PointXY<P>) -> Self {
        Self::new(to.x - from.x, to.y - from.y)
    }

    #[inline]
    pub fn x(&self) -> P {
        self.x
    }
    #[inline]
    pub fn y(&self) -> P {
        self.y
    }
    #[inline]
    pub fn set_x(&mut self, x: P) {
        self.x = x;
    }
    #[inline]
    pub fn set_y(&mut self, y: P) {
        self.y = y;
    }
    #[inline]
    pub fn set(&mut self, x: P, y: P) {
        self.x = x;
        self.y = y;
    }

    /// Dot product with another vector.
    #[inline]
    pub fn dot(&self, other: &Self) -> P {
        self.x * other.x + self.y * other.y
    }

    /// 2D cross product (returns magnitude along z-axis).
    ///
    /// `self.cross(other)` > 0 ⟹ other is counter-clockwise from self.
    #[inline]
    pub fn cross(&self, other: &Self) -> P {
        self.x * other.y - self.y * other.x
    }

    /// Norm (length) of the vector.
    #[inline]
    pub fn norm(&self) -> P {
        self.dot(self).sqrt()
    }

    /// Squared norm (avoids sqrt when only comparisons needed).
    #[inline]
    pub fn norm_squared(&self) -> P {
        self.dot(self)
    }

    /// Normalize in-place; returns self. No-op if near-zero length.
    pub fn normalize(&mut self) -> &mut Self {
        let n = self.norm();
        let eps = P::from_f32(K_EPSILON).unwrap_or_default();
        if n > eps && n != P::one() {
            self.x /= n;
            self.y /= n;
        }
        self
    }

    /// Returns a normalized copy.
    pub fn normalized(mut self) -> Self {
        self.normalize();
        self
    }

    /// Component of self along `other`.
    #[inline]
    pub fn component(&self, other: &Self) -> P {
        let n = other.dot(other);
        if n != P::zero() {
            self.dot(other) / n
        } else {
            P::zero()
        }
    }

    /// Projection of self onto `other` as a new vector.
    #[inline]
    pub fn projection(&self, other: &Self) -> Self {
        other * self.component(other)
    }

    /// Angle between self and other (radians).
    #[inline]
    pub fn angle_between(&self, other: &Self) -> P {
        let cos_angle = self.dot(other) / (self.norm() * other.norm());
        // Clamp to [-1, 1] to avoid NaN from floating point noise
        let clamped = P::max_val(
            P::min_val(cos_angle, P::from_f32(1.0).unwrap_or_else(P::zero)),
            P::from_f32(-1.0).unwrap_or_else(P::zero),
        );
        clamped.acos()
    }

    /// Reflect self given a surface normal (assumed unit length).
    #[inline]
    pub fn reflect(&self, normal: &Self) -> Self {
        *self - normal * (P::from_f32(2.0).unwrap_or_default() * self.dot(normal))
    }

    /// Get a perpendicular vector.
    ///
    /// `clockwise = true` ⟹ clockwise (y, -x); `false` ⟹ counter-clockwise (-y, x).
    #[inline]
    pub fn perpendicular(&self, clockwise: bool) -> Self {
        if clockwise {
            Self::new(self.y, -self.x)
        } else {
            Self::new(-self.y, self.x)
        }
    }
}

/// Trait for 2D vector-like types (dot and cross products).
pub trait Vector2Like<P: FloatCoord> {
    fn x(&self) -> P;
    fn y(&self) -> P;
    fn dot(&self, other: &Self) -> P;
    fn cross(&self, other: &Self) -> P;
}

impl<P: FloatCoord> Vector2Like<P> for Vector2<P> {
    fn x(&self) -> P {
        self.x()
    }
    fn y(&self) -> P {
        self.y()
    }
    fn dot(&self, other: &Self) -> P {
        self.dot(other)
    }
    fn cross(&self, other: &Self) -> P {
        self.cross(other)
    }
}

impl<P: FloatCoord> std::ops::Add for &Vector2<P> {
    type Output = Vector2<P>;
    fn add(self, other: Self) -> Vector2<P> {
        Vector2::new(self.x + other.x, self.y + other.y)
    }
}

impl<P: FloatCoord> std::ops::Sub for &Vector2<P> {
    type Output = Vector2<P>;
    fn sub(self, other: Self) -> Vector2<P> {
        Vector2::new(self.x - other.x, self.y - other.y)
    }
}

impl<P: FloatCoord> std::ops::Mul<P> for &Vector2<P> {
    type Output = Vector2<P>;
    fn mul(self, scalar: P) -> Vector2<P> {
        Vector2::new(self.x * scalar, self.y * scalar)
    }
}

/// Right-multiply scalar × vector.
impl<P: FloatCoord> std::ops::Mul<Vector2<P>> for PointXY<P> {
    type Output = Vector2<P>;
    fn mul(self, v: Vector2<P>) -> Vector2<P> {
        Vector2::new(self.x * v.x, self.y * v.y)
    }
}
