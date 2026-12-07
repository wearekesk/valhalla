//! Port of `valhalla/midgard/point2.h` and `src/midgard/point2.cc`.

use std::hash::{Hash, Hasher};
use std::ops::{Add, Sub};

use crate::coord::Coord;
use crate::precision::Precision;
use crate::util_core::equal;
use crate::vector2::VectorXY;

/// `LL_EPSILON` from point2.h.
pub const LL_EPSILON: f32 = 0.00002;

/// 2D cartesian point (`std::pair<T, T>` in C++).
#[derive(Debug, Clone, Copy, Default, PartialEq, PartialOrd)]
pub struct PointXY<T: Precision> {
    pub first: T,
    pub second: T,
}

pub type Point2 = PointXY<f32>;
pub type Point2d = PointXY<f64>;

impl<T: Precision> PointXY<T> {
    #[inline]
    pub const fn new(x: T, y: T) -> Self {
        Self {
            first: x,
            second: y,
        }
    }
    #[inline]
    pub fn x(&self) -> T {
        self.first
    }
    #[inline]
    pub fn y(&self) -> T {
        self.second
    }
    #[inline]
    pub fn set_x(&mut self, x: T) {
        self.first = x;
    }
    #[inline]
    pub fn set_y(&mut self, y: T) {
        self.second = y;
    }
    #[inline]
    pub fn set(&mut self, x: T, y: T) {
        self.first = x;
        self.second = y;
    }

    /// `ApproximatelyEqual` with the default `LL_EPSILON`.
    pub fn approximately_equal(&self, p: &Self) -> bool {
        self.approximately_equal_eps(p, T::from_f32(LL_EPSILON))
    }

    pub fn approximately_equal_eps(&self, p: &Self, e: T) -> bool {
        equal(self.first, p.first, e) && equal(self.second, p.second, e)
    }

    #[inline]
    pub fn distance_squared(&self, p: &Self) -> T {
        let a = self.first - p.first;
        let b = self.second - p.second;
        a * a + b * b
    }

    #[inline]
    pub fn distance(&self, p: &Self) -> T {
        self.distance_squared(p).sqrt()
    }

    pub fn point_along_segment(&self, p1: &Self, distance: T) -> Self {
        Self::new(
            self.first + distance * (p1.first - self.first),
            self.second + distance * (p1.second - self.second),
        )
    }

    /// Midpoint (`PointAlongSegment` with its default distance of `.5`).
    pub fn midpoint(&self, p1: &Self) -> Self {
        self.point_along_segment(p1, T::from_f64(0.5))
    }

    /// Closest point on the polyline, its distance and the index of its segment.
    pub fn closest_point(&self, pts: &[Self]) -> (Self, T, i32) {
        let mut closest = Self::default();
        let mut mindist = T::MAX;

        if pts.is_empty() {
            return (closest, mindist, 0);
        }
        if pts.len() == 1 {
            return (pts[0], self.distance_squared(&pts[0]).sqrt(), 0);
        }

        let mut beyond_end = true;
        let mut idx: i32 = 0;
        let zero = T::ZERO;
        for index in 0..pts.len() - 1 {
            let p0 = &pts[index];
            let p1 = &pts[index + 1];

            let v1 = VectorXY::from_points(p0, p1);
            if v1.x() == zero && v1.y() == zero && index < pts.len() - 2 {
                continue;
            }

            let v2 = VectorXY::from_points(p0, self);

            let dot = v1.dot(&v2);
            if dot <= zero {
                beyond_end = false;
                let dist = self.distance_squared(p0);
                if dist < mindist {
                    mindist = dist;
                    closest = *p0;
                    idx = index as i32;
                }
                continue;
            }

            let comp = dot / v1.dot(&v1);

            if comp >= T::ONE {
                beyond_end = true;
            } else {
                beyond_end = false;
                let projpt = *p0 + v1 * comp;
                let dist = self.distance_squared(&projpt);
                if dist < mindist {
                    mindist = dist;
                    closest = projpt;
                    idx = index as i32;
                }
            }
        }

        if beyond_end {
            let back = pts[pts.len() - 1];
            let dist = self.distance_squared(&back);
            if dist < mindist {
                mindist = dist;
                closest = back;
                idx = (pts.len() - 2) as i32;
            }
        }
        (closest, mindist.sqrt(), idx)
    }

