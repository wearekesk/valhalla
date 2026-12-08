//! Port of `src/sif/bicyclecost.cc`: bicycle costing. Costs are distance based with
//! favor/avoid factors from the edge attribution; speed comes from the bicycle type or user
//! input, modulated by surface and grade.

use std::sync::Arc;

use baldr::{
    ConditionalEvaluator, DirectedEdge, GraphId, GraphTile, K_BICYCLE_ACCESS, K_MAX_GRADE_FACTOR,
    K_MAX_SPEED_KPH, LimitedGraphReader, NodeInfo, Surface, TimeInfo, TransitDeparture, Use,
};
use proto::Costing;
use proto::costing::Type;
use serde_json::Value;

use crate::cost_constants::{BicycleType, Cost, InternalTurn, TravelMode};
use crate::dynamic_cost::{
    DynamicCost, DynamicCostBase, K_MAX_FACTOR, K_MAX_PENALTY, K_MIN_FACTOR, K_SPEED_FACTOR,
    RangedDefault,
};
use crate::edge_label::EdgeLabel;
use crate::error::{Error, Result};
use crate::hierarchy_limits::K_UNLIMITED_TRANSITIONS;
use crate::json;
use crate::options_ext::{CostingExt, OptionsExt};
use crate::parse::{
    BaseCostingOptionsConfig, Warnings, costing_enum_name, json_pbf_default,
    json_pbf_ranged_default, parse_base_cost_options, pbf_oneof,
};

// Base transition costs
const K_DEFAULT_ALLEY_PENALTY: f32 = 60.0;
const K_DEFAULT_GATE_PENALTY: f32 = 300.0;
const K_DEFAULT_BSS_COST: f32 = 120.0;
const K_DEFAULT_BSS_PENALTY: f32 = 0.0;

// Other options
const K_DEFAULT_USE_ROAD: f32 = 0.25;
const K_DEFAULT_AVOID_BAD_SURFACES: f32 = 0.25;
const K_DEFAULT_USE_LIVING_STREETS: f32 = 0.5;
const K_DEFAULT_BICYCLE_TYPE: &str = "hybrid";

// Default turn costs - modified by the stop impact.
const K_TC_STRAIGHT: f32 = 0.15;
const K_TC_FAVORABLE_SLIGHT: f32 = 0.2;
const K_TC_FAVORABLE: f32 = 0.3;
const K_TC_FAVORABLE_SHARP: f32 = 0.5;
const K_TC_CROSSING: f32 = 0.75;
const K_TC_UNFAVORABLE_SLIGHT: f32 = 0.4;
const K_TC_UNFAVORABLE: f32 = 1.0;
const K_TC_UNFAVORABLE_SHARP: f32 = 1.5;
const K_TC_REVERSE: f32 = 5.0;

const K_RIGHT_SIDE_TURN_COSTS: [f32; 8] = [
    K_TC_STRAIGHT,
    K_TC_FAVORABLE_SLIGHT,
    K_TC_FAVORABLE,
    K_TC_FAVORABLE_SHARP,
    K_TC_REVERSE,
    K_TC_UNFAVORABLE_SHARP,
    K_TC_UNFAVORABLE,
    K_TC_UNFAVORABLE_SLIGHT,
];
const K_LEFT_SIDE_TURN_COSTS: [f32; 8] = [
    K_TC_STRAIGHT,
    K_TC_UNFAVORABLE_SLIGHT,
    K_TC_UNFAVORABLE,
    K_TC_UNFAVORABLE_SHARP,
    K_TC_REVERSE,
    K_TC_FAVORABLE_SHARP,
    K_TC_FAVORABLE,
    K_TC_FAVORABLE_SLIGHT,
];

// Turn stress penalties for low-stress bike.
const K_TP_STRAIGHT: f32 = 0.0;
const K_TP_FAVORABLE_SLIGHT: f32 = 0.25;
const K_TP_FAVORABLE: f32 = 0.75;
const K_TP_FAVORABLE_SHARP: f32 = 1.0;
const K_TP_UNFAVORABLE_SLIGHT: f32 = 0.75;
const K_TP_UNFAVORABLE: f32 = 1.75;
const K_TP_UNFAVORABLE_SHARP: f32 = 2.25;
const K_TP_REVERSE: f32 = 4.0;

const K_RIGHT_SIDE_TURN_PENALTIES: [f32; 8] = [
    K_TP_STRAIGHT,
    K_TP_FAVORABLE_SLIGHT,
    K_TP_FAVORABLE,
    K_TP_FAVORABLE_SHARP,
    K_TP_REVERSE,
    K_TP_UNFAVORABLE_SHARP,
    K_TP_UNFAVORABLE,
    K_TP_UNFAVORABLE_SLIGHT,
];
const K_LEFT_SIDE_TURN_PENALTIES: [f32; 8] = [
    K_TP_STRAIGHT,
    K_TP_UNFAVORABLE_SLIGHT,
    K_TP_UNFAVORABLE,
    K_TP_UNFAVORABLE_SHARP,
    K_TP_REVERSE,
    K_TP_FAVORABLE_SHARP,
    K_TP_FAVORABLE,
    K_TP_FAVORABLE_SLIGHT,
];

