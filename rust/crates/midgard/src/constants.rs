//! Port of `valhalla/midgard/constants.h`.

// Time constants
pub const K_SEC_PER_MINUTE: f32 = 60.0;
pub const K_MIN_PER_SEC: f32 = 1.0 / 60.0;
pub const K_SEC_PER_HOUR: f32 = 3600.0;
pub const K_HOUR_PER_SEC: f32 = 1.0 / 3600.0;
pub const K_SEC_PER_MILLISECOND: f64 = 0.001;
pub const K_MILLISECOND_PER_SEC: f64 = 1000.0;
pub const K_SECONDS_PER_MINUTE: u32 = 60;
pub const K_SECONDS_PER_HOUR: u32 = 3600;
pub const K_SECONDS_PER_DAY: u32 = 86400;
pub const K_SECONDS_PER_WEEK: u32 = 604_800;

// Distance constants
pub const K_FEET_PER_MILE: f32 = 5280.0;
pub const K_MILE_PER_FOOT: f32 = 1.0 / K_FEET_PER_MILE;
pub const K_FEET_PER_METER: f32 = 3.280_839_9;
pub const K_METERS_PER_KM: f32 = 1000.0;
pub const K_KM_PER_METER: f32 = 0.001;
pub const K_MILE_PER_KM: f32 = 0.621_371;
pub const K_MILE_PER_METER: f32 = K_MILE_PER_KM / 1000.0;
pub const K_KM_PER_MILE: f32 = 1.609_344;
pub const K_RAD_EARTH_METERS: f32 = 6_378_160.187;
pub const K_RAD_EARTH_METERS_D: f64 = 6_378_160.187;
// C++ declares this double but initialises it from a float literal
pub const K_METERS_PER_DEGREE_LAT: f64 = 110_567.0_f32 as f64;
pub const K_KM_PER_DECIMETER: f64 = 0.0001;
pub const K_METER_PER_DECIMETER: f64 = 0.1;
pub const K_DECIMETER_PER_METER: f64 = 10.0;

// Speed conversion constants
pub const K_MPH_TO_METERS_PER_SEC: f32 = 0.44704;
pub const K_DECIMETER_PER_SEC_TO_KPH: f64 = 0.36;
pub const K_KPH_TO_METERS_PER_SEC: f64 = 1000. / 3600.;
pub const K_METERS_PER_SEC_TO_KPH: f64 = 3600. / 1000.;

// Angular measures
pub const K_PI: f32 = 3.141_592_65;
pub const K_PI_D: f64 = 3.141_592_653_589_793_238_462_643_383_279_502_88;
pub const K_PI_OVER_2: f32 = K_PI * 0.5;
pub const K_PI_OVER_4: f32 = K_PI * 0.25;
pub const K_DEG_PER_RAD: f32 = 180.0 / K_PI;
pub const K_DEG_PER_RAD_D: f64 = 180.0 / K_PI_D;
pub const K_RAD_PER_DEG: f32 = K_PI / 180.0;
pub const K_RAD_PER_DEG_D: f64 = K_PI_D / 180.0;
pub const K_EPSILON: f32 = 0.000_001;
pub const K_PI_OVER_2_D: f64 = K_PI_D * 0.5;
pub const K_PI_DOUBLE: f64 = 3.141_592_653_589_793_238_46;

// Weight measures
pub const K_TONS_SHORT_TO_METRIC: f32 = 0.907;
