//! Port of `src/sif/pedestriancost.cc`: pedestrian costing for foot, wheelchair and blind users.
//!
//! `CreateBikeShareCost` is declared in `valhalla/sif/pedestriancost.h` but never defined in C++,
//! so there is no bike-share constructor to port; bike share uses `BSSCost` of this model.

use std::sync::Arc;

use baldr::{
    ConditionalEvaluator, DirectedEdge, GraphId, GraphTile, K_MAX_FERRY_SPEED_KPH,
    K_MAX_GRADE_FACTOR, K_PEDESTRIAN_ACCESS, K_WHEELCHAIR_ACCESS, LimitedGraphReader, NodeInfo,
    NodeType, SacScale, Surface, TimeInfo, TransitDeparture, Use,
};
use proto::Costing;
use proto::costing::Type;
use serde_json::Value;

use crate::cost_constants::{Cost, InternalTurn, PedestrianType, TravelMode};
use crate::dynamic_cost::{
    DynamicCost, DynamicCostBase, K_MAX_FACTOR, K_MAX_PENALTY, K_MIN_FACTOR, RangedDefault,
    TransitionPredecessor,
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

const K_SEC_PER_HOUR: f32 = 3600.0;

// Base transition costs
const K_DEFAULT_GATE_PENALTY: f32 = 10.0;
const K_DEFAULT_PRIVATE_ACCESS_PENALTY: f32 = 600.0;
const K_DEFAULT_BSS_COST: f32 = 120.0;
const K_DEFAULT_BSS_PENALTY: f32 = 0.0;
const K_DEFAULT_SERVICE_PENALTY: f32 = 0.0;

// Maximum route distances
const K_MAX_DISTANCE_FOOT: u32 = 100_000;
const K_MAX_DISTANCE_WHEELCHAIR: u32 = 10_000;

// Default speeds
const K_DEFAULT_SPEED_FOOT: f32 = 5.1;
const K_DEFAULT_SPEED_WHEELCHAIR: f32 = 4.0;

// Penalty to take steps
const K_DEFAULT_STEP_PENALTY_FOOT: f32 = 30.0;
const K_DEFAULT_STEP_PENALTY_WHEELCHAIR: f32 = 600.0;

// Penalty to take elevator
const K_DEFAULT_ELEVATOR_PENALTY: f32 = 5.0;

// Maximum grade
const K_DEFAULT_MAX_GRADE_FOOT: u32 = 90;
const K_DEFAULT_MAX_GRADE_WHEELCHAIR: u32 = 12;

// Other defaults (not dependent on type)
const K_DEFAULT_MAX_HIKING_DIFFICULTY: u32 = 1;
const K_MODE_FACTOR: f32 = 1.5;
const K_DEFAULT_WALKWAY_FACTOR: f32 = 1.0;
const K_DEFAULT_SIDE_WALK_FACTOR: f32 = 1.0;
const K_DEFAULT_ALLEY_FACTOR: f32 = 2.0;
const K_DEFAULT_DRIVEWAY_FACTOR: f32 = 5.0;
const K_DEFAULT_USE_FERRY: f32 = 1.0;
const K_DEFAULT_USE_LIVING_STREETS: f32 = 0.6;

const K_MULTIMODAL_START_END_MAX_DISTANCE: u32 = 2415;
const K_TRANSIT_TRANSFER_MAX_DISTANCE: u32 = 805;

// Avoid roundabouts
const K_ROUNDABOUT_FACTOR: f32 = 2.0;

const K_MIN_PEDESTRIAN_SPEED: f32 = 0.5;
const K_MAX_PEDESTRIAN_SPEED: f32 = 25.0;

// Crossing penalties
const K_CROSSING_COSTS: [u32; 8] = [0, 0, 1, 1, 2, 3, 5, 15];

const K_DEFAULT_PEDESTRIAN_TYPE: &str = "foot";

const K_DEFAULT_USE_HILLS: f32 = 0.5;
const K_DEFAULT_USE_LIT: f32 = 0.0;

pub const K_MAX_DISTANCE_WHEELCHAIR_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_MAX_DISTANCE_WHEELCHAIR,
    max: K_MAX_DISTANCE_FOOT,
};
pub const K_MAX_DISTANCE_FOOT_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_MAX_DISTANCE_FOOT,
    max: K_MAX_DISTANCE_FOOT,
};
pub const K_SPEED_WHEELCHAIR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_PEDESTRIAN_SPEED,
    def: K_DEFAULT_SPEED_WHEELCHAIR,
    max: K_MAX_PEDESTRIAN_SPEED,
};
pub const K_SPEED_FOOT_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_PEDESTRIAN_SPEED,
    def: K_DEFAULT_SPEED_FOOT,
    max: K_MAX_PEDESTRIAN_SPEED,
};
pub const K_STEP_PENALTY_WHEELCHAIR_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_STEP_PENALTY_WHEELCHAIR,
    max: K_MAX_PENALTY,
};
pub const K_STEP_PENALTY_FOOT_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_STEP_PENALTY_FOOT,
    max: K_MAX_PENALTY,
};
pub const K_MAX_GRADE_WHEELCHAIR_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_DEFAULT_MAX_GRADE_WHEELCHAIR,
    max: K_DEFAULT_MAX_GRADE_FOOT,
};
pub const K_MAX_GRADE_FOOT_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_DEFAULT_MAX_GRADE_FOOT,
    max: K_DEFAULT_MAX_GRADE_FOOT,
};

