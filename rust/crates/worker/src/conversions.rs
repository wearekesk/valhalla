//! Port of the string tables of `valhalla/proto_conversions.h` and `src/proto_conversions.cc`.
//! The `GetTripLeg*` baldr → proto mappings live with the trip leg builder in
//! `thor::triplegbuilder_utils`.
//!
//! Names take the raw `i32` a prost enum field holds; values outside the tables give `""`
//! exactly where the C++ returns its empty string.

use midgard::PointLL;
use proto::costing::Type as CostingType;
use proto::directions_leg::Maneuver;
use proto::directions_leg::guidance_view::Type as GuidanceViewType;
use proto::expansion::EdgeStatus;
use proto::incidents_tile::metadata::{Impact, Type as IncidentType};
use proto::location::{PreferredSide, SideOfStreet, Type as LocationType};
use proto::matrix::Algorithm;
use proto::options::{Action, ExpansionProperties, Format, ReverseTimeTracking, Units};
use proto::{
    BicycleType, DirectionsType, FilterAction, LanguageTag, LatLng, Location, PedestrianType,
    RoadClass, ShapeMatch, TransitType, TravelMode, VehicleType, lat_lng,
};

pub const K_EDGE_LAYER_NAME: &str = "edges";
pub const K_NODE_LAYER_NAME: &str = "nodes";
pub const K_ACCESS_RESTRICTION_LAYER_NAME: &str = "access_restrictions";
pub const K_SHORTCUT_LAYER_NAME: &str = "shortcuts";
pub const K_INCIDENT_LAYER_NAME: &str = "incidents";

/// `MatrixAlgoToString`
#[must_use]
pub fn matrix_algo_to_string(algo: i32) -> &'static str {
    match Algorithm::try_from(algo) {
        Ok(Algorithm::CostMatrix) => "costmatrix",
        Ok(Algorithm::TimeDistanceMatrix) => "timedistancematrix",
        Ok(Algorithm::TimeDistanceBssMatrix) => "timedistancebssmatrix",
        Err(_) => "",
    }
}

/// `incidentTypeToString`; unknown values fail like the C++ `std::runtime_error`.
///
/// # Errors
/// The C++ message for a value outside the enum.
pub fn incident_type_to_string(incident_type: i32) -> Result<&'static str, String> {
    Ok(match IncidentType::try_from(incident_type) {
        Ok(IncidentType::Accident) => "accident",
        Ok(IncidentType::Congestion) => "congestion",
        Ok(IncidentType::Construction) => "construction",
        Ok(IncidentType::DisabledVehicle) => "disabled_vehicle",
        Ok(IncidentType::LaneRestriction) => "lane_restriction",
        Ok(IncidentType::MassTransit) => "mass_transit",
        Ok(IncidentType::Miscellaneous) => "miscellaneous",
        Ok(IncidentType::OtherNews) => "other_news",
        Ok(IncidentType::PlannedEvent) => "planned_event",
        Ok(IncidentType::RoadClosure) => "road_closure",
        Ok(IncidentType::RoadHazard) => "road_hazard",
        Ok(IncidentType::Weather) => "weather",
        Err(_) => {
            return Err(format!(
                "Unhandled case in incidentTypeToString: {incident_type}"
            ));
        }
    })
}

/// `incidentImpactToString`
#[must_use]
pub fn incident_impact_to_string(impact: i32) -> &'static str {
    match Impact::try_from(impact) {
        Ok(Impact::Unknown) => "unknown",
        Ok(Impact::Critical) => "critical",
        Ok(Impact::Major) => "major",
        Ok(Impact::Minor) => "minor",
        Ok(Impact::Low) => "low",
        Err(_) => {
            tracing::warn!("Unhandled case in incidentCriticalityToString: {impact}");
            "UNHANDLED_CASE"
        }
    }
}

/// `GuidanceViewTypeToString`
#[must_use]
pub fn guidance_view_type_to_string(t: i32) -> &'static str {
    match GuidanceViewType::try_from(t) {
        Ok(GuidanceViewType::KJunction) => "jct",
        Ok(GuidanceViewType::KSapa) => "sapa",
        Ok(GuidanceViewType::KTollbranch) => "tollbranch",
        Ok(GuidanceViewType::KAftertoll) => "aftertoll",
        Ok(GuidanceViewType::KEnt) => "ent",
        Ok(GuidanceViewType::KExit) => "exit",
        Ok(GuidanceViewType::KCityreal) => "cityreal",
        Ok(GuidanceViewType::KDirectionboard) => "directionboard",
        Ok(GuidanceViewType::KSignboard) => "signboard",
        Err(_) => "",
    }
}

