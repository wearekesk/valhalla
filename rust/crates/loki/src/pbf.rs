//! protobuf-C++-style accessors for the proto3 `oneof has_*` fields loki reads and writes:
//! `x()` returns the value or the proto default, `set_x(v)` sets it and `has_x_case()` tells
//! whether it was set.

use proto::{LatLng, Location, Options, SearchFilter, lat_lng, location, options, search_filter};

use midgard::PointLL;

macro_rules! oneof_accessors {
    ($trait:ident for $ty:ty { $( $field:ident : $variant:path => $get:ident, $set:ident, $has:ident : $t:ty = $default:expr ; )* }) => {
        pub trait $trait {
            $(
                fn $get(&self) -> $t;
                fn $set(&mut self, v: $t);
                fn $has(&self) -> bool;
            )*
        }
        impl $trait for $ty {
            $(
                #[inline]
                fn $get(&self) -> $t {
                    match &self.$field {
                        Some($variant(v)) => v.clone(),
                        #[allow(unreachable_patterns)]
                        _ => $default,
                    }
                }
                #[inline]
                fn $set(&mut self, v: $t) {
                    self.$field = Some($variant(v));
                }
                #[inline]
                fn $has(&self) -> bool {
                    self.$field.is_some()
                }
            )*
        }
    };
}

oneof_accessors!(LatLngExt for LatLng {
    has_lat: lat_lng::HasLat::Lat => lat, set_lat, has_lat_case: f64 = 0.0;
    has_lng: lat_lng::HasLng::Lng => lng, set_lng, has_lng_case: f64 = 0.0;
});

oneof_accessors!(LocationExt for Location {
    has_heading: location::HasHeading::Heading => heading, set_heading, has_heading_case: u32 = 0;
    has_heading_tolerance: location::HasHeadingTolerance::HeadingTolerance => heading_tolerance, set_heading_tolerance, has_heading_tolerance_case: u32 = 0;
    has_node_snap_tolerance: location::HasNodeSnapTolerance::NodeSnapTolerance => node_snap_tolerance, set_node_snap_tolerance, has_node_snap_tolerance_case: u32 = 0;
    has_minimum_reachability: location::HasMinimumReachability::MinimumReachability => minimum_reachability, set_minimum_reachability, has_minimum_reachability_case: u32 = 0;
    has_radius: location::HasRadius::Radius => radius, set_radius, has_radius_case: u32 = 0;
    has_accuracy: location::HasAccuracy::Accuracy => accuracy, set_accuracy, has_accuracy_case: u32 = 0;
    has_time: location::HasTime::Time => time, set_time, has_time_case: f64 = 0.0;
    has_search_cutoff: location::HasSearchCutoff::SearchCutoff => search_cutoff, set_search_cutoff, has_search_cutoff_case: u32 = 0;
    has_street_side_tolerance: location::HasStreetSideTolerance::StreetSideTolerance => street_side_tolerance, set_street_side_tolerance, has_street_side_tolerance_case: u32 = 0;
    has_street_side_max_distance: location::HasStreetSideMaxDistance::StreetSideMaxDistance => street_side_max_distance, set_street_side_max_distance, has_street_side_max_distance_case: u32 = 0;
    has_preferred_layer: location::HasPreferredLayer::PreferredLayer => preferred_layer, set_preferred_layer, has_preferred_layer_case: i32 = 0;
    has_street_side_cutoff: location::HasStreetSideCutoff::StreetSideCutoff => street_side_cutoff, set_street_side_cutoff, has_street_side_cutoff_case: i32 = 0;
    has_minimum_inbound_reachability: location::HasMinimumInboundReachability::MinimumInboundReachability => minimum_inbound_reachability, set_minimum_inbound_reachability, has_minimum_inbound_reachability_case: u32 = 0;
    has_minimum_outbound_reachability: location::HasMinimumOutboundReachability::MinimumOutboundReachability => minimum_outbound_reachability, set_minimum_outbound_reachability, has_minimum_outbound_reachability_case: u32 = 0;
});

