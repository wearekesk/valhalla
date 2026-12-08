//! Port of `src/sif/autocost.cc`: auto costing and its bus and taxi variants.

use std::sync::Arc;

use baldr::{
    AccessRestriction, AccessType, ConditionalEvaluator, DirectedEdge, GraphId, GraphTile,
    HOVEdgeType, K_AUTO_ACCESS, K_BUS_ACCESS, K_CURRENT_FLOW_MASK, K_DEFAULT_FLOW_MASK,
    K_DISABLE_FIXED_SPEED, K_HOV_ACCESS, K_MAX_ASSUMED_SPEED, K_MAX_SPEED_KPH, K_TAXI_ACCESS,
    LimitedGraphReader, NodeInfo, Surface, TimeInfo, TransitDeparture, TurnType, Use,
};
use proto::Costing;
use proto::costing::Type;
use serde_json::Value;

use crate::cost_constants::{Cost, InternalTurn, TravelMode, VehicleType};
use crate::dynamic_cost::{
    DynamicCost, DynamicCostBase, K_DENSITY_FACTOR, K_DISALLOW_CLOSURE, K_MAX_FACTOR,
    K_MAX_HIGHWAY_BIAS_FACTOR, K_MIN_FACTOR, K_SPEED_FACTOR, K_TRANS_DENSITY_FACTOR, RangedDefault,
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

// Base transition costs
const K_DEFAULT_SERVICE_PENALTY: f32 = 75.0;

// Other options
const K_DEFAULT_USE_HIGHWAYS: f32 = 0.5;
const K_DEFAULT_USE_TOLLS: f32 = 0.5;
const K_DEFAULT_USE_TRACKS: f32 = 0.0;
const K_DEFAULT_RESTRICTION_PROBABILITY: u32 = 100;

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

const K_TAXI_FACTOR: f32 = 0.85;
const K_DEFAULT_ALLEY_FACTOR: f32 = 1.0;
const K_TURN_CHANNEL_FACTOR: f32 = 0.6;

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

pub const K_ALLEY_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_DEFAULT_ALLEY_FACTOR,
    max: K_MAX_FACTOR,
};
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
pub const K_PROBABILITY_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_DEFAULT_RESTRICTION_PROBABILITY,
    max: 100,
};
pub const K_VEHICLE_SPEED_RANGE: RangedDefault<u32> = RangedDefault {
    min: 10,
    def: K_MAX_ASSUMED_SPEED as u32,
    max: K_MAX_SPEED_KPH,
};

