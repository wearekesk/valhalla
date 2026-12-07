//! Request parsing of costing options: `BaseCostingOptionsConfig`, `ParseBaseCostOptions`,
//! `ParseCosting` (`src/sif/dynamiccost.cc`) and the `JSON_PBF_*` macros of
//! `valhalla/sif/dynamiccost.h`, plus `Costing_Enum_Name`/`Costing_Enum_Parse`
//! (`src/proto_conversions.cc`).

use baldr::{
    K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK, K_DEFAULT_FLOW_MASK, K_DISABLE_FIXED_SPEED,
    K_FREE_FLOW_MASK, K_MAX_SPEED_KPH, K_PREDICTED_FLOW_MASK, TileHierarchy,
};
use errors::ValhallaError;
use proto::costing::Type;
use proto::{CodedDescription, Costing, HierarchyLimits, Options};
use serde_json::Value;

use crate::dynamic_cost::{K_MAX_FACTOR, K_MAX_PENALTY, K_MIN_FACTOR, RangedDefault};
use crate::error::{Error, Result};
use crate::hierarchy_limits::{K_MAX_DISTANCE, K_UNLIMITED_TRANSITIONS};
use crate::json::{self, FromJson};
use crate::options_ext::{CostingExt, OptionsExt};

/// `google::protobuf::RepeatedPtrField<CodedDescription>` of request warnings.
pub type Warnings = Vec<CodedDescription>;

/// `std::to_string` of a range default, as used in the clamp warning.
pub trait CppToString {
    fn cpp_to_string(&self) -> String;
}

impl CppToString for f32 {
    fn cpp_to_string(&self) -> String {
        format!("{:.6}", f64::from(*self))
    }
}

impl CppToString for u32 {
    fn cpp_to_string(&self) -> String {
        self.to_string()
    }
}

/// The value a `JSON_PBF_*` macro falls back to for a `oneof` field: the pbf value when set.
#[inline]
pub fn pbf_oneof<T>(has: bool, value: T) -> Option<T> {
    has.then_some(value)
}

/// The value a `*_V2` macro falls back to for a plain field: the pbf value when truthy.
#[inline]
pub fn pbf_v2<T: Default + PartialEq>(value: T) -> Option<T> {
    (value != T::default()).then_some(value)
}

/// `JSON_PBF_RANGED_DEFAULT` / `JSON_PBF_RANGED_DEFAULT_V2`: the json value (else the pbf value,
/// else the default), snapped to the default with a warning when out of range.
pub fn json_pbf_ranged_default<T>(
    range: &RangedDefault<T>,
    json: &Value,
    json_key: &str,
    pbf: Option<T>,
    warnings: &mut Warnings,
) -> T
where
    T: FromJson + PartialOrd + Copy + CppToString,
{
    let mut clamped = false;
    let value = range.clamp(
        json::get(json, json_key, pbf.unwrap_or(range.def)),
        &mut clamped,
    );
    if clamped {
        warnings.push(CodedDescription {
            description: format!(
                "'{json_key}' has been clamped to {}",
                range.def.cpp_to_string()
            ),
            code: 500,
        });
    }
    value
}

/// `JSON_PBF_DEFAULT` / `JSON_PBF_DEFAULT_V2`: the json value, else the pbf value, else `def`.
pub fn json_pbf_default<T: FromJson>(def: T, json: &Value, json_key: &str, pbf: Option<T>) -> T {
    json::get(json, json_key, pbf.unwrap_or(def))
}

/// `kCostingTypeMapping`.
#[must_use]
pub fn costing_type_mapping(t: Type) -> &'static [Type] {
    match t {
        Type::None => &[Type::None],
        Type::Bicycle => &[Type::Bicycle],
        Type::Bus => &[Type::Bus],
        Type::MotorScooter => &[Type::MotorScooter],
        Type::Multimodal => &[Type::Multimodal, Type::Transit, Type::Pedestrian],
        Type::Pedestrian => &[Type::Pedestrian],
        Type::Transit => &[Type::Transit, Type::Pedestrian],
        Type::Truck => &[Type::Truck],
        Type::Motorcycle => &[Type::Motorcycle],
        Type::Taxi => &[Type::Taxi],
        Type::Auto => &[Type::Auto],
        Type::Bikeshare => &[Type::Bikeshare, Type::Pedestrian, Type::Bicycle],
        Type::AutoPedestrian => &[Type::AutoPedestrian, Type::Pedestrian, Type::Auto],
    }
}

