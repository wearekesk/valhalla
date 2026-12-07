// Geographic point (lat/lng) with spherical geometry. Migrated from valhalla/midgard/pointll.h.
//
// GeoPoint extends PointXY with spherical (great-circle) distance, heading,
// and curvature calculations using the WGS84 earth radius.

use crate::constants::{K_METERS_PER_DEGREE_LAT, K_RAD_EARTH_METERS_D, K_RAD_PER_DEG_D};
use crate::geometry::point2::{FloatCoord, PointXY};
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, Neg, Sub};

/// Invalid longitude/latitude sentinel.
pub const INVALID_LL: f64 = f64::from_bits(0xBADBADBAD);

/// Longitude, Latitude point with spherical geometry.
///
/// Ported from `GeoPoint<PrecisionT>`. Coordinates are in degrees,
/// with longitude as `.x`/`.lng()` and latitude as `.y`/`.lat()`.
///
/// Supports 64-bit encoding (7 decimal places of precision) for
/// compact storage.
#[derive(Clone, Copy, PartialEq, Debug, PartialOrd)]
#[repr(C)]
pub struct GeoPoint<P: GeoPrecision = f64> {
    x: P, // longitude
    y: P, // latitude
}

impl<P: GeoPrecision> GeoPoint<P> {
    /// Default constructor — sets to invalid coordinates.
    pub fn invalid() -> Self {
        Self {
            x: P::invalid(),
            y: P::invalid(),
        }
    }

    /// Create a new GeoPoint with given longitude and latitude (in degrees).
    #[inline]
    pub const fn new(x: P, y: P) -> Self {
        Self { x, y }
    }

    /// Construct from a PointXY (for trait compatibility).
    #[inline]
    pub const fn from_point(point: &PointXY<P>) -> Self {
        Self::new(point.x, point.y)
    }

    /// Get longitude in degrees.
    #[inline]
    pub const fn lng(&self) -> P {
        self.x
    }

    /// Get latitude in degrees.
    #[inline]
    pub const fn lat(&self) -> P {
        self.y
    }

    /// Get the x component (alias for lng).
    #[inline]
    pub const fn x(&self) -> P {
        self.x
    }

    /// Get the y component (alias for lat).
    #[inline]
    pub const fn y(&self) -> P {
        self.y
    }

    /// Set longitude.
    #[inline]
    pub fn set_lng(&mut self, lng: P) {
        self.x = lng;
    }

    /// Set latitude.
    #[inline]
    pub fn set_lat(&mut self, lat: P) {
        self.y = lat;
    }

    /// Set x component.
    #[inline]
    pub fn set_x(&mut self, x: P) {
        self.x = x;
    }

    /// Set y component.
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

    /// Check validity (not INVALID_LL).
    #[inline]
    pub fn is_valid(&self) -> bool {
        self.x != P::invalid() && self.y != P::invalid()
    }

    /// Invalidate the point.
    #[inline]
    pub fn invalidate(&mut self) {
        self.x = P::invalid();
        self.y = P::invalid();
    }

    /// Check if coordinates are within valid ranges (-180/180, -90/90).
    #[inline]
    pub fn in_range(&self) -> bool {
        self.x >= P::from_f32(-180.0).unwrap_or_default()
            && self.x <= P::from_f32(180.0).unwrap_or_default()
            && self.y >= P::from_f32(-90.0).unwrap_or_default()
            && self.y <= P::from_f32(90.0).unwrap_or_default()
    }

    /// Point along the segment between this and another point.
    ///
    /// Uses linear interpolation (not great-circle). For most use cases
    /// (short segments) this is sufficient.
    pub fn point_along_segment(&self, other: &Self, distance: P) -> Self {
        Self::new(
            self.x + distance * (other.x - self.x),
            self.y + distance * (other.y - self.y),
        )
    }

    /// Great-circle distance to another point in meters (uses f64 internally).
    ///
    /// Ported from C++ `GeoPoint::Distance()` using the law of cosines
    /// on a sphere. Loses precision for very short distances (< 1m).
    pub fn distance_to(&self, other: &Self) -> f64 {
        self.distance_to_impl(other, K_RAD_EARTH_METERS_D)
    }

