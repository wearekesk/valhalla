// Utility functions. Migrated from valhalla/midgard/util_core.h and valhalla/midgard/util.h.
//
/// Core utilities: approximate equality, clamping, normalization,
/// polyline trimming, bounding box expansion, and more.
use crate::constants::{
    K_DEG_PER_RAD_D, K_METERS_PER_DEGREE_LAT, K_RAD_EARTH_METERS_D, K_RAD_PER_DEG_D,
};
use crate::geometry::aabb2::AABB2;
use crate::geometry::point2::PointXY;
use crate::geometry::pointll::GeoPoint;

/// Approximate equality with epsilon tolerance.
///
/// Returns true if |a - b| <= epsilon.
#[inline]
pub fn equal<
    T: PartialOrd + std::ops::Sub<Output = T> + std::ops::Neg<Output = T> + Default + Copy,
>(
    a: T,
    b: T,
    epsilon: T,
) -> bool {
    if epsilon < T::default() {
        panic!("Using a negative epsilon is not supported");
    }
    let diff = a - b;
    diff <= epsilon && diff >= -epsilon
}

/// Similarity check: ratio of min/max >= similarity threshold.
///
/// Returns false if either value is zero, or if signs differ.
#[inline]
pub fn similar(a: f64, b: f64, similarity: f64) -> bool {
    if a == 0.0 || b == 0.0 {
        return a == b;
    }
    if (a < 0.0) != (b < 0.0) {
        return false;
    }
    (a.min(b) / a.max(b)) >= similarity
}

/// Clamp a value to [min, max].
#[inline]
pub fn clamp<T: PartialOrd>(value: T, min: T, max: T) -> T {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

/// Normalize angle to [0, 360).
#[inline]
pub fn normalize_degrees(degrees: f32) -> f32 {
    let mut d = degrees % 360.0;
    if d < 0.0 {
        d += 360.0;
    }
    d
}

/// Normalize angle to [-180, 180).
#[inline]
pub fn normalize_angle(degrees: f32) -> f32 {
    let mut d = degrees % 360.0;
    if d <= -180.0 {
        d += 360.0;
    } else if d > 180.0 {
        d -= 360.0;
    }
    d
}

/// Square a value.
#[inline]
pub fn sqr<T: std::ops::Mul<Output = T> + Copy>(v: T) -> T {
    let w = v;
    w * w
}

/// Get current time as seconds since epoch (u32).
pub fn get_time() -> u32 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as u32)
        .unwrap_or(0)
}

/// Get turn degree from a bearing (degrees).
///
/// Maps a bearing to one of 8 cardinal/ordinal directions (0-7).
#[inline]
pub fn get_turn_degree(bearing: f32) -> u32 {
    normalize_degrees(bearing + 22.5) as u32 / 45 % 8
}

/// Get turn degree from 180-degree bearing.
#[inline]
pub fn get_turn_degree180(bearing: f32) -> u8 {
    let turn = normalize_degrees(bearing + 45.0) / 180.0;
    turn as u8 % 2
}

/// Expand a bounding box by a given number of meters.
///
/// Expands in all directions by the given distance.
pub fn expand_meters_ll(bbox: &AABB2<f64>, meters: f64) -> AABB2<f64> {
    let center = bbox.center();
    let dlat = meters / K_METERS_PER_DEGREE_LAT;

    // Longitude expansion depends on latitude
    let lat_rad = center.y() * K_RAD_PER_DEG_D;
    let lon_scale = lat_rad.cos();
    let dlng = meters / (K_METERS_PER_DEGREE_LAT * lon_scale);

    let min_pt = GeoPoint::new(bbox.minx() - dlng, bbox.miny() - dlat);
    let max_pt = GeoPoint::new(bbox.maxx() + dlng, bbox.maxy() + dlat);

    AABB2::from_bounds(
        min_pt.lng() - dlng,
        min_pt.lat() - dlat,
        max_pt.lng() + dlng,
        max_pt.lat() + dlat,
    )
}

/// Convert length in arbitrary units to meters.
pub fn units_to_meters(units: f32, factor: f32) -> f32 {
    units * factor
}

/// Combine hash values (for hash map/sets).
#[inline]
pub fn hash_combine<H: std::hash::Hasher>(state: &mut H, value: u64) {
    use std::hash::Hasher;
    state.write_u64(value);
}

/// Read an unaligned value from bytes.
///
/// WARNING: Only safe for trivially copyable types on platforms that support
/// unaligned access. On ARM, this may cause a fault.
#[inline]
pub unsafe fn unaligned_read<T: Copy>(ptr: *const u8) -> T {
    let mut r = std::mem::MaybeUninit::<T>::uninit();
    std::ptr::copy_nonoverlapping(ptr, r.as_mut_ptr() as *mut u8, std::mem::size_of::<T>());
    r.assume_init()
}

/// Get a sentinel value for "invalid" floating-point.
#[inline]
pub fn invalid<T: FloatInvalid>() -> T {
    T::invalid()
}

/// Check if a floating-point value is invalid (sentinel).
#[inline]
pub fn is_invalid<T: FloatInvalid>(v: T) -> bool {
    v == T::invalid()
}

/// Check if a floating-point value is valid (not sentinel).
#[inline]
pub fn is_valid<T: FloatInvalid>(v: T) -> bool {
    v != T::invalid()
}