const ACTIONS: [(&str, Action); 13] = [
    ("route", Action::Route),
    ("locate", Action::Locate),
    ("sources_to_targets", Action::SourcesToTargets),
    ("optimized_route", Action::OptimizedRoute),
    ("isochrone", Action::Isochrone),
    ("trace_route", Action::TraceRoute),
    ("trace_attributes", Action::TraceAttributes),
    ("height", Action::Height),
    ("transit_available", Action::TransitAvailable),
    ("expansion", Action::Expansion),
    ("centroid", Action::Centroid),
    ("status", Action::Status),
    ("tile", Action::Tile),
];

/// `Options_Action_Enum_Parse`
#[must_use]
pub fn options_action_enum_parse(action: &str) -> Option<Action> {
    ACTIONS.iter().find(|(n, _)| *n == action).map(|(_, a)| *a)
}

/// `Options_ExpansionAction_Enum_Parse`
#[must_use]
pub fn options_expansion_action_enum_parse(action: &str) -> Option<Action> {
    match action {
        "route" => Some(Action::Route),
        "isochrone" => Some(Action::Isochrone),
        "sources_to_targets" => Some(Action::SourcesToTargets),
        _ => None,
    }
}

/// `Options_Action_Enum_Name`
#[must_use]
pub fn options_action_enum_name(action: i32) -> &'static str {
    ACTIONS
        .iter()
        .find(|(_, a)| *a as i32 == action)
        .map_or("", |(n, _)| n)
}

/// `Location_Type_Enum_Parse`
#[must_use]
pub fn location_type_enum_parse(t: &str) -> Option<LocationType> {
    match t {
        "break" => Some(LocationType::KBreak),
        "through" => Some(LocationType::KThrough),
        "break_through" => Some(LocationType::KBreakThrough),
        "via" => Some(LocationType::KVia),
        _ => None,
    }
}

/// `Location_Type_Enum_Name`
#[must_use]
pub fn location_type_enum_name(t: i32) -> &'static str {
    match LocationType::try_from(t) {
        Ok(LocationType::KBreak) => "break",
        Ok(LocationType::KThrough) => "through",
        Ok(LocationType::KBreakThrough) => "break_through",
        Ok(LocationType::KVia) => "via",
        Err(_) => "",
    }
}

/// `Location_SideOfStreet_Enum_Name`
#[must_use]
pub fn location_side_of_street_enum_name(s: i32) -> &'static str {
    match SideOfStreet::try_from(s) {
        Ok(SideOfStreet::KLeft) => "left",
        Ok(SideOfStreet::KRight) => "right",
        Ok(SideOfStreet::KNone) => "none",
        Err(_) => "",
    }
}

/// `Costing_Enum_Parse`: `""` and `"none"` are `none_`; the deprecated `auto_shorter`,
/// `auto_data_fix` and `hov` are rewritten before parsing and are not in the table.
#[must_use]
pub fn costing_enum_parse(costing: &str) -> Option<CostingType> {
    Some(match costing {
        "auto" => CostingType::Auto,
        "bicycle" => CostingType::Bicycle,
        "bus" => CostingType::Bus,
        "taxi" => CostingType::Taxi,
        "motor_scooter" => CostingType::MotorScooter,
        "multimodal" => CostingType::Multimodal,
        "pedestrian" => CostingType::Pedestrian,
        "transit" => CostingType::Transit,
        "truck" => CostingType::Truck,
        "motorcycle" => CostingType::Motorcycle,
        "none" | "" => CostingType::None,
        "bikeshare" => CostingType::Bikeshare,
        "auto_pedestrian" => CostingType::AutoPedestrian,
        _ => return None,
    })
}

/// `Costing_Enum_Name`
#[must_use]
pub fn costing_enum_name(costing: i32) -> &'static str {
    match CostingType::try_from(costing) {
        Ok(CostingType::Auto) => "auto",
        Ok(CostingType::Bicycle) => "bicycle",
        Ok(CostingType::Bus) => "bus",
        Ok(CostingType::Taxi) => "taxi",
        Ok(CostingType::MotorScooter) => "motor_scooter",
        Ok(CostingType::Multimodal) => "multimodal",
        Ok(CostingType::Pedestrian) => "pedestrian",
        Ok(CostingType::Transit) => "transit",
        Ok(CostingType::Truck) => "truck",
        Ok(CostingType::Motorcycle) => "motorcycle",
        Ok(CostingType::None) => "none",
        Ok(CostingType::Bikeshare) => "bikeshare",
        Ok(CostingType::AutoPedestrian) => "auto_pedestrian",
        Err(_) => "",
    }
}