    /// Distance squared approximation using planar projection.
    ///
    /// More efficient than great-circle but less accurate for long distances.
    /// Uses `kMetersPerDegreeLat` for lat and cos(lat) for lng scaling.
    pub fn distance_squared_approx(&self, other: &Self) -> f64 {
        let self_lat = self.lat().as_f64();
        let other_lat = other.lat().as_f64();
        let self_lng = self.lng().as_f64();
        let other_lng = other.lng().as_f64();
        let dlat = (other_lat - self_lat) * K_METERS_PER_DEGREE_LAT;
        let lon_scale = (self_lat * K_RAD_PER_DEG_D).cos();
        let dlng = (other_lng - self_lng) * K_METERS_PER_DEGREE_LAT * lon_scale;
        dlat * dlat + dlng * dlng
    }

    /// Curvature through three points.
    ///
    /// Returns the radius of the circle passing through all three points.
    /// Returns `f64::MAX` if points are collinear.
    pub fn curvature(&self, p1: &Self, p2: &Self) -> f64 {
        // Great-circle distances between points
        let a = self.distance_to(p1);
        let b = self.distance_to(p2);
        let c = p1.distance_to(p2);

        // Collinear check
        if a + b <= c || a + c <= b || b + c <= a {
            return f64::MAX;
        }

        // Triangle area via cross product of unit vectors
        // Convert to 3D unit vectors
        let self_rad = self.to_rad_vector();
        let p1_rad = p1.to_rad_vector();
        let p2_rad = p2.to_rad_vector();

        // Cross product of (p1 - self) and (p2 - self) in tangent plane
        let dx1 = p1_rad.0 - self_rad.0;
        let dy1 = p1_rad.1 - self_rad.1;
        let dz1 = p1_rad.2 - self_rad.2;
        let dx2 = p2_rad.0 - self_rad.0;
        let dy2 = p2_rad.1 - self_rad.1;
        let dz2 = p2_rad.2 - self_rad.2;

        let cross_x = dy1 * dz2 - dz1 * dy2;
        let cross_y = dz1 * dx2 - dx1 * dz2;
        let cross_z = dx1 * dy2 - dy1 * dx2;
        let area2 = (cross_x * cross_x + cross_y * cross_y + cross_z * cross_z).sqrt();

        if area2 < 1e-20 {
            return f64::MAX;
        }

        // Radius = (a * b * c) / (4 * area)
        let area = area2 * K_RAD_EARTH_METERS_D * K_RAD_EARTH_METERS_D / 4.0;
        (a * b * c) / (4.0 * area)
    }

    /// Heading (azimuth) from this point to another, in degrees [0, 360).
    ///
    /// Uses the Haversine formula (spherical geometry).
    /// 0° = north, 90° = east, 180° = south, 270° = west.
    pub fn heading_to(&self, other: &Self) -> f64 {
        let self_lat = self.lat().as_f64();
        let other_lat = other.lat().as_f64();
        let self_lng = self.lng().as_f64();
        let other_lng = other.lng().as_f64();
        let lat1 = self_lat * K_RAD_PER_DEG_D;
        let lat2 = other_lat * K_RAD_PER_DEG_D;
        let dlon = (other_lng - self_lng) * K_RAD_PER_DEG_D;

        let x = dlon.sin() * lat2.cos();
        let y = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();

        let mut bearing = x.atan2(y).to_degrees();
        if bearing < 0.0 {
            bearing += 360.0;
        }
        bearing
    }

    /// Project this point onto the line from u to v (spherical).
    ///
    /// Returns the closest point on the geodesic segment from u to v.
    pub fn project_onto(&self, u: &Self, v: &Self) -> Self {
        let self_lat = self.lat().as_f64();
        self.project_onto_scale(u, v, (self_lat * K_RAD_PER_DEG_D).cos())
    }