// Additional stress factor for designated truck routes
const K_TRUCK_STRESS: f32 = 0.5;

// Cost of traversing an edge with steps. Make this high but not impassible.
const K_DEFAULT_STEPS_FACTOR: f32 = 8.0;

/// Default cycling speed on smooth, flat roads by bicycle type (KPH): road, cross, hybrid,
/// mountain.
pub const K_DEFAULT_CYCLING_SPEED: [f32; 4] = [25.0, 20.0, 18.0, 16.0];

const K_DISMOUNT_SPEED: f32 = 5.1;

// Minimum and maximum average bicycling speed (to validate input).
pub const K_MIN_CYCLING_SPEED: f32 = 5.0;
pub const K_MAX_CYCLING_SPEED: f32 = 60.0;

// Speed factors based on surface types (defined for each bicycle type).
const K_ROAD_SURFACE_SPEED_FACTORS: [f32; 8] = [1.0, 1.0, 0.9, 0.6, 0.5, 0.3, 0.2, 0.0];
const K_HYBRID_SURFACE_SPEED_FACTORS: [f32; 8] = [1.0, 1.0, 1.0, 0.8, 0.6, 0.4, 0.25, 0.0];
const K_CROSS_SURFACE_SPEED_FACTORS: [f32; 8] = [1.0, 1.0, 1.0, 0.8, 0.7, 0.5, 0.4, 0.0];
const K_MOUNTAIN_SURFACE_SPEED_FACTORS: [f32; 8] = [1.0, 1.0, 1.0, 1.0, 0.9, 0.75, 0.55, 0.0];

// Worst allowed surface based on bicycle type
const K_WORST_ALLOWED_SURFACE: [Surface; 4] = [
    Surface::Compacted,
    Surface::Gravel,
    Surface::Dirt,
    Surface::Path,
];

const K_SURFACE_FACTORS: [f32; 4] = [1.0, 2.5, 4.5, 7.0];

// Weighting factor based on road class.
const K_ROAD_CLASS_FACTOR: [f32; 8] = [1.0, 0.4, 0.2, 0.1, 0.05, 0.05, 0.0, 0.5];

// Speed adjustment factors based on weighted grade.
const K_GRADE_BASED_SPEED_FACTOR: [f32; 16] = [
    2.2, 2.0, 1.9, 1.7, 1.4, 1.2, 1.0, 0.95, 0.85, 0.75, 0.65, 0.55, 0.5, 0.45, 0.4, 0.3,
];

// Cycle lane transition costing factors
const K_CYCLE_LANE_TRANSITION_FACTOR: [f32; 8] = [1.0, 0.5, 0.25, 0.1, 0.4, 0.5, 0.25, 0.1];

// Factor when transitioning onto a living street
const K_LIVING_STREET_TRANSITION_FACTOR: f32 = 0.15;

// User propensity to use "hilly" roads.
const K_DEFAULT_USE_HILLS: f32 = 0.25;

// Avoid hills "strength" per weighted grade.
const K_AVOID_HILLS_STRENGTH: [f32; 16] = [
    2.0, 1.0, 0.5, 0.2, 0.1, 0.0, 0.05, 0.1, 0.3, 0.8, 2.0, 3.0, 4.5, 6.5, 10.0, 12.0,
];

// Edge speed above which extra penalties apply.
const K_SPEED_PENALTY_THRESHOLD: u32 = 40;

// How much to favor bicycle networks.
const K_BICYCLE_NETWORK_FACTOR: f32 = 0.95;

// Valid ranges and defaults
pub const K_USE_ROAD_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_ROAD,
    max: 1.0,
};
pub const K_USE_HILLS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_HILLS,
    max: 1.0,
};
pub const K_AVOID_BAD_SURFACES_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_AVOID_BAD_SURFACES,
    max: 1.0,
};
pub const K_STEPS_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_DEFAULT_STEPS_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_BSS_COST_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_BSS_COST,
    max: K_MAX_PENALTY,
};
pub const K_BSS_PENALTY_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_BSS_PENALTY,
    max: K_MAX_PENALTY,
};

/// The bicycle `BaseCostingOptionsConfig` (`kBaseCostOptsConfig`).
#[must_use]
pub const fn base_cost_opts_config() -> BaseCostingOptionsConfig {
    let mut cfg = BaseCostingOptionsConfig::new();
    cfg.alley_penalty.def = K_DEFAULT_ALLEY_PENALTY;
    cfg.gate_penalty.def = K_DEFAULT_GATE_PENALTY;
    cfg.disable_toll_booth = true;
    cfg.disable_rail_ferry = true;
    cfg.use_living_streets.def = K_DEFAULT_USE_LIVING_STREETS;
    cfg
}