/// `Costing_Enum_Name`.
#[must_use]
pub fn costing_enum_name(t: Type) -> &'static str {
    match t {
        Type::Auto => "auto",
        Type::Bicycle => "bicycle",
        Type::Bus => "bus",
        Type::Taxi => "taxi",
        Type::MotorScooter => "motor_scooter",
        Type::Multimodal => "multimodal",
        Type::Pedestrian => "pedestrian",
        Type::Transit => "transit",
        Type::Truck => "truck",
        Type::Motorcycle => "motorcycle",
        Type::None => "none",
        Type::Bikeshare => "bikeshare",
        Type::AutoPedestrian => "auto_pedestrian",
    }
}

/// `Costing_Enum_Name` of a raw enum value (empty for unknown values).
#[must_use]
pub fn costing_enum_name_i32(t: i32) -> &'static str {
    Type::try_from(t).map_or("", costing_enum_name)
}

/// `Costing_Enum_Parse`.
#[must_use]
pub fn costing_enum_parse(costing: &str) -> Option<Type> {
    Some(match costing {
        "auto" => Type::Auto,
        "bicycle" => Type::Bicycle,
        "bus" => Type::Bus,
        "taxi" => Type::Taxi,
        "motor_scooter" => Type::MotorScooter,
        "multimodal" => Type::Multimodal,
        "pedestrian" => Type::Pedestrian,
        "transit" => Type::Transit,
        "truck" => Type::Truck,
        "motorcycle" => Type::Motorcycle,
        "none" | "" => Type::None,
        "bikeshare" => Type::Bikeshare,
        "auto_pedestrian" => Type::AutoPedestrian,
        _ => return None,
    })
}

// Base transition costs
const K_DEFAULT_DESTINATION_ONLY_PENALTY: f32 = 600.0;
const K_DEFAULT_MANEUVER_PENALTY: f32 = 5.0;
const K_DEFAULT_ALLEY_PENALTY: f32 = 5.0;
const K_DEFAULT_GATE_COST: f32 = 30.0;
const K_DEFAULT_GATE_PENALTY: f32 = 300.0;
const K_DEFAULT_PRIVATE_ACCESS_PENALTY: f32 = 450.0;
const K_DEFAULT_TOLL_BOOTH_COST: f32 = 15.0;
const K_DEFAULT_TOLL_BOOTH_PENALTY: f32 = 0.0;
const K_DEFAULT_FERRY_COST: f32 = 300.0;
const K_DEFAULT_RAIL_FERRY_COST: f32 = 300.0;
const K_DEFAULT_COUNTRY_CROSSING_COST: f32 = 600.0;
const K_DEFAULT_COUNTRY_CROSSING_PENALTY: f32 = 0.0;
const K_DEFAULT_SERVICE_PENALTY: f32 = 15.0;
const K_DEFAULT_USE_FERRY: f32 = 0.5;
const K_DEFAULT_USE_RAIL_FERRY: f32 = 0.4;
const K_DEFAULT_USE_TRACKS: f32 = 0.5;
const K_DEFAULT_USE_LIVING_STREETS: f32 = 0.1;
const K_DEFAULT_USE_LIT: f32 = 0.0;
const K_DEFAULT_USE_CURVATURE: f32 = 0.5;
const K_DEFAULT_SERVICE_FACTOR: f32 = 1.0;
const K_DEFAULT_CLOSURE_FACTOR: f32 = 9.0;
const K_DEFAULT_USE_DISTANCE: f32 = 0.0;
pub const K_CLOSURE_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: 1.0,
    def: K_DEFAULT_CLOSURE_FACTOR,
    max: 10.0,
};
const K_DEFAULT_SPEED_PENALTY_FACTOR: f32 = 0.05;
pub const K_SPEED_PENALTY_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_SPEED_PENALTY_FACTOR,
    max: 1.0,
};
pub const K_FIXED_SPEED_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_DISABLE_FIXED_SPEED,
    max: K_MAX_SPEED_KPH,
};
const K_DEFAULT_HEIGHT: f32 = 1.6;
const K_DEFAULT_WIDTH: f32 = 1.9;
const K_DEFAULT_LENGTH: f32 = 2.7;
const K_DEFAULT_WEIGHT: f32 = 0.8;

