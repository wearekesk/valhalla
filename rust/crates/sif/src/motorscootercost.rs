//! Port of `src/sif/motorscootercost.cc`: motor scooter (moped) costing.

use std::sync::Arc;

use baldr::{
    ConditionalEvaluator, DirectedEdge, GraphId, GraphTile, K_DISABLE_FIXED_SPEED, K_MOPED_ACCESS,
    LimitedGraphReader, NodeInfo, Surface, TimeInfo, TransitDeparture, Use,
};
use proto::Costing;
use proto::costing::Type;
use serde_json::Value;

use crate::cost_constants::{Cost, InternalTurn, TravelMode, VehicleType};
use crate::dynamic_cost::{
    DynamicCost, DynamicCostBase, K_DENSITY_FACTOR, K_SPEED_FACTOR, RangedDefault,
};
use crate::edge_label::EdgeLabel;
use crate::error::{Error, Result};
use crate::json;
use crate::motorcyclecost::{moto_allowed_edge, moto_turn_cost};
use crate::options_ext::{CostingExt, OptionsExt};
use crate::osrm_car_duration::osrm_car_turn_duration;
use crate::parse::{
    BaseCostingOptionsConfig, Warnings, costing_enum_name, json_pbf_ranged_default,
    parse_base_cost_options, pbf_oneof,
};

const K_DEFAULT_DESTINATION_ONLY_PENALTY: f32 = 120.0;
const K_DEFAULT_USE_HILLS: f32 = 0.5;
const K_DEFAULT_USE_PRIMARY: f32 = 0.5;

const K_MINIMUM_TOP_SPEED: u32 = 20;
const K_DEFAULT_TOP_SPEED: u32 = 45;
const K_MAXIMUM_TOP_SPEED: u32 = 120;
const K_MINIMUM_SCOOTER_SURFACE: Surface = Surface::Dirt;

pub const K_USE_HILLS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_HILLS,
    max: 1.0,
};
pub const K_USE_PRIMARY_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_PRIMARY,
    max: 1.0,
};
pub const K_TOP_SPEED_RANGE: RangedDefault<u32> = RangedDefault {
    min: K_MINIMUM_TOP_SPEED,
    def: K_DEFAULT_TOP_SPEED,
    max: K_MAXIMUM_TOP_SPEED,
};

const K_DESTINATION_ONLY_FACTOR: f32 = 0.2;

const K_ROAD_CLASS_FACTOR: [f32; 8] = [1.0, 0.5, 0.2, 0.1, 0.05, 0.05, 0.0, 0.5];

const K_MAX_GRADE_FACTOR: usize = 15;

const K_AVOID_HILLS_STRENGTH: [f32; 16] = [
    1.0, 0.8, 0.5, 0.2, 0.1, 0.0, 0.05, 0.1, 0.3, 0.8, 2.0, 3.0, 4.5, 6.0, 8.0, 10.0,
];

const K_GRADE_BASED_SPEED_FACTOR: [f32; 16] = [
    1.25, 1.2, 1.15, 1.1, 1.05, 1.0, 1.0, 1.0, 0.95, 0.75, 0.6, 0.5, 0.45, 0.4, 0.35, 0.25,
];

const K_SURFACE_SPEED_FACTORS: [f32; 8] = [1.0, 1.0, 0.9, 0.6, 0.1, 0.0, 0.0, 0.0];

/// The motor scooter `BaseCostingOptionsConfig` (`kBaseCostOptsConfig`).
#[must_use]
pub const fn base_cost_opts_config() -> BaseCostingOptionsConfig {
    let mut cfg = BaseCostingOptionsConfig::new();
    cfg.dest_only_penalty.def = K_DEFAULT_DESTINATION_ONLY_PENALTY;
    cfg.disable_toll_booth = true;
    cfg.disable_rail_ferry = true;
    cfg
}

/// Dynamic edge costing for motor scooter routes (`MotorScooterCost`).
#[derive(Clone, Debug)]
pub struct MotorScooterCost {
    pub base: DynamicCostBase,
    /// Road factor based on use_primary.
    pub road_factor: f32,
    pub grade_penalty: [f32; 16],
}

impl MotorScooterCost {
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        let base = DynamicCostBase::new(
            costing,
            TravelMode::Drive,
            u32::from(K_MOPED_ACCESS),
            false,
            evaluator,
        );
        let mut c = Self {
            base,
            road_factor: 0.0,
            grade_penalty: [0.0; 16],
        };
        c.get_base_costs(costing);
        let co = costing.options();

        let use_hills = co.use_hills();
        let avoid_hills = 1.0 - use_hills;
        for i in 0..=K_MAX_GRADE_FACTOR {
            c.grade_penalty[i] = avoid_hills * K_AVOID_HILLS_STRENGTH[i];
        }

        let use_primary = co.use_primary();
        c.road_factor = if use_primary >= 0.5 {
            1.5 - use_primary
        } else {
            3.0 - use_primary * 5.0
        };
        c
    }
}

impl DynamicCost for MotorScooterCost {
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
            || edge.surface() > K_MINIMUM_SCOOTER_SURFACE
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
            || opp_edge.surface() > K_MINIMUM_SCOOTER_SURFACE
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
            "MotorScooterCost::EdgeCost does not support transit edges",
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
        let speed = if b.fixed_speed == K_DISABLE_FIXED_SPEED {
            b.tile_speed(tile, edge, time_info, false, flow_sources)
        } else {
            b.fixed_speed
        };

        if edge.use_type() == Use::Ferry {
            let sec = edge.length() as f32 * K_SPEED_FACTOR[speed as usize];
            return Cost::new(sec * b.ferry_factor, sec);
        }

