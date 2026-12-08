//! Port of `src/sif/truckcost.cc`: truck (HGV) costing.

use std::sync::Arc;

use baldr::{
    AccessRestriction, AccessType, ConditionalEvaluator, DirectedEdge, GraphId, GraphTile,
    K_AUTO_ACCESS, K_CURRENT_FLOW_MASK, K_DISABLE_FIXED_SPEED, K_MAX_ASSUMED_TRUCK_SPEED,
    K_MAX_SPEED_KPH, K_TRUCK_ACCESS, LimitedGraphReader, NodeInfo, RoadClass, Surface, TimeInfo,
    TransitDeparture, TurnType, Use,
};
use proto::Costing;
use proto::costing::Type;
use serde_json::Value;

use crate::cost_constants::{Cost, InternalTurn, TravelMode, VehicleType};
use crate::dynamic_cost::{
    DynamicCost, DynamicCostBase, K_DENSITY_FACTOR, K_DISALLOW_CLOSURE, K_MAX_FACTOR,
    K_MAX_HIGHWAY_BIAS_FACTOR, K_MAX_PENALTY, K_MIN_FACTOR, K_SPEED_FACTOR, K_TRANS_DENSITY_FACTOR,
    RangedDefault,
};
use crate::edge_label::EdgeLabel;
use crate::error::{Error, Result};
use crate::json;
use crate::options_ext::{CostingExt, OptionsExt};
use crate::osrm_car_duration::osrm_car_turn_duration;
use crate::parse::{
    BaseCostingOptionsConfig, Warnings, costing_enum_name, json_pbf_default,
    json_pbf_ranged_default, parse_base_cost_options, pbf_oneof, pbf_v2,
};

// Base transition costs. All "Service, other" roads are already penalized with the low class
// penalty, so for generic service roads these penalties add up.
const K_DEFAULT_SERVICE_PENALTY: f32 = 0.0;

// Other options
const K_DEFAULT_LOW_CLASS_PENALTY: f32 = 15.0;
const K_DEFAULT_LOW_CLASS_FACTOR: f32 = 1.5;
const K_DEFAULT_USE_TOLLS: f32 = 0.5;
const K_DEFAULT_USE_TRACKS: f32 = 0.0;
const K_DEFAULT_USE_LIVING_STREETS: f32 = 0.0;
const K_DEFAULT_USE_HIGHWAYS: f32 = 0.5;

// Default turn costs
const K_TC_STRAIGHT: f32 = 0.5;
const K_TC_SLIGHT: f32 = 0.75;
const K_TC_FAVORABLE: f32 = 1.0;
const K_TC_FAVORABLE_SHARP: f32 = 1.5;
const K_TC_CROSSING: f32 = 2.0;
const K_TC_UNFAVORABLE: f32 = 2.5;
const K_TC_UNFAVORABLE_SHARP: f32 = 3.5;
const K_TC_REVERSE: f32 = 9.5;
const K_TC_RAMP: f32 = 1.5;
const K_TC_ROUNDABOUT: f32 = 0.5;

// Default truck attributes
const K_DEFAULT_TRUCK_WEIGHT: f32 = 21.77;
const K_DEFAULT_TRUCK_AXLE_LOAD: f32 = 9.07;
const K_DEFAULT_TRUCK_HEIGHT: f32 = 4.11;
const K_DEFAULT_TRUCK_WIDTH: f32 = 2.6;
const K_DEFAULT_TRUCK_LENGTH: f32 = 21.64;
const K_DEFAULT_AXLE_COUNT: u32 = 5;

const K_RIGHT_SIDE_TURN_COSTS: [f32; 8] = [
    K_TC_STRAIGHT,
    K_TC_SLIGHT,
    K_TC_FAVORABLE,
    K_TC_FAVORABLE_SHARP,
    K_TC_REVERSE,
    K_TC_UNFAVORABLE_SHARP,
    K_TC_UNFAVORABLE,
    K_TC_SLIGHT,
];
const K_LEFT_SIDE_TURN_COSTS: [f32; 8] = [
    K_TC_STRAIGHT,
    K_TC_SLIGHT,
    K_TC_UNFAVORABLE,
    K_TC_UNFAVORABLE_SHARP,
    K_TC_REVERSE,
    K_TC_FAVORABLE_SHARP,
    K_TC_FAVORABLE,
    K_TC_SLIGHT,
];

