//! The enum-to-string helpers of `proto_conversions.{h,cc}` and `odin/enhancedtrippath.h` that
//! the serializers use, over the raw proto enum values.

/// `MatrixAlgoToString`
#[must_use]
pub fn matrix_algo_to_string(algo: i32) -> &'static str {
    match algo {
        0 => "timedistancematrix",
        1 => "costmatrix",
        2 => "timedistancebssmatrix",
        _ => "",
    }
}

/// `incidentTypeToString`
///
/// # Panics
/// On a value outside the enum, like the C++ `runtime_error`.
#[must_use]
pub fn incident_type_to_string(t: i32) -> &'static str {
    match t {
        0 => "accident",
        1 => "congestion",
        2 => "construction",
        3 => "disabled_vehicle",
        4 => "lane_restriction",
        5 => "mass_transit",
        6 => "miscellaneous",
        7 => "other_news",
        8 => "planned_event",
        9 => "road_closure",
        10 => "road_hazard",
        11 => "weather",
        _ => panic!("Unhandled case in incidentTypeToString: {t}"),
    }
}

/// `incidentImpactToString`
#[must_use]
pub fn incident_impact_to_string(impact: i32) -> &'static str {
    match impact {
        0 => "unknown",
        1 => "critical",
        2 => "major",
        3 => "minor",
        4 => "low",
        _ => {
            tracing::warn!("Unhandled case in incidentCriticalityToString: {impact}");
            "UNHANDLED_CASE"
        }
    }
}

/// `GuidanceViewTypeToString`
#[must_use]
pub fn guidance_view_type_to_string(t: i32) -> &'static str {
    match t {
        0 => "jct",
        1 => "sapa",
        2 => "tollbranch",
        3 => "aftertoll",
        4 => "ent",
        5 => "exit",
        6 => "cityreal",
        7 => "directionboard",
        8 => "signboard",
        _ => "",
    }
}

/// `Options_Action_Enum_Name`
#[must_use]
pub fn options_action_enum_name(action: i32) -> &'static str {
    match action {
        1 => "route",
        2 => "locate",
        3 => "sources_to_targets",
        4 => "optimized_route",
        5 => "isochrone",
        6 => "trace_route",
        7 => "trace_attributes",
        8 => "height",
        9 => "transit_available",
        10 => "expansion",
        11 => "centroid",
        12 => "status",
        13 => "tile",
        _ => "",
    }
}

/// `Options_Units_Enum_Name`
#[must_use]
pub fn options_units_enum_name(units: i32) -> &'static str {
    match units {
        0 => "kilometers",
        1 => "miles",
        _ => "",
    }
}

/// `Location_Type_Enum_Name`
#[must_use]
pub fn location_type_enum_name(t: i32) -> &'static str {
    match t {
        0 => "break",
        1 => "through",
        2 => "via",
        3 => "break_through",
        _ => "",
    }
}

/// `Location_SideOfStreet_Enum_Name`
#[must_use]
pub fn location_side_of_street_enum_name(s: i32) -> &'static str {
    match s {
        0 => "none",
        1 => "left",
        2 => "right",
        _ => "",
    }
}

/// `Expansion_EdgeStatus_Enum_Name`
#[must_use]
pub fn expansion_edge_status_enum_name(s: i32) -> &'static str {
    match s {
        0 => "c",
        1 => "s",
        2 => "r",
        _ => "",
    }
}

/// `TravelMode_Enum_Name`
#[must_use]
pub fn travel_mode_enum_name(mode: i32) -> &'static str {
    match mode {
        0 => "drive",
        1 => "pedestrian",
        2 => "bicycle",
        3 => "transit",
        _ => "unknown",
    }
}

/// odin `to_string(TravelMode)`
#[must_use]
pub fn travel_mode_to_string(mode: i32) -> &'static str {
    match mode {
        0 => "drive",
        1 => "pedestrian",
        2 => "bicycle",
        3 => "transit",
        _ => "null",
    }
}

/// odin `to_string(VehicleType)`
#[must_use]
pub fn vehicle_type_to_string(t: i32) -> &'static str {
    match t {
        0 => "car",
        1 => "motorcycle",
        2 => "bus",
        3 => "truck",
        _ => "null",
    }
}

/// odin `to_string(PedestrianType)`
#[must_use]
pub fn pedestrian_type_to_string(t: i32) -> &'static str {
    match t {
        0 => "foot",
        1 => "wheelchair",
        _ => "null",
    }
}

/// odin `to_string(BicycleType)`
#[must_use]
pub fn bicycle_type_to_string(t: i32) -> &'static str {
    match t {
        0 => "road",
        1 => "cross",
        2 => "hybrid",
        3 => "mountain",
        _ => "null",
    }
}

/// odin `to_string(TripLeg_Sidewalk)`
#[must_use]
pub fn sidewalk_to_string(s: i32) -> &'static str {
    match s {
        0 => "none",
        1 => "left",
        2 => "right",
        3 => "both",
        _ => "null",
    }
}

/// odin `to_string(TripLeg_Traversability)`
#[must_use]
pub fn traversability_to_string(t: i32) -> &'static str {
    match t {
        0 => "none",
        1 => "forward",
        2 => "backward",
        3 => "both",
        _ => "null",
    }
}