/// The bicycle type named by `transport_type` (hybrid for anything unknown).
#[inline]
fn bicycle_type_from_str(s: &str) -> BicycleType {
    match s {
        "cross" => BicycleType::Cross,
        "road" => BicycleType::Road,
        "mountain" => BicycleType::Mountain,
        _ => BicycleType::Hybrid,
    }
}

/// Dynamic edge costing for bicycle routes (`BicycleCost`).
#[derive(Clone, Debug)]
pub struct BicycleCost {
    pub base: DynamicCostBase,
    /// Preference of using roads between 0 and 1.
    pub use_roads: f32,
    /// Inverse of use roads.
    pub avoid_roads: f32,
    /// Road factor based on use_roads.
    pub road_factor: f32,
    /// Factor to use when use_sidepath is set on an edge.
    pub sidepath_factor: f32,
    /// Factor to use for living streets.
    pub livingstreet_factor: f32,
    /// Factor to use for cycle streets.
    pub cyclestreet_factor: f32,
    /// Factor to use for tracks (shadows the base track factor, as in C++).
    pub track_factor: f32,
    /// Preference of avoiding bad surfaces for the bike type.
    pub avoid_bad_surfaces: f32,
    /// Cost factor for steps, applied on top of a 1 kph pace.
    pub steps_factor: f32,
    /// Average speed (kph) on smooth, flat roads.
    pub speed: f32,
    pub type_: BicycleType,
    /// Minimal surface type that will be penalized for costing.
    pub minimal_surface_penalized: Surface,
    pub worst_allowed_surface: Surface,
    pub cyclelane_factor: [f32; 8],
    pub path_cyclelane_factor: [f32; 4],
    /// Surface speed factors (based on road surface type).
    pub surface_speed_factor: &'static [f32; 8],
    /// Road speed penalty factor per speed (kph).
    pub speedpenalty: [f32; K_MAX_SPEED_KPH as usize + 1],
    pub speed_penalty_threshold: u32,
    /// Weighting applied based on the edge's weighted grade.
    pub grade_penalty: [f32; 16],
}

impl BicycleCost {
    // exact comparisons with 1.0 mirror the C++
    #[allow(clippy::float_cmp, clippy::too_many_lines)]
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        let base = DynamicCostBase::new(
            costing,
            TravelMode::Bicycle,
            u32::from(K_BICYCLE_ACCESS),
            false,
            evaluator,
        );
        let mut c = Self {
            base,
            use_roads: 0.0,
            avoid_roads: 0.0,
            road_factor: 0.0,
            sidepath_factor: 0.0,
            livingstreet_factor: 0.0,
            cyclestreet_factor: 0.0,
            track_factor: 0.0,
            avoid_bad_surfaces: 0.0,
            steps_factor: 0.0,
            speed: 0.0,
            type_: BicycleType::Hybrid,
            minimal_surface_penalized: Surface::PavedSmooth,
            worst_allowed_surface: Surface::Path,
            cyclelane_factor: [0.0; 8],
            path_cyclelane_factor: [0.0; 4],
            surface_speed_factor: &K_HYBRID_SURFACE_SPEED_FACTORS,
            speedpenalty: [0.0; K_MAX_SPEED_KPH as usize + 1],
            speed_penalty_threshold: 0,
            grade_penalty: [0.0; 16],
        };

        // Set hierarchy to allow unlimited transitions
        for h in &mut c.base.hierarchy_limits {
            h.max_up_transitions = K_UNLIMITED_TRANSITIONS;
        }

        c.get_base_costs(costing);
        let co = costing.options();

        c.type_ = bicycle_type_from_str(&co.transport_type());

        c.speed = co.cycling_speed();
        c.avoid_bad_surfaces = co.avoid_bad_surfaces();
        c.minimal_surface_penalized = K_WORST_ALLOWED_SURFACE[c.type_.0 as usize];
        c.worst_allowed_surface = if c.avoid_bad_surfaces == 1.0 {
            c.minimal_surface_penalized
        } else {
            Surface::Path
        };
        c.steps_factor = co.steps_factor();

        c.surface_speed_factor = if c.type_ == BicycleType::Road {
            &K_ROAD_SURFACE_SPEED_FACTORS
        } else if c.type_ == BicycleType::Hybrid {
            &K_HYBRID_SURFACE_SPEED_FACTORS
        } else if c.type_ == BicycleType::Cross {
            &K_CROSS_SURFACE_SPEED_FACTORS
        } else {
            &K_MOUNTAIN_SURFACE_SPEED_FACTORS
        };