const fn rd(min: f32, def: f32, max: f32) -> RangedDefault<f32> {
    RangedDefault { min, def, max }
}

/// `BaseCostingOptionsConfig`: defaults and parse switches for the common options.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct BaseCostingOptionsConfig {
    pub dest_only_penalty: RangedDefault<f32>,
    pub maneuver_penalty: RangedDefault<f32>,
    pub alley_penalty: RangedDefault<f32>,
    pub gate_cost: RangedDefault<f32>,
    pub gate_penalty: RangedDefault<f32>,
    pub private_access_penalty: RangedDefault<f32>,
    pub country_crossing_cost: RangedDefault<f32>,
    pub country_crossing_penalty: RangedDefault<f32>,
    pub disable_toll_booth: bool,
    pub toll_booth_cost: RangedDefault<f32>,
    pub toll_booth_penalty: RangedDefault<f32>,
    pub disable_ferry: bool,
    pub ferry_cost: RangedDefault<f32>,
    pub use_ferry: RangedDefault<f32>,
    pub disable_rail_ferry: bool,
    pub rail_ferry_cost: RangedDefault<f32>,
    pub use_rail_ferry: RangedDefault<f32>,
    pub service_penalty: RangedDefault<f32>,
    pub service_factor: RangedDefault<f32>,
    pub use_tracks: RangedDefault<f32>,
    pub use_living_streets: RangedDefault<f32>,
    pub use_lit: RangedDefault<f32>,
    pub use_curvature: RangedDefault<f32>,
    pub closure_factor: RangedDefault<f32>,
    pub speed_penalty_factor: RangedDefault<f32>,
    pub exclude_unpaved: bool,
    pub exclude_bridges: bool,
    pub exclude_tunnels: bool,
    pub exclude_tolls: bool,
    pub exclude_highways: bool,
    pub exclude_ferries: bool,
    pub has_excludes: bool,
    pub exclude_cash_only_tolls: bool,
    pub include_hot: bool,
    pub include_hov2: bool,
    pub include_hov3: bool,
    pub height: RangedDefault<f32>,
    pub width: RangedDefault<f32>,
    pub length: RangedDefault<f32>,
    pub weight: RangedDefault<f32>,
    pub use_distance: RangedDefault<f32>,
}

