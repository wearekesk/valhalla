//! Port of `valhalla/midgard/pointll.h` and `src/midgard/pointll.cc`.

use std::hash::{Hash, Hasher};
use std::ops::{Add, Sub};

use crate::constants::{K_DEG_PER_RAD_D, K_RAD_EARTH_METERS_D, K_RAD_PER_DEG, K_RAD_PER_DEG_D};
use crate::coord::Coord;
use crate::distanceapproximator::DistanceApproximator;
use crate::point2::{PointXY, within_polygon_impl};
use crate::precision::Precision;
use crate::vector2::VectorXY;

/// `1.0 / 6378160.187`, the anonymous `RAD_PER_METER` of pointll.h.
pub const RAD_PER_METER: f64 = 1.0 / 6_378_160.187;

/// `(double)0xBADBADBAD`
pub const INVALID_LL: f64 = 0xB_ADBA_DBAD_u64 as f64;

/// Longitude (`first`) / latitude (`second`) point in degrees.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct GeoPoint<T: Precision> {
    pub first: T,
    pub second: T,
}

pub type PointLL = GeoPoint<f64>;

impl<T: Precision> Default for GeoPoint<T> {
    fn default() -> Self {
        Self {
            first: T::from_f64(INVALID_LL),
            second: T::from_f64(INVALID_LL),
        }
    }
}

impl<T: Precision> GeoPoint<T> {
    #[inline]
    pub const fn new(lng: T, lat: T) -> Self {
        Self {
            first: lng,
            second: lat,
        }
    }

    /// Decode the 64-bit packed form produced by [`GeoPoint::to_u64`].
    pub fn from_u64(encoded: u64) -> Self {
        let lng = (((encoded >> 31) & ((1u64 << 32) - 1)) as i64 as f64 - 180.0 * 1e7) * 1e-7;
        let lat = ((encoded & ((1u64 << 31) - 1)) as i64 as f64 - 90.0 * 1e7) * 1e-7;
        Self::new(T::from_f64(lng), T::from_f64(lat))
    }

    /// `explicit operator uint64_t()`: 32 bits of longitude and 31 bits of latitude at 1e-7.
    pub fn to_u64(&self) -> u64 {
        // uint64_t(negative double) wraps on the platforms C++ targets
        let lng = (self.first.to_f64() * 1e7) as i64 as u64;
        let lat = (self.second.to_f64() * 1e7) as i64 as u64;
        ((lng.wrapping_add((180.0 * 1e7) as u64) & ((1u64 << 32) - 1)) << 31)
            | (lat.wrapping_add((90.0 * 1e7) as u64) & ((1u64 << 31) - 1))
    }