/// `TravelMode_Enum_Name`
#[must_use]
pub fn travel_mode_enum_name(mode: i32) -> &'static str {
    const MODES: [&str; 4] = ["drive", "pedestrian", "bicycle", "transit"];
    usize::try_from(mode)
        .ok()
        .and_then(|m| MODES.get(m).copied())
        .unwrap_or("unknown")
}

/// `ShapeMatch_Enum_Parse`
#[must_use]
pub fn shape_match_enum_parse(m: &str) -> Option<ShapeMatch> {
    match m {
        "edge_walk" => Some(ShapeMatch::EdgeWalk),
        "map_snap" => Some(ShapeMatch::MapSnap),
        "walk_or_snap" => Some(ShapeMatch::WalkOrSnap),
        _ => None,
    }
}

/// `ShapeMatch_Enum_Name`
#[must_use]
pub fn shape_match_enum_name(m: i32) -> &'static str {
    match ShapeMatch::try_from(m) {
        Ok(ShapeMatch::EdgeWalk) => "edge_walk",
        Ok(ShapeMatch::MapSnap) => "map_snap",
        Ok(ShapeMatch::WalkOrSnap) => "walk_or_snap",
        Err(_) => "",
    }
}

/// `Options_Format_Enum_Parse`: `mvt` is set by the `/tile` action only.
#[must_use]
pub fn options_format_enum_parse(format: &str) -> Option<Format> {
    match format {
        "json" => Some(Format::Json),
        "gpx" => Some(Format::Gpx),
        "osrm" => Some(Format::Osrm),
        "pbf" => Some(Format::Pbf),
        "geotiff" => Some(Format::Geotiff),
        _ => None,
    }
}

/// `Options_Format_Enum_Name`
#[must_use]
pub fn options_format_enum_name(format: i32) -> &'static str {
    match Format::try_from(format) {
        Ok(Format::Json) => "json",
        Ok(Format::Gpx) => "gpx",
        Ok(Format::Osrm) => "osrm",
        Ok(Format::Pbf) => "pbf",
        Ok(Format::Geotiff) => "geotiff",
        Ok(Format::Mvt) | Err(_) => "",
    }
}

/// `Options_Units_Enum_Name`
#[must_use]
pub fn options_units_enum_name(unit: i32) -> &'static str {
    match Units::try_from(unit) {
        Ok(Units::Kilometers) => "kilometers",
        Ok(Units::Miles) => "miles",
        Err(_) => "",
    }
}

/// `FilterAction_Enum_Parse`
#[must_use]
pub fn filter_action_enum_parse(action: &str) -> Option<FilterAction> {
    match action {
        "exclude" => Some(FilterAction::Exclude),
        "include" => Some(FilterAction::Include),
        _ => None,
    }
}

/// `FilterAction_Enum_Name`
#[must_use]
pub fn filter_action_enum_name(action: i32) -> &'static str {
    match FilterAction::try_from(action) {
        Ok(FilterAction::Exclude) => "exclude",
        Ok(FilterAction::Include) => "include",
        _ => "",
    }
}

/// `DirectionsType_Enum_Parse`
#[must_use]
pub fn directions_type_enum_parse(dtype: &str) -> Option<DirectionsType> {
    match dtype {
        "none" => Some(DirectionsType::None),
        "maneuvers" => Some(DirectionsType::Maneuvers),
        "instructions" => Some(DirectionsType::Instructions),
        _ => None,
    }
}

/// `PreferredSide_Enum_Parse`
#[must_use]
pub fn preferred_side_enum_parse(side: &str) -> Option<PreferredSide> {
    match side {
        "either" => Some(PreferredSide::Either),
        "same" => Some(PreferredSide::Same),
        "opposite" => Some(PreferredSide::Opposite),
        _ => None,
    }
}