// How much to favor truck routes.
const K_TRUCK_ROUTE_FACTOR: f32 = 0.85;
const K_DEFAULT_USE_TRUCK_ROUTE: f32 = 0.0;
const K_MIN_NON_TRUCK_ROUTE_FACTOR: f32 = 1.0;

const K_HIGHWAY_FACTOR: [f32; 8] = [1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const K_SURFACE_FACTOR: [f32; 7] = [0.0, 0.0, 0.0, 0.1, 0.2, 0.5, 1.0];

// Valid ranges and defaults
pub const K_LOW_CLASS_PENALTY_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_LOW_CLASS_PENALTY,
    max: K_MAX_PENALTY,
};
pub const K_LOW_CLASS_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_DEFAULT_LOW_CLASS_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_TRUCK_AXLE_LOAD_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_TRUCK_AXLE_LOAD,
    max: 40.0,
};
pub const K_USE_TOLLS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_TOLLS,
    max: 1.0,
};
pub const K_AXLE_COUNT_RANGE: RangedDefault<u32> = RangedDefault {
    min: 2,
    def: K_DEFAULT_AXLE_COUNT,
    max: 20,
};
pub const K_USE_HIGHWAYS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_HIGHWAYS,
    max: 1.0,
};
pub const K_TOP_SPEED_RANGE: RangedDefault<f32> = RangedDefault {
    min: 10.0,
    def: K_MAX_ASSUMED_TRUCK_SPEED as f32,
    max: K_MAX_SPEED_KPH as f32,
};
pub const K_HGV_NO_ACCESS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_MAX_PENALTY,
    max: K_MAX_PENALTY,
};
pub const K_USE_TRUCK_ROUTE_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_TRUCK_ROUTE,
    max: 1.0,
};

/// The truck `BaseCostingOptionsConfig` (`kBaseCostOptsConfig`).
#[must_use]
pub const fn base_cost_opts_config() -> BaseCostingOptionsConfig {
    let mut cfg = BaseCostingOptionsConfig::new();
    cfg.service_penalty.def = K_DEFAULT_SERVICE_PENALTY;
    cfg.use_tracks.def = K_DEFAULT_USE_TRACKS;
    cfg.use_living_streets.def = K_DEFAULT_USE_LIVING_STREETS;
    cfg.height.def = K_DEFAULT_TRUCK_HEIGHT;
    cfg.width.def = K_DEFAULT_TRUCK_WIDTH;
    cfg.length.def = K_DEFAULT_TRUCK_LENGTH;
    cfg.weight.def = K_DEFAULT_TRUCK_WEIGHT;
    cfg
}

#[inline]
fn b2f(b: bool) -> f32 {
    f32::from(u8::from(b))
}

/// Dynamic edge costing for truck routes (`TruckCost`).
#[derive(Clone, Debug)]
pub struct TruckCost {
    pub base: DynamicCostBase,
    pub type_: VehicleType,
    pub toll_factor: f32,
    /// Penalty (seconds) to go onto a residential or service road.
    pub low_class_penalty: f32,
    /// Factor added when the edge has a low road class.
    pub low_class_factor: f32,
    pub hazmat: bool,
    pub weight: f32,
    pub axle_load: f32,
    pub height: f32,
    pub width: f32,
    pub length: f32,
    pub highway_factor: f32,
    pub non_truck_route_factor: f32,
    pub axle_count: u8,
    /// Penalty for hgv=no edges when they are penalized instead of disallowed.
    pub no_hgv_access_penalty: f32,
}

impl TruckCost {
    /// `TruckCost(costing)`.
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        let base = DynamicCostBase::new(
            costing,
            TravelMode::Drive,
            u32::from(K_TRUCK_ACCESS),
            true,
            evaluator,
        );
        let mut c = Self {
            base,
            type_: VehicleType::Truck,
            toll_factor: 0.0,
            low_class_penalty: 0.0,
            low_class_factor: 0.0,
            hazmat: false,
            weight: 0.0,
            axle_load: 0.0,
            height: 0.0,
            width: 0.0,
            length: 0.0,
            highway_factor: 0.0,
            non_truck_route_factor: 0.0,
            axle_count: 0,
            no_hgv_access_penalty: 0.0,
        };
        c.get_base_costs(costing);
        let co = costing.options();