impl Default for BaseCostingOptionsConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl BaseCostingOptionsConfig {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            dest_only_penalty: rd(0.0, K_DEFAULT_DESTINATION_ONLY_PENALTY, K_MAX_PENALTY),
            maneuver_penalty: rd(0.0, K_DEFAULT_MANEUVER_PENALTY, K_MAX_PENALTY),
            alley_penalty: rd(0.0, K_DEFAULT_ALLEY_PENALTY, K_MAX_PENALTY),
            gate_cost: rd(0.0, K_DEFAULT_GATE_COST, K_MAX_PENALTY),
            gate_penalty: rd(0.0, K_DEFAULT_GATE_PENALTY, K_MAX_PENALTY),
            private_access_penalty: rd(0.0, K_DEFAULT_PRIVATE_ACCESS_PENALTY, K_MAX_PENALTY),
            country_crossing_cost: rd(0.0, K_DEFAULT_COUNTRY_CROSSING_COST, K_MAX_PENALTY),
            country_crossing_penalty: rd(0.0, K_DEFAULT_COUNTRY_CROSSING_PENALTY, K_MAX_PENALTY),
            disable_toll_booth: false,
            toll_booth_cost: rd(0.0, K_DEFAULT_TOLL_BOOTH_COST, K_MAX_PENALTY),
            toll_booth_penalty: rd(0.0, K_DEFAULT_TOLL_BOOTH_PENALTY, K_MAX_PENALTY),
            disable_ferry: false,
            ferry_cost: rd(0.0, K_DEFAULT_FERRY_COST, K_MAX_PENALTY),
            use_ferry: rd(0.0, K_DEFAULT_USE_FERRY, 1.0),
            disable_rail_ferry: false,
            rail_ferry_cost: rd(0.0, K_DEFAULT_RAIL_FERRY_COST, K_MAX_PENALTY),
            use_rail_ferry: rd(0.0, K_DEFAULT_USE_RAIL_FERRY, 1.0),
            service_penalty: rd(0.0, K_DEFAULT_SERVICE_PENALTY, K_MAX_PENALTY),
            service_factor: rd(K_MIN_FACTOR, K_DEFAULT_SERVICE_FACTOR, K_MAX_FACTOR),
            use_tracks: rd(0.0, K_DEFAULT_USE_TRACKS, 1.0),
            use_living_streets: rd(0.0, K_DEFAULT_USE_LIVING_STREETS, 1.0),
            use_lit: rd(0.0, K_DEFAULT_USE_LIT, 1.0),
            use_curvature: rd(0.0, K_DEFAULT_USE_CURVATURE, 1.0),
            closure_factor: K_CLOSURE_FACTOR_RANGE,
            speed_penalty_factor: K_SPEED_PENALTY_FACTOR_RANGE,
            exclude_unpaved: false,
            exclude_bridges: false,
            exclude_tunnels: false,
            exclude_tolls: false,
            exclude_highways: false,
            exclude_ferries: false,
            has_excludes: false,
            exclude_cash_only_tolls: false,
            include_hot: false,
            include_hov2: false,
            include_hov3: false,
            height: rd(0.0, K_DEFAULT_HEIGHT, 10.0),
            width: rd(0.0, K_DEFAULT_WIDTH, 10.0),
            length: rd(0.0, K_DEFAULT_LENGTH, 50.0),
            weight: rd(0.0, K_DEFAULT_WEIGHT, 100.0),
            use_distance: rd(0.0, K_DEFAULT_USE_DISTANCE, 1.0),
        }
    }
}

/// `SpeedMask_Parse`.
fn speed_mask_parse(speed_types: Option<&Value>) -> u8 {
    let Some(speed_types) = speed_types else {
        return K_DEFAULT_FLOW_MASK;
    };
    let Some(arr) = speed_types.as_array() else {
        return K_DEFAULT_FLOW_MASK;
    };
    let mut mask = 0u8;
    for speed_type in arr {
        if let Some(s) = speed_type.as_str() {
            mask |= match s {
                "freeflow" => K_FREE_FLOW_MASK,
                "constrained" => K_CONSTRAINED_FLOW_MASK,
                "predicted" => K_PREDICTED_FLOW_MASK,
                "current" => K_CURRENT_FLOW_MASK,
                _ => 0,
            };
        }
    }
    mask
}