    #[inline]
    pub fn is_left(&self, p1: &Self, p2: &Self) -> T {
        (p2.x() - p1.x()) * (self.y() - p1.y()) - (self.x() - p1.x()) * (p2.y() - p1.y())
    }

    /// Winding-number point in polygon test. Only the first and last vertex may repeat.
    pub fn within_polygon(&self, poly: &[Self]) -> bool {
        within_polygon_impl(self, poly, Self::is_left)
    }

    pub fn is_spherical() -> bool {
        false
    }

    /// `std::to_string(x) + "," + std::to_string(y)`.
    pub fn to_string_cpp(&self) -> String {
        format!("{:.6},{:.6}", self.first, self.second)
    }
}

/// Shared winding-number loop of `PointXY::WithinPolygon` and `GeoPoint::WithinPolygon`.
pub(crate) fn within_polygon_impl<C: Coord>(
    pt: &C,
    poly: &[C],
    is_left: impl Fn(&C, &C, &C) -> C::Value,
) -> bool {
    if poly.is_empty() {
        return false;
    }
    let closed = poly[0] == poly[poly.len() - 1];
    let (mut p1, mut p2) = if closed { (0, 1) } else { (poly.len() - 1, 0) };
    let zero = C::Value::ZERO;
    let mut winding_number: usize = 0;
    while p2 < poly.len() {
        let a = &poly[p1];
        let b = &poly[p2];
        if a.y() <= pt.y() {
            winding_number = winding_number
                .wrapping_add(usize::from(b.y() > pt.y() && is_left(pt, a, b) > zero));
        } else {
            winding_number = winding_number
                .wrapping_sub(usize::from(b.y() <= pt.y() && is_left(pt, a, b) < zero));
        }
        p1 = p2;
        p2 += 1;
    }
    winding_number != 0
}

impl<T: Precision> From<(T, T)> for PointXY<T> {
    fn from(v: (T, T)) -> Self {
        Self::new(v.0, v.1)
    }
}

impl<T: Precision> Add<VectorXY<T>> for PointXY<T> {
    type Output = PointXY<T>;
    fn add(self, v: VectorXY<T>) -> Self {
        Self::new(self.first + v.x(), self.second + v.y())
    }
}

impl<T: Precision> Sub<VectorXY<T>> for PointXY<T> {
    type Output = PointXY<T>;
    fn sub(self, v: VectorXY<T>) -> Self {
        Self::new(self.first - v.x(), self.second - v.y())
    }
}

impl<T: Precision> Sub<PointXY<T>> for PointXY<T> {
    type Output = VectorXY<T>;
    fn sub(self, p: PointXY<T>) -> VectorXY<T> {
        VectorXY::new(self.first - p.first, self.second - p.second)
    }
}

impl<T: Precision> Eq for PointXY<T> {}

impl<T: Precision> Hash for PointXY<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.first.hash_bits());
        state.write_u64(self.second.hash_bits());
    }
}

impl<T: Precision> Coord for PointXY<T> {
    type Value = T;
    #[inline]
    fn new(x: T, y: T) -> Self {
        PointXY::new(x, y)
    }
    #[inline]
    fn x(&self) -> T {
        self.first
    }
    #[inline]
    fn y(&self) -> T {
        self.second
    }
    #[inline]
    fn distance(&self, other: &Self) -> T {
        PointXY::distance(self, other)
    }
    #[inline]
    fn distance_squared(&self, other: &Self) -> T {
        PointXY::distance_squared(self, other)
    }
    fn point_along_segment(&self, other: &Self, distance: T) -> Self {
        PointXY::point_along_segment(self, other, distance)
    }
    fn closest_point(&self, pts: &[Self]) -> (Self, T, i32) {
        PointXY::closest_point(self, pts)
    }
    fn is_spherical() -> bool {
        false
    }
}