const K_HIGHWAY_FACTOR: [f32; 8] = [1.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const K_SURFACE_FACTOR: [f32; 7] = [0.0, 0.0, 0.0, 0.1, 0.2, 0.5, 1.0];

/// The auto `BaseCostingOptionsConfig` (`kBaseCostOptsConfig`).
#[must_use]
pub const fn base_cost_opts_config() -> BaseCostingOptionsConfig {
    let mut cfg = BaseCostingOptionsConfig::new();
    cfg.service_penalty.def = K_DEFAULT_SERVICE_PENALTY;
    cfg.use_tracks.def = K_DEFAULT_USE_TRACKS;
    cfg
}

/// Dynamic edge costing for auto routes (`AutoCost`). `BusCost` and `TaxiCost` wrap it.
#[derive(Clone, Debug)]
pub struct AutoCost {
    pub base: DynamicCostBase,
    /// Vehicle type: car (default), bus.
    pub type_: VehicleType,
    pub highway_factor: f32,
    pub alley_factor: f32,
    pub toll_factor: f32,
    pub surface_factor: f32,
    pub height: f32,
    pub width: f32,
    pub length: f32,
    pub weight: f32,
}

impl AutoCost {
    /// `AutoCost(costing)` with the default auto and HOV access.
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        Self::with_access_mask(costing, u32::from(K_AUTO_ACCESS | K_HOV_ACCESS), evaluator)
    }

    /// `AutoCost(costing, access_mask)`.
    #[must_use]
    pub fn with_access_mask(
        costing: &Costing,
        access_mask: u32,
        evaluator: Arc<dyn ConditionalEvaluator>,
    ) -> Self {
        let base = DynamicCostBase::new(costing, TravelMode::Drive, access_mask, true, evaluator);
        let mut c = Self {
            base,
            type_: VehicleType::Car,
            highway_factor: 0.0,
            alley_factor: 0.0,
            toll_factor: 0.0,
            surface_factor: 0.5,
            height: 0.0,
            width: 0.0,
            length: 0.0,
            weight: 0.0,
        };
        c.get_base_costs(costing);
        let co = costing.options();

        c.alley_factor = co.alley_factor();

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
            4.0 - 8.0 * use_tolls
        } else {
            (0.5 - use_tolls) * 0.03
        };

        c.base.include_hot = co.include_hot;
        c.base.include_hov2 = co.include_hov2;
        c.base.include_hov3 = co.include_hov3;

        c.height = co.height();
        c.width = co.width();
        c.length = co.length();
        c.weight = co.weight();
        c
    }

    /// `IsHOVAllowed`.
    #[inline]
    #[must_use]
    pub fn is_hov_allowed(&self, edge: &DirectedEdge) -> bool {
        // A non-hov edge means hov is allowed.
        if !edge.is_hov_only() {
            return true;
        }
        if self.base.include_hov3 {
            return true;
        }
        if self.base.include_hov2 && edge.hov_type() == HOVEdgeType::HOV2 {
            return true;
        }
        if self.base.include_hot && edge.toll() {
            return true;
        }
        false
    }

    /// `AutoCost::Allowed(edge, tile, edgeid, disallow_mask)`.
    #[inline]
    fn allowed_edge_impl(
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
            && self.is_hov_allowed(edge)
    }

    /// The forward `Allowed` shared by the three variants. Bus and taxi test the simple turn
    /// restriction against `ignore_restrictions` where auto uses `ignore_turn_restrictions`.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn allowed_impl(
        &self,
        ignore_simple_restrictions: bool,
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
        // Check access, U-turn, and simple turn restriction. Allow U-turns at dead-end nodes in
        // case the origin is inside a not thru region and a heading selected an edge entering it.
        if !b.is_accessible_base(edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || ((pred.restrictions() & (1 << edge.localedgeidx())) != 0
                && !ignore_simple_restrictions)
            || edge.surface() == Surface::Impassable
            || b.is_user_avoid_edge(edgeid)
            || (!b.allow_destination_only && !pred.destonly() && edge.destonly())
            || (pred.closure_pruning() && b.is_closed(edge, tile))
            || (b.exclude_unpaved && !pred.unpaved() && edge.unpaved())
            || !self.is_hov_allowed(edge)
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

    /// The reverse `AllowedReverse`, identical for the three variants.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn allowed_reverse_impl(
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
            || (!b.allow_destination_only && !pred.destonly() && opp_edge.destonly())
            || (pred.closure_pruning() && b.is_closed(opp_edge, tile))
            || (b.exclude_unpaved && !pred.unpaved() && opp_edge.unpaved())
            || !self.is_hov_allowed(opp_edge)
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

    /// The common tail of `TransitionCost`/`TransitionCostReverse` after the base cost.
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

    /// `AutoCost::EdgeCost`.
    #[inline]
    fn auto_edge_cost(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost {
        let b = &self.base;
        // either the computed edge speed or optional top_speed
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

        // base factor is either ferry, rail ferry or density based
        let mut factor = match edge.use_type() {
            Use::Ferry => b.ferry_factor,
            Use::RailFerry => b.rail_ferry_factor,
            _ => K_DENSITY_FACTOR[edge.density() as usize],
        };

        factor += self.highway_factor * K_HIGHWAY_FACTOR[edge.classification().0 as usize]
            + self.surface_factor * K_SURFACE_FACTOR[edge.surface().0 as usize]
            + b.speed_penalty(edge, tile, time_info, *flow_sources, edge_speed as f32)
            + f32::from(u8::from(edge.toll())) * self.toll_factor;

        match edge.use_type() {
            Use::Alley => factor *= self.alley_factor,
            Use::Track => factor *= b.track_factor,
            Use::LivingStreet => factor *= b.living_street_factor,
            Use::ServiceRoad => factor *= b.service_factor,
            // boost only historic & live speeds
            Use::TurnChannel if (*flow_sources & K_DEFAULT_FLOW_MASK) != 0 => {
                factor *= K_TURN_CHANNEL_FACTOR;
            }
            _ => {}
        }

        factor = b.apply_edge_factor(factor, edgeid);

        if b.is_closed(edge, tile) {
            // Add a penalty for traversing a closed edge
            factor *= b.closure_factor;
        }

        // base cost before the factor is a linear combination of time vs distance
        Cost::new(
            (sec * b.inv_distance_factor + edge.length() as f32 * b.distance_factor) * factor,
            sec,
        )
    }

    /// `TaxiCost::EdgeCost`.
    #[inline]
    fn taxi_edge_cost(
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

        let mut factor = if edge.use_type() == Use::Ferry {
            b.ferry_factor
        } else {
            K_DENSITY_FACTOR[edge.density() as usize]
        };
        factor += b.speed_penalty(edge, tile, time_info, *flow_sources, edge_speed as f32);
        if (edge.forwardaccess() & u32::from(K_TAXI_ACCESS)) != 0
            && (edge.forwardaccess() & u32::from(K_AUTO_ACCESS)) == 0
        {
            factor *= K_TAXI_FACTOR;
        }

        match edge.use_type() {
            Use::Alley => factor *= self.alley_factor,
            Use::Track => factor *= b.track_factor,
            Use::LivingStreet => factor *= b.living_street_factor,
            Use::ServiceRoad => factor *= b.service_factor,
            _ => {}
        }
        if b.is_closed(edge, tile) {
            factor *= b.closure_factor;
        }

        factor = b.apply_edge_factor(factor, edgeid);

        Cost::new(
            (sec * b.inv_distance_factor + edge.length() as f32 * b.distance_factor) * factor,
            sec,
        )
    }

    /// `AutoCost::TransitionCost`.
    #[inline]
    fn auto_transition_cost(
        &self,
        edge: &DirectedEdge,
        node: &NodeInfo,
        pred: &EdgeLabel,
        edge_destonly: bool,
    ) -> Cost {
        // Get the transition cost for country crossing, ferry, gate, toll booth,
        // destination only, alley, maneuver penalty
        let idx = pred.opp_local_idx();
        let mut c = self
            .base
            .base_transition_cost(node, edge, pred, idx, edge_destonly, false);
        c.secs += osrm_car_turn_duration(edge, node, pred.opp_local_idx());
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

    /// `AutoCost::TransitionCostReverse`. `opp_edge` is the predecessor of the transition and
    /// `opp_pred_edge` the edge entered.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn auto_transition_cost_reverse(
        &self,
        idx: u32,
        node: &NodeInfo,
        opp_edge: &DirectedEdge,
        opp_pred_edge: &DirectedEdge,
        pred_label: &EdgeLabel,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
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

    /// `AutoCost::ModeSpecificAllowed`.
    #[inline]
    fn auto_mode_specific_allowed(&self, restriction: &AccessRestriction) -> bool {
        let limit = || (restriction.value() as f64 * 0.01) as f32;
        match restriction.access_type() {
            AccessType::MaxHeight => self.height <= limit(),
            AccessType::MaxWidth => self.width <= limit(),
            AccessType::MaxLength => self.length <= limit(),
            AccessType::MaxWeight => self.weight <= limit(),
            _ => true,
        }
    }
}

/// Implements the `DynamicCost` methods the auto variants share.
macro_rules! auto_common_impl {
    ($inner:ident) => {
        fn base(&self) -> &DynamicCostBase {
            &self.$inner.base
        }
        fn base_mut(&mut self) -> &mut DynamicCostBase {
            &mut self.$inner.base
        }
        fn allow_multi_pass(&self) -> bool {
            true
        }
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
            edge_destonly: Option<&mut bool>,
        ) -> bool {
            self.$inner.allowed_reverse_impl(
                edge,
                pred,
                opp_edge,
                tile,
                opp_edgeid,
                current_time,
                tz_index,
                restriction_idx,
                destonly_access_restr_mask,
                edge_destonly,
            )
        }
        fn mode_specific_allowed(&self, restriction: &AccessRestriction) -> bool {
            self.$inner.auto_mode_specific_allowed(restriction)
        }
        fn edge_cost_transit(
            &self,
            _: &DirectedEdge,
            _: Option<&TransitDeparture>,
            _: u32,
        ) -> Result<Cost> {
            Err(Error::runtime(
                "AutoCost::EdgeCost does not support transit edges",
            ))
        }
        fn transition_cost(
            &self,
            edge: &DirectedEdge,
            node: &NodeInfo,
            pred: &EdgeLabel,
            _tile: &GraphTile,
            _reader: &dyn LimitedGraphReader,
            edge_destonly: bool,
        ) -> Cost {
            self.$inner
                .auto_transition_cost(edge, node, pred, edge_destonly)
        }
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
            self.$inner.auto_transition_cost_reverse(
                idx,
                node,
                opp_edge,
                opp_pred_edge,
                pred_label,
                has_measured_speed,
                internal_turn,
                opp_edge_destonly,
            )
        }
        fn a_star_cost_factor(&self) -> f32 {
            let b = &self.$inner.base;
            K_SPEED_FACTOR[b.top_speed as usize] * b.min_linear_cost_factor as f32
        }
        fn travel_type(&self) -> u8 {
            self.$inner.type_.0
        }
        fn allowed_edge(
            &self,
            edge: &DirectedEdge,
            tile: &GraphTile,
            edgeid: GraphId,
            disallow_mask: u16,
        ) -> bool {
            self.$inner
                .allowed_edge_impl(edge, tile, edgeid, disallow_mask)
        }
    };
}