oneof_accessors!(SearchFilterExt for SearchFilter {
    has_min_road_class: search_filter::HasMinRoadClass::MinRoadClass => min_road_class, set_min_road_class, has_min_road_class_case: i32 = 0;
    has_max_road_class: search_filter::HasMaxRoadClass::MaxRoadClass => max_road_class, set_max_road_class, has_max_road_class_case: i32 = 0;
    has_exclude_closures: search_filter::HasExcludeClosures::ExcludeClosures => exclude_closures, set_exclude_closures, has_exclude_closures_case: bool = false;
    has_level: search_filter::HasLevel::Level => level, set_level, has_level_case: f32 = 0.0;
    has_exclude_steps: search_filter::HasExcludeSteps::ExcludeSteps => exclude_steps, set_exclude_steps, has_exclude_steps_case: bool = false;
});

oneof_accessors!(OptionsExt for Options {
    has_verbose: options::HasVerbose::Verbose => verbose, set_verbose, has_verbose_case: bool = false;
    has_resample_distance: options::HasResampleDistance::ResampleDistance => resample_distance, set_resample_distance, has_resample_distance_case: f64 = 0.0;
    has_generalize: options::HasGeneralize::Generalize => generalize, set_generalize, has_generalize_case: f32 = 0.0;
    has_gps_accuracy: options::HasGpsAccuracy::GpsAccuracy => gps_accuracy, set_gps_accuracy, has_gps_accuracy_case: f32 = 0.0;
    has_search_radius: options::HasSearchRadius::SearchRadius => search_radius, set_search_radius, has_search_radius_case: f32 = 0.0;
    has_turn_penalty_factor: options::HasTurnPenaltyFactor::TurnPenaltyFactor => turn_penalty_factor, set_turn_penalty_factor, has_turn_penalty_factor_case: f32 = 0.0;
    has_breakage_distance: options::HasBreakageDistance::BreakageDistance => breakage_distance, set_breakage_distance, has_breakage_distance_case: f32 = 0.0;
    has_shape_format: options::HasShapeFormat::ShapeFormat => shape_format, set_shape_format, has_shape_format_case: i32 = 0;
    has_alternates: options::HasAlternates::Alternates => alternates, set_alternates, has_alternates_case: u32 = 0;
    has_encoded_polyline: options::HasEncodedPolyline::EncodedPolyline => encoded_polyline, set_encoded_polyline, has_encoded_polyline_case: String = String::new();
    has_expansion_action: options::HasExpansionAction::ExpansionAction => expansion_action, set_expansion_action, has_expansion_action_case: i32 = 0;
    has_matrix_locations: options::HasMatrixLocations::MatrixLocations => matrix_locations, set_matrix_locations, has_matrix_locations_case: u32 = 0;
    has_denoise: options::HasDenoise::Denoise => denoise, set_denoise, has_denoise_case: f32 = 0.0;
});

/// `PointLL::new()` of a location, the default instance when unset.
pub fn loc_ll(location: &Location) -> LatLng {
    location.ll.unwrap_or_default()
}

/// `PointLL(latlng.lng(), latlng.lat())`.
pub fn point_ll(latlng: &LatLng) -> PointLL {
    PointLL::new(latlng.lng(), latlng.lat())
}

/// `to_ll(location)` of `proto_conversions.h`.
pub fn to_ll(location: &Location) -> PointLL {
    point_ll(&loc_ll(location))
}

/// A `LatLng` with both coordinates set.
pub fn latlng(p: &PointLL) -> LatLng {
    let mut l = LatLng::default();
    l.set_lng(p.lng());
    l.set_lat(p.lat());
    l
}

/// `location.search_filter()`, the default instance when unset.
pub fn search_filter(location: &Location) -> SearchFilter {
    location.search_filter.unwrap_or_default()
}
