//! Port of the costing-option cases of `test/parse_request.cc`. The request is parsed the way
//! `ParseApi` handles costing: the `costing` string selects the type and
//! `sif::parse_costing_options` fills `options.costings` from `/costing_options`. The first
//! eleven C++ cases (polygons, denoise, generalize, show_locations, shape_match, best_paths,
//! gps_accuracy, search_radius, turn_penalty_factor, filter_action, filter_attributes) exercise
//! worker-only request fields and belong with the `ParseApi` port.
#![allow(
    non_upper_case_globals,
    unused_mut,
    clippy::float_cmp,
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::cast_sign_loss,
    clippy::unnecessary_cast,
    clippy::doc_markdown
)]

use std::sync::Arc;

use baldr::{ConditionalEvaluator, ConditionalTime};
use proto::costing::{Options as CostingOptions, Type};
use proto::{FilterAction, Options};
use serde_json::Value;
use sif::cost_constants::BicycleType;
use sif::hierarchy_limits::K_UNLIMITED_TRANSITIONS;
use sif::{
    CostFactory, CostingExt, OptionsExt, costing_enum_name, costing_enum_parse,
    parse_costing_options,
};

// Base defaults
const kDefaultClosureFactor: f32 = 9.0;

// Auto defaults
const kDefaultAuto_ManeuverPenalty: f32 = 5.0;
const kDefaultAuto_DestinationOnlyPenalty: f32 = 600.0;
const kDefaultAuto_AlleyPenalty: f32 = 5.0;
const kDefaultAuto_GateCost: f32 = 30.0;
const kDefaultAuto_GatePenalty: f32 = 300.0;
const kDefaultAuto_PrivateAccessPenalty: f32 = 450.0;
const kDefaultAuto_TollBoothCost: f32 = 15.0;
const kDefaultAuto_TollBoothPenalty: f32 = 0.0;
const kDefaultAuto_FerryCost: f32 = 300.0;
const kDefaultAuto_CountryCrossingCost: f32 = 600.0;
const kDefaultAuto_CountryCrossingPenalty: f32 = 0.0;
const kDefaultAuto_UseFerry: f32 = 0.5;
const kDefaultAuto_UseHighways: f32 = 0.5;
const kDefaultAuto_UseTolls: f32 = 0.5;
const kDefaultAuto_UseTracks: f32 = 0.0;
const kDefaultAuto_UseLivingStreets: f32 = 0.1;
const kDefaultAuto_ServicePenalty: f32 = 75.0;
const kDefaultAuto_ServiceFactor: f32 = 1.0;

// Motor Scooter defaults
const kDefaultMotorScooter_ManeuverPenalty: f32 = 5.0;
const kDefaultMotorScooter_AlleyPenalty: f32 = 5.0;
const kDefaultMotorScooter_GateCost: f32 = 30.0;
const kDefaultMotorScooter_GatePenalty: f32 = 300.0;
const kDefaultMotorScooter_PrivateAccessPenalty: f32 = 450.0;
const kDefaultMotorScooter_FerryCost: f32 = 300.0;
const kDefaultMotorScooter_CountryCrossingCost: f32 = 600.0;
const kDefaultMotorScooter_CountryCrossingPenalty: f32 = 0.0;
const kDefaultMotorScooter_UseFerry: f32 = 0.5;
const kDefaultMotorScooter_DestinationOnlyPenalty: f32 = 120.0;
const kDefaultMotorScooter_UseHills: f32 = 0.5;
const kDefaultMotorScooter_UsePrimary: f32 = 0.5;
const kDefaultMotorScooter_UseLivingStreets: f32 = 0.1;
const kDefaultMotorScooter_TopSpeed: u32 = 45;
const kDefaultMotorScooter_ServicePenalty: f32 = 15.0;
const kDefaultMotorScooter_ServiceFactor: f32 = 1.0;

// Motorcycle defaults
const kDefaultMotorcycle_ManeuverPenalty: f32 = 5.0;
const kDefaultMotorcycle_AlleyPenalty: f32 = 5.0;
const kDefaultMotorcycle_GateCost: f32 = 30.0;
const kDefaultMotorcycle_GatePenalty: f32 = 300.0;
const kDefaultMotorcycle_PrivateAccessPenalty: f32 = 450.0;
const kDefaultMotorcycle_TollBoothCost: f32 = 15.0;
const kDefaultMotorcycle_TollBoothPenalty: f32 = 0.0;
const kDefaultMotorcycle_FerryCost: f32 = 300.0;
const kDefaultMotorcycle_CountryCrossingCost: f32 = 600.0;
const kDefaultMotorcycle_CountryCrossingPenalty: f32 = 0.0;
const kDefaultMotorcycle_UseFerry: f32 = 0.5;
const kDefaultMotorcycle_UseHighways: f32 = 0.5;
const kDefaultMotorcycle_UseTolls: f32 = 0.5;
const kDefaultMotorcycle_UseTrails: f32 = 0.0;
const kDefaultMotorcycle_UseLivingStreets: f32 = 0.1;
const kDefaultMotorcycle_DestinationOnlyPenalty: f32 = 600.0;
const kDefaultMotorcycle_ServicePenalty: f32 = 15.0;
const kDefaultMotorcycle_ServiceFactor: f32 = 1.0;

// Pedestrian defaults
const kDefaultPedestrian_MaxDistanceFoot: u32 = 100000;
const kDefaultPedestrian_MaxDistanceWheelchair: u32 = 10000;
const kDefaultPedestrian_SpeedFoot: f32 = 5.1;
const kDefaultPedestrian_SpeedWheelchair: f32 = 4.0;
const kDefaultPedestrian_StepPenaltyFoot: f32 = 30.0;
const kDefaultPedestrian_StepPenaltyWheelchair: f32 = 600.0;
const kDefaultPedestrian_MaxGradeFoot: u32 = 90;
const kDefaultPedestrian_MaxGradeWheelchair: u32 = 12;
const kDefaultPedestrian_MaxHikingDifficulty: u8 = 1;
const kDefaultPedestrian_ModeFactor: f32 = 1.5;
const kDefaultPedestrian_ManeuverPenalty: f32 = 5.0;
const kDefaultPedestrian_GatePenalty: f32 = 10.0;
const kDefaultPedestrian_WalkwayFactor: f32 = 1.0;
const kDefaultPedestrian_SideWalkFactor: f32 = 1.0;
const kDefaultPedestrian_AlleyFactor: f32 = 2.0;
const kDefaultPedestrian_DrivewayFactor: f32 = 5.0;
const kDefaultPedestrian_FerryCost: f32 = 300.0;
const kDefaultPedestrian_CountryCrossingCost: f32 = 600.0;
const kDefaultPedestrian_CountryCrossingPenalty: f32 = 0.0;
const kDefaultPedestrian_UseFerry: f32 = 1.0;
const kDefaultPedestrian_UseLivingStreets: f32 = 0.6;
const kDefaultPedestrian_TransitStartEndMaxDistance: u32 = 2415;
const kDefaultPedestrian_TransitTransferMaxDistance: u32 = 805;
const kDefaultPedestrian_ServicePenalty: f32 = 0.0;
const kDefaultPedestrian_ServiceFactor: f32 = 1.0;

// Bicycle defaults
const kDefaultBicycle_ManeuverPenalty: f32 = 5.0;
const kDefaultBicycle_AlleyPenalty: f32 = 60.0;
const kDefaultBicycle_GateCost: f32 = 30.0;
const kDefaultBicycle_GatePenalty: f32 = 300.0;
const kDefaultBicycle_PrivateAccessPenalty: f32 = 450.0;
const kDefaultBicycle_FerryCost: f32 = 300.0;
const kDefaultBicycle_CountryCrossingCost: f32 = 600.0;
const kDefaultBicycle_CountryCrossingPenalty: f32 = 0.0;
const kDefaultBicycle_UseRoad: f32 = 0.25;
const kDefaultBicycle_UseFerry: f32 = 0.5;
const kDefaultBicycle_UseHills: f32 = 0.25;
const kDefaultBicycle_AvoidBadSurfaces: f32 = 0.25;
const kDefaultBicycle_UseLivingStreets: f32 = 0.5;
const kDefaultBicycle_StepsFactor: f32 = 8.0;
const kDefaultBicycle_ServicePenalty: f32 = 15.0;
const kDefaultBicycle_BicycleType: &str = "hybrid";
const kDefaultBicycle_CyclingSpeed: [f32; 4] = [25.0, 20.0, 18.0, 16.0];

// Truck defaults
const kDefaultTruck_ManeuverPenalty: f32 = 5.0;
const kDefaultTruck_DestinationOnlyPenalty: f32 = 600.0;
const kDefaultTruck_AlleyPenalty: f32 = 5.0;
const kDefaultTruck_GateCost: f32 = 30.0;
const kDefaultTruck_GatePenalty: f32 = 300.0;
const kDefaultTruck_PrivateAccessPenalty: f32 = 450.0;
const kDefaultTruck_TollBoothCost: f32 = 15.0;
const kDefaultTruck_TollBoothPenalty: f32 = 0.0;
const kDefaultTruck_CountryCrossingCost: f32 = 600.0;
const kDefaultTruck_CountryCrossingPenalty: f32 = 0.0;
const kDefaultTruck_LowClassPenalty: f32 = 15.0;
const kDefaultTruck_TruckWeight: f32 = 21.77;
const kDefaultTruck_TruckAxleLoad: f32 = 9.07;
const kDefaultTruck_TruckAxles: u32 = 5;
const kDefaultTruck_TruckHeight: f32 = 4.11;
const kDefaultTruck_TruckWidth: f32 = 2.6;
const kDefaultTruck_TruckLength: f32 = 21.64;
const kDefaultTruck_UseTracks: f32 = 0.0;
const kDefaultTruck_UseLivingStreets: f32 = 0.0;
const kDefaultTruck_ServicePenalty: f32 = 0.0;
const kDefaultTruck_ServiceFactor: f32 = 1.0;

// Transit defaults
const kDefaultTransit_ModeFactor: f32 = 1.0;
const kDefaultTransit_TransferCost: f32 = 15.0;
const kDefaultTransit_TransferPenalty: f32 = 300.0;
const kDefaultTransit_UseBus: f32 = 0.3;
const kDefaultTransit_UseRail: f32 = 0.6;
const kDefaultTransit_UseTransfers: f32 = 0.3;

struct NeverActive;
impl ConditionalEvaluator for NeverActive {
    fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
        false
    }
}

/// The costing part of `ParseApi`: read the costing type and parse every costing it needs.
fn get_request(request_str: &str) -> Options {
    let doc: Value = serde_json::from_str(request_str).expect("valid json");
    let costing_str = doc.get("costing").and_then(Value::as_str).unwrap_or("");
    let mut options = Options {
        costing_type: costing_enum_parse(costing_str).expect("known costing") as i32,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings)
        .expect("costing parses");
    options
}

fn costing_options(costing_type: Type, request_str: &str) -> CostingOptions {
    let options = get_request(request_str);
    options
        .costings
        .get(&(costing_type as i32))
        .expect("costing parsed")
        .options()
        .clone()
}

