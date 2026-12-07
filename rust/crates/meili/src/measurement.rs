//! `valhalla/meili/measurement.h`.

use midgard::PointLL;

use crate::error::{Error, Result};
use crate::pbf::LocationType;

/// `Measurement`: one GPS point of a trace.
#[derive(Debug, Clone, PartialEq)]
pub struct Measurement {
    lnglat: PointLL,
    gps_accuracy: f32,
    search_radius: f32,
    epoch_time: f64,
    stop_type: LocationType,
}

impl Measurement {
    /// `Measurement(lnglat, gps_accuracy, search_radius, epoch_time, stop_type)`.
    ///
    /// # Errors
    /// A negative accuracy or radius (`std::invalid_argument`).
    pub fn new(
        lnglat: PointLL,
        gps_accuracy: f32,
        search_radius: f32,
        epoch_time: f64,
        stop_type: LocationType,
    ) -> Result<Self> {
        if gps_accuracy < 0.0 {
            return Err(Error::InvalidArgument(
                "non-negative gps_accuracy required".into(),
            ));
        }
        if search_radius < 0.0 {
            return Err(Error::InvalidArgument(
                "non-negative search_radius required".into(),
            ));
        }
        Ok(Self {
            lnglat,
            gps_accuracy,
            search_radius,
            epoch_time,
            stop_type,
        })
    }

    /// The C++ defaults: no time (`-1`) and a via stop.
    pub fn with_defaults(lnglat: PointLL, gps_accuracy: f32, search_radius: f32) -> Result<Self> {
        Self::new(
            lnglat,
            gps_accuracy,
            search_radius,
            f64::from(-1.0f32),
            LocationType::KVia,
        )
    }

    pub fn lnglat(&self) -> &PointLL {
        &self.lnglat
    }

    pub fn search_radius(&self) -> f32 {
        self.search_radius
    }

    pub fn sq_search_radius(&self) -> f32 {
        self.search_radius * self.search_radius
    }

    pub fn sq_gps_accuracy(&self) -> f32 {
        self.gps_accuracy * self.gps_accuracy
    }

    pub fn gps_accuracy(&self) -> f32 {
        self.gps_accuracy
    }

    pub fn epoch_time(&self) -> f64 {
        self.epoch_time
    }

    pub fn is_break_point(&self) -> bool {
        self.stop_type == LocationType::KBreak || self.stop_type == LocationType::KBreakThrough
    }

    pub fn stop_type(&self) -> LocationType {
        self.stop_type
    }

    pub fn distance(&self, other: &Measurement) -> f32 {
        self.lnglat.distance(&other.lnglat) as f32
    }

    pub fn distance_squared(&self, other: &Measurement) -> f32 {
        self.lnglat.distance_squared(&other.lnglat) as f32
    }
}
