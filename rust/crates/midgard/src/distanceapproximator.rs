//! Port of `valhalla/midgard/distanceapproximator.h`.

use crate::constants::{K_METERS_PER_DEGREE_LAT, K_RAD_PER_DEG};
use crate::pointll::GeoPoint;
use crate::precision::Precision;

/// Fast approximate squared distances (meters²) from a fixed test point, using a
/// flat-earth longitude scale taken at the test point's latitude.
#[derive(Debug, Clone, Copy)]
pub struct DistanceApproximator<T: Precision = f64> {
    centerlat: T,
    centerlng: T,
    m_lng_scale: T,
    m_per_lng_degree: T,
}

impl<T: Precision> DistanceApproximator<T> {
    pub fn new(ll: &GeoPoint<T>) -> Self {
        let centerlat = ll.lat();
        let m_lng_scale = Self::lng_scale_per_lat(centerlat);
        Self {
            centerlat,
            centerlng: ll.lng(),
            m_lng_scale,
            m_per_lng_degree: T::from_f64(m_lng_scale.to_f64() * K_METERS_PER_DEGREE_LAT),
        }
    }

    pub fn set_test_point(&mut self, ll: &GeoPoint<T>) {
        *self = Self::new(ll);
    }

    pub fn get_lng_scale(&self) -> T {
        self.m_lng_scale
    }

    pub fn get_meters_per_lng_degree(&self) -> T {
        self.m_per_lng_degree
    }

    /// Approximate squared distance in meters from the test point to `ll`.
    #[inline]
    pub fn distance_squared(&self, ll: &GeoPoint<T>) -> T {
        Self::sqr(T::from_f64(
            (ll.lat() - self.centerlat).to_f64() * K_METERS_PER_DEGREE_LAT,
        )) + Self::sqr((ll.lng() - self.centerlng) * self.m_per_lng_degree)
    }

    /// Static `DistanceSquared(ll1, ll2)`: scale taken at the mean latitude.
    pub fn distance_squared_between(ll1: &GeoPoint<T>, ll2: &GeoPoint<T>) -> T {
        let latm = (ll1.lat() - ll2.lat()).to_f64() * K_METERS_PER_DEGREE_LAT;
        let mid_lat = T::from_f64((ll1.lat() + ll2.lat()).to_f64() * 0.5);
        let lngm = (ll1.lng() - ll2.lng()) * Self::meters_per_lng_degree(mid_lat);
        T::from_f64(latm * latm + (lngm * lngm).to_f64())
    }

    pub fn meters_per_lng_degree(lat: T) -> T {
        T::from_f64(Self::lng_scale_per_lat(lat).to_f64() * K_METERS_PER_DEGREE_LAT)
    }

    /// `cosf(lat * kRadPerDeg)`.
    #[inline]
    pub fn lng_scale_per_lat(lat: T) -> T {
        T::from_f32((lat * T::from_f32(K_RAD_PER_DEG)).to_f32().cos())
    }

    #[inline]
    fn sqr(v: T) -> T {
        v * v
    }
}