fn get_costing_str(costing: Type) -> &'static str {
    costing_enum_name(costing)
}

/// `std::to_string(float)`.
fn to_string_f(v: f32) -> String {
    format!("{:.6}", f64::from(v))
}

fn request_str(parent_key: &str, key: &str, value: &str) -> String {
    format!(
        r#"{{"costing":"{parent_key}","costing_options":{{"{parent_key}":{{"{key}":{value}}}}}}}"#
    )
}

fn request_str_sibling(
    parent_key: &str,
    sibling_key: &str,
    sibling_value: &str,
    key: &str,
    value: &str,
) -> String {
    format!(
        r#"{{"costing":"{parent_key}","costing_options":{{"{parent_key}":{{"{sibling_key}":"{sibling_value}","{key}":{value}}}}}}}"#
    )
}

macro_rules! float_test {
    ($name:ident, $key:literal, $get:expr) => {
        fn $name(
            costing_type: Type,
            specified_value: impl Into<f64>,
            expected_value: impl Into<f64>,
        ) {
            let specified_value = specified_value.into() as f32;
            let expected_value = expected_value.into() as f32;
            let costing_str = get_costing_str(costing_type);
            let options = costing_options(
                costing_type,
                &request_str(costing_str, $key, &to_string_f(specified_value)),
            );
            let get: fn(&CostingOptions) -> f32 = $get;
            assert_eq!(
                get(&options),
                expected_value,
                "incorrect {} for {costing_str} ({specified_value})",
                $key
            );
        }
    };
}

/// The implicit C++ conversion of an `int`, `uint32_t` or `float` argument to `uint32_t`.
trait UintArg {
    fn to_u32(self) -> u32;
}
impl UintArg for i32 {
    fn to_u32(self) -> u32 {
        self as u32
    }
}
impl UintArg for u32 {
    fn to_u32(self) -> u32 {
        self
    }
}
impl UintArg for f32 {
    fn to_u32(self) -> u32 {
        self as u32
    }
}

macro_rules! uint_test {
    ($name:ident, $key:literal, $get:expr) => {
        fn $name(costing_type: Type, specified_value: impl UintArg, expected_value: impl UintArg) {
            let specified_value = specified_value.to_u32();
            let expected_value = expected_value.to_u32();
            let costing_str = get_costing_str(costing_type);
            let options = costing_options(
                costing_type,
                &request_str(costing_str, $key, &specified_value.to_string()),
            );
            let get: fn(&CostingOptions) -> u32 = $get;
            assert_eq!(
                get(&options),
                expected_value,
                "incorrect {} for {costing_str} ({specified_value})",
                $key
            );
        }
    };
}

macro_rules! bool_test {
    ($name:ident, $key:literal, $get:expr) => {
        fn $name(costing_type: Type, specified_value: bool, expected_value: bool) {
            let costing_str = get_costing_str(costing_type);
            let options = costing_options(
                costing_type,
                &request_str(
                    costing_str,
                    $key,
                    if specified_value { "true" } else { "false" },
                ),
            );
            let get: fn(&CostingOptions) -> bool = $get;
            assert_eq!(get(&options), expected_value, "incorrect {}", $key);
        }
    };
}

macro_rules! float_sibling_test {
    ($name:ident, $sibling:literal, $key:literal, $get:expr) => {
        fn $name(
            costing_type: Type,
            transport_type: &str,
            specified_value: impl Into<f64>,
            expected_value: impl Into<f64>,
        ) {
            let specified_value = specified_value.into() as f32;
            let expected_value = expected_value.into() as f32;
            let costing_str = get_costing_str(costing_type);
            let options = costing_options(
                costing_type,
                &request_str_sibling(
                    costing_str,
                    $sibling,
                    transport_type,
                    $key,
                    &to_string_f(specified_value),
                ),
            );
            let get: fn(&CostingOptions) -> f32 = $get;
            assert_eq!(
                get(&options),
                expected_value,
                "incorrect {} for {transport_type} ({specified_value})",
                $key
            );
        }
    };
}

macro_rules! uint_sibling_test {
    ($name:ident, $sibling:literal, $key:literal, $get:expr) => {
        fn $name(
            costing_type: Type,
            transport_type: &str,
            specified_value: impl UintArg,
            expected_value: impl UintArg,
        ) {
            let specified_value = specified_value.to_u32();
            let expected_value = expected_value.to_u32();
            let costing_str = get_costing_str(costing_type);
            let options = costing_options(
                costing_type,
                &request_str_sibling(
                    costing_str,
                    $sibling,
                    transport_type,
                    $key,
                    &specified_value.to_string(),
                ),
            );
            let get: fn(&CostingOptions) -> u32 = $get;
            assert_eq!(
                get(&options),
                expected_value,
                "incorrect {} for {transport_type} ({specified_value})",
                $key
            );
        }
    };
}

fn test_transport_type_parsing(
    costing_type: Type,
    key: &str,
    specified_value: &str,
    expected_value: &str,
) {
    let costing_str = get_costing_str(costing_type);
    let options = costing_options(
        costing_type,
        &request_str(costing_str, key, &format!("\"{specified_value}\"")),
    );
    assert_eq!(options.transport_type(), expected_value, "incorrect {key}");
}

float_test!(test_maneuver_penalty_parsing, "maneuver_penalty", |o| o
    .maneuver_penalty());
float_test!(
    test_destination_only_penalty_parsing,
    "destination_only_penalty",
    |o| o.destination_only_penalty()
);
float_test!(test_gate_cost_parsing, "gate_cost", |o| o.gate_cost());
float_test!(test_gate_penalty_parsing, "gate_penalty", |o| o
    .gate_penalty());
float_test!(
    test_private_access_penalty_parsing,
    "private_access_penalty",
    |o| o.private_access_penalty()
);
float_test!(test_toll_booth_cost_parsing, "toll_booth_cost", |o| o
    .toll_booth_cost());
float_test!(test_toll_booth_penalty_parsing, "toll_booth_penalty", |o| o
    .toll_booth_penalty());
float_test!(test_alley_penalty_parsing, "alley_penalty", |o| o
    .alley_penalty());
float_test!(
    test_country_crossing_cost_parsing,
    "country_crossing_cost",
    |o| o.country_crossing_cost()
);
float_test!(
    test_country_crossing_penalty_parsing,
    "country_crossing_penalty",
    |o| o.country_crossing_penalty()
);
float_test!(test_ferry_cost_parsing, "ferry_cost", |o| o.ferry_cost());
float_test!(test_use_ferry_parsing, "use_ferry", |o| o.use_ferry());
float_test!(test_use_highways_parsing, "use_highways", |o| o
    .use_highways());
float_test!(test_use_tolls_parsing, "use_tolls", |o| o.use_tolls());
float_test!(test_use_tracks_parsing, "use_tracks", |o| o.use_tracks());
float_test!(test_use_living_streets_parsing, "use_living_streets", |o| o
    .use_living_streets());
float_test!(test_use_hills_parsing, "use_hills", |o| o.use_hills());
float_test!(test_use_primary_parsing, "use_primary", |o| o.use_primary());
float_test!(test_top_speed_parsing, "top_speed", |o| o.top_speed());
float_test!(test_use_trails_parsing, "use_trails", |o| o.use_trails());
uint_sibling_test!(test_max_distance_parsing, "type", "max_distance", |o| o
    .max_distance());
float_sibling_test!(test_walking_speed_parsing, "type", "walking_speed", |o| o
    .walking_speed());
float_sibling_test!(
    test_cycling_speed_parsing,
    "bicycle_type",
    "cycling_speed",
    |o| o.cycling_speed()
);
float_sibling_test!(test_step_penalty_parsing, "type", "step_penalty", |o| o
    .step_penalty());
uint_sibling_test!(test_max_grade_parsing, "type", "max_grade", |o| o
    .max_grade());
uint_test!(
    test_max_hiking_difficulty_parsing,
    "max_hiking_difficulty",
    |o| o.max_hiking_difficulty()
);
float_test!(test_mode_factor_parsing, "mode_factor", |o| o.mode_factor());
float_test!(test_walkway_factor_parsing, "walkway_factor", |o| o
    .walkway_factor());
float_test!(test_sidewalk_factor_parsing, "sidewalk_factor", |o| o
    .sidewalk_factor());
float_test!(test_alley_factor_parsing, "alley_factor", |o| o
    .alley_factor());
float_test!(test_driveway_factor_parsing, "driveway_factor", |o| o
    .driveway_factor());
float_test!(test_use_roads_parsing, "use_roads", |o| o.use_roads());
float_test!(test_avoid_bad_surfaces_parsing, "avoid_bad_surfaces", |o| o
    .avoid_bad_surfaces());
float_test!(test_steps_factor_parsing, "steps_factor", |o| o
    .steps_factor());
uint_test!(
    test_transit_start_end_max_distance_parsing,
    "transit_start_end_max_distance",
    |o| o.transit_start_end_max_distance()
);
uint_test!(
    test_transit_transfer_max_distance_parsing,
    "transit_transfer_max_distance",
    |o| o.transit_transfer_max_distance()
);
float_test!(test_low_class_penalty_parsing, "low_class_penalty", |o| o
    .low_class_penalty());
float_test!(test_weight_parsing, "weight", |o| o.weight());
float_test!(test_axle_load_parsing, "axle_load", |o| o.axle_load());
uint_test!(test_axle_count_parsing, "axle_count", |o| o.axle_count);
float_test!(test_height_parsing, "height", |o| o.height());
float_test!(test_width_parsing, "width", |o| o.width());
float_test!(test_length_parsing, "length", |o| o.length());
float_test!(test_use_bus_parsing, "use_bus", |o| o.use_bus());
float_test!(test_use_rail_parsing, "use_rail", |o| o.use_rail());
float_test!(test_use_transfers_parsing, "use_transfers", |o| o
    .use_transfers());
float_test!(test_transfer_cost_parsing, "transfer_cost", |o| o
    .transfer_cost());
float_test!(test_transfer_penalty_parsing, "transfer_penalty", |o| o
    .transfer_penalty());
bool_test!(test_hazmat_parsing, "hazmat", |o| o.hazmat);
bool_test!(test_wheelchair_parsing, "wheelchair", |o| o.wheelchair);
bool_test!(test_bicycle_parsing, "bicycle", |o| o.bicycle);
float_test!(test_service_penalty_parsing, "service_penalty", |o| o
    .service_penalty());
float_test!(test_service_factor_parsing, "service_factor", |o| o
    .service_factor());
float_test!(test_closure_factor_parsing, "closure_factor", |o| o
    .closure_factor());

fn filter_request_str(
    costing: &str,
    filter_type: &str,
    filter_action: FilterAction,
    filter_ids: &[&str],
) -> String {
    let ids = filter_ids
        .iter()
        .map(|id| format!("\"{id}\""))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"costing":"{costing}","costing_options":{{"{costing}":{{"filters":{{"{filter_type}":{{"action":"{}","ids":[{ids}]}}}}}}}}}}"#,
        filter_action.as_str_name()
    )
}