        c.low_class_penalty = co.low_class_penalty();
        // gets added to the base factor
        c.low_class_factor = co.low_class_factor() - 1.0;
        c.non_truck_route_factor = if co.use_truck_route < 0.5 {
            K_MIN_NON_TRUCK_ROUTE_FACTOR + 2.0 * co.use_truck_route
        } else {
            (K_MIN_NON_TRUCK_ROUTE_FACTOR - 5.0) + 12.0 * co.use_truck_route
        };

        c.hazmat = co.hazmat;
        c.weight = co.weight();
        c.axle_load = co.axle_load();
        c.height = co.height();
        c.width = co.width();
        c.length = co.length();
        c.axle_count = co.axle_count as u8;

        // Preference to use highways: 0.5 is neutral, above slightly prefers, below avoids.
        let use_highways = co.use_highways();
        if use_highways >= 0.5 {
            let f = 0.5 - use_highways;
            c.highway_factor = f * f * f;
        } else {
            let f = 1.0 - (use_highways * 2.0);
            c.highway_factor = K_MAX_HIGHWAY_BIAS_FACTOR * (f * f);
        }

        // Preference to use toll roads (separate from toll booth penalty).
        let use_tolls = co.use_tolls();
        c.toll_factor = if use_tolls < 0.5 {
            2.0 - 4.0 * use_tolls
        } else {
            (0.5 - use_tolls) * 0.03
        };

        // determine what to do with hgv=no edges
        let no_hgv_access_penalty_active = co.hgv_no_access_penalty() != K_MAX_PENALTY;
        c.no_hgv_access_penalty = b2f(no_hgv_access_penalty_active) * co.hgv_no_access_penalty();
        // set the access mask to both car & truck if that penalty is active
        c.base.access_mask = if no_hgv_access_penalty_active {
            u32::from(K_AUTO_ACCESS | K_TRUCK_ACCESS)
        } else {
            u32::from(K_TRUCK_ACCESS)
        };
        c
    }

    /// `AllowTransitions`: truck costing allows hierarchy transitions.
    #[must_use]
    pub fn allow_transitions(&self) -> bool {
        true
    }

    /// The common tail of `TransitionCost`/`TransitionCostReverse` after the hgv penalty.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn turn_cost(
        &self,
        mut c: Cost,
        idx: u32,
        node: &NodeInfo,
        edge: &DirectedEdge,
        pred_use: Use,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
    ) -> Cost {
        let b = &self.base;
        let stopimpact = edge.stopimpact(idx);
        let turntype = edge.turntype(idx);
        // Transition time = turncost * stopimpact * densityfactor
        if stopimpact > 0 && !b.shortest {
            let mut turn_cost = if edge.edge_to_right(idx) && edge.edge_to_left(idx) {
                K_TC_CROSSING
            } else if node.drive_on_right() {
                K_RIGHT_SIDE_TURN_COSTS[turntype.0 as usize]
            } else {
                K_LEFT_SIDE_TURN_COSTS[turntype.0 as usize]
            };

            if (edge.use_type() != Use::Ramp && pred_use == Use::Ramp)
                || (edge.use_type() == Use::Ramp && pred_use != Use::Ramp)
            {
                turn_cost += K_TC_RAMP;
                if edge.roundabout() {
                    turn_cost += K_TC_ROUNDABOUT;
                }
            }

            let mut seconds = turn_cost;
            let has_left = turntype == TurnType::Left || turntype == TurnType::SharpLeft;
            let has_right = turntype == TurnType::Right || turntype == TurnType::SharpRight;
            let has_reverse = turntype == TurnType::Reverse;
            let is_turn = has_left || has_right || has_reverse;
            if is_turn {
                seconds *= stopimpact as f32;
            }

            b.add_uturn_penalty(
                idx,
                node,
                edge,
                has_reverse,
                has_left,
                has_right,
                true,
                internal_turn,
                &mut seconds,
            );

            // Apply density factor and stop impact penalty if there isn't traffic on this edge
            if !has_measured_speed {
                if !is_turn {
                    seconds *= stopimpact as f32;
                }
                seconds *= K_TRANS_DENSITY_FACTOR[node.density() as usize];
            }
            c.cost += seconds;
        }

        // Account for the user preferring distance
        c.cost *= b.inv_distance_factor;
        c
    }
}

