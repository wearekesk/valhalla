//! Port of `valhalla/baldr/boundingcircle.h` (4 bytes) and the read side of
//! `src/baldr/boundingcircle.cc`.

use crate::bitfield;
use midgard::PointLL;

pub const K_COORDINATE_BITS: u32 = 13;
pub const K_RADII_BITS: u32 = 32 - K_COORDINATE_BITS * 2;
pub const K_RADII_COUNT: usize = 1 << K_RADII_BITS;
pub const K_MAX_OFFSET_VALUE: u32 = (1 << K_COORDINATE_BITS) - 1;
pub const K_MAX_CIRCLE_RADIUS: f64 = 2500.0;
#[allow(clippy::approx_constant)]
pub const K_MAX_CIRCLE_BBOX: f64 = 2.0 * 1.414_213_56 * K_MAX_CIRCLE_RADIUS + 1.0;

/// `midgard::kMetersPerDegreeLat`.
const K_METERS_PER_DEGREE_LAT: f64 = 110_567.0;

pub const K_BOUNDING_CIRCLE_RADII: [f64; K_RADII_COUNT] = [
    1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 13., 15., 17., 18., 20., 23., 25., 27., 30., 35., 40.,
    43., 45., 50., 55., 60., 65., 70., 75., 80., 85., 90., 95., 100., 110., 120., 130., 140., 150.,
    160., 170., 180., 190., 200., 210., 220., 230., 240., 250., 275., 300., 325., 350., 375., 400.,
    500., 550., 600., 700., 800., 1000., 1500., 2000., 2500.,
];

const _: () = assert!(K_BOUNDING_CIRCLE_RADII[K_RADII_COUNT - 1] == K_MAX_CIRCLE_RADIUS);

pub const K_MAX_OFFSET_METERS: f64 =
    0.05 * K_METERS_PER_DEGREE_LAT / 2.0 + K_BOUNDING_CIRCLE_RADII[K_RADII_COUNT - 1];
pub const K_OFFSET_INCREMENT: f64 = K_MAX_OFFSET_METERS / (1u32 << (K_COORDINATE_BITS - 1)) as f64;

/// A circle around an edge, stored as a discretized offset from its bin center and a radius
/// index.
#[derive(Clone, Copy, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct DiscretizedBoundingCircle {
    w0: u32,
}

const _: () = assert!(std::mem::size_of::<DiscretizedBoundingCircle>() == 4);

bitfield! { DiscretizedBoundingCircle {
    w0: u32 {
        pub y_offset -> u32, set_y_offset: 13,
        pub x_offset -> u32, set_x_offset: 13,
        pub radius_index -> u32, set_radius_index: 6,
    }
}}

impl Default for DiscretizedBoundingCircle {
    /// The invalid circle: both offsets at their maximum, radius index 0.
    fn default() -> Self {
        Self::from_parts(K_MAX_OFFSET_VALUE, K_MAX_OFFSET_VALUE, 0)
    }
}

impl std::fmt::Display for DiscretizedBoundingCircle {
    /// `std::to_string(circle)`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "x={}|y={}|r={}",
            self.x_offset(),
            self.y_offset(),
            self.radius_index()
        )
    }
}

impl std::fmt::Debug for DiscretizedBoundingCircle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DiscretizedBoundingCircle({self})")
    }
}

impl DiscretizedBoundingCircle {
    /// The write-side constructor from `boundingcircle.cc`: discretizes `circle_center` relative
    /// to `bin_center` and grows the radius by the precision lost.
    #[must_use]
    pub fn new(
        bin_center_approx: &midgard::DistanceApproximator<f64>,
        bin_center: PointLL,
        circle_center: PointLL,
        mut radius: f64,
    ) -> Self {
        let lat_m = midgard::constants::K_METERS_PER_DEGREE_LAT;
        let off_lng = circle_center.lng() - bin_center.lng();
        let off_lat = circle_center.lat() - bin_center.lat();
        let x_meters = off_lng * bin_center_approx.get_lng_scale() * lat_m;
        let y_meters = off_lat * lat_m;
        if x_meters.abs() >= K_MAX_OFFSET_METERS - 0.5
            || y_meters.abs() >= K_MAX_OFFSET_METERS - 0.5
        {
            return Self::default();
        }
        let x_inc = ((x_meters + K_MAX_OFFSET_METERS) / K_OFFSET_INCREMENT + 0.5) as u32;
        let y_inc = ((y_meters + K_MAX_OFFSET_METERS) / K_OFFSET_INCREMENT + 0.5) as u32;
        let dy = (f64::from(y_inc) / f64::from(K_MAX_OFFSET_VALUE)) * K_MAX_OFFSET_METERS * 2.0
            - K_MAX_OFFSET_METERS;
        let dx = (f64::from(x_inc) / f64::from(K_MAX_OFFSET_VALUE)) * K_MAX_OFFSET_METERS * 2.0
            - K_MAX_OFFSET_METERS;
        let discretized_center = PointLL::new(
            (dx / (bin_center_approx.get_lng_scale() * lat_m)) + bin_center.lng(),
            dy / lat_m + bin_center.lat(),
        );
        radius += circle_center.distance(&discretized_center);
        match K_BOUNDING_CIRCLE_RADII.iter().position(|&r| radius <= r) {
            Some(index) => Self::from_parts(y_inc, x_inc, index as u32),
            None => Self::default(),
        }
    }

    #[must_use]
    pub fn from_parts(y_offset: u32, x_offset: u32, radius_index: u32) -> Self {
        let mut c = Self { w0: 0 };
        c.set_y_offset(y_offset);
        c.set_x_offset(x_offset);
        c.set_radius_index(radius_index);
        c
    }

    #[must_use]
    pub fn is_valid(&self) -> bool {
        !(self.x_offset() == K_MAX_OFFSET_VALUE
            && self.y_offset() == K_MAX_OFFSET_VALUE
            && self.radius_index() == 0)
    }

    /// `get`: the circle center and radius in meters. `meters_per_lng_degree` is
    /// `DistanceApproximator::GetMetersPerLngDegree()` at the bin center.
    #[must_use]
    pub fn get(&self, meters_per_lng_degree: f64, bin_center: PointLL) -> (PointLL, f64) {
        let y = (f64::from(self.y_offset()) / f64::from(K_MAX_OFFSET_VALUE))
            * K_MAX_OFFSET_METERS
            * 2.0
            - K_MAX_OFFSET_METERS;
        let x = (f64::from(self.x_offset()) / f64::from(K_MAX_OFFSET_VALUE))
            * K_MAX_OFFSET_METERS
            * 2.0
            - K_MAX_OFFSET_METERS;
        let center = PointLL::new(
            (x / meters_per_lng_degree) + bin_center.lng(),
            y / K_METERS_PER_DEGREE_LAT + bin_center.lat(),
        );
        (
            center,
            K_BOUNDING_CIRCLE_RADII[self.radius_index() as usize],
        )
    }
}