    /// Project with pre-computed longitude scale (for tight loops).
    pub fn project_onto_scale(&self, u: &Self, v: &Self, lon_scale: f64) -> Self {
        let u_lng = u.lng().as_f64();
        let u_lat = u.lat().as_f64();
        let v_lng = v.lng().as_f64();
        let v_lat = v.lat().as_f64();
        let self_lng = self.lng().as_f64();
        let self_lat = self.lat().as_f64();
        let u_rad = (u_lng * K_RAD_PER_DEG_D, u_lat * K_RAD_PER_DEG_D);
        let v_rad = (v_lng * K_RAD_PER_DEG_D, v_lat * K_RAD_PER_DEG_D);
        let p_rad = (self_lng * K_RAD_PER_DEG_D, self_lat * K_RAD_PER_DEG_D);

        // Project onto line in lon/lat space with longitude scaling
        let dx = v_rad.0 - u_rad.0;
        let dy = v_rad.1 - u_rad.1;
        let dx_scaled = dx * lon_scale;

        let len_sq = dx_scaled * dx_scaled + dy * dy;
        if len_sq < 1e-20 {
            return *self;
        }

        let p_dx = p_rad.0 - u_rad.0;
        let p_dy = p_rad.1 - u_rad.1;
        let t = (p_dx * dx_scaled + p_dy * dy) / len_sq;

        let proj_lon = u_rad.0 + t * dx;
        let proj_lat = u_rad.1 + t * dy;

        Self::new(
            P::from_f64(proj_lon / K_RAD_PER_DEG_D).unwrap_or_default(),
            P::from_f64(proj_lat / K_RAD_PER_DEG_D).unwrap_or_default(),
        )
    }

    /// 64-bit encoded representation (7 decimal places).
    ///
    /// Layout:
    /// - bits 0-30: latitude (31 bits, signed, offset by +90° * 1e7)
    /// - bits 31-62: longitude (32 bits, signed, offset by +180° * 1e7)
    /// - bit 63: spare
    pub fn encode(&self) -> u64 {
        let self_lng = self.lng().as_f64();
        let self_lat = self.lat().as_f64();
        let lon_bits = (self_lng * 1e7 + 180.0 * 1e7) as u64 & ((1u64 << 32) - 1);
        let lat_bits = (self_lat * 1e7 + 90.0 * 1e7) as u64 & ((1u64 << 31) - 1);
        (lon_bits << 31) | lat_bits
    }

    /// Decode from 64-bit representation.
    pub fn from_encoded(encoded: u64) -> Self {
        let lon = (encoded >> 31 & ((1u64 << 32) - 1)) as i64 - 180_000_000_i64;
        let lat = (encoded & ((1u64 << 31) - 1)) as i64 - 90_000_000_i64;
        Self::new(
            P::from_f64(lon as f64 * 1e-7).unwrap_or_default(),
            P::from_f64(lat as f64 * 1e-7).unwrap_or_default(),
        )
    }

    /// Test whether this point is to the left of the segment from p1 to p2.
    #[inline]
    pub fn is_left(&self, p1: &Self, p2: &Self) -> f64 {
        (p2.lng().as_f64() - p1.lng().as_f64()) * (self.lat().as_f64() - p1.lat().as_f64())
            - (self.lng().as_f64() - p1.lng().as_f64()) * (p2.lat().as_f64() - p1.lat().as_f64())
    }

    /// Test whether this point is within a polygon (using lng, lat).
    pub fn within_polygon(&self, poly: &[Self]) -> bool {
        if poly.is_empty() {
            return false;
        }
        let mut inside = false;
        let n = poly.len();
        let last = if poly.first() == poly.last() && n > 1 {
            n - 1
        } else {
            n
        };

        let mut j = last - 1;
        for i in 0..last {
            if (poly[i].lat() > self.lat()) != (poly[j].lat() > self.lat())
                && self.lng()
                    < poly[j].lng()
                        + (poly[i].lng() - poly[j].lng()) * (self.lat() - poly[j].lat())
                            / (poly[i].lat() - poly[j].lat())
            {
                inside = !inside;
            }
            j = i;
        }
        inside
    }

    /// Returns true — this coordinate system is spherical.
    #[inline]
    pub const fn is_spherical() -> bool {
        true
    }

    // --- Private helpers ---