macro_rules! filter_test {
    ($name:ident, $filter_type:literal, $action:ident, $ids:ident) => {
        fn $name(costing_type: Type, filter_action: FilterAction, filter_ids: &[&str]) {
            let costing_str = get_costing_str(costing_type);
            let options = costing_options(
                costing_type,
                &filter_request_str(costing_str, $filter_type, filter_action, filter_ids),
            );
            assert_eq!(
                options.$action,
                filter_action as i32,
                "incorrect {}",
                stringify!($action)
            );
            assert!(
                !options.$ids.is_empty(),
                "string values not found in pbf for key={}",
                stringify!($ids)
            );
            assert_eq!(options.$ids, filter_ids, "incorrect {}", stringify!($ids));
        }
    };
}

filter_test!(
    test_filter_stop_parsing,
    "stops",
    filter_stop_action,
    filter_stop_ids
);
filter_test!(
    test_filter_route_parsing,
    "routes",
    filter_route_action,
    filter_route_ids
);
filter_test!(
    test_filter_operator_parsing,
    "operators",
    filter_operator_action,
    filter_operator_ids
);

fn default_options(costing_type: Type) -> CostingOptions {
    costing_options(
        costing_type,
        &format!(r#"{{"costing":"{}"}}"#, get_costing_str(costing_type)),
    )
}

fn check_default_base_auto_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(o.maneuver_penalty(), kDefaultAuto_ManeuverPenalty);
    assert_eq!(
        o.destination_only_penalty(),
        kDefaultAuto_DestinationOnlyPenalty
    );
    assert_eq!(o.gate_cost(), kDefaultAuto_GateCost);
    assert_eq!(o.gate_penalty(), kDefaultAuto_GatePenalty);
    assert_eq!(
        o.private_access_penalty(),
        kDefaultAuto_PrivateAccessPenalty
    );
    assert_eq!(o.toll_booth_cost(), kDefaultAuto_TollBoothCost);
    assert_eq!(o.toll_booth_penalty(), kDefaultAuto_TollBoothPenalty);
    assert_eq!(o.alley_penalty(), kDefaultAuto_AlleyPenalty);
    assert_eq!(o.country_crossing_cost(), kDefaultAuto_CountryCrossingCost);
    assert_eq!(
        o.country_crossing_penalty(),
        kDefaultAuto_CountryCrossingPenalty
    );
    assert_eq!(o.ferry_cost(), kDefaultAuto_FerryCost);
    assert_eq!(o.use_ferry(), kDefaultAuto_UseFerry);
    assert_eq!(o.use_highways(), kDefaultAuto_UseHighways);
    assert_eq!(o.use_tolls(), kDefaultAuto_UseTolls);
    assert_eq!(o.use_tracks(), kDefaultAuto_UseTracks);
    assert_eq!(o.use_living_streets(), kDefaultAuto_UseLivingStreets);
    assert_eq!(o.service_penalty(), kDefaultAuto_ServicePenalty);
    assert_eq!(o.service_factor(), kDefaultAuto_ServiceFactor);
}

fn check_default_motor_scooter_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(o.maneuver_penalty(), kDefaultMotorScooter_ManeuverPenalty);
    assert_eq!(
        o.destination_only_penalty(),
        kDefaultMotorScooter_DestinationOnlyPenalty
    );
    assert_eq!(o.gate_cost(), kDefaultMotorScooter_GateCost);
    assert_eq!(o.gate_penalty(), kDefaultMotorScooter_GatePenalty);
    assert_eq!(
        o.private_access_penalty(),
        kDefaultMotorScooter_PrivateAccessPenalty
    );
    assert_eq!(o.alley_penalty(), kDefaultMotorScooter_AlleyPenalty);
    assert_eq!(
        o.country_crossing_cost(),
        kDefaultMotorScooter_CountryCrossingCost
    );
    assert_eq!(
        o.country_crossing_penalty(),
        kDefaultMotorScooter_CountryCrossingPenalty
    );
    assert_eq!(o.ferry_cost(), kDefaultMotorScooter_FerryCost);
    assert_eq!(o.use_ferry(), kDefaultMotorScooter_UseFerry);
    assert_eq!(o.top_speed(), kDefaultMotorScooter_TopSpeed as f32);
    assert_eq!(o.use_hills(), kDefaultMotorScooter_UseHills);
    assert_eq!(o.use_primary(), kDefaultMotorScooter_UsePrimary);
    assert_eq!(
        o.use_living_streets(),
        kDefaultMotorScooter_UseLivingStreets
    );
    assert_eq!(o.service_penalty(), kDefaultMotorScooter_ServicePenalty);
    assert_eq!(o.service_factor(), kDefaultMotorcycle_ServiceFactor);
}

fn check_default_motorcycle_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(o.maneuver_penalty(), kDefaultMotorcycle_ManeuverPenalty);
    assert_eq!(
        o.destination_only_penalty(),
        kDefaultMotorcycle_DestinationOnlyPenalty
    );
    assert_eq!(o.gate_cost(), kDefaultMotorcycle_GateCost);
    assert_eq!(o.gate_penalty(), kDefaultMotorcycle_GatePenalty);
    assert_eq!(
        o.private_access_penalty(),
        kDefaultMotorcycle_PrivateAccessPenalty
    );
    assert_eq!(o.alley_penalty(), kDefaultMotorcycle_AlleyPenalty);
    assert_eq!(
        o.country_crossing_cost(),
        kDefaultMotorcycle_CountryCrossingCost
    );
    assert_eq!(
        o.country_crossing_penalty(),
        kDefaultMotorcycle_CountryCrossingPenalty
    );
    assert_eq!(o.ferry_cost(), kDefaultMotorcycle_FerryCost);
    assert_eq!(o.use_ferry(), kDefaultMotorcycle_UseFerry);
    assert_eq!(o.use_trails(), kDefaultMotorcycle_UseTrails);
    assert_eq!(o.use_living_streets(), kDefaultMotorcycle_UseLivingStreets);
    assert_eq!(o.service_penalty(), kDefaultMotorcycle_ServicePenalty);
    assert_eq!(o.service_factor(), kDefaultMotorcycle_ServiceFactor);
}

fn check_default_pedestrian_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(o.transport_type(), "foot");
    assert_eq!(o.maneuver_penalty(), kDefaultPedestrian_ManeuverPenalty);
    assert_eq!(o.gate_penalty(), kDefaultPedestrian_GatePenalty);
    assert_eq!(
        o.country_crossing_cost(),
        kDefaultPedestrian_CountryCrossingCost
    );
    assert_eq!(
        o.country_crossing_penalty(),
        kDefaultPedestrian_CountryCrossingPenalty
    );
    assert_eq!(o.ferry_cost(), kDefaultPedestrian_FerryCost);
    assert_eq!(o.use_ferry(), kDefaultPedestrian_UseFerry);
    assert_eq!(o.max_distance(), kDefaultPedestrian_MaxDistanceFoot);
    assert_eq!(o.walking_speed(), kDefaultPedestrian_SpeedFoot);
    assert_eq!(o.step_penalty(), kDefaultPedestrian_StepPenaltyFoot);
    assert_eq!(o.max_grade(), kDefaultPedestrian_MaxGradeFoot);
    assert_eq!(
        o.max_hiking_difficulty(),
        u32::from(kDefaultPedestrian_MaxHikingDifficulty)
    );
    assert_eq!(o.mode_factor(), kDefaultPedestrian_ModeFactor);
    assert_eq!(o.walkway_factor(), kDefaultPedestrian_WalkwayFactor);
    assert_eq!(o.sidewalk_factor(), kDefaultPedestrian_SideWalkFactor);
    assert_eq!(o.alley_factor(), kDefaultPedestrian_AlleyFactor);
    assert_eq!(o.driveway_factor(), kDefaultPedestrian_DrivewayFactor);
    assert_eq!(o.use_living_streets(), kDefaultPedestrian_UseLivingStreets);
    assert_eq!(o.service_penalty(), kDefaultPedestrian_ServicePenalty);
    assert_eq!(o.service_factor(), kDefaultPedestrian_ServiceFactor);
    assert_eq!(
        o.transit_start_end_max_distance(),
        kDefaultPedestrian_TransitStartEndMaxDistance
    );
    assert_eq!(
        o.transit_transfer_max_distance(),
        kDefaultPedestrian_TransitTransferMaxDistance
    );
}

fn check_default_bicycle_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(o.transport_type(), kDefaultBicycle_BicycleType);
    assert_eq!(o.maneuver_penalty(), kDefaultBicycle_ManeuverPenalty);
    assert_eq!(o.alley_penalty(), kDefaultBicycle_AlleyPenalty);
    assert_eq!(o.gate_cost(), kDefaultBicycle_GateCost);
    assert_eq!(o.gate_penalty(), kDefaultBicycle_GatePenalty);
    assert_eq!(
        o.private_access_penalty(),
        kDefaultBicycle_PrivateAccessPenalty
    );
    assert_eq!(
        o.country_crossing_cost(),
        kDefaultBicycle_CountryCrossingCost
    );
    assert_eq!(
        o.country_crossing_penalty(),
        kDefaultBicycle_CountryCrossingPenalty
    );
    assert_eq!(o.ferry_cost(), kDefaultBicycle_FerryCost);
    assert_eq!(o.use_ferry(), kDefaultBicycle_UseFerry);
    assert_eq!(o.use_roads(), kDefaultBicycle_UseRoad);
    assert_eq!(o.use_hills(), kDefaultBicycle_UseHills);
    assert_eq!(o.avoid_bad_surfaces(), kDefaultBicycle_AvoidBadSurfaces);
    assert_eq!(o.use_living_streets(), kDefaultBicycle_UseLivingStreets);
    assert_eq!(o.steps_factor(), kDefaultBicycle_StepsFactor);
    assert_eq!(o.service_penalty(), kDefaultBicycle_ServicePenalty);
    assert_eq!(
        o.cycling_speed(),
        kDefaultBicycle_CyclingSpeed[BicycleType::Hybrid.0 as usize]
    );
}

fn check_default_truck_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(o.maneuver_penalty(), kDefaultTruck_ManeuverPenalty);
    assert_eq!(
        o.destination_only_penalty(),
        kDefaultTruck_DestinationOnlyPenalty
    );
    assert_eq!(o.alley_penalty(), kDefaultTruck_AlleyPenalty);
    assert_eq!(o.gate_cost(), kDefaultTruck_GateCost);
    assert_eq!(o.gate_penalty(), kDefaultTruck_GatePenalty);
    assert_eq!(
        o.private_access_penalty(),
        kDefaultTruck_PrivateAccessPenalty
    );
    assert_eq!(o.toll_booth_cost(), kDefaultTruck_TollBoothCost);
    assert_eq!(o.toll_booth_penalty(), kDefaultTruck_TollBoothPenalty);
    assert_eq!(o.country_crossing_cost(), kDefaultTruck_CountryCrossingCost);
    assert_eq!(
        o.country_crossing_penalty(),
        kDefaultTruck_CountryCrossingPenalty
    );
    assert_eq!(o.low_class_penalty(), kDefaultTruck_LowClassPenalty);
    assert!(!o.hazmat);
    assert_eq!(o.weight(), kDefaultTruck_TruckWeight);
    assert_eq!(o.axle_load(), kDefaultTruck_TruckAxleLoad);
    assert_eq!(o.axle_count, kDefaultTruck_TruckAxles);
    assert_eq!(o.height(), kDefaultTruck_TruckHeight);
    assert_eq!(o.width(), kDefaultTruck_TruckWidth);
    assert_eq!(o.length(), kDefaultTruck_TruckLength);
    assert_eq!(o.use_tracks(), kDefaultTruck_UseTracks);
    assert_eq!(o.use_living_streets(), kDefaultTruck_UseLivingStreets);
    assert_eq!(o.service_penalty(), kDefaultTruck_ServicePenalty);
    assert_eq!(o.service_factor(), kDefaultTruck_ServiceFactor);
}