impl DynamicCost for AutoCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn allow_multi_pass(&self) -> bool {
        true
    }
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
        edge_destonly: Option<&mut bool>,
    ) -> bool {
        self.allowed_impl(
            self.base.ignore_turn_restrictions,
            edge,
            pred,
            tile,
            edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            edge_destonly,
        )
    }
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
        edge_destonly: Option<&mut bool>,
    ) -> bool {
        self.allowed_reverse_impl(
            edge,
            pred,
            opp_edge,
            tile,
            opp_edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            edge_destonly,
        )
    }
    fn mode_specific_allowed(&self, restriction: &AccessRestriction) -> bool {
        self.auto_mode_specific_allowed(restriction)
    }
    fn edge_cost_transit(
        &self,
        _: &DirectedEdge,
        _: Option<&TransitDeparture>,
        _: u32,
    ) -> Result<Cost> {
        Err(Error::runtime(
            "AutoCost::EdgeCost does not support transit edges",
        ))
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost {
        self.auto_edge_cost(edge, edgeid, tile, time_info, flow_sources)
    }
    fn transition_cost(
        &self,
        edge: &DirectedEdge,
        node: &NodeInfo,
        pred: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        edge_destonly: bool,
    ) -> Cost {
        self.auto_transition_cost(edge, node, pred, edge_destonly)
    }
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
        self.auto_transition_cost_reverse(
            idx,
            node,
            opp_edge,
            opp_pred_edge,
            pred_label,
            has_measured_speed,
            internal_turn,
            opp_edge_destonly,
        )
    }
    fn a_star_cost_factor(&self) -> f32 {
        K_SPEED_FACTOR[self.base.top_speed as usize] * self.base.min_linear_cost_factor as f32
    }
    fn travel_type(&self) -> u8 {
        self.type_.0
    }
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        self.allowed_edge_impl(edge, tile, edgeid, disallow_mask)
    }
}

