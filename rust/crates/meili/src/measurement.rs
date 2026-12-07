// Valhalla meili — GPS measurement representation.
//
// Ported from `valhalla/meili/measurement.h`.
//
// Represents a GPS point with accuracy, timestamp, and stop type. Used as input to the HMM map
// matching algorithm.

use midgard::PointLL;
use proto::Location;

/// Sentinel for "no time" (invalid epoch time).
const K_INVALID_TIME: f64 = -1.0;

/// GPS measurement for HMM map matching.
///
/// Wraps a GPS coordinate with additional metadata: accuracy, search radius, timestamp, and
/// stop type (break/via/etc.).
#[derive(Clone, Debug)]
pub struct Measurement {
    /// GPS coordinate (longitude, latitude).
    lnglat: PointLL,
    /// GPS accuracy in meters.
    gps_accuracy: f32,
    /// Search radius in meters for candidate edge search.
    search_radius: f32,
    /// Epoch time (seconds since Unix epoch), -1.0 if unavailable.
    epoch_time: f64,
    /// Type of stop point (break, via, etc.).
    stop_type: Location_Type,
}

/// Stop type, matching `proto::Location::Type`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Location_Type {
    #[default]
    /// Break point - route starts/ends or has a significant stop.
    KBreak = 0,
    /// Through point - pass through without stopping.
    KThrough = 1,
    /// Via point - waypoint along the route.
    KVia = 2,
    /// Break-through - significant point but continue through.
    KBreakThrough = 3,
}

impl Location_Type {
    /// Convert from proto enum.
    pub fn from_proto(value: i32) -> Self {
        match value {
            0 => Self::KBreak,
            1 => Self::KThrough,
            2 => Self::KVia,
            3 => Self::KBreakThrough,
            _ => Self::KVia,
        }
    }
}

impl Measurement {
    /// Create a new measurement from a coordinate and accuracy.
    pub fn new(lnglat: PointLL, gps_accuracy: f32, search_radius: f32) -> Self {
        if gps_accuracy < 0.0 {
            panic!("non-negative gps_accuracy required");
        }
        if search_radius < 0.0 {
            panic!("non-negative search_radius required");
        }
        Self {
            lnglat,
            gps_accuracy,
            search_radius,
            epoch_time: K_INVALID_TIME,
            stop_type: Location_Type::KVia,
        }
    }

    /// Create from a proto Location.
    pub fn from_location(loc: &proto::Location) -> Self {
        let lat = loc.lat.unwrap_or_default();
        let lng = loc.lng.unwrap_or_default();
        let accuracy = loc.accuracy.unwrap_or(5) as f32; // default 5 meters
        let search_radius = accuracy * 10.0; // default: 10x accuracy as search radius

        Self {
            lnglat: PointLL::from_lng_lat(lng, lat),
            gps_accuracy: accuracy,
            search_radius,
            epoch_time: if loc.has_time() {
                loc.time
            } else {
                K_INVALID_TIME
            },
            stop_type: Location_Type::from_proto(loc.r#type),
        }
    }

    /// Longitude, latitude of the measurement.
    #[inline]
    pub fn lnglat(&self) -> &PointLL {
        &self.lnglat
    }

    /// GPS accuracy in meters.
    #[inline]
    pub fn gps_accuracy(&self) -> f32 {
        self.gps_accuracy
    }

    /// Search radius in meters for candidate edge search.
    #[inline]
    pub fn search_radius(&self) -> f32 {
        self.search_radius
    }

    /// Squared search radius (avoids sqrt in distance comparisons).
    #[inline]
    pub fn sq_search_radius(&self) -> f32 {
        self.search_radius * self.search_radius
    }

    /// Squared GPS accuracy (avoids sqrt in distance comparisons).
    #[inline]
    pub fn sq_gps_accuracy(&self) -> f32 {
        self.gps_accuracy * self.gps_accuracy
    }

    /// Epoch time in seconds, -1.0 if unavailable.
    #[inline]
    pub fn epoch_time(&self) -> f64 {
        self.epoch_time
    }

    /// Stop type.
    #[inline]
    pub fn stop_type(&self) -> Location_Type {
        self.stop_type
    }

    /// Whether this is a break or break-through point.
    #[inline]
    pub fn is_break_point(&self) -> bool {
        matches!(
            self.stop_type,
            Location_Type::KBreak | Location_Type::KBreakThrough
        )
    }

    /// Distance to another measurement.
    pub fn distance(&self, other: &Self) -> f32 {
        self.lnglat.distance(&other.lnglat)
    }

    /// Squared distance to another measurement.
    pub fn distance_squared(&self, other: &Self) -> f32 {
        self.lnglat.distance_squared(&other.lnglat)
    }
}