/// `RoadClass_Enum_Parse`
#[must_use]
pub fn road_class_enum_parse(rc: &str) -> Option<RoadClass> {
    Some(match rc {
        "motorway" => RoadClass::KMotorway,
        "trunk" => RoadClass::KTrunk,
        "primary" => RoadClass::KPrimary,
        "secondary" => RoadClass::KSecondary,
        "tertiary" => RoadClass::KTertiary,
        "unclassified" => RoadClass::KUnclassified,
        "residential" => RoadClass::KResidential,
        "service_other" => RoadClass::KServiceOther,
        _ => return None,
    })
}

/// `Options_ExpansionProperties_Enum_Parse`
#[must_use]
pub fn options_expansion_properties_enum_parse(prop: &str) -> Option<ExpansionProperties> {
    Some(match prop {
        "cost" => ExpansionProperties::Cost,
        "duration" => ExpansionProperties::Duration,
        "distance" => ExpansionProperties::Distance,
        "edge_status" => ExpansionProperties::EdgeStatus,
        "edge_id" => ExpansionProperties::EdgeId,
        "pred_edge_id" => ExpansionProperties::PredEdgeId,
        "expansion_type" => ExpansionProperties::ExpansionType,
        "flow_sources" => ExpansionProperties::FlowSources,
        "travel_mode" => ExpansionProperties::TravelMode,
        "expansion_index" => ExpansionProperties::ExpansionIndex,
        _ => return None,
    })
}

/// `Expansion_EdgeStatus_Enum_Name`
#[must_use]
pub fn expansion_edge_status_enum_name(status: i32) -> &'static str {
    match EdgeStatus::try_from(status) {
        Ok(EdgeStatus::Reached) => "r",
        Ok(EdgeStatus::Settled) => "s",
        Ok(EdgeStatus::Connected) => "c",
        Err(_) => "",
    }
}

/// `Options_ReverseTimeTracking_Enum_Parse`
#[must_use]
pub fn options_reverse_time_tracking_enum_parse(strategy: &str) -> Option<ReverseTimeTracking> {
    match strategy {
        "disabled" => Some(ReverseTimeTracking::RttDisabled),
        "heuristic" => Some(ReverseTimeTracking::RttHeuristic),
        _ => None,
    }
}

/// `travel_mode_type`: the travel mode and its vehicle, pedestrian, bicycle or transit type.
///
/// # Errors
/// `"Unknown travel mode"` (the C++ `std::logic_error`).
pub fn travel_mode_type(maneuver: &Maneuver) -> Result<(&'static str, &'static str), String> {
    Ok(match TravelMode::try_from(maneuver.travel_mode) {
        Ok(TravelMode::KDrive) => (
            "drive",
            match VehicleType::try_from(maneuver.vehicle_type) {
                Ok(VehicleType::KMotorcycle) => "motorcycle",
                Ok(VehicleType::KAutoBus) => "bus",
                Ok(VehicleType::KTruck) => "truck",
                Ok(VehicleType::KMotorScooter) => "motor_scooter",
                _ => "car",
            },
        ),
        Ok(TravelMode::KPedestrian) => (
            "pedestrian",
            match PedestrianType::try_from(maneuver.pedestrian_type) {
                Ok(PedestrianType::KWheelchair) => "wheelchair",
                _ => "foot",
            },
        ),
        Ok(TravelMode::KBicycle) => (
            "bicycle",
            match BicycleType::try_from(maneuver.bicycle_type) {
                Ok(BicycleType::KCross) => "cross",
                Ok(BicycleType::KHybrid) => "hybrid",
                Ok(BicycleType::KMountain) => "mountain",
                _ => "road",
            },
        ),
        Ok(TravelMode::KTransit) => (
            "transit",
            match TransitType::try_from(maneuver.transit_type) {
                Ok(TransitType::KTram) => "tram",
                Ok(TransitType::KMetro) => "metro",
                Ok(TransitType::KBus) => "bus",
                Ok(TransitType::KFerry) => "ferry",
                Ok(TransitType::KCableCar) => "cable_car",
                Ok(TransitType::KGondola) => "gondola",
                Ok(TransitType::KFunicular) => "funicular",
                _ => "rail",
            },
        ),
        Err(_) => return Err("Unknown travel mode".to_string()),
    })
}