/// Get the bounding circle of a set of points.
///
/// Returns (center, radius) of the minimum bounding circle.
/// Uses an approximation algorithm.
pub fn get_bounding_circle(points: &[GeoPoint]) -> Option<(GeoPoint, f64)> {
    if points.is_empty() {
        return None;
    }
    if points.len() == 1 {
        return Some((points[0], 0.0));
    }

    // Simple approach: center of min/max bounding box
    let mut min_lng = f64::INFINITY;
    let mut max_lng = f64::NEG_INFINITY;
    let mut min_lat = f64::INFINITY;
    let mut max_lat = f64::NEG_INFINITY;

    for p in points {
        min_lng = min_lng.min(p.lng());
        max_lng = max_lng.max(p.lng());
        min_lat = min_lat.min(p.lat());
        max_lat = max_lat.max(p.lat());
    }

    let center = GeoPoint::new((min_lng + max_lng) * 0.5, (min_lat + max_lat) * 0.5);
    let radius = center
        .distance_to(&GeoPoint::new(min_lng, min_lat))
        .max(center.distance_to(&GeoPoint::new(max_lng, max_lat)));

    Some((center, radius))
}

/// Enumerate a collection with indices.
pub fn enumerate<T>(iter: impl IntoIterator<Item = T>) -> impl Iterator<Item = (usize, T)> {
    iter.into_iter().enumerate()
}

/// Convert a string to f64 using from_chars.
pub fn to_float(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

/// Convert a string to i64 using from_chars.
pub fn to_int(s: &str) -> Option<i64> {
    s.trim().parse::<i64>().ok()
}

/// Trait for types that have an invalid sentinel value.
pub trait FloatInvalid: Copy + PartialEq {
    fn invalid() -> Self;
}

impl FloatInvalid for f32 {
    fn invalid() -> Self {
        f32::from_bits(0xBADBADBA)
    }
}

impl FloatInvalid for f64 {
    fn invalid() -> Self {
        crate::constants::INVALID_LL
    }
}

/// Azimuthal Equidistant projection centered at a given point.
///
/// Preserves distances and directions from the center point.
#[derive(Debug, Clone)]
pub struct AzimuthalEquidistant {
    center: GeoPoint,
    center_rad: (f64, f64),
    sin_lat_center: f64,
    cos_lat_center: f64,
}

impl AzimuthalEquidistant {
    /// Create with a center point in degrees.
    pub fn new(center: GeoPoint) -> Self {
        let center_rad = (
            center.lng() * K_RAD_PER_DEG_D,
            center.lat() * K_RAD_PER_DEG_D,
        );
        Self {
            center,
            center_rad,
            sin_lat_center: center_rad.1.sin(),
            cos_lat_center: center_rad.1.cos(),
        }
    }

    /// Create with a default center (0, 0).
    pub fn default_center() -> Self {
        Self::new(GeoPoint::new(0.0, 0.0))
    }

    /// Get the center point.
    pub fn center(&self) -> GeoPoint {
        self.center
    }

    /// Project a point to the azimuthal equidistant plane.
    pub fn project(&self, point: &GeoPoint) -> PointXY<f64> {
        let phi1 = self.center_rad.1;
        let lam1 = self.center_rad.0;
        let phi2 = point.lat() * K_RAD_PER_DEG_D;
        let lam2 = point.lng() * K_RAD_PER_DEG_D;

        let cos_phi2 = phi2.cos();
        let sin_phi2 = phi2.sin();
        let delta_lambda = lam2 - lam1;

        let cos_delta_lambda = delta_lambda.cos();

        // Angular distance
        let cos_gamma =
            self.sin_lat_center * sin_phi2 + self.cos_lat_center * cos_phi2 * cos_delta_lambda;
        let gamma = cos_gamma.acos().clamp(0.0, std::f64::consts::PI);

        if gamma == 0.0 {
            return PointXY::new(0.0, 0.0);
        }

        // Projected distance
        let k = gamma / gamma.max(1e-10);

        let x = k * cos_phi2 * delta_lambda.sin() * self.cos_lat_center
            - k * self.sin_lat_center * cos_phi2 * cos_delta_lambda.sin();
        let y = k
            * (self.sin_lat_center * sin_phi2 - self.cos_lat_center * cos_phi2 * cos_delta_lambda);

        // Simplified projection
        let x_proj = gamma
            * (if delta_lambda.abs() < 1e-10 {
                0.0
            } else {
                cos_phi2 * delta_lambda.sin() / delta_lambda.sin().max(1e-10)
            });

        PointXY::new(
            K_RAD_EARTH_METERS_D * x_proj,
            K_RAD_EARTH_METERS_D
                * (gamma
                    * (self.sin_lat_center * sin_phi2
                        - self.cos_lat_center * cos_phi2 * cos_delta_lambda)
                    / gamma.max(1e-10)),
        )
    }

    /// Inverse projection: from plane back to geographic coordinates.
    pub fn project_inverse(&self, px: f64, py: f64) -> GeoPoint {
        let r = (px * px + py * py).sqrt();
        let c = r / K_RAD_EARTH_METERS_D;

        let sin_c = c.sin();
        let cos_c = c.cos();

        let phi2 = sin_c.acos().clamp(0.0, std::f64::consts::PI);
        let lam2 = self.center_rad.0
            + (px * f64::sin(self.center_rad.0) + py * f64::cos(self.center_rad.0))
                / sin_c.max(1e-10);

        GeoPoint::new(lam2 / K_RAD_PER_DEG_D, phi2 / K_RAD_PER_DEG_D)
    }
}

impl Default for AzimuthalEquidistant {
    fn default() -> Self {
        Self::default_center()
    }
}

// Simple helpers for the equal function
mod private {
    pub fn neg<T: Copy + Default + std::ops::Sub<Output = T>>(eps: T) -> T {
        let zero = T::default();
        zero - eps
    }
}
