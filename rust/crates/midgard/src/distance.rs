// Distance approximation for A* heuristics. Migrated from valhalla/midgard/distanceapproximator.h.
//
/// Approximates distance squared in lat/lng space using planar projection
/// at a reference latitude. More efficient than great-circle but only accurate
/// for nearby points (within several hundred meters).
use crate::constants::{K_METERS_PER_DEGREE_LAT, K_RAD_PER_DEG_D};
use crate::geometry::pointll::{GeoPoint, GeoPrecision};

/// Distance approximation using planar projection at a reference latitude.
///
/// Ported from `DistanceApproximator<PointT>`. Computes approximate distance
/// squared in meters using the Pythagorean theorem with meters-per-degree
/// scaling at the test point's latitude.
///
/// This is the hot path for A* heuristics — distance comparisons relative
/// to a single location with precomputed scaling.
#[derive(Clone, Copy, Debug)]
pub struct DistanceApproximator<P> {
    center_lat: P,
    center_lng: P,
    lng_scale: P,
    meters_per_lng_degree: P,
}

impl<P: DistancePrecision + GeoPrecision> DistanceApproximator<P> {
    /// Create with a reference point.
    ///
    /// Precalculates the meters-per-degree-of-longitude at the reference latitude.
    pub fn new(point: &GeoPoint<P>) -> Self {
        let center_lat = point.lat();
        let center_lng = point.lng();
        let lng_scale = Self::lng_scale_per_lat(center_lat);
        let meters_per_lng_degree = lng_scale * P::from_meters_per_degree_lat();

        Self {
            center_lat,
            center_lng,
            lng_scale,
            meters_per_lng_degree,
        }
    }

    /// Set a new reference point.
    pub fn set_test_point(&mut self, point: &GeoPoint<P>) {
        self.center_lat = point.lat();
        self.center_lng = point.lng();
        self.lng_scale = Self::lng_scale_per_lat(self.center_lat);
        self.meters_per_lng_degree = self.lng_scale * P::from_meters_per_degree_lat();
    }

    /// Get the longitude scale at the reference latitude.
    pub fn get_lng_scale(&self) -> P {
        self.lng_scale
    }

    /// Get meters per degree of longitude at the reference latitude.
    pub fn get_meters_per_lng_degree(&self) -> P {
        self.meters_per_lng_degree
    }

    /// Distance squared from this point to another, in meters.
    ///
    /// Uses planar projection at the reference latitude.
    pub fn distance_squared(&self, other: &GeoPoint<P>) -> P {
        let dlat = other.lat() - self.center_lat;
        let dlng = other.lng() - self.center_lng;
        dlat * P::from_meters_per_degree_lat() * (dlat * P::from_meters_per_degree_lat())
            + dlng * self.meters_per_lng_degree * (dlng * self.meters_per_lng_degree)
    }

    /// Static distance squared between two points using mid-latitude.
    pub fn distance_squared_static(ll1: &GeoPoint<P>, ll2: &GeoPoint<P>) -> P {
        let latm = (ll1.lat() - ll2.lat()) * P::from_meters_per_degree_lat();
        let mid_lat =
            (ll1.lat() + ll2.lat()) * <P as DistancePrecision>::from_f32(0.5).unwrap_or_default();
        let lngm = (ll1.lng() - ll2.lng()) * Self::meters_per_lng_degree(mid_lat);
        latm * latm + lngm * lngm
    }

    /// Meters per degree of longitude at a given latitude.
    pub fn meters_per_lng_degree(lat: P) -> P {
        Self::lng_scale_per_lat(lat) * P::from_meters_per_degree_lat()
    }

    /// Longitude scale factor at a given latitude (cos(lat) in radians).
    pub fn lng_scale_per_lat(lat: P) -> P {
        let lat_rad = lat * P::from_rad_per_deg();
        <P as DistancePrecision>::cos(lat_rad)
    }

    /// Squared value helper.
    fn sqr(v: P) -> P {
        v * v
    }
}

/// Trait for coordinate types used in distance calculations.
pub trait DistancePrecision: Copy + Default {
    fn from_f32(val: f32) -> Option<Self>;
    fn from_meters_per_degree_lat() -> Self;
    fn from_rad_per_deg() -> Self;
    fn cos(self) -> Self;
    fn sqrt(self) -> Self;
}

impl DistancePrecision for f64 {
    fn from_f32(val: f32) -> Option<Self> {
        Some(val as f64)
    }
    fn from_meters_per_degree_lat() -> Self {
        crate::constants::K_METERS_PER_DEGREE_LAT
    }
    fn from_rad_per_deg() -> Self {
        crate::constants::K_RAD_PER_DEG_D
    }
    fn cos(self) -> Self {
        f64::cos(self)
    }
    fn sqrt(self) -> Self {
        f64::sqrt(self)
    }
}

impl DistancePrecision for f32 {
    fn from_f32(val: f32) -> Option<Self> {
        Some(val)
    }
    fn from_meters_per_degree_lat() -> Self {
        crate::constants::K_METERS_PER_DEGREE_LAT as f32
    }
    fn from_rad_per_deg() -> Self {
        crate::constants::K_RAD_PER_DEG as f32
    }
    fn cos(self) -> Self {
        f32::cos(self)
    }
    fn sqrt(self) -> Self {
        f32::sqrt(self)
    }
}
