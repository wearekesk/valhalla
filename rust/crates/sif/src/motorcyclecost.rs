//! Port of `src/sif/motorcyclecost.cc`: motorcycle costing.

use std::sync::Arc;

use baldr::{
    ConditionalEvaluator, DirectedEdge, GraphId, GraphTile, K_CURRENT_FLOW_MASK,
    K_DISABLE_FIXED_SPEED, K_MAX_ASSUMED_SPEED, K_MAX_SPEED_KPH, K_MOTORCYCLE_ACCESS,
    LimitedGraphReader, NodeInfo, Surface, TimeInfo, TransitDeparture, TurnType, Use,
};
use proto::Costing;
use proto::costing::Type;
use serde_json::Value;

use crate::cost_constants::{Cost, InternalTurn, TravelMode, VehicleType};
use crate::dynamic_cost::{
    DynamicCost, DynamicCostBase, K_CURVATURE_FACTOR, K_CURVATURE_RURAL_DENSITY,
    K_CURVATURE_URBAN_DENSITY, K_DENSITY_FACTOR, K_DISALLOW_CLOSURE, K_MAX_HIGHWAY_BIAS_FACTOR,
    K_NEUTRAL_CURVATURE_STEP, K_SPEED_FACTOR, K_TRANS_DENSITY_FACTOR, RangedDefault,
};
use crate::edge_label::EdgeLabel;
use crate::error::{Error, Result};
use crate::json;
use crate::options_ext::{CostingExt, OptionsExt};
use crate::osrm_car_duration::osrm_car_turn_duration;
use crate::parse::{
    BaseCostingOptionsConfig, Warnings, costing_enum_name, json_pbf_ranged_default,
    parse_base_cost_options, pbf_oneof,
};

const K_DEFAULT_USE_HIGHWAYS: f32 = 0.5;
const K_DEFAULT_USE_TOLLS: f32 = 0.5;
const K_DEFAULT_USE_TRAILS: f32 = 0.0;

const K_MINIMUM_MOTORCYCLE_SURFACE: Surface = Surface::Impassable;

// Default turn costs (shared with motor_scooter)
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

pub const K_USE_HIGHWAYS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_HIGHWAYS,
    max: 1.0,
};
pub const K_USE_TOLLS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_TOLLS,
    max: 1.0,
};
pub const K_USE_TRAILS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_TRAILS,
    max: 1.0,
};
pub const K_MOTORCYCLE_SPEED_RANGE: RangedDefault<u32> = RangedDefault {
    min: 10,
    def: K_MAX_ASSUMED_SPEED as u32,
    max: K_MAX_SPEED_KPH,
};

const K_HIGHWAY_FACTOR: [f32; 8] = [1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const K_MAX_TRAIL_BIAS_FACTOR: f32 = 8.0;
const K_SURFACE_FACTOR: [f32; 7] = [0.0, 0.0, 0.0, 0.1, 0.2, 0.5, 1.0];

/// The motorcycle `BaseCostingOptionsConfig` (`kBaseCostOptsConfig`).
#[must_use]
pub const fn base_cost_opts_config() -> BaseCostingOptionsConfig {
    let mut cfg = BaseCostingOptionsConfig::new();
    cfg.disable_rail_ferry = true;
    cfg
}

/// The turn part of the motorcycle and motor scooter `TransitionCost`/`TransitionCostReverse`
/// (no internal u-turn penalty), applied to the base transition cost `c`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn moto_turn_cost(
    b: &DynamicCostBase,
    mut c: Cost,
    idx: u32,
    node: &NodeInfo,
    edge: &DirectedEdge,
    pred_use: Use,
    has_measured_speed: bool,
) -> Cost {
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
            false,
            InternalTurn::NoTurn,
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

/// The `Allowed(edge, tile, edgeid, disallow_mask)` override shared by motorcycle and scooter.
#[inline]
pub(crate) fn moto_allowed_edge(
    b: &DynamicCostBase,
    edge: &DirectedEdge,
    tile: &GraphTile,
    edgeid: GraphId,
    disallow_mask: u16,
) -> bool {
    if b.allowed_linear_feature(edgeid) {
        return true;
    }
    let allow_closures = (!b.filter_closures && (disallow_mask & K_DISALLOW_CLOSURE) == 0)
        || (b.flow_mask & K_CURRENT_FLOW_MASK) == 0;
    b.allowed_edge_base(edge, disallow_mask)
        && !edge.bss_connection()
        && (allow_closures || !tile.is_closed(edge).unwrap_or(false))
}

/// Dynamic edge costing for motorcycle routes (`MotorcycleCost`).
#[derive(Clone, Debug)]
pub struct MotorcycleCost {
    pub base: DynamicCostBase,
    pub type_: VehicleType,
    /// Factor applied when road has a toll.
    pub toll_factor: f32,
    /// How much the surface factors are applied when using trails.
    pub surface_factor: f32,
    /// Factor applied when road is a motorway or trunk.
    pub highway_factor: f32,
}

impl MotorcycleCost {
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        let base = DynamicCostBase::new(
            costing,
            TravelMode::Drive,
            u32::from(K_MOTORCYCLE_ACCESS),
            false,
            evaluator,
        );
        let mut c = Self {
            base,
            type_: VehicleType::Motorcycle,
            toll_factor: 0.0,
            surface_factor: 0.0,
            highway_factor: 0.0,
        };
        c.get_base_costs(costing);
        let co = costing.options();

        let use_highways = co.use_highways();
        if use_highways >= 0.5 {
            let f = 0.5 - use_highways;
            c.highway_factor = f * f * f;
        } else {
            let f = 1.0 - (use_highways * 2.0);
            c.highway_factor = K_MAX_HIGHWAY_BIAS_FACTOR * (f * f);
        }

        let use_tolls = co.use_tolls();
        c.toll_factor = if use_tolls < 0.5 {
            2.0 - 4.0 * use_tolls
        } else {
            (0.5 - use_tolls) * 0.03
        };

        let use_trails = co.use_trails();
        if use_trails >= 0.5 {
            let f = 0.5 - use_trails;
            c.surface_factor = f * f * f;
        } else {
            let f = 1.0 - use_trails * 2.0;
            // truncated through uint32_t as in C++
            c.surface_factor = (K_MAX_TRAIL_BIAS_FACTOR * (f * f)) as u32 as f32;
        }
        c
    }
}