pub const K_MAX_HIKING_DIFFICULTY_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_DEFAULT_MAX_HIKING_DIFFICULTY,
    max: 6,
};
pub const K_MODE_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_MODE_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_WALKWAY_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_DEFAULT_WALKWAY_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_SIDE_WALK_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_DEFAULT_SIDE_WALK_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_ALLEY_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_DEFAULT_ALLEY_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_DRIVEWAY_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_DEFAULT_DRIVEWAY_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_MULTIMODAL_START_END_MAX_DISTANCE_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_MULTIMODAL_START_END_MAX_DISTANCE,
    max: 100_000,
};
pub const K_TRANSIT_TRANSFER_MAX_DISTANCE_RANGE: RangedDefault<u32> = RangedDefault {
    min: 0,
    def: K_TRANSIT_TRANSFER_MAX_DISTANCE,
    max: 50_000,
};
pub const K_USE_HILLS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_HILLS,
    max: 1.0,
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
pub const K_ELEVATOR_PENALTY_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_ELEVATOR_PENALTY,
    max: K_MAX_PENALTY,
};

const K_SAC_SCALE_SPEED_FACTOR: [f32; 7] = [1.0, 1.11, 1.25, 1.54, 2.5, 4.0, 6.67];
const K_SAC_SCALE_COST_FACTOR: [f32; 7] = [0.0, 0.25, 0.75, 1.25, 2.0, 2.5, 3.0];

/// Speed factor per weighted grade (DIN 33466 with a modified Tobler's function downhill).
const K_GRADE_BASED_SPEED_FACTOR: [f32; 16] = [
    1.33, 1.22, 1.08, 0.97, 0.88, 0.92, 1.00, 1.10, 1.20, 1.33, 1.43, 1.57, 1.83, 2.03, 2.23, 2.50,
];

/// How strongly each weighted grade is avoided, scaled by `1 - use_hills`.
const K_AVOID_HILLS_STRENGTH: [f32; 16] = [
    2.0, 1.0, 0.5, 0.2, 0.1, 0.0, 0.0, 0.0, 0.1, 0.3, 0.4, 0.5, 0.7, 1.0, 3.0, 5.0,
];

/// The pedestrian `BaseCostingOptionsConfig` (`kBaseCostOptsConfig`).
#[must_use]
pub const fn base_cost_opts_config() -> BaseCostingOptionsConfig {
    let mut cfg = BaseCostingOptionsConfig::new();
    cfg.gate_penalty.def = K_DEFAULT_GATE_PENALTY;
    cfg.private_access_penalty.def = K_DEFAULT_PRIVATE_ACCESS_PENALTY;
    cfg.disable_toll_booth = true;
    cfg.disable_rail_ferry = true;
    cfg.service_penalty.def = K_DEFAULT_SERVICE_PENALTY;
    cfg.use_ferry.def = K_DEFAULT_USE_FERRY;
    cfg.use_living_streets.def = K_DEFAULT_USE_LIVING_STREETS;
    cfg.use_lit.def = K_DEFAULT_USE_LIT;
    cfg
}

#[inline]
fn b2f(b: bool) -> f32 {
    f32::from(u8::from(b))
}

/// Dynamic edge costing for pedestrian routes (`PedestrianCost`).
#[derive(Clone, Debug)]
pub struct PedestrianCost {
    pub base: DynamicCostBase,
    /// Type: foot (default), wheelchair, blind.
    pub type_: PedestrianType,
    pub max_distance: u32,
    pub mode_factor: f32,
    pub transit_start_end_max_distance: u32,
    pub transit_transfer_max_distance: u32,
    /// Minimal surface type usable by the pedestrian type.
    pub minimal_allowed_surface: Surface,
    pub max_grade: u32,
    pub max_hiking_difficulty: SacScale,
    pub speed: f32,
    pub speedfactor: f32,
    pub walkway_factor: f32,
    pub sidewalk_factor: f32,
    pub alley_factor: f32,
    pub driveway_factor: f32,
    pub step_penalty: f32,
    pub elevator_penalty: f32,
    /// Indexed by `Use`; 0.0 means no use-specific factor.
    pub use_factor: [f32; Use::Size.0 as usize],
    /// Weighting per weighted grade (0-15).
    pub grade_penalty: [f32; 16],
}

impl PedestrianCost {
    /// `PedestrianCost(costing)`.
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        let base = DynamicCostBase::new(
            costing,
            TravelMode::Pedestrian,
            u32::from(K_PEDESTRIAN_ACCESS),
            false,
            evaluator,
        );
        let mut c = Self {
            base,
            type_: PedestrianType::Foot,
            max_distance: 0,
            mode_factor: 0.0,
            transit_start_end_max_distance: 0,
            transit_transfer_max_distance: 0,
            minimal_allowed_surface: Surface::Path,
            max_grade: 0,
            max_hiking_difficulty: SacScale::None,
            speed: 0.0,
            speedfactor: 0.0,
            walkway_factor: 0.0,
            sidewalk_factor: 0.0,
            alley_factor: 0.0,
            driveway_factor: 0.0,
            step_penalty: 0.0,
            elevator_penalty: 0.0,
            use_factor: [0.0; Use::Size.0 as usize],
            grade_penalty: [0.0; 16],
        };
        let co = costing.options();