/// `ParseBaseCostOptions`: the options common to most costing models.
#[allow(clippy::too_many_lines)]
pub fn parse_base_cost_options(
    json: &Value,
    c: &mut Costing,
    cfg: &BaseCostingOptionsConfig,
    warnings: &mut Warnings,
) {
    {
        let co = c.mutable_options();
        // ignore bogus input
        if co.has_flow_mask_case() && co.flow_mask() > u32::from(K_DEFAULT_FLOW_MASK) {
            co.clear_flow_mask();
        }
        // defer to json or defaults if no pbf is present
        let speed_types = json::get_child_optional(json, "/speed_types");
        if speed_types.is_some() || !co.has_flow_mask_case() {
            co.set_flow_mask(u32::from(speed_mask_parse(speed_types)));
        }
    }

    // named costing
    if let Some(name) = json::get_optional::<String>(json, "/name") {
        c.set_name(name);
    }

    let co = c.mutable_options();

    // various traversability flags
    co.ignore_restrictions = json_pbf_default(
        false,
        json,
        "/ignore_restrictions",
        pbf_v2(co.ignore_restrictions),
    );
    co.ignore_oneways = json_pbf_default(false, json, "/ignore_oneways", pbf_v2(co.ignore_oneways));
    co.ignore_access = json_pbf_default(false, json, "/ignore_access", pbf_v2(co.ignore_access));
    let ic = json_pbf_default(
        false,
        json,
        "/ignore_closures",
        pbf_v2(co.ignore_closures()),
    );
    co.set_ignore_closures(ic);
    co.ignore_construction = json_pbf_default(
        false,
        json,
        "/ignore_construction",
        pbf_v2(co.ignore_construction),
    );
    co.ignore_non_vehicular_restrictions = json_pbf_default(
        false,
        json,
        "/ignore_non_vehicular_restrictions",
        pbf_v2(co.ignore_non_vehicular_restrictions),
    );

    // shortest
    co.shortest = json_pbf_default(false, json, "/shortest", pbf_v2(co.shortest));

    // disable hierarchy pruning
    co.disable_hierarchy_pruning = json::get(
        json,
        "/disable_hierarchy_pruning",
        co.disable_hierarchy_pruning,
    );

    // hierarchy limits
    for level in TileHierarchy::levels() {
        let path = format!("/hierarchy_limits/{}", level.level);
        let max_up_transitions: u32 = json::get(
            json,
            &format!("{path}/max_up_transitions"),
            K_UNLIMITED_TRANSITIONS,
        );
        let expand_within_distance: f32 = json::get(
            json,
            &format!("{path}/expand_within_distance"),
            K_MAX_DISTANCE,
        );
        // don't set anything on the protobuf if the user sent nothing
        if max_up_transitions == K_UNLIMITED_TRANSITIONS && expand_within_distance == K_MAX_DISTANCE
        {
            continue;
        }
        // map insert: an existing (pbf) entry wins
        co.hierarchy_limits
            .entry(u32::from(level.level))
            .or_insert(HierarchyLimits {
                up_transition_count: 0,
                max_up_transitions,
                expand_within_dist: expand_within_distance,
            });
    }

    macro_rules! ranged {
        ($range:expr, $key:literal, $get:ident, $set:ident, $has:ident) => {{
            let v = json_pbf_ranged_default(
                &$range,
                json,
                $key,
                pbf_oneof(co.$has(), co.$get()),
                warnings,
            );
            co.$set(v);
        }};
    }

    ranged!(
        cfg.dest_only_penalty,
        "/destination_only_penalty",
        destination_only_penalty,
        set_destination_only_penalty,
        has_destination_only_penalty_case
    );
    ranged!(
        cfg.maneuver_penalty,
        "/maneuver_penalty",
        maneuver_penalty,
        set_maneuver_penalty,
        has_maneuver_penalty_case
    );
    ranged!(
        cfg.alley_penalty,
        "/alley_penalty",
        alley_penalty,
        set_alley_penalty,
        has_alley_penalty_case
    );
    ranged!(
        cfg.gate_cost,
        "/gate_cost",
        gate_cost,
        set_gate_cost,
        has_gate_cost_case
    );
    ranged!(
        cfg.gate_penalty,
        "/gate_penalty",
        gate_penalty,
        set_gate_penalty,
        has_gate_penalty_case
    );
    ranged!(
        cfg.private_access_penalty,
        "/private_access_penalty",
        private_access_penalty,
        set_private_access_penalty,
        has_private_access_penalty_case
    );
    ranged!(
        cfg.country_crossing_cost,
        "/country_crossing_cost",
        country_crossing_cost,
        set_country_crossing_cost,
        has_country_crossing_cost_case
    );
    ranged!(
        cfg.country_crossing_penalty,
        "/country_crossing_penalty",
        country_crossing_penalty,
        set_country_crossing_penalty,
        has_country_crossing_penalty_case
    );

    if !cfg.disable_toll_booth {
        ranged!(
            cfg.toll_booth_cost,
            "/toll_booth_cost",
            toll_booth_cost,
            set_toll_booth_cost,
            has_toll_booth_cost_case
        );
        ranged!(
            cfg.toll_booth_penalty,
            "/toll_booth_penalty",
            toll_booth_penalty,
            set_toll_booth_penalty,
            has_toll_booth_penalty_case
        );
    }

    if !cfg.disable_ferry {
        ranged!(
            cfg.ferry_cost,
            "/ferry_cost",
            ferry_cost,
            set_ferry_cost,
            has_ferry_cost_case
        );
        ranged!(
            cfg.use_ferry,
            "/use_ferry",
            use_ferry,
            set_use_ferry,
            has_use_ferry_case
        );
    }

    if !cfg.disable_rail_ferry {
        ranged!(
            cfg.rail_ferry_cost,
            "/rail_ferry_cost",
            rail_ferry_cost,
            set_rail_ferry_cost,
            has_rail_ferry_cost_case
        );
        ranged!(
            cfg.use_rail_ferry,
            "/use_rail_ferry",
            use_rail_ferry,
            set_use_rail_ferry,
            has_use_rail_ferry_case
        );
    }

    co.exclude_unpaved = json_pbf_default(
        cfg.exclude_unpaved,
        json,
        "/exclude_unpaved",
        pbf_v2(co.exclude_unpaved),
    );
    co.exclude_bridges = json_pbf_default(
        cfg.exclude_bridges,
        json,
        "/exclude_bridges",
        pbf_v2(co.exclude_bridges),
    );
    co.exclude_tunnels = json_pbf_default(
        cfg.exclude_tunnels,
        json,
        "/exclude_tunnels",
        pbf_v2(co.exclude_tunnels),
    );
    co.exclude_tolls = json_pbf_default(
        cfg.exclude_tolls,
        json,
        "/exclude_tolls",
        pbf_v2(co.exclude_tolls),
    );
    co.exclude_highways = json_pbf_default(
        cfg.exclude_highways,
        json,
        "/exclude_highways",
        pbf_v2(co.exclude_highways),
    );
    co.exclude_ferries = json_pbf_default(
        cfg.exclude_ferries,
        json,
        "/exclude_ferries",
        pbf_v2(co.exclude_ferries),
    );
    co.exclude_cash_only_tolls = json_pbf_default(
        cfg.exclude_cash_only_tolls,
        json,
        "/exclude_cash_only_tolls",
        pbf_v2(co.exclude_cash_only_tolls),
    );

    ranged!(
        cfg.service_penalty,
        "/service_penalty",
        service_penalty,
        set_service_penalty,
        has_service_penalty_case
    );
    ranged!(
        cfg.use_distance,
        "/use_distance",
        use_distance,
        set_use_distance,
        has_use_distance_case
    );
    ranged!(
        cfg.service_factor,
        "/service_factor",
        service_factor,
        set_service_factor,
        has_service_factor_case
    );
    ranged!(
        cfg.use_tracks,
        "/use_tracks",
        use_tracks,
        set_use_tracks,
        has_use_tracks_case
    );
    ranged!(
        cfg.use_living_streets,
        "/use_living_streets",
        use_living_streets,
        set_use_living_streets,
        has_use_living_streets_case
    );

    // use_lit and use_curvature go through the V2 macro (truthiness of the pbf value)
    co.use_lit =
        json_pbf_ranged_default(&cfg.use_lit, json, "/use_lit", pbf_v2(co.use_lit), warnings);
    let uc = json_pbf_ranged_default(
        &cfg.use_curvature,
        json,
        "/use_curvature",
        pbf_v2(co.use_curvature()),
        warnings,
    );
    co.set_use_curvature(uc);

    ranged!(
        cfg.closure_factor,
        "/closure_factor",
        closure_factor,
        set_closure_factor,
        has_closure_factor_case
    );
    ranged!(
        cfg.speed_penalty_factor,
        "/speed_penalty_factor",
        speed_penalty_factor,
        set_speed_penalty_factor,
        has_speed_penalty_factor_case
    );

    // HOT/HOV
    co.include_hot = json_pbf_default(
        cfg.include_hot,
        json,
        "/include_hot",
        pbf_v2(co.include_hot),
    );
    co.include_hov2 = json_pbf_default(
        cfg.include_hov2,
        json,
        "/include_hov2",
        pbf_v2(co.include_hov2),
    );
    co.include_hov3 = json_pbf_default(
        cfg.include_hov3,
        json,
        "/include_hov3",
        pbf_v2(co.include_hov3),
    );

    co.fixed_speed = json_pbf_ranged_default(
        &K_FIXED_SPEED_RANGE,
        json,
        "/fixed_speed",
        pbf_v2(co.fixed_speed),
        warnings,
    );

    // Dimensions
    ranged!(cfg.height, "/height", height, set_height, has_height_case);
    ranged!(cfg.width, "/width", width, set_width, has_width_case);
    ranged!(cfg.length, "/length", length, set_length, has_length_case);
    ranged!(cfg.weight, "/weight", weight, set_weight, has_weight_case);
}

