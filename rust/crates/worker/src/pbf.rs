//! protobuf-C++-style accessors for the proto3 `oneof has_*` fields request parsing reads and
//! writes: `x()` returns the value or the proto default, `set_x(v)` sets it, `has_x_case()`
//! tells whether it was set and `clear_x()` unsets it.

use proto::{
    Contour, LatLng, Location, Options, SearchFilter, Tile, contour, lat_lng, location, options,
    search_filter, tile,
};

macro_rules! oneof_accessors {
    ($trait:ident for $ty:ty { $( $field:ident : $variant:path => $get:ident, $set:ident, $has:ident, $clear:ident : $t:ty ; )* }) => {
        pub trait $trait {
            $(
                fn $get(&self) -> $t;
                fn $set(&mut self, v: $t);
                fn $has(&self) -> bool;
                fn $clear(&mut self);
            )*
        }
        impl $trait for $ty {
            $(
                #[inline]
                fn $get(&self) -> $t {
                    match &self.$field {
                        Some($variant(v)) => v.clone(),
                        #[allow(unreachable_patterns)]
                        _ => Default::default(),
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
                #[inline]
                fn $clear(&mut self) {
                    self.$field = None;
                }
            )*
        }
    };
}

oneof_accessors!(LatLngExt for LatLng {
    has_lat: lat_lng::HasLat::Lat => lat, set_lat, has_lat_case, clear_lat: f64;
    has_lng: lat_lng::HasLng::Lng => lng, set_lng, has_lng_case, clear_lng: f64;
});

oneof_accessors!(LocationExt for Location {
    has_heading: location::HasHeading::Heading => heading, set_heading, has_heading_case, clear_heading: u32;
    has_heading_tolerance: location::HasHeadingTolerance::HeadingTolerance => heading_tolerance, set_heading_tolerance, has_heading_tolerance_case, clear_heading_tolerance: u32;
    has_node_snap_tolerance: location::HasNodeSnapTolerance::NodeSnapTolerance => node_snap_tolerance, set_node_snap_tolerance, has_node_snap_tolerance_case, clear_node_snap_tolerance: u32;
    has_minimum_reachability: location::HasMinimumReachability::MinimumReachability => minimum_reachability, set_minimum_reachability, has_minimum_reachability_case, clear_minimum_reachability: u32;
    has_radius: location::HasRadius::Radius => radius, set_radius, has_radius_case, clear_radius: u32;
    has_accuracy: location::HasAccuracy::Accuracy => accuracy, set_accuracy, has_accuracy_case, clear_accuracy: u32;
    has_time: location::HasTime::Time => time, set_time, has_time_case, clear_time: f64;
    has_search_cutoff: location::HasSearchCutoff::SearchCutoff => search_cutoff, set_search_cutoff, has_search_cutoff_case, clear_search_cutoff: u32;
    has_street_side_tolerance: location::HasStreetSideTolerance::StreetSideTolerance => street_side_tolerance, set_street_side_tolerance, has_street_side_tolerance_case, clear_street_side_tolerance: u32;
    has_street_side_max_distance: location::HasStreetSideMaxDistance::StreetSideMaxDistance => street_side_max_distance, set_street_side_max_distance, has_street_side_max_distance_case, clear_street_side_max_distance: u32;
    has_preferred_layer: location::HasPreferredLayer::PreferredLayer => preferred_layer, set_preferred_layer, has_preferred_layer_case, clear_preferred_layer: i32;
    has_street_side_cutoff: location::HasStreetSideCutoff::StreetSideCutoff => street_side_cutoff, set_street_side_cutoff, has_street_side_cutoff_case, clear_street_side_cutoff: i32;
});

oneof_accessors!(SearchFilterExt for SearchFilter {
    has_min_road_class: search_filter::HasMinRoadClass::MinRoadClass => min_road_class, set_min_road_class, has_min_road_class_case, clear_min_road_class: i32;
    has_max_road_class: search_filter::HasMaxRoadClass::MaxRoadClass => max_road_class, set_max_road_class, has_max_road_class_case, clear_max_road_class: i32;
    has_exclude_closures: search_filter::HasExcludeClosures::ExcludeClosures => exclude_closures, set_exclude_closures, has_exclude_closures_case, clear_exclude_closures: bool;
    has_level: search_filter::HasLevel::Level => level, set_level, has_level_case, clear_level: f32;
    has_exclude_steps: search_filter::HasExcludeSteps::ExcludeSteps => exclude_steps, set_exclude_steps, has_exclude_steps_case, clear_exclude_steps: bool;
});

oneof_accessors!(TileExt for Tile {
    has_x: tile::HasX::X => x, set_x, has_x_case, clear_x: u32;
    has_y: tile::HasY::Y => y, set_y, has_y_case, clear_y: u32;
    has_z: tile::HasZ::Z => z, set_z, has_z_case, clear_z: u32;
});

oneof_accessors!(ContourExt for Contour {
    has_time: contour::HasTime::Time => time, set_time, has_time_case, clear_time: f32;
    has_color: contour::HasColor::Color => color, set_color, has_color_case, clear_color: String;
    has_distance: contour::HasDistance::Distance => distance, set_distance, has_distance_case, clear_distance: f32;
});

oneof_accessors!(OptionsExt for Options {
    has_language: options::HasLanguage::Language => language, set_language, has_language_case, clear_language: String;
    has_id: options::HasId::Id => id, set_id, has_id_case, clear_id: String;
    has_encoded_polyline: options::HasEncodedPolyline::EncodedPolyline => encoded_polyline, set_encoded_polyline, has_encoded_polyline_case, clear_encoded_polyline: String;
    has_verbose: options::HasVerbose::Verbose => verbose, set_verbose, has_verbose_case, clear_verbose: bool;
    has_date_time: options::HasDateTime::DateTime => date_time, set_date_time, has_date_time_case, clear_date_time: String;
    has_resample_distance: options::HasResampleDistance::ResampleDistance => resample_distance, set_resample_distance, has_resample_distance_case, clear_resample_distance: f64;
    has_denoise: options::HasDenoise::Denoise => denoise, set_denoise, has_denoise_case, clear_denoise: f32;
    has_generalize: options::HasGeneralize::Generalize => generalize, set_generalize, has_generalize_case, clear_generalize: f32;
    has_gps_accuracy: options::HasGpsAccuracy::GpsAccuracy => gps_accuracy, set_gps_accuracy, has_gps_accuracy_case, clear_gps_accuracy: f32;
    has_search_radius: options::HasSearchRadius::SearchRadius => search_radius, set_search_radius, has_search_radius_case, clear_search_radius: f32;
    has_turn_penalty_factor: options::HasTurnPenaltyFactor::TurnPenaltyFactor => turn_penalty_factor, set_turn_penalty_factor, has_turn_penalty_factor_case, clear_turn_penalty_factor: f32;
    has_breakage_distance: options::HasBreakageDistance::BreakageDistance => breakage_distance, set_breakage_distance, has_breakage_distance_case, clear_breakage_distance: f32;
    has_shape_format: options::HasShapeFormat::ShapeFormat => shape_format, set_shape_format, has_shape_format_case, clear_shape_format: i32;
    has_alternates: options::HasAlternates::Alternates => alternates, set_alternates, has_alternates_case, clear_alternates: u32;
    has_interpolation_distance: options::HasInterpolationDistance::InterpolationDistance => interpolation_distance, set_interpolation_distance, has_interpolation_distance_case, clear_interpolation_distance: f32;
    has_height_precision: options::HasHeightPrecision::HeightPrecision => height_precision, set_height_precision, has_height_precision_case, clear_height_precision: u32;
    has_roundabout_exits: options::HasRoundaboutExits::RoundaboutExits => roundabout_exits, set_roundabout_exits, has_roundabout_exits_case, clear_roundabout_exits: bool;
    has_expansion_action: options::HasExpansionAction::ExpansionAction => expansion_action, set_expansion_action, has_expansion_action_case, clear_expansion_action: i32;
    has_matrix_locations: options::HasMatrixLocations::MatrixLocations => matrix_locations, set_matrix_locations, has_matrix_locations_case, clear_matrix_locations: u32;
});