        // Set hierarchy to allow unlimited transitions
        for h in &mut c.base.hierarchy_limits {
            h.max_up_transitions = K_UNLIMITED_TRANSITIONS;
        }

        c.base.allow_transit_connections = false;

        c.get_base_costs(costing);

        // Get the pedestrian type - enter as string and convert to enum
        let t = co.transport_type();
        if t == "wheelchair" {
            c.type_ = PedestrianType::Wheelchair;
            c.base.access_mask = u32::from(K_WHEELCHAIR_ACCESS);
            c.minimal_allowed_surface = Surface::Compacted;
        } else {
            c.type_ = if t == "blind" {
                PedestrianType::Blind
            } else {
                PedestrianType::Foot
            };
            c.base.access_mask = u32::from(K_PEDESTRIAN_ACCESS);
            c.minimal_allowed_surface = Surface::Path;
        }

        c.max_distance = co.max_distance();
        c.speed = co.walking_speed();
        c.step_penalty = co.step_penalty();
        c.elevator_penalty = co.elevator_penalty();
        c.max_grade = co.max_grade();

        c.max_hiking_difficulty = if c.type_ == PedestrianType::Foot {
            SacScale(co.max_hiking_difficulty() as u8)
        } else {
            SacScale::None
        };

        c.mode_factor = co.mode_factor();
        c.walkway_factor = co.walkway_factor();
        c.sidewalk_factor = co.sidewalk_factor();
        c.alley_factor = co.alley_factor();
        c.driveway_factor = co.driveway_factor();
        c.transit_start_end_max_distance = co.transit_start_end_max_distance();
        c.transit_transfer_max_distance = co.transit_transfer_max_distance();

        // Set the speed factor (to avoid division in costing)
        c.speedfactor = (K_SEC_PER_HOUR * 0.001) / c.speed;

        // Populate the grade penalties (based on use_hills factor - value between 0 and 1)
        let avoid_hills = 1.0 - co.use_hills();
        for i in 0..=K_MAX_GRADE_FACTOR as usize {
            c.grade_penalty[i] = avoid_hills * K_AVOID_HILLS_STRENGTH[i];
        }

        c.base.use_hierarchy_limits = false;

        c.use_factor[Use::Footway.0 as usize] = c.walkway_factor;
        c.use_factor[Use::Sidewalk.0 as usize] = c.sidewalk_factor;
        c.use_factor[Use::Alley.0 as usize] = c.alley_factor;
        c.use_factor[Use::Driveway.0 as usize] = c.driveway_factor;
        c.use_factor[Use::Track.0 as usize] = c.base.track_factor;
        c.use_factor[Use::LivingStreet.0 as usize] = c.base.living_street_factor;
        c.use_factor[Use::ServiceRoad.0 as usize] = c.base.service_factor;
        c
    }

    /// `PedestrianCost::base_transition_cost`: the base costs without toll booths and without a
    /// maneuver penalty onto transit connections; private access only applies at gates.
    #[inline]
    fn ped_base_transition_cost<P: TransitionPredecessor + ?Sized>(
        &self,
        node: &NodeInfo,
        edge: &DirectedEdge,
        pred: &P,
        idx: u32,
        edge_destonly: bool,
        pred_destonly: bool,
    ) -> Cost {
        let b = &self.base;
        let nt = node.node_type();
        let mut c = Cost::default();
        c += b.country_crossing_cost * b2f(nt == NodeType::BorderControl);
        c += b.gate_cost * b2f(nt == NodeType::Gate) * b2f(!node.tagged_access());
        c += b.private_access_cost * b2f(nt == NodeType::Gate) * b2f(node.private_access());
        c += b.bike_share_cost * b2f(nt == NodeType::BikeShare);
        c += b.ferry_transition_cost
            * b2f(edge.use_type() == Use::Ferry && pred.use_type() != Use::Ferry);
        c += b.rail_ferry_transition_cost
            * b2f(edge.use_type() == Use::RailFerry && pred.use_type() != Use::RailFerry);

        c.cost += b.destination_only_penalty
            * b2f((edge_destonly || edge.destonly()) && !(pred_destonly || pred.destonly()));
        c.cost +=
            b.alley_penalty * b2f(edge.use_type() == Use::Alley && pred.use_type() != Use::Alley);
        c.cost += b.maneuver_penalty
            * b2f(!edge.link()
                && edge.use_type() != Use::EgressConnection
                && edge.use_type() != Use::PlatformConnection
                && !edge.name_consistency_at(idx));
        c.cost += b.living_street_penalty
            * b2f(edge.use_type() == Use::LivingStreet && pred.use_type() != Use::LivingStreet);
        c.cost +=
            b.track_penalty * b2f(edge.use_type() == Use::Track && pred.use_type() != Use::Track);
        c.cost += b.service_penalty
            * b2f(edge.use_type() == Use::ServiceRoad && pred.use_type() != Use::ServiceRoad);

        // shortest ignores any penalties in favor of path length
        c.cost *= b2f(!b.shortest);
        c
    }

    /// Number of levels an elevator ride between two edges traverses: the level difference when
    /// both edges sit on exactly one single level, else 1.
    #[inline]
    #[allow(clippy::float_cmp)]
    fn traversed_levels(levels: &[(f32, f32)], prev_levels: &[(f32, f32)]) -> u32 {
        if levels.len() == 1
            && prev_levels.len() == 1
            && levels[0].0 == levels[0].1
            && prev_levels[0].0 == prev_levels[0].1
        {
            (prev_levels[0].0 - levels[0].0).abs() as u32
        } else {
            1
        }
    }

    /// Levels of `edge` in `tile` (none if the edge info cannot be read).
    fn edge_levels(tile: &GraphTile, edge: &DirectedEdge) -> Vec<(f32, f32)> {
        tile.edgeinfo(edge)
            .and_then(|ei| ei.levels())
            .map_or_else(|_| Vec::new(), |l| l.0)
    }

    /// Levels of the edge with id `edgeid`, fetched through the reader.
    fn edge_levels_by_id(reader: &dyn LimitedGraphReader, edgeid: GraphId) -> Vec<(f32, f32)> {
        reader
            .get_graph_tile(edgeid)
            .and_then(|t| {
                let de = t.directededge_by_id(edgeid).ok()?;
                t.edgeinfo(de).and_then(|ei| ei.levels()).map(|l| l.0).ok()
            })
            .unwrap_or_default()
    }

    /// Crossing cost shared by both transition directions.
    #[inline]
    fn crossing_cost(&self, mut c: Cost, edge: &DirectedEdge, idx: u32) -> Cost {
        if edge.edge_to_right(idx) && edge.edge_to_left(idx) {
            let seconds = K_CROSSING_COSTS[edge.stopimpact(idx) as usize] as f32;
            c.secs += seconds;
            c.cost += if self.base.shortest { 0.0 } else { seconds };
        }
        c
    }
}