/// `ParseCosting(doc, costing_options_key, options, warnings)`: parses every costing the
/// request's costing type needs into `options.costings`.
pub fn parse_costing_options(
    doc: &Value,
    costing_options_key: &str,
    options: &mut Options,
    warnings: &mut Warnings,
) -> Result<()> {
    let costing_type =
        Type::try_from(options.costing_type).map_err(|_| Error::logic("Unknown costing"))?;
    for &t in costing_type_mapping(costing_type) {
        let costing_str = costing_enum_name(t);
        if costing_str.is_empty() {
            continue;
        }
        let key = format!("{costing_options_key}/{costing_str}");
        let costing = options.costings.entry(t as i32).or_default();
        parse_costing(doc, &key, costing, warnings, Some(t))?;
    }
    Ok(())
}

/// `ParseCosting(doc, key, costing, warnings, costing_type)`. With `costing_type == None`
/// the type is read from the `costing` member of the json object at `key`.
pub fn parse_costing(
    doc: &Value,
    key: &str,
    costing: &mut Costing,
    warnings: &mut Warnings,
    costing_type: Option<Type>,
) -> Result<()> {
    let costing_type = if let Some(t) = costing_type {
        t
    } else {
        let json = json::get_child_optional(doc, key);
        let costing_str = json
            .and_then(Value::as_object)
            .and_then(|o| o.get("costing"))
            .and_then(Value::as_str)
            .ok_or_else(|| ValhallaError::from_code(127))?;
        costing_enum_parse(costing_str)
            .ok_or_else(|| ValhallaError::new(125, &format!("'{costing_str}'")))?
    };
    match costing_type {
        Type::Auto => crate::autocost::parse_auto_cost_options(doc, key, costing, warnings),
        Type::Bicycle => {
            crate::bicyclecost::parse_bicycle_cost_options(doc, key, costing, warnings);
        }
        Type::Bus => crate::autocost::parse_bus_cost_options(doc, key, costing, warnings),
        Type::Taxi => crate::autocost::parse_taxi_cost_options(doc, key, costing, warnings),
        Type::MotorScooter => {
            crate::motorscootercost::parse_motor_scooter_cost_options(doc, key, costing, warnings);
        }
        Type::Multimodal | Type::Bikeshare | Type::AutoPedestrian => {
            costing.set_costing_type(costing_type);
        }
        Type::Pedestrian => {
            crate::pedestriancost::parse_pedestrian_cost_options(doc, key, costing, warnings);
        }
        Type::Transit => {
            crate::transitcost::parse_transit_cost_options(doc, key, costing, warnings);
        }
        Type::Truck => crate::truckcost::parse_truck_cost_options(doc, key, costing, warnings),
        Type::Motorcycle => {
            crate::motorcyclecost::parse_motorcycle_cost_options(doc, key, costing, warnings);
        }
        Type::None => crate::nocost::parse_no_cost_options(doc, key, costing, warnings),
    }
    costing.set_costing_type(costing_type);
    Ok(())
}
