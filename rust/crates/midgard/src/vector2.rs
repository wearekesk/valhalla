//! Port of `valhalla/midgard/vector2.h`.

use std::ops::{Add, AddAssign, Mul, MulAssign, Sub, SubAssign};

use crate::constants::K_EPSILON;
use crate::coord::Coord;
use crate::point2::PointXY;
use crate::precision::Precision;

/// 2D vector.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VectorXY<T: Precision> {
    x: T,
    y: T,
}

pub type Vector2 = VectorXY<f32>;
pub type Vector2d = VectorXY<f64>;

impl<T: Precision> VectorXY<T> {
    #[inline]
    pub const fn new(x: T, y: T) -> Self {
        Self { x, y }
    }

    /// Vector from the origin to `p`.
    #[inline]
    pub fn from_point<C: Coord<Value = T>>(p: &C) -> Self {
        Self::new(p.x(), p.y())
    }

    /// Vector from `from` to `to`.
    #[inline]
    pub fn from_points<C: Coord<Value = T>>(from: &C, to: &C) -> Self {
        Self::new(to.x() - from.x(), to.y() - from.y())
    }

    #[inline]
    pub fn x(&self) -> T {
        self.x
    }
    #[inline]
    pub fn y(&self) -> T {
        self.y
    }
    #[inline]
    pub fn set_x(&mut self, x: T) {
        self.x = x;
    }
    #[inline]
    pub fn set_y(&mut self, y: T) {
        self.y = y;
    }
    #[inline]
    pub fn set(&mut self, x: T, y: T) {
        self.x = x;
        self.y = y;
    }
    #[inline]
    pub fn set_point<C: Coord<Value = T>>(&mut self, p: &C) {
        self.x = p.x();
        self.y = p.y();
    }
    #[inline]
    pub fn set_points<C: Coord<Value = T>>(&mut self, from: &C, to: &C) {
        self.x = to.x() - from.x();
        self.y = to.y() - from.y();
    }

    #[inline]
    pub fn dot(&self, w: &Self) -> T {
        self.x * w.x + self.y * w.y
    }

    #[inline]
    pub fn cross(&self, w: &Self) -> T {
        self.x * w.y - self.y * w.x
    }

    pub fn get_perpendicular(&self, clockwise: bool) -> Self {
        if clockwise {
            Self::new(self.y, -self.x)
        } else {
            Self::new(-self.y, self.x)
        }
    }

    /// C++ uses `sqrtf` regardless of precision.
    pub fn norm(&self) -> T {
        T::from_f32(self.dot(self).to_f32().sqrt())
    }

    pub fn norm_squared(&self) -> T {
        self.dot(self)
    }

    pub fn normalize(&mut self) -> &mut Self {
        let n = self.norm();
        if n > T::from_f32(K_EPSILON) && n != T::ONE {
            self.x /= n;
            self.y /= n;
        }
        self
    }

    /// Component of this vector along `w`.
    pub fn component(&self, w: &Self) -> T {
        let n = w.dot(w);
        if n != T::ZERO {
            self.dot(w) / n
        } else {
            T::ZERO
        }
    }

    pub fn projection(&self, w: &Self) -> Self {
        *w * self.component(w)
    }

    /// C++ uses `acosf` regardless of precision.
    pub fn angle_between(&self, w: &Self) -> T {
        T::from_f32((self.dot(w) / (self.norm() * w.norm())).to_f32().acos())
    }

    pub fn reflect(&self, normal: &Self) -> Self {
        let d = *self;
        // 2.0 * T is evaluated in double then narrowed back to T
        let s = T::from_f64(2.0 * d.dot(normal).to_f64());
        d - (*normal * s)
    }
}

impl<T: Precision> From<PointXY<T>> for VectorXY<T> {
    fn from(p: PointXY<T>) -> Self {
        Self::new(p.first, p.second)
    }
}

impl<T: Precision> Add for VectorXY<T> {
    type Output = Self;
    fn add(self, w: Self) -> Self {
        Self::new(self.x + w.x, self.y + w.y)
    }
}

impl<T: Precision> AddAssign for VectorXY<T> {
    fn add_assign(&mut self, w: Self) {
        self.x += w.x;
        self.y += w.y;
    }
}

impl<T: Precision> Sub for VectorXY<T> {
    type Output = Self;
    fn sub(self, w: Self) -> Self {
        Self::new(self.x - w.x, self.y - w.y)
    }
}

impl<T: Precision> SubAssign for VectorXY<T> {
    fn sub_assign(&mut self, w: Self) {
        self.x -= w.x;
        self.y -= w.y;
    }
}

impl<T: Precision> Mul<T> for VectorXY<T> {
    type Output = Self;
    fn mul(self, scalar: T) -> Self {
        Self::new(self.x * scalar, self.y * scalar)
    }
}

impl<T: Precision> MulAssign<T> for VectorXY<T> {
    fn mul_assign(&mut self, scalar: T) {
        self.x *= scalar;
        self.y *= scalar;
    }
}

impl Mul<Vector2> for f32 {
    type Output = Vector2;
    fn mul(self, v: Vector2) -> Vector2 {
        Vector2::new(v.x() * self, v.y() * self)
    }
}

impl Mul<Vector2d> for f64 {
    type Output = Vector2d;
    fn mul(self, v: Vector2d) -> Vector2d {
        Vector2d::new(v.x() * self, v.y() * self)
    }
}