    fn distance_to_impl(&self, other: &Self, radius: f64) -> f64 {
        let self_lat = self.lat().as_f64();
        let other_lat = other.lat().as_f64();
        let self_lng = self.lng().as_f64();
        let other_lng = other.lng().as_f64();
        let lat1 = self_lat * K_RAD_PER_DEG_D;
        let lat2 = other_lat * K_RAD_PER_DEG_D;
        let dlat = (other_lat - self_lat) * K_RAD_PER_DEG_D;
        let dlon = (other_lng - self_lng) * K_RAD_PER_DEG_D;

        let a = (dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlon / 2.0).sin().powi(2);
        let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
        radius * c
    }

    fn to_rad_vector(&self) -> (f64, f64, f64) {
        let self_lat = self.lat().as_f64();
        let self_lng = self.lng().as_f64();
        let lat = self_lat * K_RAD_PER_DEG_D;
        let lon = self_lng * K_RAD_PER_DEG_D;
        (lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin())
    }
}

impl GeoPoint {
    /// Convenience access for f64 GeoPoint to avoid type parameters everywhere.
    pub fn lng_deg(&self) -> f64 {
        self.lng()
    }
    pub fn lat_deg(&self) -> f64 {
        self.lat()
    }
}

// Alias for the default double-precision version.
pub type PointLL = GeoPoint<f64>;

/// Trait for GeoPoint precision types.
pub trait GeoPrecision: FloatCoord + AddAssign + DivAssign {
    fn invalid() -> Self;
    fn deg_to_rad(deg: Self) -> Self;
    fn rad_to_deg(rad: Self) -> Self;
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn tan(self) -> Self;
    fn asin(self) -> Self;
    fn acos(self) -> Self;
    fn atan2(self, y: Self) -> Self;
    fn sqrt(self) -> Self;
    fn powi(self, n: i32) -> Self;
}

impl GeoPrecision for f64 {
    fn invalid() -> Self {
        INVALID_LL
    }
    fn deg_to_rad(deg: Self) -> Self {
        deg * K_RAD_PER_DEG_D
    }
    fn rad_to_deg(rad: Self) -> Self {
        rad * K_RAD_PER_DEG_D.recip() * 180.0
    }
    fn sin(self) -> Self {
        f64::sin(self)
    }
    fn cos(self) -> Self {
        f64::cos(self)
    }
    fn tan(self) -> Self {
        f64::tan(self)
    }
    fn asin(self) -> Self {
        f64::asin(self)
    }
    fn acos(self) -> Self {
        f64::acos(self)
    }
    fn atan2(self, y: Self) -> Self {
        f64::atan2(self, y)
    }
    fn sqrt(self) -> Self {
        f64::sqrt(self)
    }
    fn powi(self, n: i32) -> Self {
        f64::powi(self, n)
    }
}

impl GeoPrecision for f32 {
    fn invalid() -> Self {
        INVALID_LL as f32
    }
    fn deg_to_rad(deg: Self) -> Self {
        deg * K_RAD_PER_DEG_D as f32
    }
    fn rad_to_deg(rad: Self) -> Self {
        (rad * (K_RAD_PER_DEG_D as f32).recip() * 180.0) as f32
    }
    fn sin(self) -> Self {
        f32::sin(self)
    }
    fn cos(self) -> Self {
        f32::cos(self)
    }
    fn tan(self) -> Self {
        f32::tan(self)
    }
    fn asin(self) -> Self {
        f32::asin(self)
    }
    fn acos(self) -> Self {
        f32::acos(self)
    }
    fn atan2(self, y: Self) -> Self {
        f32::atan2(self, y)
    }
    fn sqrt(self) -> Self {
        f32::sqrt(self)
    }
    fn powi(self, n: i32) -> Self {
        (self as f64).powi(n) as f32
    }
}

impl<P: GeoPrecision> std::fmt::Display for GeoPoint<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{},{}", self.lng(), self.lat())
    }
}

impl<P: GeoPrecision> From<(P, P)> for GeoPoint<P> {
    fn from((lng, lat): (P, P)) -> Self {
        Self::new(lng, lat)
    }
}

// ── FloatCoord impl for GeoPoint ──────────────────────────────────────────
// GeoPoint delegates all FloatCoord operations to its component type P.
// This lets AABB2<GeoPoint>, Tiles<GeoPoint>, etc. work seamlessly.