        // Willingness to use roads.
        let use_roads = co.use_roads();
        c.use_roads = use_roads;
        c.avoid_roads = 1.0 - use_roads;

        // Road classification factor.
        c.road_factor = if use_roads >= 0.5 {
            1.5 - use_roads
        } else {
            2.0 - use_roads * 2.0
        };

        // Edge costing factors
        c.sidepath_factor = 3.0 * (1.0 - use_roads);
        c.livingstreet_factor = 0.2 + use_roads * 0.8;
        c.cyclestreet_factor = 0.2 + use_roads * 0.5;
        c.track_factor = 0.5 + use_roads;
        c.cyclelane_factor = [
            1.0,                    // No shoulder or cycle lane
            0.9 + use_roads * 0.05, // No shoulder, shared cycle lane
            0.4 + use_roads * 0.45, // No shoulder, dedicated cycle lane
            0.15 + use_roads * 0.6, // No shoulder, separated cycle lane
            0.7 + use_roads * 0.2,  // Shoulder, no cycle lane
            0.9 + use_roads * 0.05, // Shoulder, shared cycle lane
            0.4 + use_roads * 0.45, // Shoulder, dedicated cycle lane
            0.15 + use_roads * 0.6, // Shoulder, separated cycle lane
        ];
        c.path_cyclelane_factor = [
            0.2 + use_roads,       // Share path with pedestrians
            0.2 + use_roads,       // Share path with pedestrians
            0.1 + use_roads * 0.9, // Segregated lane from pedestrians
            use_roads * 0.8,       // No pedestrians allowed on path
        ];

        // Speed penalty threshold: with useroads = 1 the threshold is 70 kph.
        c.speed_penalty_threshold = K_SPEED_PENALTY_THRESHOLD + (use_roads * 30.0) as u32;

        // Speed penalty table. `0.25` is a double literal in C++.
        let avoid_roads: f32 = (f64::from((1.0 - use_roads) * 0.75) + 0.25) as f32;
        c.speedpenalty[0] = 0.0;
        for s in 1..=K_MAX_SPEED_KPH {
            let base_pen: f32 = if s <= 40 {
                s as f32 / 40.0
            } else if s <= 65 {
                (s as f32 / 25.0) - 0.6
            } else {
                // `/ 50.0` is a double division in C++
                (f64::from(s as f32) / 50.0 + f64::from(0.7f32)) as f32
            };
            c.speedpenalty[s as usize] = (base_pen - 1.0) * avoid_roads + 1.0;
        }

        // Grade penalties (based on use_hills factor - value between 0 and 1)
        let use_hills = co.use_hills();
        let avoid_hills = 1.0 - use_hills;
        for i in 0..=K_MAX_GRADE_FACTOR as usize {
            c.grade_penalty[i] = avoid_hills * K_AVOID_HILLS_STRENGTH[i];
        }

        c.base.use_hierarchy_limits = false;
        c
    }

    /// The transition cost shared by `TransitionCost` and `TransitionCostReverse` after the base
    /// cost. `pred_class` is the road class of the predecessor of the transition.
    #[inline]
    fn bike_turn_cost(
        &self,
        mut c: Cost,
        idx: u32,
        node: &NodeInfo,
        edge: &DirectedEdge,
        pred_class: baldr::RoadClass,
    ) -> Cost {
        // Reduce penalty to make this turn if the road we are turning on has bicycle accommodation
        let mut class_factor = K_ROAD_CLASS_FACTOR[edge.classification().0 as usize];
        let u = edge.use_type();
        let bike_accom = if u == Use::Cycleway || u == Use::Footway || u == Use::Path {
            // These uses are "service/other" roads but should not be penalized as such
            class_factor = 0.1;
            0.05
        } else if u == Use::LivingStreet {
            K_LIVING_STREET_TRANSITION_FACTOR
        } else {
            K_CYCLE_LANE_TRANSITION_FACTOR
                [usize::from(edge.shoulder()) * 4 + edge.cyclelane().0 as usize]
        };

        let mut seconds: f32 = 0.0;
        let mut turn_stress: f32 = 1.0;
        let stopimpact = edge.stopimpact(idx);
        if stopimpact > 0 {
            // Increase turn stress depending on the kind of turn that has to be made.
            let turn_type = edge.turntype(idx).0 as usize;
            let turn_penalty = if node.drive_on_right() {
                K_RIGHT_SIDE_TURN_PENALTIES[turn_type]
            } else {
                K_LEFT_SIDE_TURN_PENALTIES[turn_type]
            };
            turn_stress += turn_penalty;

            // Take the higher of the turn degree cost and the crossing cost
            let mut turn_cost = if node.drive_on_right() {
                K_RIGHT_SIDE_TURN_COSTS[turn_type]
            } else {
                K_LEFT_SIDE_TURN_COSTS[turn_type]
            };
            if turn_cost < K_TC_CROSSING && edge.edge_to_right(idx) && edge.edge_to_left(idx) {
                turn_cost = K_TC_CROSSING;
            }

            // Transition time = stopimpact * turncost
            seconds += stopimpact as f32 * turn_cost;
        }

        // Reduce stress by road class factor the closer use_roads is to 0
        turn_stress *= (class_factor * self.avoid_roads) + self.use_roads + 1.0;

        // Penalize transition to higher class road.
        let mut penalty: f32 = 0.0;
        if edge.classification() < pred_class && u != Use::LivingStreet {
            penalty += 10.0 * (u32::from(pred_class.0) - u32::from(edge.classification().0)) as f32;
            // Reduce the turn stress if there is a traffic signal (double literals in C++)
            turn_stress =
                (f64::from(turn_stress) + if node.traffic_signal() { 0.4 } else { 1.0 }) as f32;

            // Reduce penalty by bike_accom the closer use_roads is to 0
            penalty *= (bike_accom * self.avoid_roads) + self.use_roads;
        }

        // Return cost (time and penalty)
        c.cost += if self.base.shortest {
            0.0
        } else {
            seconds * (turn_stress + 1.0) + penalty
        };
        c.secs += seconds;
        c
    }
}