    #[inline]
    pub fn lng(&self) -> T {
        self.first
    }
    #[inline]
    pub fn lat(&self) -> T {
        self.second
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

    pub fn is_valid(&self) -> bool {
        let invalid = T::from_f64(INVALID_LL);
        self.first != invalid && self.second != invalid
    }

    pub fn in_range(&self) -> bool {
        let (lng, lat) = (self.first.to_f64(), self.second.to_f64());
        (-180.0..=180.0).contains(&lng) && (-90.0..=90.0).contains(&lat)
    }

    pub fn invalidate(&mut self) {
        *self = Self::default();
    }

    /// Spherical interpolation along the great circle to `p` (`distance` in `[0,1]`).
    pub fn point_along_segment(&self, p: &Self, distance: T) -> Self {
        if distance == T::ZERO {
            return *self;
        }
        if distance == T::ONE {
            return *p;
        }

        let lon1 = self.first.to_f64() * -K_RAD_PER_DEG_D;
        let lat1 = self.second.to_f64() * K_RAD_PER_DEG_D;
        let lon2 = p.first.to_f64() * -K_RAD_PER_DEG_D;
        let lat2 = p.second.to_f64() * K_RAD_PER_DEG_D;

        let sl1 = lat1.sin();
        let sl2 = lat2.sin();
        let cl1 = lat1.cos();
        let cl2 = lat2.cos();

        let d = (sl1 * sl2 + cl1 * cl2 * (lon1 - lon2).cos()).acos();

        let sd = d.sin();
        // identical points, nothing to interpolate. Handles NaN as well
        if !(sd > 0.0) {
            return *self;
        }

        let a = (d * (T::ONE - distance).to_f64()).sin() / sd;
        let b = (d * distance.to_f64()).sin() / sd;

        let acs1 = a * cl1;
        let bcs2 = b * cl2;
        let x = acs1 * lon1.cos() + bcs2 * lon2.cos();
        let y = acs1 * lon1.sin() + bcs2 * lon2.sin();
        let z = a * sl1 + b * sl2;
        Self::new(
            T::from_f64(y.atan2(x) * -K_DEG_PER_RAD_D),
            T::from_f64(z.atan2((x * x + y * y).sqrt()) * K_DEG_PER_RAD_D),
        )
    }

    /// Midpoint along the great circle (`PointAlongSegment` default distance `.5`).
    pub fn midpoint(&self, p: &Self) -> Self {
        self.point_along_segment(p, T::from_f64(0.5))
    }

    /// Haversine great-circle distance in meters.
    pub fn distance(&self, other: &Self) -> T {
        if self == other {
            return T::ZERO;
        }
        let phi1 = self.lat().to_f64() * K_RAD_PER_DEG_D;
        let phi2 = other.lat().to_f64() * K_RAD_PER_DEG_D;
        let dphi = phi2 - phi1;
        let lambda1 = self.lng().to_f64() * K_RAD_PER_DEG_D;
        let lambda2 = other.lng().to_f64() * K_RAD_PER_DEG_D;
        let dlambda = lambda2 - lambda1;

        let c1 = phi1.cos();
        let c2 = phi2.cos();
        let sdphi2 = (dphi / 2.0).sin();
        let sdlmb2 = (dlambda / 2.0).sin();

        let mut h = sdphi2 * sdphi2 + c1 * c2 * sdlmb2 * sdlmb2;
        h = f64_min(1.0, f64_max(0.0, h));
        let d = 2.0 * h.sqrt().asin();
        T::from_f64(K_RAD_EARTH_METERS_D * d)
    }

    /// Approximate squared distance (meters²) via [`DistanceApproximator`].
    pub fn distance_squared(&self, ll2: &Self) -> T {
        DistanceApproximator::new(self).distance_squared(ll2)
    }

    /// Radius (meters) of the circle through this point, `ll1` and `ll2`.
    pub fn curvature(&self, ll1: &Self, ll2: &Self) -> T {
        let a = self.distance(ll1);
        let b = ll1.distance(ll2);
        let c = self.distance(ll2);
        let s = (a + b + c).to_f64() * 0.5;
        let k = (s * (s - a.to_f64()) * (s - b.to_f64()) * (s - c.to_f64())).sqrt();
        if k.is_nan() || k == 0.0 {
            T::MAX
        } else {
            T::from_f64((a * b * c).to_f64() / (4.0 * k))
        }
    }

    /// Initial bearing in degrees `[0,360)` to `ll2`.
    pub fn heading(&self, ll2: &Self) -> T {
        if self == ll2 {
            return T::ZERO;
        }
        let lat1 = self.lat().to_f64() * K_RAD_PER_DEG_D;
        let lat2 = ll2.lat().to_f64() * K_RAD_PER_DEG_D;
        let dlng = (ll2.lng() - self.lng()).to_f64() * K_RAD_PER_DEG_D;
        let y = dlng.sin() * lat2.cos();
        let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlng.cos();
        let bearing = y.atan2(x) * K_DEG_PER_RAD_D;
        T::from_f64(if bearing < 0.0 {
            bearing + 360.0
        } else {
            bearing
        })
    }

    /// `ClosestPoint(pts)` with the C++ default arguments.
    pub fn closest_point(&self, pts: &[Self]) -> (Self, T, i32) {
        self.closest_point_with(pts, 0, T::INFINITY, T::ZERO)
    }

    /// Closest point on `pts` searching backwards then forwards from `pivot_index`,
    /// giving up after the given along-shape distances.
    pub fn closest_point_with(
        &self,
        pts: &[Self],
        pivot_index: i32,
        forward_dist_cutoff: T,
        reverse_dist_cutoff: T,
    ) -> (Self, T, i32) {
        if pts.is_empty() || pivot_index < 0 || pivot_index > pts.len() as i32 - 1 {
            return (Self::default(), T::MAX, -1);
        }

        let mut closest_segment = pivot_index;
        let mut closest = pts[pivot_index as usize];
        let approx = DistanceApproximator::new(self);
        let mut mindistsqr = approx.distance_squared(&closest);
        let lng_scale = approx.get_lng_scale();

        for reverse in [true, false] {
            let mut dist_cutoff = if reverse {
                reverse_dist_cutoff
            } else {
                forward_dist_cutoff
            };
            let increment: i32 = if reverse { -1 } else { 1 };
            let mut indices: i32 = if reverse {
                pivot_index
            } else {
                (pts.len() as i32 - 1) - pivot_index
            };
            let mut index = pivot_index - i32::from(reverse);
            while indices > 0 && dist_cutoff > T::ZERO {
                let u = &pts[index as usize];
                let v = &pts[index as usize + 1];
                let bx = v.lng() - u.lng();
                let by = v.lat() - u.lat();

                let bx2 = bx * lng_scale;
                let sq = bx2 * bx2 + by * by;
                // the conditional promotes to double
                let scale: f64 = if sq > T::ZERO {
                    (((self.lng() - u.lng()) * lng_scale * bx2 + (self.lat() - u.lat()) * by) / sq)
                        .to_f64()
                } else {
                    0.
                };

                let mut right_most = false;
                let point = if scale <= 0. {
                    Self::new(u.lng(), u.lat())
                } else if scale >= 1. {
                    right_most = true;
                    Self::new(v.lng(), v.lat())
                } else {
                    Self::new(
                        T::from_f64(u.lng().to_f64() + bx.to_f64() * scale),
                        T::from_f64(u.lat().to_f64() + by.to_f64() * scale),
                    )
                };

                let sq_distance = approx.distance_squared(&point);
                if sq_distance < mindistsqr {
                    closest_segment = index + i32::from(right_most);
                    mindistsqr = sq_distance;
                    closest = point;
                }

                if dist_cutoff != T::INFINITY {
                    dist_cutoff -= u.distance(v);
                }
                index += increment;
                indices -= 1;
            }
        }

        (closest, mindistsqr.sqrt(), closest_segment)
    }

    /// Heading from the start of the polyline to the point `dist` meters along it.
    pub fn heading_along_polyline(pts: &[Self], dist: T) -> T {
        Self::heading_along_polyline_range(pts, dist, 0, (pts.len() as u32).wrapping_sub(1))
    }

    pub fn heading_along_polyline_range(pts: &[Self], dist: T, idx0: u32, idx1: u32) -> T {
        let n = idx1 as i32 - idx0 as i32;
        if n < 1 {
            crate::log_error!("PointLL::HeadingAlongPolyline has < 2 vertices");
            return T::ZERO;
        }

        if n > 1 {
            let mut d = 0.0f64;
            let mut pt0 = idx0 as usize;
            let mut pt1 = pt0 + 1;
            let dist_d = dist.to_f64();
            while d < dist_d && pt1 <= idx1 as usize {
                let seglength = pts[pt0].distance(&pts[pt1]);
                if d + seglength.to_f64() > dist_d {
                    let pct = (dist_d - d) / seglength.to_f64();
                    let ll = Self::new(
                        T::from_f64(
                            pts[pt0].lng().to_f64()
                                + (pts[pt1].lng() - pts[pt0].lng()).to_f64() * pct,
                        ),
                        T::from_f64(
                            pts[pt0].lat().to_f64()
                                + (pts[pt1].lat() - pts[pt0].lat()).to_f64() * pct,
                        ),
                    );
                    return pts[idx0 as usize].heading(&ll);
                }
                d += seglength.to_f64();
                pt0 += 1;
                pt1 += 1;
            }
        }
        pts[idx0 as usize].heading(&pts[idx1 as usize])
    }

    /// Heading from the point `dist` meters before the end of the polyline to its end.
    pub fn heading_at_end_of_polyline(pts: &[Self], dist: T) -> T {
        Self::heading_at_end_of_polyline_range(pts, dist, 0, (pts.len() as u32).wrapping_sub(1))
    }

    pub fn heading_at_end_of_polyline_range(pts: &[Self], dist: T, idx0: u32, idx1: u32) -> T {
        let n = idx1 as i32 - idx0 as i32;
        if n < 1 {
            crate::log_error!("PointLL::HeadingAtEndOfPolyline has < 2 vertices");
            return T::ZERO;
        }

        if n > 1 {
            let mut d = 0.0f64;
            let mut pt1 = idx1 as usize;
            let mut pt0 = pt1 - 1;
            let dist_d = dist.to_f64();
            while d < dist_d && pt0 >= idx0 as usize {
                let seglength = pts[pt0].distance(&pts[pt1]);
                if d + seglength.to_f64() > dist_d {
                    let pct = (dist_d - d) / seglength.to_f64();
                    let ll = Self::new(
                        T::from_f64(
                            pts[pt1].lng().to_f64()
                                + (pts[pt0].lng() - pts[pt1].lng()).to_f64() * pct,
                        ),
                        T::from_f64(
                            pts[pt1].lat().to_f64()
                                + (pts[pt0].lat() - pts[pt1].lat()).to_f64() * pct,
                        ),
                    );
                    return ll.heading(&pts[idx1 as usize]);
                }
                if pt0 == 0 {
                    break;
                }
                d += seglength.to_f64();
                pt1 -= 1;
                pt0 -= 1;
            }
        }
        pts[idx0 as usize].heading(&pts[idx1 as usize])
    }

    #[inline]
    pub fn is_left(&self, p1: &Self, p2: &Self) -> T {
        (p2.lng() - p1.lng()) * (self.lat() - p1.lat())
            - (self.lng() - p1.lng()) * (p2.lat() - p1.lat())
    }

    /// Winding-number point in polygon test. Only the first and last vertex may repeat.
    pub fn within_polygon(&self, poly: &[Self]) -> bool {
        within_polygon_impl(self, poly, Self::is_left)
    }

    pub fn is_spherical() -> bool {
        true
    }

    /// Project onto segment `u`-`v` using a longitude scale at this point's latitude.
    pub fn project(&self, u: &Self, v: &Self) -> Self {
        let lon_scale = T::from_f32((self.second * T::from_f32(K_RAD_PER_DEG)).to_f32().cos());
        self.project_with_scale(u, v, lon_scale)
    }

    /// Project onto segment `u`-`v`; `lon_scale` lets tight loops cache the trig.
    pub fn project_with_scale(&self, u: &Self, v: &Self, lon_scale: T) -> Self {
        if u == v {
            return *u;
        }
        let bx = v.first - u.first;
        let by = v.second - u.second;
        let bx2 = bx * lon_scale;
        let sq = bx2 * bx2 + by * by;
        let mut scale = (self.first - u.first) * lon_scale * bx2 + (self.second - u.second) * by;
        if scale <= T::ZERO {
            return *u;
        } else if scale >= sq {
            return *v;
        }
        scale /= sq;
        Self::new(u.first + bx * scale, u.second + by * scale)
    }

    /// Project onto the polyline: `(point, distance in meters, segment index)`.
    pub fn project_polyline(&self, pts: &[Self]) -> (Self, T, i32) {
        let mut min_distance = T::MAX;
        let mut best = Self::default();
        let mut best_index = 0;
        for (i, w) in pts.windows(2).enumerate() {
            let candidate = self.project(&w[0], &w[1]);
            let distance = self.distance(&candidate);
            if distance < min_distance {
                min_distance = distance;
                best = candidate;
                best_index = i as i32;
            }
        }
        (best, min_distance, best_index)
    }

    /// `std::to_string(lng) + "," + std::to_string(lat)`.
    pub fn to_string_cpp(&self) -> String {
        format!("{:.6},{:.6}", self.first, self.second)
    }
}

// std::min / std::max argument order matters for NaN propagation
#[inline]
fn f64_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}
#[inline]
fn f64_max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