/// The lower case tag of a `LanguageTag` variant name (`kSrLatn` is special cased by callers).
fn tag_of(t: LanguageTag) -> String {
    t.as_str_name()
        .strip_prefix('k')
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// `GetTripLanguageTag(const std::string&)`
#[must_use]
pub fn get_trip_language_tag(language: &str) -> LanguageTag {
    if language == "sr-latn" {
        return LanguageTag::KSrLatn;
    }
    (1..)
        .map_while(|i| LanguageTag::try_from(i).ok())
        .find(|&t| t != LanguageTag::KSrLatn && tag_of(t) == language)
        .unwrap_or(LanguageTag::KUnspecified)
}

/// `to_string(LanguageTag)`
#[must_use]
pub fn language_tag_to_string(tag: i32) -> String {
    match LanguageTag::try_from(tag) {
        Ok(LanguageTag::KUnspecified) => "unspecified".to_string(),
        Ok(LanguageTag::KSrLatn) => "sr-Latn".to_string(),
        Ok(t) => tag_of(t),
        Err(_) => "unknown".to_string(),
    }
}

/// `to_ll(const LatLng&)`
#[must_use]
pub fn latlng_to_ll(ll: &LatLng) -> PointLL {
    let lat = match ll.has_lat {
        Some(lat_lng::HasLat::Lat(v)) => v,
        None => 0.0,
    };
    let lng = match ll.has_lng {
        Some(lat_lng::HasLng::Lng(v)) => v,
        None => 0.0,
    };
    PointLL::new(lng, lat)
}

/// `to_ll(const Location&)`
#[must_use]
pub fn to_ll(location: &Location) -> PointLL {
    location
        .ll
        .as_ref()
        .map_or_else(|| PointLL::new(0.0, 0.0), latlng_to_ll)
}

/// `from_ll`
pub fn from_ll(location: &mut Location, p: &PointLL) {
    let ll = location.ll.get_or_insert_with(Default::default);
    ll.has_lat = Some(lat_lng::HasLat::Lat(p.lat()));
    ll.has_lng = Some(lat_lng::HasLng::Lng(p.lng()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for (name, a) in ACTIONS {
            assert_eq!(options_action_enum_parse(name), Some(a));
            assert_eq!(options_action_enum_name(a as i32), name);
        }
        assert_eq!(options_action_enum_name(0), "");
        assert_eq!(options_action_enum_parse("no_action"), None);
        for c in 0..13 {
            let name = costing_enum_name(c);
            assert_eq!(costing_enum_parse(name).map(|t| t as i32), Some(c));
        }
        assert_eq!(costing_enum_parse(""), Some(CostingType::None));
        assert_eq!(costing_enum_parse("auto_shorter"), None);
        assert_eq!(options_format_enum_name(Format::Mvt as i32), "");
        assert_eq!(options_format_enum_parse("mvt"), None);
    }

    #[test]
    fn language_tags() {
        assert_eq!(get_trip_language_tag("de"), LanguageTag::KDe);
        assert_eq!(get_trip_language_tag("ckb"), LanguageTag::KCkb);
        assert_eq!(get_trip_language_tag("sr-latn"), LanguageTag::KSrLatn);
        assert_eq!(get_trip_language_tag("cy"), LanguageTag::KCy);
        assert_eq!(get_trip_language_tag("sr-Latn"), LanguageTag::KUnspecified);
        assert_eq!(get_trip_language_tag("xx"), LanguageTag::KUnspecified);
        assert_eq!(language_tag_to_string(LanguageTag::KPap as i32), "pap");
        assert_eq!(
            language_tag_to_string(LanguageTag::KSrLatn as i32),
            "sr-Latn"
        );
        assert_eq!(language_tag_to_string(0), "unspecified");
        assert_eq!(language_tag_to_string(9999), "unknown");
    }

    #[test]
    fn travel_modes() {
        let mut m = Maneuver {
            travel_mode: TravelMode::KPedestrian as i32,
            pedestrian_type: PedestrianType::KBlind as i32,
            ..Default::default()
        };
        assert_eq!(travel_mode_type(&m).unwrap(), ("pedestrian", "foot"));
        m.travel_mode = TravelMode::KTransit as i32;
        m.transit_type = TransitType::KCableCar as i32;
        assert_eq!(travel_mode_type(&m).unwrap(), ("transit", "cable_car"));
        m.travel_mode = 7;
        assert!(travel_mode_type(&m).is_err());
        assert_eq!(travel_mode_enum_name(4), "unknown");
        assert_eq!(
            expansion_edge_status_enum_name(EdgeStatus::Settled as i32),
            "s"
        );
        assert_eq!(incident_impact_to_string(Impact::Low as i32), "low");
        assert!(incident_type_to_string(99).is_err());
    }
}