impl DynamicCost for TruckCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn allow_multi_pass(&self) -> bool {
        true
    }

    #[inline]
    fn allowed(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        tile: &GraphTile,
        edgeid: GraphId,
        current_time: u64,
        tz_index: u32,
        restriction_idx: &mut u8,
        destonly_access_restr_mask: &mut u8,
        mut edge_destonly: Option<&mut bool>,
    ) -> bool {
        let b = &self.base;
        // the user asked for this edge to be usable no matter what
        if b.allowed_linear_feature(edgeid) {
            return true;
        }
        // Check access, U-turn, and simple turn restriction.
        if !b.is_accessible_base(edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || ((pred.restrictions() & (1 << edge.localedgeidx())) != 0
                && !b.ignore_turn_restrictions)
            || edge.surface() == Surface::Impassable
            || b.is_user_avoid_edge(edgeid)
            || (!b.allow_destination_only && !pred.destonly() && edge.destonly_hgv())
            || (pred.closure_pruning() && b.is_closed(edge, tile))
            || (b.exclude_unpaved && !pred.unpaved() && edge.unpaved())
            || b.check_exclusions(true, edge, pred)
        {
            return false;
        }
        if let Some(d) = edge_destonly.as_deref_mut() {
            *d = edge.destonly_hgv();
        }
        self.evaluate_restrictions(
            b.access_mask,
            edge,
            tile,
            edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            pred.destonly(),
            edge_destonly,
        )
    }

    #[inline]
    fn allowed_reverse(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        opp_edge: &DirectedEdge,
        tile: &GraphTile,
        opp_edgeid: GraphId,
        current_time: u64,
        tz_index: u32,
        restriction_idx: &mut u8,
        destonly_access_restr_mask: &mut u8,
        mut edge_destonly: Option<&mut bool>,
    ) -> bool {
        let b = &self.base;
        if b.allowed_linear_feature(opp_edgeid) {
            return true;
        }
        if !b.is_accessible_base(opp_edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || ((opp_edge.restrictions() & (1 << pred.opp_local_idx())) != 0
                && !b.ignore_turn_restrictions)
            || opp_edge.surface() == Surface::Impassable
            || b.is_user_avoid_edge(opp_edgeid)
            || (!b.allow_destination_only && !pred.destonly() && opp_edge.destonly_hgv())
            || (pred.closure_pruning() && b.is_closed(opp_edge, tile))
            || (b.exclude_unpaved && !pred.unpaved() && opp_edge.unpaved())
            || b.check_exclusions(false, opp_edge, pred)
        {
            return false;
        }
        if let Some(d) = edge_destonly.as_deref_mut() {
            *d = opp_edge.destonly_hgv();
        }
        self.evaluate_restrictions(
            b.access_mask,
            opp_edge,
            tile,
            opp_edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            pred.destonly(),
            edge_destonly,
        )
    }

    #[inline]
    fn mode_specific_allowed(&self, restriction: &AccessRestriction) -> bool {
        let limit = || (restriction.value() as f64 * 0.01) as f32;
        // `value > limit` disallows, so a NaN dimension is allowed as in C++
        let exceeds = match restriction.access_type() {
            AccessType::Hazmat => self.hazmat && restriction.value() == 0,
            AccessType::MaxAxleLoad => self.axle_load > limit(),
            AccessType::MaxAxles => self.axle_count > restriction.value() as u8,
            AccessType::MaxHeight => self.height > limit(),
            AccessType::MaxLength => self.length > limit(),
            AccessType::MaxWeight => self.weight > limit(),
            AccessType::MaxWidth => self.width > limit(),
            _ => false,
        };
        !exceeds
    }

    fn edge_cost_transit(
        &self,
        _: &DirectedEdge,
        _: Option<&TransitDeparture>,
        _: u32,
    ) -> Result<Cost> {
        Err(Error::runtime(
            "TruckCost::EdgeCost does not support transit edges",
        ))
    }

    #[inline]
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost {
        let b = &self.base;
        let edge_speed = if b.fixed_speed == K_DISABLE_FIXED_SPEED {
            b.tile_speed(tile, edge, time_info, true, flow_sources)
        } else {
            b.fixed_speed
        };

        let cap = if edge.truck_speed() != 0 {
            edge.truck_speed().min(b.top_speed)
        } else {
            b.top_speed
        };
        let final_speed = edge_speed.min(cap);

        let sec = edge.length() as f32 * K_SPEED_FACTOR[final_speed as usize];

        if b.shortest {
            return Cost::new(edge.length() as f32, sec);
        }

        let mut factor = match edge.use_type() {
            Use::Ferry => b.ferry_factor,
            Use::RailFerry => b.rail_ferry_factor,
            _ => K_DENSITY_FACTOR[edge.density() as usize],
        };

        factor += self.highway_factor * K_HIGHWAY_FACTOR[edge.classification().0 as usize]
            + K_SURFACE_FACTOR[edge.surface().0 as usize]
            + b.speed_penalty(edge, tile, time_info, *flow_sources, edge_speed as f32)
            + b2f(edge.toll()) * self.toll_factor
            + (self.low_class_factor * b2f(edge.classification() >= RoadClass::Residential));

        if edge.truck_route() {
            factor *= K_TRUCK_ROUTE_FACTOR;
        } else {
            factor *= self.non_truck_route_factor;
        }

        match edge.use_type() {
            Use::Track => factor *= b.track_factor,
            Use::LivingStreet => factor *= b.living_street_factor,
            Use::ServiceRoad => factor *= b.service_factor,
            _ => {}
        }

        factor = b.apply_edge_factor(factor, edgeid);

        if b.is_closed(edge, tile) {
            // Add a penalty for traversing a closed edge
            factor *= b.closure_factor;
        }

        Cost::new(
            (sec * b.inv_distance_factor + edge.length() as f32 * b.distance_factor) * factor,
            sec,
        )
    }

    #[inline]
    fn transition_cost(
        &self,
        edge: &DirectedEdge,
        node: &NodeInfo,
        pred: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        edge_destonly: bool,
    ) -> Cost {
        let b = &self.base;
        // Get the transition cost for country crossing, ferry, gate, toll booth,
        // destination only, alley, maneuver penalty
        let idx = pred.opp_local_idx();
        let mut c = b.base_transition_cost(node, edge, pred, idx, edge_destonly, false);
        c.secs += osrm_car_turn_duration(edge, node, idx);

        // Penalty to transition onto low class roads.
        if !b.shortest
            && pred.classification() <= RoadClass::Unclassified
            && edge.classification() >= RoadClass::Residential
        {
            c.cost += self.low_class_penalty;
        }

        // Penalty if the request wants to avoid hgv=no edges instead of disallowing
        c.cost += self.no_hgv_access_penalty
            * b2f(pred.has_hgv_access() && (edge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) == 0);

        self.turn_cost(
            c,
            idx,
            node,
            edge,
            pred.use_type(),
            pred.has_measured_speed(),
            pred.internal_turn(),
        )
    }

    /// `opp_edge` is the predecessor of the transition (`pred` in C++) and `opp_pred_edge` the
    /// edge entered (`edge` in C++).
    #[inline]
    fn transition_cost_reverse(
        &self,
        idx: u32,
        node: &NodeInfo,
        opp_edge: &DirectedEdge,
        opp_pred_edge: &DirectedEdge,
        pred_label: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
        opp_edge_destonly: bool,
    ) -> Cost {
        let b = &self.base;
        let mut c = b.base_transition_cost(
            node,
            opp_pred_edge,
            opp_edge,
            idx,
            pred_label.destonly(),
            opp_edge_destonly,
        );
        c.secs += osrm_car_turn_duration(opp_pred_edge, node, opp_edge.opp_local_idx());

        // Penalty to transition onto low class roads.
        if !b.shortest
            && opp_edge.classification() <= RoadClass::Unclassified
            && opp_pred_edge.classification() >= RoadClass::Residential
        {
            c.cost += self.low_class_penalty;
        }

        // Penalty if the request wants to avoid hgv=no edges instead of disallowing
        c.cost += self.no_hgv_access_penalty
            * b2f((opp_edge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0
                && (opp_pred_edge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) == 0);

        self.turn_cost(
            c,
            idx,
            node,
            opp_pred_edge,
            opp_edge.use_type(),
            has_measured_speed,
            internal_turn,
        )
    }

    /// `float * double` evaluated in double and narrowed, as in C++.
    #[inline]
    fn a_star_cost_factor(&self) -> f32 {
        (f64::from(K_SPEED_FACTOR[self.base.top_speed as usize]) * self.base.min_linear_cost_factor)
            as f32
    }

    fn travel_type(&self) -> u8 {
        self.type_.0
    }

    #[inline]
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        let b = &self.base;
        if b.allowed_linear_feature(edgeid) {
            return true;
        }
        let allow_closures = (!b.filter_closures && (disallow_mask & K_DISALLOW_CLOSURE) == 0)
            || (b.flow_mask & K_CURRENT_FLOW_MASK) == 0;
        b.allowed_edge_base(edge, disallow_mask)
            && !edge.bss_connection()
            && (allow_closures || !tile.is_closed(edge).unwrap_or(false))
    }
}

/// `ParseTruckCostOptions`.
pub fn parse_truck_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    c.set_costing_type(Type::Truck);
    c.set_name(costing_enum_name(Type::Truck).to_owned());
    let json = json::get_child_or_null(doc, costing_options_key);
    parse_base_cost_options(json, c, &base_cost_opts_config(), warnings);
    let co = c.mutable_options();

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
        K_LOW_CLASS_PENALTY_RANGE,
        "/low_class_penalty",
        low_class_penalty,
        set_low_class_penalty,
        has_low_class_penalty_case
    );
    ranged!(
        K_LOW_CLASS_FACTOR_RANGE,
        "/low_class_factor",
        low_class_factor,
        set_low_class_factor,
        has_low_class_factor_case
    );
    co.hazmat = json_pbf_default(false, json, "/hazmat", pbf_v2(co.hazmat));
    ranged!(
        K_TRUCK_AXLE_LOAD_RANGE,
        "/axle_load",
        axle_load,
        set_axle_load,
        has_axle_load_case
    );
    ranged!(
        K_USE_TOLLS_RANGE,
        "/use_tolls",
        use_tolls,
        set_use_tolls,
        has_use_tolls_case
    );
    ranged!(
        K_USE_HIGHWAYS_RANGE,
        "/use_highways",
        use_highways,
        set_use_highways,
        has_use_highways_case
    );
    co.axle_count = json_pbf_ranged_default(
        &K_AXLE_COUNT_RANGE,
        json,
        "/axle_count",
        pbf_v2(co.axle_count),
        warnings,
    );
    ranged!(
        K_TOP_SPEED_RANGE,
        "/top_speed",
        top_speed,
        set_top_speed,
        has_top_speed_case
    );
    ranged!(
        K_HGV_NO_ACCESS_RANGE,
        "/hgv_no_access_penalty",
        hgv_no_access_penalty,
        set_hgv_no_access_penalty,
        has_hgv_no_access_penalty_case
    );
    co.use_truck_route = json_pbf_ranged_default(
        &K_USE_TRUCK_ROUTE_RANGE,
        json,
        "/use_truck_route",
        pbf_v2(co.use_truck_route),
        warnings,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use baldr::ConditionalTime;
    use proto::Options;

    struct NeverActive;
    impl ConditionalEvaluator for NeverActive {
        fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
            false
        }
    }

    /// Deterministic stand-in for `std::mt19937` + `uniform_real_distribution<float>`.
    struct Rng(u64);
    impl Rng {
        fn next_f32(&mut self, lo: f32, hi: f32) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            let unit = (self.0 >> 40) as f32 / (1u64 << 24) as f32;
            lo + unit * (hi - lo)
        }
    }

    fn make_distributor_from_range(range: &RangedDefault<f32>) -> (f32, f32) {
        let range_length = range.max - range.min;
        (range.min - range_length, range.max + range_length)
    }

    fn make_truckcost_from_json(property: &str, test_val: f32) -> TruckCost {
        let doc: Value = serde_json::from_str(&format!(
            r#"{{"costing": "truck", "costing_options":{{"truck":{{"{property}":{test_val}}}}}}}"#
        ))
        .unwrap();
        let mut options = Options {
            costing_type: Type::Truck as i32,
            ..Default::default()
        };
        let mut warnings = Warnings::new();
        crate::parse::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings)
            .unwrap();
        TruckCost::new(
            &options.costings[&(Type::Truck as i32)],
            Arc::new(NeverActive),
        )
    }

    fn is_between(v: f32, lo: f32, hi: f32) -> bool {
        lo <= v && v <= hi
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn truck_cost_test_truck_cost_params() {
        const ITERATIONS: usize = 250;
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let defaults = base_cost_opts_config();

        let mut check = |range: &RangedDefault<f32>,
                         key: &str,
                         get: &dyn Fn(&TruckCost) -> f32,
                         lo: f32,
                         hi: f32| {
            let (a, z) = make_distributor_from_range(range);
            for _ in 0..ITERATIONS {
                let t = make_truckcost_from_json(key, rng.next_f32(a, z));
                let v = get(&t);
                assert!(is_between(v, lo, hi), "{key}: {v} not in [{lo}, {hi}]");
            }
        };

        let r = defaults.maneuver_penalty;
        check(
            &r,
            "maneuver_penalty",
            &|t| t.base.maneuver_penalty,
            r.min,
            r.max,
        );
        let r = defaults.alley_penalty;
        check(&r, "alley_penalty", &|t| t.base.alley_penalty, r.min, r.max);
        let r = defaults.dest_only_penalty;
        check(
            &r,
            "destination_only_penalty",
            &|t| t.base.destination_only_penalty,
            r.min,
            r.max,
        );
        let r = defaults.gate_cost;
        check(&r, "gate_cost", &|t| t.base.gate_cost.secs, r.min, r.max);
        let r = defaults.gate_penalty;
        check(&r, "gate_penalty", &|t| t.base.gate_cost.cost, r.min, r.max);
        let r = defaults.toll_booth_cost;
        check(
            &r,
            "toll_booth_cost",
            &|t| t.base.toll_booth_cost.secs,
            r.min,
            r.max,
        );
        let r = defaults.toll_booth_penalty;
        check(
            &r,
            "toll_booth_penalty",
            &|t| t.base.toll_booth_cost.cost,
            r.min,
            r.max + defaults.toll_booth_cost.def,
        );
        let r = defaults.country_crossing_cost;
        check(
            &r,
            "country_crossing_cost",
            &|t| t.base.country_crossing_cost.secs,
            r.min,
            r.max,
        );
        let r = defaults.country_crossing_penalty;
        check(
            &r,
            "country_crossing_penalty",
            &|t| t.base.country_crossing_cost.cost,
            r.min,
            r.max + defaults.country_crossing_cost.def,
        );
        let r = defaults.ferry_cost;
        check(
            &r,
            "ferry_cost",
            &|t| t.base.ferry_transition_cost.secs,
            r.min,
            r.max,
        );
        let r = K_LOW_CLASS_PENALTY_RANGE;
        check(
            &r,
            "low_class_penalty",
            &|t| t.low_class_penalty,
            r.min,
            r.max,
        );
        let r = defaults.service_penalty;
        check(
            &r,
            "service_penalty",
            &|t| t.base.service_penalty,
            r.min,
            r.max,
        );
        let r = defaults.service_factor;
        check(
            &r,
            "service_factor",
            &|t| t.base.service_factor,
            r.min,
            r.max,
        );
        let r = K_TRUCK_AXLE_LOAD_RANGE;
        check(&r, "axle_load", &|t| t.axle_load, r.min, r.max);
    }

    #[test]
    fn truck_defaults_and_hgv_penalty() {
        let t = make_truckcost_from_json("hgv_no_access_penalty", 100.0);
        assert_eq!(t.no_hgv_access_penalty, 100.0);
        assert_eq!(
            t.base.access_mask,
            u32::from(K_AUTO_ACCESS | K_TRUCK_ACCESS)
        );
        assert!(t.base.is_hgv());

        let t = make_truckcost_from_json("foo", 0.0);
        assert_eq!(t.no_hgv_access_penalty, 0.0);
        assert_eq!(t.base.access_mask, u32::from(K_TRUCK_ACCESS));
        assert_eq!(t.axle_count, 5);
        assert_eq!(t.weight, K_DEFAULT_TRUCK_WEIGHT);
        assert_eq!(t.height, K_DEFAULT_TRUCK_HEIGHT);
        assert_eq!(t.base.top_speed, K_MAX_ASSUMED_TRUCK_SPEED);
        assert_eq!(t.low_class_factor, K_DEFAULT_LOW_CLASS_FACTOR - 1.0);
        assert_eq!(t.non_truck_route_factor, 1.0);
    }
}