impl DynamicCost for PedestrianCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn allow_multi_pass(&self) -> bool {
        true
    }
    fn get_max_transfer_distance_mm(&self) -> u32 {
        self.transit_transfer_max_distance
    }
    fn get_mode_factor(&self) -> f32 {
        self.mode_factor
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
        // the C++ compares `(!allow_transit_connections && path_distance + length) > max_distance`,
        // i.e. a bool against the max distance; kept as is
        let distance_flag =
            u32::from(!b.allow_transit_connections && (pred.path_distance() + edge.length()) != 0);
        if !b.is_accessible_base(edge)
            || edge.surface() > self.minimal_allowed_surface
            || edge.is_shortcut()
            || b.is_user_avoid_edge(edgeid)
            || edge.sac_scale() > self.max_hiking_difficulty
            || (!pred.deadend()
                && pred.opp_local_idx() == edge.localedgeidx()
                && pred.mode() == TravelMode::Pedestrian)
            || distance_flag > self.max_distance
            || b.check_exclusions(true, edge, pred)
        {
            return false;
        }

        // Disallow transit connections (except when set for multi-modal routes)
        if !b.allow_transit_connections
            && (edge.use_type() == Use::PlatformConnection
                || edge.use_type() == Use::EgressConnection
                || edge.use_type() == Use::TransitConnection)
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
        // Do not check max walking distance and assume we are not allowing transit connections.
        if !b.is_accessible_base(opp_edge)
            || opp_edge.surface() > self.minimal_allowed_surface
            || opp_edge.is_shortcut()
            || b.is_user_avoid_edge(opp_edgeid)
            || edge.sac_scale() > self.max_hiking_difficulty
            || (!pred.deadend()
                && pred.opp_local_idx() == edge.localedgeidx()
                && pred.mode() == TravelMode::Pedestrian)
            || opp_edge.use_type() == Use::TransitConnection
            || opp_edge.use_type() == Use::EgressConnection
            || opp_edge.use_type() == Use::PlatformConnection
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
            "PedestrianCost::EdgeCost does not support transit edges",
        ))
    }

    fn is_closed(&self, _edge: &DirectedEdge, _tile: &GraphTile) -> bool {
        false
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
        // Ferries are a special case - they use the ferry speed (stored on the edge)
        if edge.use_type() == Use::Ferry {
            let speed = crate::speed::get_speed(
                tile,
                edge,
                b.flow_mask,
                u64::from(time_info.second_of_week),
                false,
                flow_sources,
                0,
            );
            let sec = edge.length() as f32 * (K_SEC_PER_HOUR * 0.001) / speed as f32;
            return Cost::new(sec * b.ferry_factor, sec);
        }

        let sec = edge.length() as f32
            * self.speedfactor
            * K_SAC_SCALE_SPEED_FACTOR[edge.sac_scale().0 as usize]
            * K_GRADE_BASED_SPEED_FACTOR[edge.weighted_grade() as usize];

        if b.shortest {
            return Cost::new(edge.length() as f32, sec);
        }

        let mut factor = 1.0
            + K_SAC_SCALE_COST_FACTOR[edge.sac_scale().0 as usize]
            + self.grade_penalty[edge.weighted_grade() as usize];
        let uf = self.use_factor[edge.use_type().0 as usize];
        if uf != 0.0 {
            factor *= uf;
        } else if edge.sidewalk_left() || edge.sidewalk_right() {
            factor *= self.sidewalk_factor;
        } else if edge.roundabout() {
            factor *= K_ROUNDABOUT_FACTOR;
        }

        factor *= b2f(edge.lit()) + (b2f(!edge.lit()) * b.unlit_factor);
        factor = b.apply_edge_factor(factor, edgeid);

        Cost::new(sec * factor, sec)
    }

    fn transition_cost(
        &self,
        edge: &DirectedEdge,
        node: &NodeInfo,
        pred: &EdgeLabel,
        tile: &GraphTile,
        reader: &dyn LimitedGraphReader,
        edge_destonly: bool,
    ) -> Cost {
        if edge.use_type() == Use::Steps || edge.use_type() == Use::Ladder {
            return Cost::new(self.step_penalty, 0.0);
        }
        // fixed penalty for elevator edge
        if edge.use_type() == Use::Elevator {
            return Cost::new(self.elevator_penalty, 0.0);
        }
        // fixed per level penalty for elevator
        if node.node_type() == NodeType::Elevator {
            let levels = Self::edge_levels(tile, edge);
            let prev_levels = Self::edge_levels_by_id(reader, pred.edgeid());
            let traversed_levels = Self::traversed_levels(&levels, &prev_levels);
            return Cost::new(self.elevator_penalty * traversed_levels as f32, 0.0);
        }

        let idx = pred.opp_local_idx();
        let c = self.ped_base_transition_cost(node, edge, pred, idx, edge_destonly, false);
        self.crossing_cost(c, edge, idx)
    }

    /// `opp_edge` is the predecessor of the transition (C++ `pred`) and `opp_pred_edge` the edge
    /// entered (C++ `edge`).
    fn transition_cost_reverse(
        &self,
        idx: u32,
        node: &NodeInfo,
        opp_edge: &DirectedEdge,
        opp_pred_edge: &DirectedEdge,
        pred_label: &EdgeLabel,
        tile: &GraphTile,
        reader: &dyn LimitedGraphReader,
        _has_measured_speed: bool,
        _internal_turn: InternalTurn,
        opp_edge_destonly: bool,
    ) -> Cost {
        if opp_pred_edge.use_type() == Use::Steps || opp_pred_edge.use_type() == Use::Ladder {
            return Cost::new(self.step_penalty, 0.0);
        }
        if opp_pred_edge.use_type() == Use::Elevator {
            return Cost::new(self.elevator_penalty, 0.0);
        }
        if node.node_type() == NodeType::Elevator {
            let levels = Self::edge_levels(tile, opp_edge);
            let prev_levels = Self::edge_levels_by_id(reader, pred_label.edgeid());
            let traversed_levels = Self::traversed_levels(&levels, &prev_levels);
            return Cost::new(self.elevator_penalty * traversed_levels as f32, 0.0);
        }

        let c = self.ped_base_transition_cost(
            node,
            opp_pred_edge,
            opp_edge,
            idx,
            pred_label.destonly(),
            opp_edge_destonly,
        );
        self.crossing_cost(c, opp_pred_edge, idx)
    }

    fn a_star_cost_factor(&self) -> f32 {
        let b = &self.base;
        // On first pass use the walking speed plus a small factor to account for favoring
        // walkways, on the second pass use the the maximum ferry speed.
        if b.pass == 0 {
            let mut factor = 1.0f32;
            if self.walkway_factor < 1.0 {
                factor *= self.walkway_factor;
            }
            if self.sidewalk_factor < 1.0 {
                factor *= self.sidewalk_factor;
            }
            if self.alley_factor < 1.0 {
                factor *= self.alley_factor;
            }
            if self.driveway_factor < 1.0 {
                factor *= self.driveway_factor;
            }
            if b.track_factor < 1.0 {
                factor *= b.track_factor;
            }
            if b.living_street_factor < 1.0 {
                factor *= b.living_street_factor;
            }
            if b.service_factor < 1.0 {
                factor *= b.service_factor;
            }
            (f64::from(self.speedfactor * factor) * b.min_linear_cost_factor) as f32
        } else {
            (f64::from((K_SEC_PER_HOUR * 0.001) / K_MAX_FERRY_SPEED_KPH as f32)
                * b.min_linear_cost_factor) as f32
        }
    }

    fn travel_type(&self) -> u8 {
        self.type_.0
    }

    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        _tile: &GraphTile,
        edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        let b = &self.base;
        if b.allowed_linear_feature(edgeid) {
            return true;
        }
        b.allowed_edge_base(edge, disallow_mask)
            && edge.use_type() < Use::RailFerry
            && edge.sac_scale() <= self.max_hiking_difficulty
            && (!edge.bss_connection() || b.project_on_bss_connection)
    }

    fn bss_cost(&self) -> Cost {
        Cost::new(K_DEFAULT_BSS_COST, K_DEFAULT_BSS_PENALTY)
    }
}

