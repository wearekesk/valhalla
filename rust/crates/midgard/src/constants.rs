// Constants used throughout the routing engine.
// Migrated from valhalla/midgard/constants.h

/// Seconds per minute
pub const K_SEC_PER_MINUTE: f32 = 60.0;
/// Minutes per second
pub const K_MIN_PER_SEC: f32 = 1.0 / 60.0;
/// Seconds per hour
pub const K_SEC_PER_HOUR: f32 = 3600.0;
/// Hours per second
pub const K_HOUR_PER_SEC: f32 = 1.0 / 3600.0;
/// Seconds per millisecond
pub const K_SEC_PER_MILLISECOND: f64 = 0.001;
/// Milliseconds per second
pub const K_MILLISECOND_PER_SEC: f64 = 1000.0;
/// Seconds in a minute (u32)
pub const K_SECONDS_PER_MINUTE: u32 = 60;
/// Seconds in an hour (u32)
pub const K_SECONDS_PER_HOUR: u32 = 3600;
/// Seconds in a day (u32)
pub const K_SECONDS_PER_DAY: u32 = 86400;
/// Seconds in a week (u32)
pub const K_SECONDS_PER_WEEK: u32 = 604800;

/// Feet per mile
pub const K_FEET_PER_MILE: f32 = 5280.0;
/// Miles per foot
pub const K_MILE_PER_FOOT: f32 = 1.0 / K_FEET_PER_MILE;
/// Feet per meter
pub const K_FEET_PER_METER: f32 = 3.2808399;
/// Meters per kilometer
pub const K_METERS_PER_KM: f32 = 1000.0;
/// Kilometers per meter
pub const K_KM_PER_METER: f32 = 0.001;
/// Miles per kilometer
pub const K_MILE_PER_KM: f32 = 0.621371;
/// Miles per meter
pub const K_MILE_PER_METER: f32 = K_MILE_PER_KM / 1000.0;
/// Kilometers per mile
pub const K_KM_PER_MILE: f32 = 1.609344;
/// Radius of Earth in meters (authalic)
pub const K_RAD_EARTH_METERS: f32 = 6378160.187;
/// Radius of Earth in meters (double precision)
pub const K_RAD_EARTH_METERS_D: f64 = 6378160.187;
/// Meters per degree of latitude (approximate)
pub const K_METERS_PER_DEGREE_LAT: f64 = 110567.0;
/// Meters per degree of longitude at the equator (approximate)
pub const K_METERS_PER_DEGREE_LNG_AT_EQUATOR: f64 = K_METERS_PER_DEGREE_LAT;
/// Kilometers per decimeter
pub const K_KM_PER_DECIMETER: f64 = 0.0001;
/// Meters per decimeter
pub const K_METER_PER_DECIMETER: f64 = 0.1;
/// Decimeters per meter
pub const K_DECIMETER_PER_METER: f64 = 10.0;

/// MPH to meters per second
pub const K_MPH_TO_METERS_PER_SEC: f32 = 0.44704;
/// Decimeters per second to km/h
pub const K_DECIMETER_PER_SEC_TO_KPH: f64 = 0.36;
/// km/h to meters per second
pub const K_KPH_TO_METERS_PER_SEC: f64 = 1000.0 / 3600.0;
/// Meters per second to km/h
pub const K_METERS_PER_SEC_TO_KPH: f64 = 3600.0 / 1000.0;

/// Pi (f32)
pub const K_PI: f32 = 3.14159265;
/// Pi (f64)
pub const K_PI_D: f64 = 3.14159265358979323846264338327950288;
/// Pi / 2 (f32)
pub const K_PI_OVER_2: f32 = K_PI * 0.5;
/// Pi / 4 (f32)
pub const K_PI_OVER_4: f32 = K_PI * 0.25;
/// Degrees per radian (f32)
pub const K_DEG_PER_RAD: f32 = 180.0 / K_PI;
/// Degrees per radian (f64)
pub const K_DEG_PER_RAD_D: f64 = 180.0 / K_PI_D;
/// Radians per degree (f32)
pub const K_RAD_PER_DEG: f32 = K_PI / 180.0;
/// Radians per degree (f64)
pub const K_RAD_PER_DEG_D: f64 = K_PI_D / 180.0;
/// Small epsilon for floating-point comparison
pub const K_EPSILON: f32 = 0.000001;
/// Pi / 2 (f64)
pub const K_PI_OVER_2_D: f64 = K_PI_D * 0.5;
/// Pi (double, for compatibility)
pub const K_PI_DOUBLE: f64 = 3.14159265358979323846;

/// Short tons to metric
pub const K_TONS_SHORT_TO_METRIC: f32 = 0.907;

/// Invalid longitude/latitude sentinel value
pub const INVALID_LL: f64 = 0xBADBADBAD_u64 as f64;

/// Longitude latitude epsilon for approximate equality
pub const LL_EPSILON: f32 = 0.00002;

/// Polyline6 decode precision (1/encoding precision)
pub const DECODE_PRECISION: f64 = 1e-6;
/// Polyline6 encode precision multiplier
pub const ENCODE_PRECISION: i32 = 1_000_000;
/// Polyline6 digits precision
pub const DIGITS_PRECISION: usize = 6;

/// Maximum sampling interval for edge elevation encoding (meters)
pub const K_MAX_EDGE_ELEVATION_SAMPLING: u32 = 32;
/// NO_DATA elevation value
pub const ELEVATION_NO_DATA_VALUE: i32 = -32768;
/// Elevation precision (0.25 degrees for grid lookup)
pub const K_ELEVATION_PRECISION: f64 = 0.25;
/// Inverse elevation precision
pub const K_INV_ELEVATION_PRECISION: f64 = 4.0;

/// Optimal generalization tolerance factor
pub const K_OPTIMAL_GENERALIZATION: f32 = 0.001;
/// NODATA value for gridded data
pub const NODATA_VALUE: f32 = -9999.0;

/// Scale factor for meters per degree of longitude at a given latitude.
/// Equivalent to cos(lat * kRadPerDeg) used in DistanceApproximator.
#[inline]
pub fn lng_scale_per_lat(lat: f64) -> f64 {
    (lat * K_RAD_PER_DEG_D).cos()
}

/// Meters per degree of longitude at a given latitude.
#[inline]
pub fn meters_per_lng_degree(lat: f64) -> f64 {
    lng_scale_per_lat(lat) * K_METERS_PER_DEGREE_LAT
}

/// Inverse of the earth radius in radians per meter.
pub const K_RAD_PER_METER: f64 = 1.0 / 6378160.187;