impl<P: GeoPrecision> FloatCoord for GeoPoint<P> {
    #[inline]
    fn from_f32(val: f32) -> Option<Self> {
        P::from_f32(val).map(|v| Self::new(v, v))
    }

    #[inline]
    fn from_f64(val: f64) -> Option<Self> {
        P::from_f64(val).map(|v| Self::new(v, v))
    }

    #[inline]
    fn zero() -> Self {
        Self::new(P::zero(), P::zero())
    }

    #[inline]
    fn one() -> Self {
        Self::new(P::one(), P::one())
    }

    #[inline]
    fn infinity() -> Self {
        Self::new(P::infinity(), P::infinity())
    }

    #[inline]
    fn nan() -> Self {
        Self::new(P::nan(), P::nan())
    }

    #[inline]
    fn sqrt(self) -> Self {
        Self::new(
            <P as FloatCoord>::sqrt(self.x),
            <P as FloatCoord>::sqrt(self.y),
        )
    }

    #[inline]
    fn abs(self) -> Self {
        Self::new(
            <P as FloatCoord>::abs(self.x),
            <P as FloatCoord>::abs(self.y),
        )
    }

    #[inline]
    fn max_val(a: Self, b: Self) -> Self {
        Self::new(
            <P as FloatCoord>::max_val(a.x, b.x),
            <P as FloatCoord>::max_val(a.y, b.y),
        )
    }

    #[inline]
    fn min_val(a: Self, b: Self) -> Self {
        Self::new(
            <P as FloatCoord>::min_val(a.x, b.x),
            <P as FloatCoord>::min_val(a.y, b.y),
        )
    }

    #[inline]
    fn as_f64(self) -> f64 {
        // Return x component (longitude) as f64.
        <P as FloatCoord>::as_f64(self.x)
    }

    #[inline]
    fn acos(self) -> Self {
        Self::new(
            <P as FloatCoord>::acos(self.x),
            <P as FloatCoord>::acos(self.y),
        )
    }

    #[inline]
    fn asin(self) -> Self {
        Self::new(
            <P as FloatCoord>::asin(self.x),
            <P as FloatCoord>::asin(self.y),
        )
    }

    #[inline]
    fn sin(self) -> Self {
        Self::new(
            <P as FloatCoord>::sin(self.x),
            <P as FloatCoord>::sin(self.y),
        )
    }

    #[inline]
    fn cos(self) -> Self {
        Self::new(
            <P as FloatCoord>::cos(self.x),
            <P as FloatCoord>::cos(self.y),
        )
    }

    #[inline]
    fn tan(self) -> Self {
        Self::new(
            <P as FloatCoord>::tan(self.x),
            <P as FloatCoord>::tan(self.y),
        )
    }

    #[inline]
    fn atan2(self, other: Self) -> Self {
        Self::new(
            <P as FloatCoord>::atan2(self.x, other.x),
            <P as FloatCoord>::atan2(self.y, other.y),
        )
    }
}

// ── Arithmetic operators for GeoPoint<P: GeoPrecision> ────────────────────
// These are required by the FloatCoord trait bounds.

impl<P: GeoPrecision> Add for GeoPoint<P> {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl<P: GeoPrecision> Sub for GeoPoint<P> {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl<P: GeoPrecision> Mul for GeoPoint<P> {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self::new(self.x * other.x, self.y * other.y)
    }
}

impl<P: GeoPrecision> Div for GeoPoint<P> {
    type Output = Self;
    fn div(self, other: Self) -> Self {
        Self::new(self.x / other.x, self.y / other.y)
    }
}

impl<P: GeoPrecision> AddAssign for GeoPoint<P> {
    fn add_assign(&mut self, other: Self) {
        self.x += other.x;
        self.y += other.y;
    }
}

impl<P: GeoPrecision> DivAssign for GeoPoint<P> {
    fn div_assign(&mut self, other: Self) {
        self.x /= other.x;
        self.y /= other.y;
    }
}

impl<P: GeoPrecision> Neg for GeoPoint<P> {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

impl<P: GeoPrecision> Default for GeoPoint<P> {
    fn default() -> Self {
        Self::new(P::default(), P::default())
    }
}