/// `BusCost`: auto costing with bus access.
#[derive(Clone, Debug)]
pub struct BusCost {
    pub auto: AutoCost,
}

impl BusCost {
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        let mut auto = AutoCost::with_access_mask(costing, u32::from(K_BUS_ACCESS), evaluator);
        auto.type_ = VehicleType::Bus;
        Self { auto }
    }
}

impl DynamicCost for BusCost {
    auto_common_impl!(auto);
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
        edge_destonly: Option<&mut bool>,
    ) -> bool {
        self.auto.allowed_impl(
            self.auto.base.ignore_restrictions,
            edge,
            pred,
            tile,
            edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            edge_destonly,
        )
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost {
        self.auto
            .auto_edge_cost(edge, edgeid, tile, time_info, flow_sources)
    }
}

/// `TaxiCost`: auto costing with taxi access that favors taxi-only roads.
#[derive(Clone, Debug)]
pub struct TaxiCost {
    pub auto: AutoCost,
}

impl TaxiCost {
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        Self {
            auto: AutoCost::with_access_mask(costing, u32::from(K_TAXI_ACCESS), evaluator),
        }
    }
}

impl DynamicCost for TaxiCost {
    auto_common_impl!(auto);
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
        edge_destonly: Option<&mut bool>,
    ) -> bool {
        self.auto.allowed_impl(
            self.auto.base.ignore_restrictions,
            edge,
            pred,
            tile,
            edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            edge_destonly,
        )
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost {
        self.auto
            .taxi_edge_cost(edge, edgeid, tile, time_info, flow_sources)
    }
}