/// `ParsePedestrianCostOptions`.
#[allow(clippy::too_many_lines)]
pub fn parse_pedestrian_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    c.set_costing_type(Type::Pedestrian);
    c.set_name(costing_enum_name(Type::Pedestrian).to_owned());
    let json = json::get_child_or_null(doc, costing_options_key);
    parse_base_cost_options(json, c, &base_cost_opts_config(), warnings);
    let co = c.mutable_options();

    let t = json_pbf_default(
        K_DEFAULT_PEDESTRIAN_TYPE.to_owned(),
        json,
        "/type",
        pbf_oneof(co.has_transport_type_case(), co.transport_type()),
    );
    co.set_transport_type(t.to_ascii_lowercase());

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

    // Set type specific defaults, override with json
    if co.transport_type() == "wheelchair" {
        ranged!(
            K_MAX_DISTANCE_WHEELCHAIR_RANGE,
            "/max_distance",
            max_distance,
            set_max_distance,
            has_max_distance_case
        );
        ranged!(
            K_SPEED_WHEELCHAIR_RANGE,
            "/walking_speed",
            walking_speed,
            set_walking_speed,
            has_walking_speed_case
        );
        ranged!(
            K_STEP_PENALTY_WHEELCHAIR_RANGE,
            "/step_penalty",
            step_penalty,
            set_step_penalty,
            has_step_penalty_case
        );
        ranged!(
            K_MAX_GRADE_WHEELCHAIR_RANGE,
            "/max_grade",
            max_grade,
            set_max_grade,
            has_max_grade_case
        );
    } else {
        ranged!(
            K_MAX_DISTANCE_FOOT_RANGE,
            "/max_distance",
            max_distance,
            set_max_distance,
            has_max_distance_case
        );
        ranged!(
            K_SPEED_FOOT_RANGE,
            "/walking_speed",
            walking_speed,
            set_walking_speed,
            has_walking_speed_case
        );
        ranged!(
            K_STEP_PENALTY_FOOT_RANGE,
            "/step_penalty",
            step_penalty,
            set_step_penalty,
            has_step_penalty_case
        );
        ranged!(
            K_MAX_GRADE_FOOT_RANGE,
            "/max_grade",
            max_grade,
            set_max_grade,
            has_max_grade_case
        );
    }
    ranged!(
        K_MAX_HIKING_DIFFICULTY_RANGE,
        "/max_hiking_difficulty",
        max_hiking_difficulty,
        set_max_hiking_difficulty,
        has_max_hiking_difficulty_case
    );
    ranged!(
        K_MODE_FACTOR_RANGE,
        "/mode_factor",
        mode_factor,
        set_mode_factor,
        has_mode_factor_case
    );
    ranged!(
        K_WALKWAY_FACTOR_RANGE,
        "/walkway_factor",
        walkway_factor,
        set_walkway_factor,
        has_walkway_factor_case
    );
    ranged!(
        K_SIDE_WALK_FACTOR_RANGE,
        "/sidewalk_factor",
        sidewalk_factor,
        set_sidewalk_factor,
        has_sidewalk_factor_case
    );
    ranged!(
        K_ALLEY_FACTOR_RANGE,
        "/alley_factor",
        alley_factor,
        set_alley_factor,
        has_alley_factor_case
    );
    ranged!(
        K_DRIVEWAY_FACTOR_RANGE,
        "/driveway_factor",
        driveway_factor,
        set_driveway_factor,
        has_driveway_factor_case
    );
    ranged!(
        K_MULTIMODAL_START_END_MAX_DISTANCE_RANGE,
        "/transit_start_end_max_distance",
        transit_start_end_max_distance,
        set_transit_start_end_max_distance,
        has_transit_start_end_max_distance_case
    );
    ranged!(
        K_TRANSIT_TRANSFER_MAX_DISTANCE_RANGE,
        "/transit_transfer_max_distance",
        transit_transfer_max_distance,
        set_transit_transfer_max_distance,
        has_transit_transfer_max_distance_case
    );
    ranged!(
        K_BSS_COST_RANGE,
        "/bss_rent_cost",
        bike_share_cost,
        set_bike_share_cost,
        has_bike_share_cost_case
    );
    ranged!(
        K_BSS_PENALTY_RANGE,
        "/bss_rent_penalty",
        bike_share_penalty,
        set_bike_share_penalty,
        has_bike_share_penalty_case
    );
    ranged!(
        K_USE_HILLS_RANGE,
        "/use_hills",
        use_hills,
        set_use_hills,
        has_use_hills_case
    );
    ranged!(
        K_ELEVATOR_PENALTY_RANGE,
        "/elevator_penalty",
        elevator_penalty,
        set_elevator_penalty,
        has_elevator_penalty_case
    );
    ranged!(
        K_MULTIMODAL_START_END_MAX_DISTANCE_RANGE,
        "/multimodal_start_end_max_distance",
        multimodal_start_end_max_distance,
        set_multimodal_start_end_max_distance,
        has_multimodal_start_end_max_distance_case
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use baldr::ConditionalTime;

    struct NoTimeEvaluator;
    impl ConditionalEvaluator for NoTimeEvaluator {
        fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
            false
        }
    }

    /// Deterministic xorshift generator standing in for `std::mt19937`.
    struct Rng(u64);
    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        /// `uniform_real_distribution(min - len, max + len)` of a range.
        fn real(&mut self, r: &RangedDefault<f32>) -> f32 {
            let len = r.max - r.min;
            let (lo, hi) = (r.min - len, r.max + len);
            let u = (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32;
            lo + u * (hi - lo)
        }
        /// The C++ `uniform_int_distribution` built from a `ranged_default_t<uint32_t>`.
        fn int(&mut self, r: &RangedDefault<u32>) -> u32 {
            let len = r.max - r.min;
            let lo = r.min.saturating_sub(len);
            let hi = r.max + len;
            lo + (self.next_u64() % u64::from(hi - lo + 1)) as u32
        }
    }

    fn make_pedestriancost_from_json(property: &str, value: &str) -> PedestrianCost {
        let doc: Value = serde_json::from_str(&format!(
            r#"{{"costing": "pedestrian", "costing_options":{{"pedestrian":{{"{property}":{value}}}}}}}"#
        ))
        .unwrap();
        let mut costing = Costing::default();
        let mut warnings = Warnings::new();
        parse_pedestrian_cost_options(
            &doc,
            "/costing_options/pedestrian",
            &mut costing,
            &mut warnings,
        );
        PedestrianCost::new(&costing, Arc::new(NoTimeEvaluator))
    }

    #[allow(clippy::needless_pass_by_value)]
    fn between<T: PartialOrd + std::fmt::Debug>(v: T, min: T, max: T) {
        assert!(v >= min && v <= max, "{v:?} not in [{min:?}, {max:?}]");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn test_pedestrian_cost_params() {
        const ITERS: usize = 250;
        let mut g = Rng(0x9E37_79B9_7F4A_7C15);
        let defaults = base_cost_opts_config();

        macro_rules! real_case {
            ($n:expr, $range:expr, $key:literal, |$t:ident| $field:expr, $min:expr, $max:expr) => {
                for _ in 0..$n {
                    let v = g.real(&$range);
                    let $t = make_pedestriancost_from_json($key, &v.to_string());
                    between($field, $min, $max);
                }
            };
        }
        macro_rules! int_case {
            ($n:expr, $range:expr, $key:literal, |$t:ident| $field:expr) => {
                for _ in 0..$n {
                    let v = g.int(&$range);
                    let $t = make_pedestriancost_from_json($key, &v.to_string());
                    between($field, $range.min, $range.max);
                }
            };
        }

        let r = defaults.maneuver_penalty;
        real_case!(
            ITERS,
            r,
            "maneuver_penalty",
            |t| t.base.maneuver_penalty,
            r.min,
            r.max
        );
        let r = defaults.gate_penalty;
        real_case!(
            ITERS,
            r,
            "gate_penalty",
            |t| t.base.gate_cost.cost,
            r.min,
            r.max
        );
        real_case!(
            ITERS,
            K_ALLEY_FACTOR_RANGE,
            "alley_factor",
            |t| t.alley_factor,
            K_ALLEY_FACTOR_RANGE.min,
            K_ALLEY_FACTOR_RANGE.max
        );
        let r = defaults.ferry_cost;
        real_case!(
            ITERS,
            r,
            "ferry_cost",
            |t| t.base.ferry_transition_cost.secs,
            r.min,
            r.max
        );
        let r = defaults.country_crossing_cost;
        real_case!(
            ITERS,
            r,
            "country_crossing_cost",
            |t| t.base.country_crossing_cost.secs,
            r.min,
            r.max
        );
        let r = defaults.country_crossing_penalty;
        real_case!(
            ITERS,
            r,
            "country_crossing_penalty",
            |t| t.base.country_crossing_cost.cost,
            r.min,
            r.max + defaults.country_crossing_cost.def
        );

        // Wheelchair tests (the C++ helper ignores the type, so these parse as foot)
        int_case!(100, K_MAX_DISTANCE_WHEELCHAIR_RANGE, "max_distance", |t| t
            .max_distance);
        real_case!(
            ITERS,
            K_SPEED_WHEELCHAIR_RANGE,
            "walking_speed",
            |t| t.speed,
            K_SPEED_WHEELCHAIR_RANGE.min,
            K_SPEED_WHEELCHAIR_RANGE.max
        );
        real_case!(
            ITERS,
            K_STEP_PENALTY_WHEELCHAIR_RANGE,
            "step_penalty",
            |t| t.step_penalty,
            K_STEP_PENALTY_WHEELCHAIR_RANGE.min,
            K_STEP_PENALTY_WHEELCHAIR_RANGE.max
        );
        int_case!(ITERS, K_MAX_GRADE_WHEELCHAIR_RANGE, "max_grade", |t| t
            .max_grade);

        // Foot tests
        int_case!(ITERS, K_MAX_DISTANCE_FOOT_RANGE, "max_distance", |t| t
            .max_distance);
        real_case!(
            ITERS,
            K_SPEED_FOOT_RANGE,
            "walking_speed",
            |t| t.speed,
            K_SPEED_FOOT_RANGE.min,
            K_SPEED_FOOT_RANGE.max
        );
        real_case!(
            ITERS,
            K_STEP_PENALTY_FOOT_RANGE,
            "step_penalty",
            |t| t.step_penalty,
            K_STEP_PENALTY_FOOT_RANGE.min,
            K_STEP_PENALTY_FOOT_RANGE.max
        );
        int_case!(ITERS, K_MAX_GRADE_FOOT_RANGE, "max_grade", |t| t.max_grade);

        // Non type dependent tests
        real_case!(
            ITERS,
            K_MODE_FACTOR_RANGE,
            "mode_factor",
            |t| t.mode_factor,
            K_MODE_FACTOR_RANGE.min,
            K_MODE_FACTOR_RANGE.max
        );
        real_case!(
            ITERS,
            K_WALKWAY_FACTOR_RANGE,
            "walkway_factor",
            |t| t.walkway_factor,
            K_WALKWAY_FACTOR_RANGE.min,
            K_WALKWAY_FACTOR_RANGE.max
        );
        real_case!(
            ITERS,
            K_SIDE_WALK_FACTOR_RANGE,
            "sidewalk_factor",
            |t| t.sidewalk_factor,
            K_SIDE_WALK_FACTOR_RANGE.min,
            K_SIDE_WALK_FACTOR_RANGE.max
        );
        real_case!(
            ITERS,
            K_DRIVEWAY_FACTOR_RANGE,
            "driveway_factor",
            |t| t.driveway_factor,
            K_DRIVEWAY_FACTOR_RANGE.min,
            K_DRIVEWAY_FACTOR_RANGE.max
        );
        // The C++ test bounds this by the transfer range although the option is parsed with
        // the multimodal start/end range (0-100000), so values above 50000 fail there; the
        // values are drawn as in C++ and checked against the range actually applied.
        for _ in 0..ITERS {
            let v = g.int(&K_TRANSIT_TRANSFER_MAX_DISTANCE_RANGE);
            let t = make_pedestriancost_from_json("transit_start_end_max_distance", &v.to_string());
            between(
                t.transit_start_end_max_distance,
                K_MULTIMODAL_START_END_MAX_DISTANCE_RANGE.min,
                K_MULTIMODAL_START_END_MAX_DISTANCE_RANGE.max,
            );
        }
        int_case!(
            ITERS,
            K_TRANSIT_TRANSFER_MAX_DISTANCE_RANGE,
            "transit_transfer_max_distance",
            |t| t.transit_transfer_max_distance
        );
        let r = defaults.service_penalty;
        real_case!(
            ITERS,
            r,
            "service_penalty",
            |t| t.base.service_penalty,
            r.min,
            r.max
        );
        let r = defaults.service_factor;
        real_case!(
            ITERS,
            r,
            "service_factor",
            |t| t.base.service_factor,
            r.min,
            r.max
        );
    }

    #[test]
    fn pedestrian_types_and_defaults() {
        let doc: Value = serde_json::from_str(
            r#"{"costing_options":{"pedestrian":{"type":"WheelChair","use_hills":0.0,"walking_speed":30}}}"#,
        )
        .unwrap();
        let mut costing = Costing::default();
        let mut warnings = Warnings::new();
        parse_pedestrian_cost_options(
            &doc,
            "/costing_options/pedestrian",
            &mut costing,
            &mut warnings,
        );
        let co = costing.options();
        assert_eq!(co.transport_type(), "wheelchair");
        assert_eq!(co.max_distance(), K_MAX_DISTANCE_WHEELCHAIR);
        assert_eq!(co.walking_speed(), K_DEFAULT_SPEED_WHEELCHAIR);
        assert_eq!(co.step_penalty(), K_DEFAULT_STEP_PENALTY_WHEELCHAIR);
        assert_eq!(co.max_grade(), K_DEFAULT_MAX_GRADE_WHEELCHAIR);
        assert_eq!(warnings.len(), 1);
        assert_eq!(
            warnings[0].description,
            "'/walking_speed' has been clamped to 4.000000"
        );
        let p = PedestrianCost::new(&costing, Arc::new(NoTimeEvaluator));
        assert_eq!(p.type_, PedestrianType::Wheelchair);
        assert_eq!(p.base.access_mask, u32::from(K_WHEELCHAIR_ACCESS));
        assert_eq!(p.minimal_allowed_surface, Surface::Compacted);
        assert_eq!(p.max_hiking_difficulty, SacScale::None);
        assert_eq!(p.grade_penalty[15], 5.0);
        assert_eq!(
            p.speedfactor,
            (K_SEC_PER_HOUR * 0.001) / K_DEFAULT_SPEED_WHEELCHAIR
        );
        assert!(!p.base.use_hierarchy_limits);
        assert!(
            p.base
                .hierarchy_limits
                .iter()
                .all(|h| h.max_up_transitions == K_UNLIMITED_TRANSITIONS)
        );
        assert_eq!(
            p.bss_cost(),
            Cost::new(K_DEFAULT_BSS_COST, K_DEFAULT_BSS_PENALTY)
        );

        let mut costing = Costing::default();
        parse_pedestrian_cost_options(&Value::Null, "/x", &mut costing, &mut warnings);
        let p = PedestrianCost::new(&costing, Arc::new(NoTimeEvaluator));
        assert_eq!(p.type_, PedestrianType::Foot);
        assert_eq!(p.max_hiking_difficulty, SacScale(1));
        assert_eq!(p.base.gate_cost.cost, K_DEFAULT_GATE_PENALTY + 30.0);
        assert_eq!(
            p.base.private_access_cost.cost,
            K_DEFAULT_PRIVATE_ACCESS_PENALTY + 30.0
        );
        assert_eq!(p.use_factor[Use::Alley.0 as usize], K_DEFAULT_ALLEY_FACTOR);
        assert_eq!(
            p.use_factor[Use::Driveway.0 as usize],
            K_DEFAULT_DRIVEWAY_FACTOR
        );
        assert_eq!(
            costing.options().multimodal_start_end_max_distance(),
            K_MULTIMODAL_START_END_MAX_DISTANCE
        );
        assert_eq!(
            costing.options().elevator_penalty(),
            K_DEFAULT_ELEVATOR_PENALTY
        );
        assert_eq!(costing.options().bike_share_cost(), K_DEFAULT_BSS_COST);
    }

    #[test]
    fn traversed_levels() {
        assert_eq!(
            PedestrianCost::traversed_levels(&[(2.0, 2.0)], &[(-1.0, -1.0)]),
            3
        );
        assert_eq!(
            PedestrianCost::traversed_levels(&[(1.0, 2.0)], &[(0.0, 0.0)]),
            1
        );
        assert_eq!(PedestrianCost::traversed_levels(&[], &[(0.0, 0.0)]), 1);
    }
}