impl<T: Precision> From<PointXY<T>> for GeoPoint<T> {
    fn from(p: PointXY<T>) -> Self {
        Self::new(p.first, p.second)
    }
}

impl<T: Precision> From<GeoPoint<T>> for PointXY<T> {
    fn from(p: GeoPoint<T>) -> Self {
        Self::new(p.first, p.second)
    }
}

impl<T: Precision> From<(T, T)> for GeoPoint<T> {
    fn from(v: (T, T)) -> Self {
        Self::new(v.0, v.1)
    }
}

impl<T: Precision> Add<VectorXY<T>> for GeoPoint<T> {
    type Output = GeoPoint<T>;
    fn add(self, v: VectorXY<T>) -> Self {
        Self::new(self.first + v.x(), self.second + v.y())
    }
}

impl<T: Precision> Sub<VectorXY<T>> for GeoPoint<T> {
    type Output = GeoPoint<T>;
    fn sub(self, v: VectorXY<T>) -> Self {
        Self::new(self.first - v.x(), self.second - v.y())
    }
}

impl<T: Precision> Sub<GeoPoint<T>> for GeoPoint<T> {
    type Output = VectorXY<T>;
    fn sub(self, p: GeoPoint<T>) -> VectorXY<T> {
        VectorXY::new(self.first - p.first, self.second - p.second)
    }
}