/// `ParseAutoCostOptions`.
pub fn parse_auto_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    c.set_costing_type(Type::Auto);
    c.set_name(costing_enum_name(Type::Auto).to_owned());
    let json = json::get_child_or_null(doc, costing_options_key);
    parse_base_cost_options(json, c, &base_cost_opts_config(), warnings);
    let co = c.mutable_options();
    let v = json_pbf_ranged_default(
        &K_ALLEY_FACTOR_RANGE,
        json,
        "/alley_factor",
        pbf_oneof(co.has_alley_factor_case(), co.alley_factor()),
        warnings,
    );
    co.set_alley_factor(v);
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
        &K_PROBABILITY_RANGE,
        json,
        "/restriction_probability",
        pbf_oneof(
            co.has_restriction_probability_case(),
            co.restriction_probability(),
        ),
        warnings,
    );
    co.set_restriction_probability(v);
    // top_speed is a float field parsed through a uint32 range, as in C++
    let v = json_pbf_ranged_default(
        &K_VEHICLE_SPEED_RANGE,
        json,
        "/top_speed",
        pbf_oneof(co.has_top_speed_case(), co.top_speed() as u32),
        warnings,
    );
    co.set_top_speed(v as f32);
}

/// `ParseBusCostOptions`.
pub fn parse_bus_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    parse_auto_cost_options(doc, costing_options_key, c, warnings);
    c.set_costing_type(Type::Bus);
    c.set_name(costing_enum_name(Type::Bus).to_owned());
}