impl DynamicCost for MotorcycleCost {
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
        if b.allowed_linear_feature(edgeid) {
            return true;
        }
        if !self.is_accessible(edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || ((pred.restrictions() & (1 << edge.localedgeidx())) != 0
                && !b.ignore_turn_restrictions)
            || edge.surface() > K_MINIMUM_MOTORCYCLE_SURFACE
            || b.is_user_avoid_edge(edgeid)
            || (!b.allow_destination_only && !pred.destonly() && edge.destonly())
            || (pred.closure_pruning() && self.is_closed(edge, tile))
            || b.check_exclusions(true, edge, pred)
        {
            return false;
        }
        if let Some(d) = edge_destonly.as_deref_mut() {
            *d = edge.destonly();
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
        if !self.is_accessible(opp_edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || ((opp_edge.restrictions() & (1 << pred.opp_local_idx())) != 0
                && !b.ignore_turn_restrictions)
            || opp_edge.surface() > K_MINIMUM_MOTORCYCLE_SURFACE
            || b.is_user_avoid_edge(opp_edgeid)
            || (!b.allow_destination_only && !pred.destonly() && opp_edge.destonly())
            || (pred.closure_pruning() && self.is_closed(opp_edge, tile))
            || b.check_exclusions(false, opp_edge, pred)
        {
            return false;
        }
        if let Some(d) = edge_destonly.as_deref_mut() {
            *d = opp_edge.destonly();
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

    fn edge_cost_transit(
        &self,
        _: &DirectedEdge,
        _: Option<&TransitDeparture>,
        _: u32,
    ) -> Result<Cost> {
        Err(Error::runtime(
            "MotorcycleCost::EdgeCost does not support transit edges",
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
            b.tile_speed(tile, edge, time_info, false, flow_sources)
        } else {
            b.fixed_speed
        };
        let final_speed = edge_speed.min(b.top_speed);
        let sec = edge.length() as f32 * K_SPEED_FACTOR[final_speed as usize];

        if b.shortest {
            return Cost::new(edge.length() as f32, sec);
        }

        if edge.use_type() == Use::Ferry {
            return Cost::new(sec * b.ferry_factor, sec);
        }

        let mut factor = K_DENSITY_FACTOR[edge.density() as usize]
            + self.highway_factor * K_HIGHWAY_FACTOR[edge.classification().0 as usize]
            + self.surface_factor * K_SURFACE_FACTOR[edge.surface().0 as usize];
        factor += b.speed_penalty(edge, tile, time_info, *flow_sources, edge_speed as f32);
        if edge.toll() {
            factor += self.toll_factor;
        }

        match edge.use_type() {
            Use::Track => factor *= b.track_factor,
            Use::LivingStreet => factor *= b.living_street_factor,
            Use::ServiceRoad => factor *= b.service_factor,
            _ => {}
        }
        if self.is_closed(edge, tile) {
            factor *= b.closure_factor;
        }

        factor = b.apply_edge_factor(factor, edgeid);
        if b.curvature_step > K_NEUTRAL_CURVATURE_STEP {
            let curvature = if edge.use_type() != Use::Road
                || edge.link()
                || edge.roundabout()
                || edge.internal()
            {
                0
            } else {
                edge.curvature()
            };
            let step = b.curvature_step as usize;
            if edge.density() < K_CURVATURE_RURAL_DENSITY {
                factor *= K_CURVATURE_FACTOR[step][curvature as usize];
            } else if edge.density() < K_CURVATURE_URBAN_DENSITY {
                factor *=
                    b.suburban_curvature_factor * K_CURVATURE_FACTOR[step][curvature as usize];
            } else {
                factor *= b.urban_curvature_factor;
            }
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
        let idx = pred.opp_local_idx();
        let mut c = self
            .base
            .base_transition_cost(node, edge, pred, idx, edge_destonly, false);
        c.secs += osrm_car_turn_duration(edge, node, idx);
        moto_turn_cost(
            &self.base,
            c,
            idx,
            node,
            edge,
            pred.use_type(),
            pred.has_measured_speed(),
        )
    }

    /// `opp_edge` is the transition's predecessor and `opp_pred_edge` the edge entered.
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
        _internal_turn: InternalTurn,
        opp_edge_destonly: bool,
    ) -> Cost {
        let mut c = self.base.base_transition_cost(
            node,
            opp_pred_edge,
            opp_edge,
            idx,
            pred_label.destonly(),
            opp_edge_destonly,
        );
        c.secs += osrm_car_turn_duration(opp_pred_edge, node, opp_edge.opp_local_idx());
        moto_turn_cost(
            &self.base,
            c,
            idx,
            node,
            opp_pred_edge,
            opp_edge.use_type(),
            has_measured_speed,
        )
    }

    fn a_star_cost_factor(&self) -> f32 {
        // float * double, narrowed back to float on return
        (f64::from(K_SPEED_FACTOR[self.base.top_speed as usize]) * self.base.min_linear_cost_factor)
            as f32
    }

    fn travel_type(&self) -> u8 {
        VehicleType::Motorcycle.0
    }

    #[inline]
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        moto_allowed_edge(&self.base, edge, tile, edgeid, disallow_mask)
    }
}

/// `ParseMotorcycleCostOptions`.
pub fn parse_motorcycle_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    c.set_costing_type(Type::Motorcycle);
    c.set_name(costing_enum_name(Type::Motorcycle).to_owned());
    let json = json::get_child_or_null(doc, costing_options_key);
    parse_base_cost_options(json, c, &base_cost_opts_config(), warnings);
    let co = c.mutable_options();
    let v = json_pbf_ranged_default(
        &K_USE_HIGHWAYS_RANGE,
        json,
        "/use_highways",
        pbf_oneof(co.has_use_highways_case(), co.use_highways()),
        warnings,
    );
    co.set_use_highways(v);
    let v = json_pbf_ranged_default(
        &K_USE_TOLLS_RANGE,
        json,
        "/use_tolls",
        pbf_oneof(co.has_use_tolls_case(), co.use_tolls()),
        warnings,
    );
    co.set_use_tolls(v);
    let v = json_pbf_ranged_default(
        &K_USE_TRAILS_RANGE,
        json,
        "/use_trails",
        pbf_oneof(co.has_use_trails_case(), co.use_trails()),
        warnings,
    );
    co.set_use_trails(v);
    // top_speed is a float field parsed through a uint32 range, as in C++
    let v = json_pbf_ranged_default(
        &K_MOTORCYCLE_SPEED_RANGE,
        json,
        "/top_speed",
        pbf_oneof(co.has_top_speed_case(), co.top_speed() as u32),
        warnings,
    );
    co.set_top_speed(v as f32);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::dynamic_cost::K_CURVATURE_STEPS;
    use baldr::{ConditionalTime, K_MAX_CURVATURE_FACTOR};

    pub(crate) struct NoTime;
    impl ConditionalEvaluator for NoTime {
        fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
            false
        }
    }

    /// Deterministic xorshift generator standing in for `std::mt19937`.
    pub(crate) struct Rng(u64);
    impl Rng {
        pub(crate) fn new() -> Self {
            Self(0x9E37_79B9_7F4A_7C15)
        }
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        /// `uniform_real_distribution(range.min - len, range.max + len)`.
        pub(crate) fn around(&mut self, range: &RangedDefault<f32>) -> f32 {
            let len = range.max - range.min;
            let (lo, hi) = (range.min - len, range.max + len);
            let u = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
            (f64::from(lo) + u * f64::from(hi - lo)) as f32
        }
        /// `uniform_int_distribution` around a `u32` range, clamped below at 0.
        pub(crate) fn around_u32(&mut self, range: &RangedDefault<u32>) -> u32 {
            let len = range.max - range.min;
            let lo = range.min.saturating_sub(len);
            let hi = range.max + len;
            lo + (self.next_u64() % u64::from(hi - lo + 1)) as u32
        }
    }

    pub(crate) fn parse(
        costing: &str,
        t: Type,
        property: &str,
        value: &serde_json::Value,
    ) -> Costing {
        let doc = serde_json::json!({"costing": costing, "costing_options": {costing: {property: value}}});
        let mut options = proto::Options {
            costing_type: t as i32,
            ..Default::default()
        };
        let mut warnings = Warnings::new();
        crate::parse::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings)
            .unwrap();
        options.costings.remove(&(t as i32)).unwrap()
    }

    fn make(property: &str, v: f32) -> MotorcycleCost {
        let c = parse(
            "motorcycle",
            Type::Motorcycle,
            property,
            &serde_json::json!(v),
        );
        MotorcycleCost::new(&c, Arc::new(NoTime))
    }

    fn between(v: f32, lo: f32, hi: f32) -> bool {
        v >= lo && v <= hi
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn motorcycle_cost_test_motorcycle_cost_params() {
        const N: usize = 250;
        let mut g = Rng::new();
        let d = base_cost_opts_config();

        for _ in 0..N {
            let t = make("maneuver_penalty", g.around(&d.maneuver_penalty));
            assert!(between(
                t.base.maneuver_penalty,
                d.maneuver_penalty.min,
                d.maneuver_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("alley_penalty", g.around(&d.alley_penalty));
            assert!(between(
                t.base.alley_penalty,
                d.alley_penalty.min,
                d.alley_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("destination_only_penalty", g.around(&d.dest_only_penalty));
            assert!(between(
                t.base.destination_only_penalty,
                d.dest_only_penalty.min,
                d.dest_only_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("gate_cost", g.around(&d.gate_cost));
            assert!(between(
                t.base.gate_cost.secs,
                d.gate_cost.min,
                d.gate_cost.max
            ));
        }
        for _ in 0..N {
            let t = make("gate_penalty", g.around(&d.gate_penalty));
            assert!(between(
                t.base.gate_cost.cost,
                d.gate_penalty.min,
                d.gate_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("toll_booth_cost", g.around(&d.toll_booth_cost));
            assert!(between(
                t.base.toll_booth_cost.secs,
                d.toll_booth_cost.min,
                d.toll_booth_cost.max
            ));
        }
        for _ in 0..N {
            let t = make("toll_booth_penalty", g.around(&d.toll_booth_penalty));
            assert!(between(
                t.base.toll_booth_cost.cost,
                d.toll_booth_penalty.min,
                d.toll_booth_penalty.max + d.toll_booth_cost.def
            ));
        }
        for _ in 0..N {
            let t = make("country_crossing_cost", g.around(&d.country_crossing_cost));
            assert!(between(
                t.base.country_crossing_cost.secs,
                d.country_crossing_cost.min,
                d.country_crossing_cost.max
            ));
        }
        for _ in 0..N {
            let t = make(
                "country_crossing_penalty",
                g.around(&d.country_crossing_penalty),
            );
            assert!(between(
                t.base.country_crossing_cost.cost,
                d.country_crossing_penalty.min,
                d.country_crossing_penalty.max + d.country_crossing_cost.def
            ));
        }
        for _ in 0..N {
            let t = make("ferry_cost", g.around(&d.ferry_cost));
            assert!(between(
                t.base.ferry_transition_cost.secs,
                d.ferry_cost.min,
                d.ferry_cost.max
            ));
        }
        for _ in 0..N {
            let t = make("service_penalty", g.around(&d.service_penalty));
            assert!(between(
                t.base.service_penalty,
                d.service_penalty.min,
                d.service_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("service_factor", g.around(&d.service_factor));
            assert!(between(
                t.base.service_factor,
                d.service_factor.min,
                d.service_factor.max
            ));
        }
    }

    #[test]
    #[allow(clippy::float_cmp, clippy::needless_range_loop)]
    fn motorcycle_cost_test_curvature_factor_array() {
        let max_c = K_MAX_CURVATURE_FACTOR as usize;
        for s in 0..=K_NEUTRAL_CURVATURE_STEP as usize {
            for c in 0..=max_c {
                assert_eq!(K_CURVATURE_FACTOR[s][c], 1.0);
            }
        }
        for s in 0..K_CURVATURE_STEPS as usize {
            assert_eq!(K_CURVATURE_FACTOR[s][max_c], 1.0);
        }
        for s in K_NEUTRAL_CURVATURE_STEP as usize + 1..K_CURVATURE_STEPS as usize {
            for c in 0..max_c {
                assert!(K_CURVATURE_FACTOR[s][c] > K_CURVATURE_FACTOR[s][c + 1]);
                assert!(K_CURVATURE_FACTOR[s][c] > K_CURVATURE_FACTOR[s - 1][c]);
            }
        }
    }
}
