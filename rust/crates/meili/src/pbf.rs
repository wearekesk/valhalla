//! protobuf-C++-style accessors for the parts of `Location`/`PathEdge`/`Options` meili uses.

use midgard::PointLL;
use proto::{LatLng, Location, Options, PathEdge, lat_lng, location, options};

pub use proto::location::Type as LocationType;

/// A `LatLng` with both coordinates set.
pub fn latlng(lng: f64, lat: f64) -> LatLng {
    LatLng {
        has_lat: Some(lat_lng::HasLat::Lat(lat)),
        has_lng: Some(lat_lng::HasLng::Lng(lng)),
    }
}

/// `ll.lat()` (0 when unset).
pub fn lat(ll: Option<&LatLng>) -> f64 {
    match ll.and_then(|l| l.has_lat.as_ref()) {
        Some(lat_lng::HasLat::Lat(v)) => *v,
        None => 0.0,
    }
}

/// `ll.lng()` (0 when unset).
pub fn lng(ll: Option<&LatLng>) -> f64 {
    match ll.and_then(|l| l.has_lng.as_ref()) {
        Some(lat_lng::HasLng::Lng(v)) => *v,
        None => 0.0,
    }
}

/// `{edge.ll().lng(), edge.ll().lat()}`
pub fn edge_ll(edge: &PathEdge) -> PointLL {
    PointLL::new(lng(edge.ll.as_ref()), lat(edge.ll.as_ref()))
}

/// `candidate.correlation().edges()`, empty when there is no correlation.
pub fn edges(location: &Location) -> &[PathEdge] {
    location
        .correlation
        .as_ref()
        .map_or(&[], |c| c.edges.as_slice())
}

/// `location.type()`
pub fn location_type(location: &Location) -> LocationType {
    LocationType::try_from(location.r#type).unwrap_or(LocationType::KBreak)
}

/// `location.time()` (0 when unset).
pub fn location_time(location: &Location) -> f64 {
    match location.has_time {
        Some(location::HasTime::Time(t)) => t,
        None => 0.0,
    }
}

macro_rules! oneof_f32 {
    ($( $field:ident : $variant:path => $get:ident ; )*) => {
        $(
            /// The `oneof` value, `None` when unset (`has_*_case()` is false).
            pub fn $get(options: &Options) -> Option<f32> {
                match options.$field {
                    Some($variant(v)) => Some(v),
                    None => None,
                }
            }
        )*
    };
}

oneof_f32! {
    has_search_radius: options::HasSearchRadius::SearchRadius => search_radius;
    has_turn_penalty_factor: options::HasTurnPenaltyFactor::TurnPenaltyFactor => turn_penalty_factor;
    has_gps_accuracy: options::HasGpsAccuracy::GpsAccuracy => gps_accuracy;
    has_breakage_distance: options::HasBreakageDistance::BreakageDistance => breakage_distance;
    has_interpolation_distance: options::HasInterpolationDistance::InterpolationDistance => interpolation_distance;
}