fn check_default_transit_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(o.mode_factor(), kDefaultTransit_ModeFactor);
    assert!(!o.wheelchair);
    assert!(!o.bicycle);
    assert_eq!(o.use_bus(), kDefaultTransit_UseBus);
    assert_eq!(o.use_rail(), kDefaultTransit_UseRail);
    assert_eq!(o.use_transfers(), kDefaultTransit_UseTransfers);
    assert_eq!(o.transfer_cost(), kDefaultTransit_TransferCost);
    assert_eq!(o.transfer_penalty(), kDefaultTransit_TransferPenalty);
}

fn check_default_base_cost_options(costing_type: Type) {
    let o = default_options(costing_type);
    assert_eq!(
        o.closure_factor(),
        kDefaultClosureFactor,
        "{} closure_factor",
        get_costing_str(costing_type)
    );
}

fn get_all_motor_costings() -> Vec<Type> {
    vec![
        Type::Auto,
        Type::Bicycle,
        Type::Bus,
        Type::Taxi,
        Type::MotorScooter,
        Type::Pedestrian,
        Type::Truck,
        Type::Motorcycle,
    ]
}

fn get_base_auto_costing_list() -> Vec<Type> {
    vec![Type::Auto, Type::Bus, Type::Taxi]
}

/// `HierarchyTest::doTest`: with hierarchy pruning disabled every limit stays unlimited.
fn hierarchy_test(costing_type: Type) {
    let mut options = Options::default();
    options
        .costings
        .entry(costing_type as i32)
        .or_default()
        .mutable_options()
        .disable_hierarchy_pruning = true;
    options.costing_type = costing_type as i32;
    let mut warnings = Vec::new();
    parse_costing_options(
        &Value::Null,
        "/costing_options",
        &mut options,
        &mut warnings,
    )
    .expect("costing parses");
    let (mode_costing, travel_mode) = CostFactory::new(Arc::new(NeverActive))
        .create_mode_costing(&options)
        .expect("mode costing");
    let costing = mode_costing[travel_mode.0 as usize]
        .as_ref()
        .expect("costing for the travel mode");
    for hierarchy in costing.base().hierarchy_limits() {
        assert_eq!(hierarchy.max_up_transitions, K_UNLIMITED_TRANSITIONS);
    }
}

#[test]
fn hierarchy_test_test_disable_hierarchy() {
    for costing in [
        Type::Auto,
        Type::Bus,
        Type::MotorScooter,
        Type::Truck,
        Type::Motorcycle,
        Type::Taxi,
    ] {
        hierarchy_test(costing);
    }
}

#[test]
fn parse_request_test_default_base_auto_cost_options() {
    for costing in get_base_auto_costing_list() {
        check_default_base_auto_cost_options(costing);
    }
}

#[test]
fn parse_request_test_default_motor_scooter_cost_options() {
    check_default_motor_scooter_cost_options(Type::MotorScooter);
}

#[test]
fn parse_request_test_default_motorcycle_cost_options() {
    check_default_motorcycle_cost_options(Type::Motorcycle);
}

#[test]
fn parse_request_test_default_pedestrian_cost_options() {
    check_default_pedestrian_cost_options(Type::Pedestrian);
}

#[test]
fn parse_request_test_default_bicycle_cost_options() {
    check_default_bicycle_cost_options(Type::Bicycle);
}

#[test]
fn parse_request_test_default_truck_cost_options() {
    check_default_truck_cost_options(Type::Truck);
}

#[test]
fn parse_request_test_default_transit_cost_options() {
    check_default_transit_cost_options(Type::Transit);
}

#[test]
fn parse_request_test_default_base_cost_options() {
    for costing in get_all_motor_costings() {
        check_default_base_cost_options(costing);
    }
}

#[test]
fn parse_request_test_transport_type() {
    let mut transport_type_key = "type";

    let mut costing = Type::Pedestrian;
    let mut lowered = vec!["foot", "wheelchair", "blind"];
    for (transport_type_value, expected) in
        ["Foot", "Wheelchair", "Blind"].into_iter().zip(&lowered)
    {
        test_transport_type_parsing(costing, transport_type_key, transport_type_value, expected);
    }

    costing = Type::Bicycle;
    transport_type_key = "bicycle_type";
    lowered = vec!["road", "cross", "hybrid", "mountain"];
    for (transport_type_value, expected) in ["Road", "Cross", "hybrid", "Mountain"]
        .into_iter()
        .zip(&lowered)
    {
        test_transport_type_parsing(costing, transport_type_key, transport_type_value, expected);
    }
}