impl DynamicCost for BicycleCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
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
        mut edge_destonly: Option<&mut bool>,
    ) -> bool {
        let b = &self.base;
        // the user asked for this edge to be usable no matter what
        if b.allowed_linear_feature(edgeid) {
            return true;
        }

        // Check bicycle access and turn restrictions. Allow Uturns at dead ends only.
        // Skip impassable edges and shortcut edges.
        if !b.is_accessible_base(edge)
            || edge.is_shortcut()
            || (!pred.deadend()
                && pred.opp_local_idx() == edge.localedgeidx()
                && pred.mode() == TravelMode::Bicycle)
            || (!b.ignore_turn_restrictions
                && (pred.restrictions() & (1 << edge.localedgeidx())) != 0)
            || b.is_user_avoid_edge(edgeid)
            || b.check_exclusions(true, edge, pred)
        {
            return false;
        }

        // Disallow transit connections
        let u = edge.use_type();
        if u == Use::TransitConnection || u == Use::EgressConnection || u == Use::PlatformConnection
        {
            return false;
        }

        // Prohibit certain roads based on surface type and bicycle type
        if edge.surface() > self.worst_allowed_surface {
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

        // Check access, U-turn (allow at dead-ends), and simple turn restriction.
        // Do not allow transit connection edges.
        let u = opp_edge.use_type();
        if !b.is_accessible_base(opp_edge)
            || opp_edge.is_shortcut()
            || u == Use::TransitConnection
            || u == Use::EgressConnection
            || u == Use::PlatformConnection
            || (!pred.deadend()
                && pred.opp_local_idx() == edge.localedgeidx()
                && pred.mode() == TravelMode::Bicycle)
            || (!b.ignore_turn_restrictions
                && (opp_edge.restrictions() & (1 << pred.opp_local_idx())) != 0)
            || b.is_user_avoid_edge(opp_edgeid)
            || b.check_exclusions(false, opp_edge, pred)
        {
            return false;
        }

        // Prohibit certain roads based on surface type and bicycle type (C++ checks `edge` here)
        if edge.surface() > self.worst_allowed_surface {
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
            "BicycleCost::EdgeCost does not support transit edges",
        ))
    }

    #[inline]
    fn is_closed(&self, _edge: &DirectedEdge, _tile: &GraphTile) -> bool {
        false
    }

    #[inline]
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        _tile: &GraphTile,
        _time_info: &TimeInfo,
        _flow_sources: &mut u8,
    ) -> Cost {
        let b = &self.base;
        let u = edge.use_type();
        let length = edge.length() as f32;

        // Stairs/steps - high cost (travel speed = 1kph) so they are generally avoided.
        if u == Use::Steps {
            let sec = length * K_SPEED_FACTOR[1];
            return Cost::new(
                if b.shortest {
                    length
                } else {
                    sec * self.steps_factor
                },
                sec,
            );
        }

        // Ferries are a special case - they use the ferry speed (stored on the edge)
        if u == Use::Ferry {
            let sec = length * K_SPEED_FACTOR[edge.speed() as usize];
            return Cost::new(
                if b.shortest {
                    length
                } else {
                    sec * b.ferry_factor
                },
                sec,
            );
        }

        // How stressful a roadway is without looking at grade or cycle accommodations
        let mut roadway_stress: f32 = 1.0;
        // The amount of accommodation that is being made for bicycling
        let mut accommodation_factor: f32 = 1.0;

        // Special use cases: cycleway, footway, path, living street, track
        if u == Use::Cycleway || u == Use::Footway || u == Use::Path {
            // Differentiate how segregated the cycleway/path is from pedestrians
            accommodation_factor = self.path_cyclelane_factor[edge.cyclelane().0 as usize];
        } else if u == Use::MountainBike && self.type_ == BicycleType::Mountain {
            accommodation_factor = 0.3 + self.use_roads;
        } else if u == Use::LivingStreet {
            roadway_stress = self.livingstreet_factor;
        } else if u == Use::CycleStreet {
            roadway_stress = self.cyclestreet_factor;
        } else if u == Use::Track {
            roadway_stress = self.track_factor;
        } else {
            // Favor roads where a cycle lane and/or shoulder exists
            accommodation_factor = self.cyclelane_factor
                [usize::from(edge.shoulder()) * 4 + edge.cyclelane().0 as usize];

            // Penalize roads that have more than one lane (in the direction of travel)
            if edge.lanecount() > 1 {
                roadway_stress += (edge.lanecount() as f32 - 1.0) * 0.05 * self.road_factor;
            }

            // Designated truck routes add to roadway stress
            if edge.truck_route() {
                roadway_stress += K_TRUCK_STRESS;
            }

            // Add in penalization for road classification
            roadway_stress +=
                self.road_factor * K_ROAD_CLASS_FACTOR[edge.classification().0 as usize];

            // Multiply by the edge's assigned speed penalty (not traffic influenced)
            roadway_stress *= self.speedpenalty[edge.speed() as usize];
        }

        // Avoid roads that specify to use a cycling path to the side
        if edge.use_sidepath() {
            accommodation_factor += self.sidepath_factor;
        }

        // Favor bicycle networks slightly
        if edge.bike_network() {
            accommodation_factor *= K_BICYCLE_NETWORK_FACTOR;
        }

        // Edge factor from total stress and the weighted grade penalty
        let mut factor = 1.0
            + self.grade_penalty[edge.weighted_grade() as usize]
            + (accommodation_factor * roadway_stress);

        // If surface is worse than the minimum we add a surface factor
        if edge.surface() >= self.minimal_surface_penalized {
            // C++ indexes past kSurfaceFactors (UB) for a road bike on an impassable edge; clamp
            let i = (u32::from(edge.surface().0) - u32::from(self.minimal_surface_penalized.0))
                as usize;
            factor +=
                self.avoid_bad_surfaces * K_SURFACE_FACTORS[i.min(K_SURFACE_FACTORS.len() - 1)];
        }

        // Bicycle speed: walking speed when dismounting, else based on surface and grade. The C++
        // ternary mixes float and uint32_t, so both arms are float before the uint32_t cast.
        let bike_speed: u32 = (if edge.dismount() {
            K_DISMOUNT_SPEED
        } else {
            ((self.speed
                * self.surface_speed_factor[edge.surface().0 as usize]
                * K_GRADE_BASED_SPEED_FACTOR[edge.weighted_grade() as usize])
                + 0.5) as u32 as f32
        }) as u32;

        factor = b.apply_edge_factor(factor, edgeid);

        // Elapsed time based on speed. Modulate cost with weighting factors.
        let sec = length * K_SPEED_FACTOR[bike_speed as usize];
        Cost::new(if b.shortest { length } else { sec * factor }, sec)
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
        let c = self
            .base
            .base_transition_cost(node, edge, pred, idx, edge_destonly, false);
        self.bike_turn_cost(c, idx, node, edge, pred.classification())
    }

    /// `opp_edge` is the predecessor of the transition and `opp_pred_edge` the edge entered.
    /// Bicycles may u-turn on short internal edges, so `internal_turn` is ignored.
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
        _has_measured_speed: bool,
        _internal_turn: InternalTurn,
        opp_edge_destonly: bool,
    ) -> Cost {
        let c = self.base.base_transition_cost(
            node,
            opp_pred_edge,
            opp_edge,
            idx,
            pred_label.destonly(),
            opp_edge_destonly,
        );
        self.bike_turn_cost(c, idx, node, opp_pred_edge, opp_edge.classification())
    }

    /// Assume a max speed of 2 * the average speed. The float/double product is narrowed back
    /// to float, as in C++.
    #[inline]
    fn a_star_cost_factor(&self) -> f32 {
        (f64::from(K_SPEED_FACTOR[(2.0 * self.speed) as u32 as usize])
            * self.base.min_linear_cost_factor) as f32
    }

    fn travel_type(&self) -> u8 {
        self.type_.0
    }

    fn bss_cost(&self) -> Cost {
        Cost::new(K_DEFAULT_BSS_COST, K_DEFAULT_BSS_PENALTY)
    }

    #[allow(clippy::float_cmp)]
    #[inline]
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        _tile: &GraphTile,
        edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        if self.base.allowed_linear_feature(edgeid) {
            return true;
        }
        self.base.allowed_edge_base(edge, disallow_mask)
            && !edge.bss_connection()
            && (self.avoid_bad_surfaces != 1.0 || edge.surface() <= self.worst_allowed_surface)
    }
}