        let scooter_speed = 1.0f32.max(
            b.top_speed.min(speed) as f32
                * K_SURFACE_SPEED_FACTORS[edge.surface().0 as usize]
                * K_GRADE_BASED_SPEED_FACTOR[edge.weighted_grade() as usize],
        ) as u32;

        let sec = edge.length() as f32 * K_SPEED_FACTOR[scooter_speed as usize];

        if b.shortest {
            return Cost::new(edge.length() as f32, sec);
        }

        let mut factor = 1.0
            + (K_DENSITY_FACTOR[edge.density() as usize] - 0.85)
            + (self.road_factor * K_ROAD_CLASS_FACTOR[edge.classification().0 as usize])
            + self.grade_penalty[edge.weighted_grade() as usize]
            + b.speed_penalty(edge, tile, time_info, *flow_sources, speed as f32);

        if edge.destonly() {
            factor += K_DESTINATION_ONLY_FACTOR;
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
        VehicleType::MotorScooter.0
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

/// `ParseMotorScooterCostOptions`.
pub fn parse_motor_scooter_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    c.set_costing_type(Type::MotorScooter);
    c.set_name(costing_enum_name(Type::MotorScooter).to_owned());
    let json = json::get_child_or_null(doc, costing_options_key);
    parse_base_cost_options(json, c, &base_cost_opts_config(), warnings);
    let co = c.mutable_options();
    // top_speed is a float field parsed through a uint32 range, as in C++
    let v = json_pbf_ranged_default(
        &K_TOP_SPEED_RANGE,
        json,
        "/top_speed",
        pbf_oneof(co.has_top_speed_case(), co.top_speed() as u32),
        warnings,
    );
    co.set_top_speed(v as f32);
    let v = json_pbf_ranged_default(
        &K_USE_HILLS_RANGE,
        json,
        "/use_hills",
        pbf_oneof(co.has_use_hills_case(), co.use_hills()),
        warnings,
    );
    co.set_use_hills(v);
    let v = json_pbf_ranged_default(
        &K_USE_PRIMARY_RANGE,
        json,
        "/use_primary",
        pbf_oneof(co.has_use_primary_case(), co.use_primary()),
        warnings,
    );
    co.set_use_primary(v);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motorcyclecost::tests::{NoTime, Rng, parse};

    fn make(property: &str, v: &serde_json::Value) -> MotorScooterCost {
        let c = parse("motor_scooter", Type::MotorScooter, property, v);
        MotorScooterCost::new(&c, Arc::new(NoTime))
    }

    fn between<T: PartialOrd + Copy>(v: T, lo: T, hi: T) -> bool {
        v >= lo && v <= hi
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn motorscooter_cost_test_motor_scooter_cost_params() {
        const N: usize = 250;
        let mut g = Rng::new();
        let d = base_cost_opts_config();
        let f = |v: f32| serde_json::json!(v);

        for _ in 0..N {
            let t = make("maneuver_penalty", &f(g.around(&d.maneuver_penalty)));
            assert!(between(
                t.base.maneuver_penalty,
                d.maneuver_penalty.min,
                d.maneuver_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("alley_penalty", &f(g.around(&d.alley_penalty)));
            assert!(between(
                t.base.alley_penalty,
                d.alley_penalty.min,
                d.alley_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make(
                "destination_only_penalty",
                &f(g.around(&d.dest_only_penalty)),
            );
            assert!(between(
                t.base.destination_only_penalty,
                d.dest_only_penalty.min,
                d.dest_only_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("gate_cost", &f(g.around(&d.gate_cost)));
            assert!(between(
                t.base.gate_cost.secs,
                d.gate_cost.min,
                d.gate_cost.max
            ));
        }
        for _ in 0..N {
            let t = make("gate_penalty", &f(g.around(&d.gate_penalty)));
            assert!(between(
                t.base.gate_cost.cost,
                d.gate_penalty.min,
                d.gate_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make(
                "country_crossing_cost",
                &f(g.around(&d.country_crossing_cost)),
            );
            assert!(between(
                t.base.country_crossing_cost.secs,
                d.country_crossing_cost.min,
                d.country_crossing_cost.max
            ));
        }
        for _ in 0..N {
            let t = make(
                "country_crossing_penalty",
                &f(g.around(&d.country_crossing_penalty)),
            );
            assert!(between(
                t.base.country_crossing_cost.cost,
                d.country_crossing_penalty.min,
                d.country_crossing_penalty.max + d.country_crossing_cost.def
            ));
        }
        for _ in 0..N {
            let t = make("ferry_cost", &f(g.around(&d.ferry_cost)));
            assert!(between(
                t.base.ferry_transition_cost.secs,
                d.ferry_cost.min,
                d.ferry_cost.max
            ));
        }
        for _ in 0..N {
            let t = make("top_speed", &f(g.around_u32(&K_TOP_SPEED_RANGE) as f32));
            assert!(between(
                t.base.top_speed,
                K_TOP_SPEED_RANGE.min,
                K_TOP_SPEED_RANGE.max
            ));
        }
        for _ in 0..N {
            let t = make("service_penalty", &f(g.around(&d.service_penalty)));
            assert!(between(
                t.base.service_penalty,
                d.service_penalty.min,
                d.service_penalty.max
            ));
        }
        for _ in 0..N {
            let t = make("service_factor", &f(g.around(&d.service_factor)));
            assert!(between(
                t.base.service_factor,
                d.service_factor.min,
                d.service_factor.max
            ));
        }
    }

    #[test]
    fn default_top_speed_is_45() {
        let t = make("foo", &serde_json::json!(1));
        assert_eq!(t.base.top_speed, 45);
    }
}