#[test]
fn parse_request_test_maneuver_penalty() {
    let mut default_value = (kDefaultAuto_ManeuverPenalty) as f32;
    for costing in get_base_auto_costing_list() {
        test_maneuver_penalty_parsing(costing, default_value, default_value);
        test_maneuver_penalty_parsing(costing, 2.0f32, 2.0f32);
        test_maneuver_penalty_parsing(costing, 30.0f32, 30.0f32);
        test_maneuver_penalty_parsing(costing, -2.0f32, default_value);
        test_maneuver_penalty_parsing(costing, 50000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_ManeuverPenalty;
    test_maneuver_penalty_parsing(costing, default_value, default_value);
    test_maneuver_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_maneuver_penalty_parsing(costing, 30.0f32, 30.0f32);
    test_maneuver_penalty_parsing(costing, -2.0f32, default_value);
    test_maneuver_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_ManeuverPenalty;
    test_maneuver_penalty_parsing(costing, default_value, default_value);
    test_maneuver_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_maneuver_penalty_parsing(costing, 30.0f32, 30.0f32);
    test_maneuver_penalty_parsing(costing, -2.0f32, default_value);
    test_maneuver_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Pedestrian;
    default_value = kDefaultPedestrian_ManeuverPenalty;
    test_maneuver_penalty_parsing(costing, default_value, default_value);
    test_maneuver_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_maneuver_penalty_parsing(costing, 30.0f32, 30.0f32);
    test_maneuver_penalty_parsing(costing, -2.0f32, default_value);
    test_maneuver_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_ManeuverPenalty;
    test_maneuver_penalty_parsing(costing, default_value, default_value);
    test_maneuver_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_maneuver_penalty_parsing(costing, 30.0f32, 30.0f32);
    test_maneuver_penalty_parsing(costing, -2.0f32, default_value);
    test_maneuver_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_ManeuverPenalty;
    test_maneuver_penalty_parsing(costing, default_value, default_value);
    test_maneuver_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_maneuver_penalty_parsing(costing, 10.0f32, 10.0f32);
    test_maneuver_penalty_parsing(costing, -2.0f32, default_value);
    test_maneuver_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_destination_only_penalty() {
    let mut default_value = (kDefaultAuto_DestinationOnlyPenalty) as f32;
    for costing in get_base_auto_costing_list() {
        test_destination_only_penalty_parsing(costing, default_value, default_value);
        test_destination_only_penalty_parsing(costing, 2.0f32, 2.0f32);
        test_destination_only_penalty_parsing(costing, 700.0f32, 700.0f32);
        test_destination_only_penalty_parsing(costing, -2.0f32, default_value);
        test_destination_only_penalty_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_DestinationOnlyPenalty;
    test_destination_only_penalty_parsing(costing, default_value, default_value);
    test_destination_only_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_destination_only_penalty_parsing(costing, 700.0f32, 700.0f32);
    test_destination_only_penalty_parsing(costing, -2.0f32, default_value);
    test_destination_only_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_DestinationOnlyPenalty;
    test_destination_only_penalty_parsing(costing, default_value, default_value);
    test_destination_only_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_destination_only_penalty_parsing(costing, 700.0f32, 700.0f32);
    test_destination_only_penalty_parsing(costing, -2.0f32, default_value);
    test_destination_only_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_DestinationOnlyPenalty;
    test_destination_only_penalty_parsing(costing, default_value, default_value);
    test_destination_only_penalty_parsing(costing, 300.0f32, 300.0f32);
    test_destination_only_penalty_parsing(costing, 700.0f32, 700.0f32);
    test_destination_only_penalty_parsing(costing, -2.0f32, default_value);
    test_destination_only_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_gate_cost() {
    let mut default_value = (kDefaultAuto_GateCost) as f32;
    for costing in get_base_auto_costing_list() {
        test_gate_cost_parsing(costing, default_value, default_value);
        test_gate_cost_parsing(costing, 2.0f32, 2.0f32);
        test_gate_cost_parsing(costing, 60.0f32, 60.0f32);
        test_gate_cost_parsing(costing, -2.0f32, default_value);
        test_gate_cost_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_GateCost;
    test_gate_cost_parsing(costing, default_value, default_value);
    test_gate_cost_parsing(costing, 2.0f32, 2.0f32);
    test_gate_cost_parsing(costing, 60.0f32, 60.0f32);
    test_gate_cost_parsing(costing, -2.0f32, default_value);
    test_gate_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_GateCost;
    test_gate_cost_parsing(costing, default_value, default_value);
    test_gate_cost_parsing(costing, 2.0f32, 2.0f32);
    test_gate_cost_parsing(costing, 60.0f32, 60.0f32);
    test_gate_cost_parsing(costing, -2.0f32, default_value);
    test_gate_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_GateCost;
    test_gate_cost_parsing(costing, default_value, default_value);
    test_gate_cost_parsing(costing, 15.0f32, 15.0f32);
    test_gate_cost_parsing(costing, 60.0f32, 60.0f32);
    test_gate_cost_parsing(costing, -2.0f32, default_value);
    test_gate_cost_parsing(costing, 50000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_GateCost;
    test_gate_cost_parsing(costing, default_value, default_value);
    test_gate_cost_parsing(costing, 15.0f32, 15.0f32);
    test_gate_cost_parsing(costing, 60.0f32, 60.0f32);
    test_gate_cost_parsing(costing, -2.0f32, default_value);
    test_gate_cost_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_gate_penalty() {
    let mut default_value = (kDefaultAuto_GatePenalty) as f32;
    for costing in get_base_auto_costing_list() {
        test_gate_penalty_parsing(costing, default_value, default_value);
        test_gate_penalty_parsing(costing, 2.0f32, 2.0f32);
        test_gate_penalty_parsing(costing, 60.0f32, 60.0f32);
        test_gate_penalty_parsing(costing, -2.0f32, default_value);
        test_gate_penalty_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_GatePenalty;
    test_gate_penalty_parsing(costing, default_value, default_value);
    test_gate_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_gate_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_gate_penalty_parsing(costing, -2.0f32, default_value);
    test_gate_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_GatePenalty;
    test_gate_penalty_parsing(costing, default_value, default_value);
    test_gate_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_gate_penalty_parsing(costing, 600.0f32, 600.0f32);
    test_gate_penalty_parsing(costing, -2.0f32, default_value);
    test_gate_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Pedestrian;
    default_value = kDefaultPedestrian_GatePenalty;
    test_gate_penalty_parsing(costing, default_value, default_value);
    test_gate_penalty_parsing(costing, 5.0f32, 5.0f32);
    test_gate_penalty_parsing(costing, 20.0f32, 20.0f32);
    test_gate_penalty_parsing(costing, -2.0f32, default_value);
    test_gate_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_GatePenalty;
    test_gate_penalty_parsing(costing, default_value, default_value);
    test_gate_penalty_parsing(costing, 150.0f32, 150.0f32);
    test_gate_penalty_parsing(costing, 600.0f32, 600.0f32);
    test_gate_penalty_parsing(costing, -2.0f32, default_value);
    test_gate_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_GatePenalty;
    test_gate_penalty_parsing(costing, default_value, default_value);
    test_gate_penalty_parsing(costing, 150.0f32, 150.0f32);
    test_gate_penalty_parsing(costing, 600.0f32, 600.0f32);
    test_gate_penalty_parsing(costing, -2.0f32, default_value);
    test_gate_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_private_access_penalty() {
    let mut default_value = (kDefaultAuto_PrivateAccessPenalty) as f32;
    for costing in get_base_auto_costing_list() {
        test_private_access_penalty_parsing(costing, default_value, default_value);
        test_private_access_penalty_parsing(costing, 2.0f32, 2.0f32);
        test_private_access_penalty_parsing(costing, 60.0f32, 60.0f32);
        test_private_access_penalty_parsing(costing, -2.0f32, default_value);
        test_private_access_penalty_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_PrivateAccessPenalty;
    test_private_access_penalty_parsing(costing, default_value, default_value);
    test_private_access_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_private_access_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_private_access_penalty_parsing(costing, -2.0f32, default_value);
    test_private_access_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_PrivateAccessPenalty;
    test_private_access_penalty_parsing(costing, default_value, default_value);
    test_private_access_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_private_access_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_private_access_penalty_parsing(costing, -2.0f32, default_value);
    test_private_access_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_PrivateAccessPenalty;
    test_private_access_penalty_parsing(costing, default_value, default_value);
    test_private_access_penalty_parsing(costing, 15.0f32, 15.0f32);
    test_private_access_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_private_access_penalty_parsing(costing, -2.0f32, default_value);
    test_private_access_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_PrivateAccessPenalty;
    test_private_access_penalty_parsing(costing, default_value, default_value);
    test_private_access_penalty_parsing(costing, 15.0f32, 15.0f32);
    test_private_access_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_private_access_penalty_parsing(costing, -2.0f32, default_value);
    test_private_access_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_toll_booth_cost() {
    let mut default_value = (kDefaultAuto_TollBoothCost) as f32;
    for costing in get_base_auto_costing_list() {
        test_toll_booth_cost_parsing(costing, default_value, default_value);
        test_toll_booth_cost_parsing(costing, 2.0f32, 2.0f32);
        test_toll_booth_cost_parsing(costing, 60.0f32, 60.0f32);
        test_toll_booth_cost_parsing(costing, -2.0f32, default_value);
        test_toll_booth_cost_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_TollBoothCost;
    test_toll_booth_cost_parsing(costing, default_value, default_value);
    test_toll_booth_cost_parsing(costing, 2.0f32, 2.0f32);
    test_toll_booth_cost_parsing(costing, 20.0f32, 20.0f32);
    test_toll_booth_cost_parsing(costing, -2.0f32, default_value);
    test_toll_booth_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_TollBoothCost;
    test_toll_booth_cost_parsing(costing, default_value, default_value);
    test_toll_booth_cost_parsing(costing, 5.0f32, 5.0f32);
    test_toll_booth_cost_parsing(costing, 20.0f32, 20.0f32);
    test_toll_booth_cost_parsing(costing, -2.0f32, default_value);
    test_toll_booth_cost_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_toll_booth_penalty() {
    let mut default_value = (kDefaultAuto_TollBoothPenalty) as f32;
    for costing in get_base_auto_costing_list() {
        test_toll_booth_penalty_parsing(costing, default_value, default_value);
        test_toll_booth_penalty_parsing(costing, 2.0f32, 2.0f32);
        test_toll_booth_penalty_parsing(costing, 60.0f32, 60.0f32);
        test_toll_booth_penalty_parsing(costing, -2.0f32, default_value);
        test_toll_booth_penalty_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_TollBoothPenalty;
    test_toll_booth_penalty_parsing(costing, default_value, default_value);
    test_toll_booth_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_toll_booth_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_toll_booth_penalty_parsing(costing, -2.0f32, default_value);
    test_toll_booth_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_TollBoothPenalty;
    test_toll_booth_penalty_parsing(costing, default_value, default_value);
    test_toll_booth_penalty_parsing(costing, 0.0f32, 0.0f32);
    test_toll_booth_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_toll_booth_penalty_parsing(costing, -2.0f32, default_value);
    test_toll_booth_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_alley_penalty() {
    let mut default_value = (kDefaultAuto_AlleyPenalty) as f32;
    for costing in get_base_auto_costing_list() {
        test_alley_penalty_parsing(costing, default_value, default_value);
        test_alley_penalty_parsing(costing, 2.0f32, 2.0f32);
        test_alley_penalty_parsing(costing, 60.0f32, 60.0f32);
        test_alley_penalty_parsing(costing, -2.0f32, default_value);
        test_alley_penalty_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_AlleyPenalty;
    test_alley_penalty_parsing(costing, default_value, default_value);
    test_alley_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_alley_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_alley_penalty_parsing(costing, -2.0f32, default_value);
    test_alley_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_AlleyPenalty;
    test_alley_penalty_parsing(costing, default_value, default_value);
    test_alley_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_alley_penalty_parsing(costing, 10.0f32, 10.0f32);
    test_alley_penalty_parsing(costing, -2.0f32, default_value);
    test_alley_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_AlleyPenalty;
    test_alley_penalty_parsing(costing, default_value, default_value);
    test_alley_penalty_parsing(costing, 30.0f32, 30.0f32);
    test_alley_penalty_parsing(costing, 90.0f32, 90.0f32);
    test_alley_penalty_parsing(costing, -2.0f32, default_value);
    test_alley_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_AlleyPenalty;
    test_alley_penalty_parsing(costing, default_value, default_value);
    test_alley_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_alley_penalty_parsing(costing, 10.0f32, 10.0f32);
    test_alley_penalty_parsing(costing, -2.0f32, default_value);
    test_alley_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_country_crossing_cost() {
    let mut default_value = (kDefaultAuto_CountryCrossingCost) as f32;
    for costing in get_base_auto_costing_list() {
        test_country_crossing_cost_parsing(costing, default_value, default_value);
        test_country_crossing_cost_parsing(costing, 2.0f32, 2.0f32);
        test_country_crossing_cost_parsing(costing, 60.0f32, 60.0f32);
        test_country_crossing_cost_parsing(costing, -2.0f32, default_value);
        test_country_crossing_cost_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_CountryCrossingCost;
    test_country_crossing_cost_parsing(costing, default_value, default_value);
    test_country_crossing_cost_parsing(costing, 2.0f32, 2.0f32);
    test_country_crossing_cost_parsing(costing, 700.0f32, 700.0f32);
    test_country_crossing_cost_parsing(costing, -2.0f32, default_value);
    test_country_crossing_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_CountryCrossingCost;
    test_country_crossing_cost_parsing(costing, default_value, default_value);
    test_country_crossing_cost_parsing(costing, 2.0f32, 2.0f32);
    test_country_crossing_cost_parsing(costing, 700.0f32, 700.0f32);
    test_country_crossing_cost_parsing(costing, -2.0f32, default_value);
    test_country_crossing_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Pedestrian;
    default_value = kDefaultPedestrian_CountryCrossingCost;
    test_country_crossing_cost_parsing(costing, default_value, default_value);
    test_country_crossing_cost_parsing(costing, 2.0f32, 2.0f32);
    test_country_crossing_cost_parsing(costing, 700.0f32, 700.0f32);
    test_country_crossing_cost_parsing(costing, -2.0f32, default_value);
    test_country_crossing_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_CountryCrossingCost;
    test_country_crossing_cost_parsing(costing, default_value, default_value);
    test_country_crossing_cost_parsing(costing, 300.0f32, 300.0f32);
    test_country_crossing_cost_parsing(costing, 1200.0f32, 1200.0f32);
    test_country_crossing_cost_parsing(costing, -2.0f32, default_value);
    test_country_crossing_cost_parsing(costing, 50000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_CountryCrossingCost;
    test_country_crossing_cost_parsing(costing, default_value, default_value);
    test_country_crossing_cost_parsing(costing, 300.0f32, 300.0f32);
    test_country_crossing_cost_parsing(costing, 1200.0f32, 1200.0f32);
    test_country_crossing_cost_parsing(costing, -2.0f32, default_value);
    test_country_crossing_cost_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_country_crossing_penalty() {
    let mut default_value = (kDefaultAuto_CountryCrossingPenalty) as f32;
    for costing in get_base_auto_costing_list() {
        test_country_crossing_penalty_parsing(costing, default_value, default_value);
        test_country_crossing_penalty_parsing(costing, 2.0f32, 2.0f32);
        test_country_crossing_penalty_parsing(costing, 60.0f32, 60.0f32);
        test_country_crossing_penalty_parsing(costing, -2.0f32, default_value);
        test_country_crossing_penalty_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_CountryCrossingPenalty;
    test_country_crossing_penalty_parsing(costing, default_value, default_value);
    test_country_crossing_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_country_crossing_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_country_crossing_penalty_parsing(costing, -2.0f32, default_value);
    test_country_crossing_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_CountryCrossingPenalty;
    test_country_crossing_penalty_parsing(costing, default_value, default_value);
    test_country_crossing_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_country_crossing_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_country_crossing_penalty_parsing(costing, -2.0f32, default_value);
    test_country_crossing_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Pedestrian;
    default_value = kDefaultPedestrian_CountryCrossingPenalty;
    test_country_crossing_penalty_parsing(costing, default_value, default_value);
    test_country_crossing_penalty_parsing(costing, 2.0f32, 2.0f32);
    test_country_crossing_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_country_crossing_penalty_parsing(costing, -2.0f32, default_value);
    test_country_crossing_penalty_parsing(costing, 500000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_CountryCrossingPenalty;
    test_country_crossing_penalty_parsing(costing, default_value, default_value);
    test_country_crossing_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_country_crossing_penalty_parsing(costing, -2.0f32, default_value);
    test_country_crossing_penalty_parsing(costing, 50000.0f32, default_value);

    costing = Type::Truck;
    default_value = kDefaultTruck_CountryCrossingPenalty;
    test_country_crossing_penalty_parsing(costing, default_value, default_value);
    test_country_crossing_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_country_crossing_penalty_parsing(costing, -2.0f32, default_value);
    test_country_crossing_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_ferry_cost() {
    let mut default_value = (kDefaultAuto_FerryCost) as f32;
    for costing in get_base_auto_costing_list() {
        test_ferry_cost_parsing(costing, default_value, default_value);
        test_ferry_cost_parsing(costing, 2.0f32, 2.0f32);
        test_ferry_cost_parsing(costing, 600.0f32, 600.0f32);
        test_ferry_cost_parsing(costing, -2.0f32, default_value);
        test_ferry_cost_parsing(costing, 500000.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_FerryCost;
    test_ferry_cost_parsing(costing, default_value, default_value);
    test_ferry_cost_parsing(costing, 2.0f32, 2.0f32);
    test_ferry_cost_parsing(costing, 600.0f32, 600.0f32);
    test_ferry_cost_parsing(costing, -2.0f32, default_value);
    test_ferry_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_FerryCost;
    test_ferry_cost_parsing(costing, default_value, default_value);
    test_ferry_cost_parsing(costing, 2.0f32, 2.0f32);
    test_ferry_cost_parsing(costing, 600.0f32, 600.0f32);
    test_ferry_cost_parsing(costing, -2.0f32, default_value);
    test_ferry_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Pedestrian;
    default_value = kDefaultPedestrian_FerryCost;
    test_ferry_cost_parsing(costing, default_value, default_value);
    test_ferry_cost_parsing(costing, 2.0f32, 2.0f32);
    test_ferry_cost_parsing(costing, 600.0f32, 600.0f32);
    test_ferry_cost_parsing(costing, -2.0f32, default_value);
    test_ferry_cost_parsing(costing, 500000.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_FerryCost;
    test_ferry_cost_parsing(costing, default_value, default_value);
    test_ferry_cost_parsing(costing, 150.0f32, 150.0f32);
    test_ferry_cost_parsing(costing, 600.0f32, 600.0f32);
    test_ferry_cost_parsing(costing, -2.0f32, default_value);
    test_ferry_cost_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_use_ferry() {
    let mut default_value = (kDefaultAuto_UseFerry) as f32;
    for costing in get_base_auto_costing_list() {
        test_use_ferry_parsing(costing, default_value, default_value);
        test_use_ferry_parsing(costing, 0.2f32, 0.2f32);
        test_use_ferry_parsing(costing, 0.6f32, 0.6f32);
        test_use_ferry_parsing(costing, -2.0f32, default_value);
        test_use_ferry_parsing(costing, 2.0f32, default_value);
    }

    let mut costing = Type::MotorScooter;
    default_value = kDefaultMotorScooter_UseFerry;
    test_use_ferry_parsing(costing, default_value, default_value);
    test_use_ferry_parsing(costing, 0.2f32, 0.2f32);
    test_use_ferry_parsing(costing, 0.6f32, 0.6f32);
    test_use_ferry_parsing(costing, -2.0f32, default_value);
    test_use_ferry_parsing(costing, 2.0f32, default_value);

    costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_UseFerry;
    test_use_ferry_parsing(costing, default_value, default_value);
    test_use_ferry_parsing(costing, 0.2f32, 0.2f32);
    test_use_ferry_parsing(costing, 0.6f32, 0.6f32);
    test_use_ferry_parsing(costing, -2.0f32, default_value);
    test_use_ferry_parsing(costing, 2.0f32, default_value);

    costing = Type::Pedestrian;
    default_value = kDefaultPedestrian_UseFerry;
    test_use_ferry_parsing(costing, default_value, default_value);
    test_use_ferry_parsing(costing, 0.2f32, 0.2f32);
    test_use_ferry_parsing(costing, 0.6f32, 0.6f32);
    test_use_ferry_parsing(costing, -2.0f32, default_value);
    test_use_ferry_parsing(costing, 2.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_UseFerry;
    test_use_ferry_parsing(costing, default_value, default_value);
    test_use_ferry_parsing(costing, 0.2f32, 0.2f32);
    test_use_ferry_parsing(costing, 0.6f32, 0.6f32);
    test_use_ferry_parsing(costing, -2.0f32, default_value);
    test_use_ferry_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_use_living_streets() {
    let mut costing_with_defaults: Vec<(Type, f64)> = Vec::new();
    for costing in get_base_auto_costing_list() {
        costing_with_defaults.push((costing, kDefaultAuto_UseLivingStreets as f64));
    }
    costing_with_defaults.push((Type::Truck, kDefaultTruck_UseLivingStreets as f64));
    costing_with_defaults.push((
        Type::MotorScooter,
        kDefaultMotorScooter_UseLivingStreets as f64,
    ));
    costing_with_defaults.push((Type::Motorcycle, kDefaultMotorcycle_UseLivingStreets as f64));
    costing_with_defaults.push((Type::Pedestrian, kDefaultPedestrian_UseLivingStreets as f64));
    costing_with_defaults.push((Type::Bicycle, kDefaultBicycle_UseLivingStreets as f64));

    for p in &costing_with_defaults {
        let costing = p.0;
        let default_value = p.1;
        test_use_living_streets_parsing(costing, default_value, default_value);
        test_use_living_streets_parsing(costing, 0.2f32, 0.2f32);
        test_use_living_streets_parsing(costing, 0.6f32, 0.6f32);
        test_use_living_streets_parsing(costing, -2.0f32, default_value);
        test_use_living_streets_parsing(costing, 2.0f32, default_value);
    }
}

#[test]
fn parse_request_test_service_penalty() {
    let mut costing_with_defaults: Vec<(Type, f64)> = Vec::new();
    for costing in get_base_auto_costing_list() {
        costing_with_defaults.push((costing, kDefaultAuto_ServicePenalty as f64));
    }
    costing_with_defaults.push((Type::Truck, kDefaultTruck_ServicePenalty as f64));
    costing_with_defaults.push((
        Type::MotorScooter,
        kDefaultMotorScooter_ServicePenalty as f64,
    ));
    costing_with_defaults.push((Type::Motorcycle, kDefaultMotorcycle_ServicePenalty as f64));
    costing_with_defaults.push((Type::Pedestrian, kDefaultPedestrian_ServicePenalty as f64));
    costing_with_defaults.push((Type::Bicycle, kDefaultBicycle_ServicePenalty as f64));

    for p in &costing_with_defaults {
        let costing = p.0;
        let default_value = p.1;
        test_service_penalty_parsing(costing, default_value, default_value);
        test_service_penalty_parsing(costing, 0.2f32, 0.2f32);
        test_service_penalty_parsing(costing, 600.0f32, 600.0f32);
        test_service_penalty_parsing(costing, -2.0f32, default_value);
        test_service_penalty_parsing(costing, 50000.0f32, default_value);
    }
}

#[test]
fn parse_request_test_service_factor() {
    let mut costing_with_defaults: Vec<(Type, f64)> = Vec::new();
    for costing in get_base_auto_costing_list() {
        costing_with_defaults.push((costing, kDefaultAuto_ServiceFactor as f64));
    }
    costing_with_defaults.push((Type::Truck, kDefaultTruck_ServiceFactor as f64));
    costing_with_defaults.push((
        Type::MotorScooter,
        kDefaultMotorScooter_ServiceFactor as f64,
    ));
    costing_with_defaults.push((Type::Motorcycle, kDefaultMotorcycle_ServiceFactor as f64));
    costing_with_defaults.push((Type::Pedestrian, kDefaultPedestrian_ServiceFactor as f64));

    for p in &costing_with_defaults {
        let costing = p.0;
        let default_value = p.1;
        test_service_factor_parsing(costing, default_value, default_value);
        test_service_factor_parsing(costing, 0.5f32, 0.5f32);
        test_service_factor_parsing(costing, 10.0f32, 10.0f32);
        test_service_factor_parsing(costing, -2.0f32, default_value);
        test_service_factor_parsing(costing, 200000.0f32, default_value);
    }
}

#[test]
fn parse_request_test_closure_factor() {
    for costing in get_all_motor_costings() {
        test_closure_factor_parsing(costing, 0.0f32, kDefaultClosureFactor);
        test_closure_factor_parsing(costing, 1.0f32, 1.0f32);
        test_closure_factor_parsing(costing, 5.0f32, 5.0f32);
        test_closure_factor_parsing(costing, 9.0f32, 9.0f32);
        test_closure_factor_parsing(costing, 10.0f32, 10.0f32);
        test_closure_factor_parsing(costing, 100.0f32, kDefaultClosureFactor);
    }
}

#[test]
fn parse_request_test_use_highways() {
    let mut default_value = (kDefaultAuto_UseHighways) as f32;
    for costing in get_base_auto_costing_list() {
        test_use_highways_parsing(costing, default_value, default_value);
        test_use_highways_parsing(costing, 0.2f32, 0.2f32);
        test_use_highways_parsing(costing, 0.6f32, 0.6f32);
        test_use_highways_parsing(costing, -2.0f32, default_value);
        test_use_highways_parsing(costing, 2.0f32, default_value);
    }

    let mut costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_UseHighways;
    test_use_highways_parsing(costing, default_value, default_value);
    test_use_highways_parsing(costing, 0.2f32, 0.2f32);
    test_use_highways_parsing(costing, 0.6f32, 0.6f32);
    test_use_highways_parsing(costing, -2.0f32, default_value);
    test_use_highways_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_use_tolls() {
    let mut default_value = (kDefaultAuto_UseTolls) as f32;
    for costing in get_base_auto_costing_list() {
        test_use_tolls_parsing(costing, default_value, default_value);
        test_use_tolls_parsing(costing, 0.2f32, 0.2f32);
        test_use_tolls_parsing(costing, 0.6f32, 0.6f32);
        test_use_tolls_parsing(costing, -2.0f32, default_value);
        test_use_tolls_parsing(costing, 2.0f32, default_value);
    }

    let mut costing = Type::Motorcycle;
    default_value = kDefaultMotorcycle_UseTolls;
    test_use_tolls_parsing(costing, default_value, default_value);
    test_use_tolls_parsing(costing, 0.2f32, 0.2f32);
    test_use_tolls_parsing(costing, 0.6f32, 0.6f32);
    test_use_tolls_parsing(costing, -2.0f32, default_value);
    test_use_tolls_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_use_tracks() {
    let mut costing_with_defaults: Vec<(Type, f64)> = Vec::new();
    for costing in get_base_auto_costing_list() {
        costing_with_defaults.push((costing, kDefaultTruck_UseTracks as f64));
    }
    costing_with_defaults.push((Type::Truck, kDefaultTruck_UseTracks as f64));

    for p in &costing_with_defaults {
        let costing = p.0;
        let default_value = p.1;
        test_use_tracks_parsing(costing, default_value, default_value);
        test_use_tracks_parsing(costing, 0.2f32, 0.2f32);
        test_use_tracks_parsing(costing, 0.6f32, 0.6f32);
        test_use_tracks_parsing(costing, -2.0f32, default_value);
        test_use_tracks_parsing(costing, 2.0f32, default_value);
    }
}

#[test]
fn parse_request_test_use_hills() {
    let mut costing = Type::MotorScooter;
    let mut default_value = (kDefaultMotorScooter_UseHills) as f32;
    test_use_hills_parsing(costing, default_value, default_value);
    test_use_hills_parsing(costing, 0.2f32, 0.2f32);
    test_use_hills_parsing(costing, 0.6f32, 0.6f32);
    test_use_hills_parsing(costing, -2.0f32, default_value);
    test_use_hills_parsing(costing, 2.0f32, default_value);

    costing = Type::Bicycle;
    default_value = kDefaultBicycle_UseHills;
    test_use_hills_parsing(costing, default_value, default_value);
    test_use_hills_parsing(costing, 0.15f32, 0.15f32);
    test_use_hills_parsing(costing, 0.5f32, 0.5f32);
    test_use_hills_parsing(costing, -2.0f32, default_value);
    test_use_hills_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_use_primary() {
    let mut costing = Type::MotorScooter;
    let mut default_value = (kDefaultMotorScooter_UsePrimary) as f32;
    test_use_primary_parsing(costing, default_value, default_value);
    test_use_primary_parsing(costing, 0.2f32, 0.2f32);
    test_use_primary_parsing(costing, 0.6f32, 0.6f32);
    test_use_primary_parsing(costing, -2.0f32, default_value);
    test_use_primary_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_top_speed() {
    let mut costing = Type::MotorScooter;
    let mut default_value = (kDefaultMotorScooter_TopSpeed) as f32;
    test_top_speed_parsing(costing, default_value, default_value);
    test_top_speed_parsing(costing, 25, 25);
    test_top_speed_parsing(costing, 50, 50);
    test_top_speed_parsing(costing, -2, default_value);
    test_top_speed_parsing(costing, 200, default_value);
}

#[test]
fn parse_request_test_use_trails() {
    let mut costing = Type::Motorcycle;
    let mut default_value = (kDefaultMotorcycle_UseTrails) as f32;
    test_use_trails_parsing(costing, default_value, default_value);
    test_use_trails_parsing(costing, 0.2f32, 0.2f32);
    test_use_trails_parsing(costing, 0.6f32, 0.6f32);
    test_use_trails_parsing(costing, -2.0f32, default_value);
    test_use_trails_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_max_distance() {
    let mut costing = Type::Pedestrian;

    let mut transport_type = "foot";
    let mut default_value = (kDefaultPedestrian_MaxDistanceFoot) as u32;
    test_max_distance_parsing(costing, transport_type, default_value, default_value);
    test_max_distance_parsing(costing, transport_type, 50, 50);
    test_max_distance_parsing(costing, transport_type, 200000, default_value);

    transport_type = "wheelchair";
    default_value = kDefaultPedestrian_MaxDistanceWheelchair;
    test_max_distance_parsing(costing, transport_type, default_value, default_value);
    test_max_distance_parsing(costing, transport_type, 50, 50);
    test_max_distance_parsing(costing, transport_type, 200000, default_value);
}

#[test]
fn parse_request_test_walking_speed() {
    let mut costing = Type::Pedestrian;

    let mut transport_type = "foot";
    let mut default_value = (kDefaultPedestrian_SpeedFoot) as f32;
    test_walking_speed_parsing(costing, transport_type, default_value, default_value);
    test_walking_speed_parsing(costing, transport_type, 2.5f32, 2.5f32);
    test_walking_speed_parsing(costing, transport_type, 6.0f32, 6.0f32);
    test_walking_speed_parsing(costing, transport_type, -2.0f32, default_value);
    test_walking_speed_parsing(costing, transport_type, 50.0f32, default_value);

    transport_type = "wheelchair";
    default_value = kDefaultPedestrian_SpeedWheelchair;
    test_walking_speed_parsing(costing, transport_type, default_value, default_value);
    test_walking_speed_parsing(costing, transport_type, 2.0f32, 2.0f32);
    test_walking_speed_parsing(costing, transport_type, 5.0f32, 5.0f32);
    test_walking_speed_parsing(costing, transport_type, -2.0f32, default_value);
    test_walking_speed_parsing(costing, transport_type, 50.0f32, default_value);
}

#[test]
fn parse_request_test_step_penalty() {
    let mut costing = Type::Pedestrian;

    let mut transport_type = "foot";
    let mut default_value = (kDefaultPedestrian_StepPenaltyFoot) as f32;
    test_step_penalty_parsing(costing, transport_type, default_value, default_value);
    test_step_penalty_parsing(costing, transport_type, 10.0f32, 10.0f32);
    test_step_penalty_parsing(costing, transport_type, 40.0f32, 40.0f32);
    test_step_penalty_parsing(costing, transport_type, -2.0f32, default_value);
    test_step_penalty_parsing(costing, transport_type, 500000.0f32, default_value);

    transport_type = "wheelchair";
    default_value = kDefaultPedestrian_StepPenaltyWheelchair;
    test_step_penalty_parsing(costing, transport_type, default_value, default_value);
    test_step_penalty_parsing(costing, transport_type, 400.0f32, 400.0f32);
    test_step_penalty_parsing(costing, transport_type, 800.0f32, 800.0f32);
    test_step_penalty_parsing(costing, transport_type, -2.0f32, default_value);
    test_step_penalty_parsing(costing, transport_type, 500000.0f32, default_value);
}

#[test]
fn parse_request_test_max_grade() {
    let mut costing = Type::Pedestrian;

    let mut transport_type = "foot";
    let mut default_value = (kDefaultPedestrian_MaxGradeFoot) as u32;
    test_max_grade_parsing(costing, transport_type, default_value, default_value);
    test_max_grade_parsing(costing, transport_type, 30, 30);
    test_max_grade_parsing(costing, transport_type, 100, default_value);

    transport_type = "wheelchair";
    default_value = kDefaultPedestrian_MaxGradeWheelchair;
    test_max_grade_parsing(costing, transport_type, default_value, default_value);
    test_max_grade_parsing(costing, transport_type, 10, 10);
    test_max_grade_parsing(costing, transport_type, 14, 14);
    test_max_grade_parsing(costing, transport_type, 100, default_value);
}

#[test]
fn parse_request_test_max_hiking_difficulty() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_MaxHikingDifficulty) as f32;
    test_max_hiking_difficulty_parsing(costing, default_value, default_value);
    test_max_hiking_difficulty_parsing(costing, 3, 3);
    test_max_hiking_difficulty_parsing(costing, 10, default_value);
}

#[test]
fn parse_request_test_mode_factor() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_ModeFactor) as f32;
    test_mode_factor_parsing(costing, default_value, default_value);
    test_mode_factor_parsing(costing, 1.0f32, 1.0f32);
    test_mode_factor_parsing(costing, 10.0f32, 10.0f32);
    test_mode_factor_parsing(costing, -2.0f32, default_value);
    test_mode_factor_parsing(costing, 200000.0f32, default_value);

    costing = Type::Transit;
    default_value = kDefaultTransit_ModeFactor;
    test_mode_factor_parsing(costing, default_value, default_value);
    test_mode_factor_parsing(costing, 10.0f32, 10.0f32);
    test_mode_factor_parsing(costing, -2.0f32, default_value);
    test_mode_factor_parsing(costing, 200000.0f32, default_value);
}

#[test]
fn parse_request_test_walkway_factor() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_WalkwayFactor) as f32;
    test_walkway_factor_parsing(costing, default_value, default_value);
    test_walkway_factor_parsing(costing, 0.5f32, 0.5f32);
    test_walkway_factor_parsing(costing, 10.0f32, 10.0f32);
    test_walkway_factor_parsing(costing, -2.0f32, default_value);
    test_walkway_factor_parsing(costing, 200000.0f32, default_value);
}

#[test]
fn parse_request_test_sidewalk_factor() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_SideWalkFactor) as f32;
    test_sidewalk_factor_parsing(costing, default_value, default_value);
    test_sidewalk_factor_parsing(costing, 0.5f32, 0.5f32);
    test_sidewalk_factor_parsing(costing, 10.0f32, 10.0f32);
    test_sidewalk_factor_parsing(costing, -2.0f32, default_value);
    test_sidewalk_factor_parsing(costing, 200000.0f32, default_value);
}

#[test]
fn parse_request_test_alley_factor() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_AlleyFactor) as f32;
    test_alley_factor_parsing(costing, default_value, default_value);
    test_alley_factor_parsing(costing, 1.0f32, 1.0f32);
    test_alley_factor_parsing(costing, 10.0f32, 10.0f32);
    test_alley_factor_parsing(costing, -2.0f32, default_value);
    test_alley_factor_parsing(costing, 200000.0f32, default_value);
}

#[test]
fn parse_request_test_driveway_factor() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_DrivewayFactor) as f32;
    test_driveway_factor_parsing(costing, default_value, default_value);
    test_driveway_factor_parsing(costing, 1.0f32, 1.0f32);
    test_driveway_factor_parsing(costing, 10.0f32, 10.0f32);
    test_driveway_factor_parsing(costing, -2.0f32, default_value);
    test_driveway_factor_parsing(costing, 200000.0f32, default_value);
}

#[test]
fn parse_request_test_transit_start_end_max_distance() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_TransitStartEndMaxDistance) as f32;
    test_transit_start_end_max_distance_parsing(costing, default_value, default_value);
    test_transit_start_end_max_distance_parsing(costing, 3000, 3000);
    test_transit_start_end_max_distance_parsing(costing, 200000, default_value);
}

#[test]
fn parse_request_test_transit_transfer_max_distance() {
    let mut costing = Type::Pedestrian;
    let mut default_value = (kDefaultPedestrian_TransitTransferMaxDistance) as f32;
    test_transit_transfer_max_distance_parsing(costing, default_value, default_value);
    test_transit_transfer_max_distance_parsing(costing, 1500, 1500);
    test_transit_transfer_max_distance_parsing(costing, 100000, default_value);
}

#[test]
fn parse_request_test_use_roads() {
    let mut costing = Type::Bicycle;
    let mut default_value = (kDefaultBicycle_UseRoad) as f32;
    test_use_roads_parsing(costing, default_value, default_value);
    test_use_roads_parsing(costing, 0.1f32, 0.1f32);
    test_use_roads_parsing(costing, 0.5f32, 0.5f32);
    test_use_roads_parsing(costing, -2.0f32, default_value);
    test_use_roads_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_avoid_bad_surfaces() {
    let mut costing = Type::Bicycle;
    let mut default_value = (kDefaultBicycle_AvoidBadSurfaces) as f32;
    test_avoid_bad_surfaces_parsing(costing, default_value, default_value);
    test_avoid_bad_surfaces_parsing(costing, 0.1f32, 0.1f32);
    test_avoid_bad_surfaces_parsing(costing, 0.5f32, 0.5f32);
    test_avoid_bad_surfaces_parsing(costing, -2.0f32, default_value);
    test_avoid_bad_surfaces_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_steps_factor() {
    let mut costing = Type::Bicycle;
    let mut default_value = (kDefaultBicycle_StepsFactor) as f32;
    test_steps_factor_parsing(costing, default_value, default_value);
    test_steps_factor_parsing(costing, 1.0f32, 1.0f32);
    test_steps_factor_parsing(costing, 2.5f32, 2.5f32);
    test_steps_factor_parsing(costing, 0.5f32, 0.5f32);
    test_steps_factor_parsing(costing, 0.05f32, default_value);
    test_steps_factor_parsing(costing, 200.0f32, 200.0f32);
    test_steps_factor_parsing(costing, 200000.0f32, default_value);
}

#[test]
fn parse_request_test_cycling_speed() {
    let mut costing = Type::Bicycle;

    let mut transport_type = "road";
    let mut default_value = kDefaultBicycle_CyclingSpeed[BicycleType::Road.0 as usize];
    test_cycling_speed_parsing(costing, transport_type, default_value, default_value);
    test_cycling_speed_parsing(costing, transport_type, 23.5f32, 23.5f32);
    test_cycling_speed_parsing(costing, transport_type, 26.5f32, 26.5f32);
    test_cycling_speed_parsing(costing, transport_type, 2.0f32, default_value);
    test_cycling_speed_parsing(costing, transport_type, 70.0f32, default_value);

    transport_type = "cross";
    default_value = kDefaultBicycle_CyclingSpeed[BicycleType::Cross.0 as usize];
    test_cycling_speed_parsing(costing, transport_type, default_value, default_value);
    test_cycling_speed_parsing(costing, transport_type, 18.5f32, 18.5f32);
    test_cycling_speed_parsing(costing, transport_type, 21.5f32, 21.5f32);
    test_cycling_speed_parsing(costing, transport_type, 2.0f32, default_value);
    test_cycling_speed_parsing(costing, transport_type, 70.0f32, default_value);

    transport_type = "hybrid";
    default_value = kDefaultBicycle_CyclingSpeed[BicycleType::Hybrid.0 as usize];
    test_cycling_speed_parsing(costing, transport_type, default_value, default_value);
    test_cycling_speed_parsing(costing, transport_type, 16.5f32, 16.5f32);
    test_cycling_speed_parsing(costing, transport_type, 19.5f32, 19.5f32);
    test_cycling_speed_parsing(costing, transport_type, 2.0f32, default_value);
    test_cycling_speed_parsing(costing, transport_type, 70.0f32, default_value);

    transport_type = "mountain";
    default_value = kDefaultBicycle_CyclingSpeed[BicycleType::Mountain.0 as usize];
    test_cycling_speed_parsing(costing, transport_type, default_value, default_value);
    test_cycling_speed_parsing(costing, transport_type, 14.5f32, 14.5f32);
    test_cycling_speed_parsing(costing, transport_type, 17.5f32, 17.5f32);
    test_cycling_speed_parsing(costing, transport_type, 2.0f32, default_value);
    test_cycling_speed_parsing(costing, transport_type, 70.0f32, default_value);
}

#[test]
fn parse_request_test_low_class_penalty() {
    let mut costing = Type::Truck;
    let mut default_value = (kDefaultTruck_LowClassPenalty) as f32;
    test_low_class_penalty_parsing(costing, default_value, default_value);
    test_low_class_penalty_parsing(costing, 15.0f32, 15.0f32);
    test_low_class_penalty_parsing(costing, 60.0f32, 60.0f32);
    test_low_class_penalty_parsing(costing, -2.0f32, default_value);
    test_low_class_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_weight() {
    let mut costing = Type::Truck;
    let mut default_value = (kDefaultTruck_TruckWeight) as f32;
    test_weight_parsing(costing, default_value, default_value);
    test_weight_parsing(costing, 15.0f32, 15.0f32);
    test_weight_parsing(costing, 30.0f32, 30.0f32);
    test_weight_parsing(costing, -2.0f32, default_value);
    test_weight_parsing(costing, 200.0f32, default_value);
}

#[test]
fn parse_request_test_axle_load() {
    let mut costing = Type::Truck;
    let mut default_value = (kDefaultTruck_TruckAxleLoad) as f32;
    test_axle_load_parsing(costing, default_value, default_value);
    test_axle_load_parsing(costing, 5.0f32, 5.0f32);
    test_axle_load_parsing(costing, 15.0f32, 15.0f32);
    test_axle_load_parsing(costing, -2.0f32, default_value);
    test_axle_load_parsing(costing, 100.0f32, default_value);
}

#[test]
fn parse_request_test_axle_count() {
    let mut costing = Type::Truck;
    let mut default_value = (kDefaultTruck_TruckAxles) as u32;
    test_axle_count_parsing(costing, default_value, default_value);
    test_axle_count_parsing(costing, 2, 2);
    test_axle_count_parsing(costing, -10, default_value);
    test_axle_count_parsing(costing, 30, default_value);
}

#[test]
fn parse_request_test_height() {
    let mut costing = Type::Truck;
    let mut default_value = (kDefaultTruck_TruckHeight) as f32;
    test_height_parsing(costing, default_value, default_value);
    test_height_parsing(costing, 2.0f32, 2.0f32);
    test_height_parsing(costing, 8.0f32, 8.0f32);
    test_height_parsing(costing, -2.0f32, default_value);
    test_height_parsing(costing, 20.0f32, default_value);
}

#[test]
fn parse_request_test_width() {
    let mut costing = Type::Truck;
    let mut default_value = (kDefaultTruck_TruckWidth) as f32;
    test_width_parsing(costing, default_value, default_value);
    test_width_parsing(costing, 2.0f32, 2.0f32);
    test_width_parsing(costing, 4.0f32, 4.0f32);
    test_width_parsing(costing, -2.0f32, default_value);
    test_width_parsing(costing, 20.0f32, default_value);
}

#[test]
fn parse_request_test_length() {
    let mut costing = Type::Truck;
    let mut default_value = (kDefaultTruck_TruckLength) as f32;
    test_length_parsing(costing, default_value, default_value);
    test_length_parsing(costing, 15.0f32, 15.0f32);
    test_length_parsing(costing, 40.0f32, 40.0f32);
    test_length_parsing(costing, -2.0f32, default_value);
    test_length_parsing(costing, 100.0f32, default_value);
}

#[test]
fn parse_request_test_hazmat() {
    let mut costing = Type::Truck;
    let default_value = false;
    test_hazmat_parsing(costing, default_value, default_value);
    test_hazmat_parsing(costing, true, true);
    test_hazmat_parsing(costing, false, false);
}

#[test]
fn parse_request_test_wheelchair() {
    let mut costing = Type::Transit;
    let default_value = false;
    test_wheelchair_parsing(costing, default_value, default_value);
    test_wheelchair_parsing(costing, true, true);
    test_wheelchair_parsing(costing, false, false);
}

#[test]
fn parse_request_test_bicycle() {
    let mut costing = Type::Transit;
    let default_value = false;
    test_bicycle_parsing(costing, default_value, default_value);
    test_bicycle_parsing(costing, true, true);
    test_bicycle_parsing(costing, false, false);
}

#[test]
fn parse_request_test_use_bus() {
    let mut costing = Type::Transit;
    let mut default_value = (kDefaultTransit_UseBus) as f32;
    test_use_bus_parsing(costing, default_value, default_value);
    test_use_bus_parsing(costing, 0.2f32, 0.2f32);
    test_use_bus_parsing(costing, 0.4f32, 0.4f32);
    test_use_bus_parsing(costing, -2.0f32, default_value);
    test_use_bus_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_use_rail() {
    let mut costing = Type::Transit;
    let mut default_value = (kDefaultTransit_UseRail) as f32;
    test_use_rail_parsing(costing, default_value, default_value);
    test_use_rail_parsing(costing, 0.3f32, 0.3f32);
    test_use_rail_parsing(costing, 0.9f32, 0.9f32);
    test_use_rail_parsing(costing, -2.0f32, default_value);
    test_use_rail_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_use_transfers() {
    let mut costing = Type::Transit;
    let mut default_value = (kDefaultTransit_UseTransfers) as f32;
    test_use_transfers_parsing(costing, default_value, default_value);
    test_use_transfers_parsing(costing, 0.2f32, 0.2f32);
    test_use_transfers_parsing(costing, 0.4f32, 0.4f32);
    test_use_transfers_parsing(costing, -2.0f32, default_value);
    test_use_transfers_parsing(costing, 2.0f32, default_value);
}

#[test]
fn parse_request_test_transfer_cost() {
    let mut costing = Type::Transit;
    let mut default_value = (kDefaultTransit_TransferCost) as f32;
    test_transfer_cost_parsing(costing, default_value, default_value);
    test_transfer_cost_parsing(costing, 10.0f32, 10.0f32);
    test_transfer_cost_parsing(costing, 15.0f32, 15.0f32);
    test_transfer_cost_parsing(costing, -2.0f32, default_value);
    test_transfer_cost_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_transfer_penalty() {
    let mut costing = Type::Transit;
    let mut default_value = (kDefaultTransit_TransferPenalty) as f32;
    test_transfer_penalty_parsing(costing, default_value, default_value);
    test_transfer_penalty_parsing(costing, 150.0f32, 150.0f32);
    test_transfer_penalty_parsing(costing, 600.0f32, 600.0f32);
    test_transfer_penalty_parsing(costing, -2.0f32, default_value);
    test_transfer_penalty_parsing(costing, 50000.0f32, default_value);
}

#[test]
fn parse_request_test_stops_transit_filter() {
    let mut costing = Type::Transit;

    let mut filter_action = FilterAction::Exclude;
    let mut filter_ids: Vec<&str> = vec!["stop1", "stop2", "stop3"];
    test_filter_stop_parsing(costing, filter_action, &filter_ids);

    filter_action = FilterAction::Include;
    filter_ids = vec!["stop10", "stop20", "stop30"];
    test_filter_stop_parsing(costing, filter_action, &filter_ids);
}

#[test]
fn parse_request_test_routes_transit_filter() {
    let mut costing = Type::Transit;

    let mut filter_action = FilterAction::Exclude;
    let mut filter_ids: Vec<&str> = vec!["route1", "route2", "route3"];
    test_filter_route_parsing(costing, filter_action, &filter_ids);

    filter_action = FilterAction::Include;
    filter_ids = vec!["route10", "route20", "route30"];
    test_filter_route_parsing(costing, filter_action, &filter_ids);
}

#[test]
fn parse_request_test_operators_transit_filter() {
    let mut costing = Type::Transit;

    let mut filter_action = FilterAction::Exclude;
    let mut filter_ids: Vec<&str> = vec!["operator1", "operator2", "operator3"];
    test_filter_operator_parsing(costing, filter_action, &filter_ids);

    filter_action = FilterAction::Include;
    filter_ids = vec!["operator10", "operator20", "operator30"];
    test_filter_operator_parsing(costing, filter_action, &filter_ids);
}

// test disable_hierarchy_pruning