/// `ParseBicycleCostOptions`.
pub fn parse_bicycle_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    c.set_costing_type(Type::Bicycle);
    c.set_name(costing_enum_name(Type::Bicycle).to_owned());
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
        K_USE_ROAD_RANGE,
        "/use_roads",
        use_roads,
        set_use_roads,
        has_use_roads_case
    );
    ranged!(
        K_USE_HILLS_RANGE,
        "/use_hills",
        use_hills,
        set_use_hills,
        has_use_hills_case
    );
    ranged!(
        K_AVOID_BAD_SURFACES_RANGE,
        "/avoid_bad_surfaces",
        avoid_bad_surfaces,
        set_avoid_bad_surfaces,
        has_avoid_bad_surfaces_case
    );
    ranged!(
        K_STEPS_FACTOR_RANGE,
        "/steps_factor",
        steps_factor,
        set_steps_factor,
        has_steps_factor_case
    );
    let tt = json_pbf_default(
        K_DEFAULT_BICYCLE_TYPE.to_owned(),
        json,
        "/bicycle_type",
        pbf_oneof(co.has_transport_type_case(), co.transport_type()),
    );
    // std::tolower per byte in the C locale
    co.set_transport_type(tt.to_ascii_lowercase());

    // convert string to enum, set ranges and defaults based on enum
    let t = bicycle_type_from_str(&co.transport_type());

    // Average speed on smooth, flat roads; out of range uses the bicycle type's default.
    let cycle_speed_range = RangedDefault {
        min: K_MIN_CYCLING_SPEED,
        def: K_DEFAULT_CYCLING_SPEED[t.0 as usize],
        max: K_MAX_CYCLING_SPEED,
    };
    ranged!(
        cycle_speed_range,
        "/cycling_speed",
        cycling_speed,
        set_cycling_speed,
        has_cycling_speed_case
    );
    ranged!(
        K_BSS_COST_RANGE,
        "/bss_return_cost",
        bike_share_cost,
        set_bike_share_cost,
        has_bike_share_cost_case
    );
    ranged!(
        K_BSS_PENALTY_RANGE,
        "/bss_return_penalty",
        bike_share_penalty,
        set_bike_share_penalty,
        has_bike_share_penalty_case
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use baldr::ConditionalTime;
    use serde_json::json;

    struct NoTz;
    impl ConditionalEvaluator for NoTz {
        fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
            false
        }
    }

    /// `make_bicyclecost_from_json`: the bicycle part of `ParseApi` then the costing.
    fn make_bicyclecost_from_json(property: &str, test_val: f32) -> BicycleCost {
        let doc =
            json!({"costing": "bicycle", "costing_options": {"bicycle": {property: test_val}}});
        let mut costing = Costing::default();
        let mut warnings = Warnings::new();
        parse_bicycle_cost_options(
            &doc,
            "/costing_options/bicycle",
            &mut costing,
            &mut warnings,
        );
        BicycleCost::new(&costing, Arc::new(NoTz))
    }

    /// Deterministic stand-in for `std::mt19937` + `uniform_real_distribution` over
    /// `[min - len, max + len)` of a range.
    struct Distributor {
        state: u64,
        lo: f32,
        hi: f32,
    }

    impl Distributor {
        fn new(range: &RangedDefault<f32>, seed: u64) -> Self {
            let len = range.max - range.min;
            Self {
                state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
                lo: range.min - len,
                hi: range.max + len,
            }
        }
        fn sample(&mut self) -> f32 {
            // splitmix64
            self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let unit = (z >> 11) as f64 / (1u64 << 53) as f64;
            (f64::from(self.lo) + unit * f64::from(self.hi - self.lo)) as f32
        }
    }

    fn between(v: f32, lo: f32, hi: f32) -> bool {
        v >= lo && v <= hi
    }

    const ITERATIONS: usize = 250;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn bicycle_cost_test_bicycle_cost_params() {
        let defaults = base_cost_opts_config();

        // maneuver_penalty
        let mut d = Distributor::new(&defaults.maneuver_penalty, 0);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("maneuver_penalty", d.sample());
            assert!(between(
                t.base.maneuver_penalty,
                t.base.maneuver_penalty,
                defaults.maneuver_penalty.max
            ));
        }

        // alley_penalty
        let mut d = Distributor::new(&defaults.alley_penalty, 1);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("alley_penalty", d.sample());
            assert!(between(
                t.base.alley_penalty,
                defaults.alley_penalty.min,
                defaults.alley_penalty.max
            ));
        }

        // service_penalty
        let mut d = Distributor::new(&defaults.service_penalty, 2);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("service_penalty", d.sample());
            assert!(between(
                t.base.service_penalty,
                defaults.service_penalty.min,
                defaults.service_penalty.max
            ));
        }

        // destination_only_penalty
        let mut d = Distributor::new(&defaults.dest_only_penalty, 3);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("destination_only_penalty", d.sample());
            assert!(between(
                t.base.destination_only_penalty,
                defaults.dest_only_penalty.min,
                defaults.dest_only_penalty.max
            ));
        }

        // gate_cost (Cost.secs)
        let mut d = Distributor::new(&defaults.gate_cost, 4);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("gate_cost", d.sample());
            assert!(between(
                t.base.gate_cost.secs,
                defaults.gate_cost.min,
                defaults.gate_cost.max
            ));
        }

        // gate_penalty (Cost.cost)
        let mut d = Distributor::new(&defaults.gate_penalty, 5);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("gate_penalty", d.sample());
            assert!(between(
                t.base.gate_cost.cost,
                defaults.gate_penalty.min,
                defaults.gate_penalty.max
            ));
        }

        // country_crossing_cost (Cost.secs)
        let mut d = Distributor::new(&defaults.country_crossing_cost, 6);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("country_crossing_cost", d.sample());
            assert!(between(
                t.base.country_crossing_cost.secs,
                defaults.country_crossing_cost.min,
                defaults.country_crossing_cost.max
            ));
        }

        // country_crossing_penalty (Cost.cost)
        let mut d = Distributor::new(&defaults.country_crossing_penalty, 7);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("country_crossing_penalty", d.sample());
            assert!(between(
                t.base.country_crossing_cost.cost,
                defaults.country_crossing_penalty.min,
                defaults.country_crossing_penalty.max + defaults.country_crossing_cost.def
            ));
        }

        // ferry_cost (Cost.secs)
        let mut d = Distributor::new(&defaults.ferry_cost, 8);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("ferry_cost", d.sample());
            assert!(between(
                t.base.ferry_transition_cost.secs,
                defaults.ferry_cost.min,
                defaults.ferry_cost.max
            ));
        }

        // use_roads
        let mut d = Distributor::new(&K_USE_ROAD_RANGE, 9);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("use_roads", d.sample());
            assert!(between(
                t.use_roads,
                K_USE_ROAD_RANGE.min,
                K_USE_ROAD_RANGE.max
            ));
        }

        // speed
        let road_cycling_speed_range = RangedDefault {
            min: K_MIN_CYCLING_SPEED,
            def: K_DEFAULT_CYCLING_SPEED[0],
            max: K_MAX_CYCLING_SPEED,
        };
        let mut d = Distributor::new(&road_cycling_speed_range, 10);
        for _ in 0..ITERATIONS {
            let t = make_bicyclecost_from_json("cycling_speed", d.sample());
            assert!(between(
                t.speed,
                road_cycling_speed_range.min,
                road_cycling_speed_range.max
            ));
        }
    }

    #[test]
    fn bicycle_defaults_and_type() {
        let doc = json!({"costing_options": {"bicycle": {"bicycle_type": "ROAD"}}});
        let mut costing = Costing::default();
        let mut warnings = Warnings::new();
        parse_bicycle_cost_options(
            &doc,
            "/costing_options/bicycle",
            &mut costing,
            &mut warnings,
        );
        let co = costing.options();
        assert_eq!(co.transport_type(), "road");
        assert_eq!(co.cycling_speed(), 25.0);
        assert_eq!(co.alley_penalty(), K_DEFAULT_ALLEY_PENALTY);
        assert!(!co.has_toll_booth_cost_case());
        assert!(!co.has_rail_ferry_cost_case());
        assert_eq!(co.use_living_streets(), K_DEFAULT_USE_LIVING_STREETS);
        assert_eq!(co.bike_share_cost(), K_DEFAULT_BSS_COST);
        let cost = BicycleCost::new(&costing, Arc::new(NoTz));
        assert_eq!(cost.type_, BicycleType::Road);
        assert_eq!(cost.worst_allowed_surface, Surface::Path);
        assert!(!cost.base.use_hierarchy_limits);
        assert!(
            cost.base
                .hierarchy_limits
                .iter()
                .all(|h| h.max_up_transitions == K_UNLIMITED_TRANSITIONS)
        );
        assert_eq!(cost.a_star_cost_factor(), K_SPEED_FACTOR[50]);

        // clamped cycling speed falls back to the type default with a warning
        let doc = json!({"costing_options": {"bicycle": {"cycling_speed": 100.0}}});
        let mut costing = Costing::default();
        let mut warnings = Warnings::new();
        parse_bicycle_cost_options(
            &doc,
            "/costing_options/bicycle",
            &mut costing,
            &mut warnings,
        );
        assert_eq!(costing.options().cycling_speed(), 18.0);
        assert!(
            warnings
                .iter()
                .any(|w| w.description == "'/cycling_speed' has been clamped to 18.000000")
        );
    }
}