impl<T: Precision> Eq for GeoPoint<T> {}

impl<T: Precision> Hash for GeoPoint<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(self.first.hash_bits());
        state.write_u64(self.second.hash_bits());
    }
}

impl<T: Precision> Coord for GeoPoint<T> {
    type Value = T;
    #[inline]
    fn new(x: T, y: T) -> Self {
        GeoPoint::new(x, y)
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
        GeoPoint::distance(self, other)
    }
    #[inline]
    fn distance_squared(&self, other: &Self) -> T {
        GeoPoint::distance_squared(self, other)
    }
    fn point_along_segment(&self, other: &Self, distance: T) -> Self {
        GeoPoint::point_along_segment(self, other, distance)
    }
    fn closest_point(&self, pts: &[Self]) -> (Self, T, i32) {
        GeoPoint::closest_point(self, pts)
    }
    fn is_spherical() -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unreadable_literal)]
    use super::PointLL;

    // upstream ac46326: sin(d) underflows to 0 (or NaN) for nearly identical points
    #[test]
    fn point_along_segment_very_close_points() {
        let a = PointLL::new(13.262609100000001, 38.159699600000003);
        let b = PointLL::new(13.262609100000003, 38.159699600000003);
        let mid = a.point_along_segment(&b, 0.5);
        assert!(mid.first.is_finite() && mid.second.is_finite());
        assert_eq!(mid, a);
        assert_eq!(a.point_along_segment(&a, 0.25), a);
    }
}