/// `ParseTaxiCostOptions`.
pub fn parse_taxi_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    parse_auto_cost_options(doc, costing_options_key, c, warnings);
    c.set_costing_type(Type::Taxi);
    c.set_name(costing_enum_name(Type::Taxi).to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motorcyclecost::tests::{NoTime, Rng};
    use baldr::{K_CONSTRAINED_FLOW_MASK, K_FREE_FLOW_MASK, K_PREDICTED_FLOW_MASK};

    /// `make_autocost_from_json`: the costing part of `ParseApi` on
    /// `{"costing":"auto","costing_options":{"auto":{property: value}} extra_json}`, including the
    /// worker's flow mask reduction for requests without a date_time.
    fn make_autocost_from_json(property: &str, value: &str, extra_json: &str) -> AutoCost {
        let request = format!(
            r#"{{"costing": "auto", "costing_options":{{"auto":{{"{property}":{value}}}}}{extra_json}}}"#
        );
        let doc: Value = serde_json::from_str(&request).unwrap();
        let mut options = proto::Options {
            costing_type: Type::Auto as i32,
            ..Default::default()
        };
        let mut warnings = Vec::new();
        crate::parse::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings)
            .unwrap();
        let has_time = json::get_optional::<u32>(&doc, "/date_time/type").is_some_and(|t| t < 4);
        if !has_time {
            for c in options.costings.values_mut() {
                let mask =
                    c.options().flow_mask() as u8 & !(K_PREDICTED_FLOW_MASK | K_CURRENT_FLOW_MASK);
                c.mutable_options().set_flow_mask(u32::from(mask));
            }
        }
        AutoCost::new(&options.costings[&(Type::Auto as i32)], Arc::new(NoTime))
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn auto_cost_test_auto_cost_params() {
        const TEST_ITERATIONS: u32 = 250;
        let mut generator = Rng::new();
        let defaults = base_cost_opts_config();
        let mut check =
            |key: &str, range: &RangedDefault<f32>, get: &dyn Fn(&AutoCost) -> f32, upper: f32| {
                for _ in 0..TEST_ITERATIONS {
                    let v = generator.around(range);
                    let tester = make_autocost_from_json(key, &v.to_string(), "");
                    let got = get(&tester);
                    assert!(
                        range.min <= got && got <= upper,
                        "{key}: {got} not in [{}, {upper}]",
                        range.min
                    );
                }
            };
        let d = &defaults;
        check(
            "maneuver_penalty",
            &d.maneuver_penalty,
            &|t| t.base.maneuver_penalty,
            d.maneuver_penalty.max,
        );
        check(
            "alley_penalty",
            &d.alley_penalty,
            &|t| t.base.alley_penalty,
            d.alley_penalty.max,
        );
        check(
            "alley_factor",
            &K_ALLEY_FACTOR_RANGE,
            &|t| t.alley_factor,
            K_ALLEY_FACTOR_RANGE.max,
        );
        check(
            "destination_only_penalty",
            &d.dest_only_penalty,
            &|t| t.base.destination_only_penalty,
            d.dest_only_penalty.max,
        );
        check(
            "gate_cost",
            &d.gate_cost,
            &|t| t.base.gate_cost.secs,
            d.gate_cost.max,
        );
        check(
            "gate_penalty",
            &d.gate_penalty,
            &|t| t.base.gate_cost.cost,
            d.gate_penalty.max,
        );
        check(
            "toll_booth_cost",
            &d.toll_booth_cost,
            &|t| t.base.toll_booth_cost.secs,
            d.toll_booth_cost.max,
        );
        check(
            "toll_booth_penalty",
            &d.toll_booth_penalty,
            &|t| t.base.toll_booth_cost.cost,
            d.toll_booth_penalty.max + d.toll_booth_cost.def,
        );
        check(
            "country_crossing_cost",
            &d.country_crossing_cost,
            &|t| t.base.country_crossing_cost.secs,
            d.country_crossing_cost.max,
        );
        check(
            "country_crossing_penalty",
            &d.country_crossing_penalty,
            &|t| t.base.country_crossing_cost.cost,
            d.country_crossing_penalty.max + d.country_crossing_cost.def,
        );
        check(
            "ferry_cost",
            &d.ferry_cost,
            &|t| t.base.ferry_transition_cost.secs,
            d.ferry_cost.max,
        );
        check(
            "service_penalty",
            &d.service_penalty,
            &|t| t.base.service_penalty,
            d.service_penalty.max,
        );
        check(
            "service_factor",
            &d.service_factor,
            &|t| t.base.service_factor,
            d.service_factor.max,
        );
        check("height", &d.height, &|t| t.height, d.height.max);
        check("width", &d.width, &|t| t.width, d.width.max);
        check("length", &d.length, &|t| t.length, d.length.max);
        check("weight", &d.weight, &|t| t.weight, d.weight.max);

        // flow_mask_
        let dt = r#","date_time":{"type":0}"#;
        let cases: &[(&str, &str, u8)] = &[
            ("", dt, K_DEFAULT_FLOW_MASK),
            (r#""""#, dt, K_DEFAULT_FLOW_MASK),
            ("[]", dt, 0),
            (r#"["foo"]"#, dt, 0),
            (r#"["freeflow"]"#, dt, K_FREE_FLOW_MASK),
            (r#"["constrained"]"#, dt, K_CONSTRAINED_FLOW_MASK),
            (r#"["predicted"]"#, dt, K_PREDICTED_FLOW_MASK),
            (r#"["current"]"#, dt, K_CURRENT_FLOW_MASK),
            (
                r#"["freeflow","current","predicted"]"#,
                dt,
                K_FREE_FLOW_MASK | K_CURRENT_FLOW_MASK | K_PREDICTED_FLOW_MASK,
            ),
            (
                r#"["freeflow","constrained","predicted","current"]"#,
                dt,
                K_DEFAULT_FLOW_MASK,
            ),
            (
                r#"["constrained","foo","predicted","freeflow"]"#,
                dt,
                K_FREE_FLOW_MASK | K_CONSTRAINED_FLOW_MASK | K_PREDICTED_FLOW_MASK,
            ),
            ("", "", K_FREE_FLOW_MASK | K_CONSTRAINED_FLOW_MASK),
            (r#""""#, "", K_FREE_FLOW_MASK | K_CONSTRAINED_FLOW_MASK),
            ("[]", "", 0),
            (r#"["foo"]"#, "", 0),
            (r#"["freeflow"]"#, "", K_FREE_FLOW_MASK),
            (r#"["constrained"]"#, "", K_CONSTRAINED_FLOW_MASK),
            (r#"["predicted"]"#, "", 0),
            (r#"["current"]"#, "", 0),
            (
                r#"["freeflow","current","predicted"]"#,
                "",
                K_FREE_FLOW_MASK,
            ),
            (
                r#"["constrained","current","predicted"]"#,
                "",
                K_CONSTRAINED_FLOW_MASK,
            ),
            (
                r#"["freeflow","constrained","predicted","current"]"#,
                "",
                K_FREE_FLOW_MASK | K_CONSTRAINED_FLOW_MASK,
            ),
            (
                r#"["constrained","foo","predicted","freeflow"]"#,
                "",
                K_FREE_FLOW_MASK | K_CONSTRAINED_FLOW_MASK,
            ),
        ];
        for &(value, extra_json, expected) in cases {
            let (key, value) = if value.is_empty() {
                ("foo", r#""bar""#)
            } else {
                ("speed_types", value)
            };
            let tester = make_autocost_from_json(key, value, extra_json);
            assert_eq!(
                tester.base.flow_mask, expected,
                "speed_types {value} {extra_json}"
            );
        }
    }
}
