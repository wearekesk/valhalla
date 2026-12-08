//! Port of `valhalla/sif/dynamiccost.h` / `src/sif/dynamiccost.cc`: the costing interface and
//! the shared state and logic of every costing model.
//!
//! C++'s abstract base class becomes a [`DynamicCostBase`] holding the protected members and
//! non-virtual helpers, plus the [`DynamicCost`] trait for the virtual methods. Costing models
//! embed a `DynamicCostBase`; a closed `enum` over the models can implement `DynamicCost` by
//! matching, so the hot path needs no virtual calls.

use std::collections::HashMap;
use std::sync::Arc;

use baldr::{
    AccessRestriction, AccessType, ConditionalEvaluator, DirectedEdge, GraphId, GraphTile,
    K_ACCESS_RESTRICTION_MASKS, K_ALL_ACCESS, K_ALLOW_ALL, K_ALLOW_NONE, K_CURRENT_FLOW_MASK,
    K_DEFAULT_FLOW_MASK, K_DISABLE_FIXED_SPEED, K_MAX_ASSUMED_SPEED, K_MAX_CURVATURE_FACTOR,
    K_MAX_SPEED_KPH, LimitedGraphReader, NodeInfo, NodeType, RestrictionType, RoadClass,
    TileHierarchy, TimeDomain, TimeInfo, TransitDeparture, TurnType, Use,
};
use proto::costing::{HasFilterClosures, HasOptions, Options as CostingOptions, options as opt};
use proto::{Costing, HierarchyLimits};

use crate::cost_constants::{AvoidEdge, Cost, InternalTurn, K_SHORT_INTERNAL_LENGTH, TravelMode};
use crate::edge_label::EdgeLabel;
use crate::hierarchy_limits::{K_MAX_DISTANCE, K_UNLIMITED_TRANSITIONS, relax_hierarchy_limits};

const K_SEC_PER_HOUR: f32 = 3600.0;
const K_KPH_TO_METERS_PER_SEC: f64 = 1000. / 3600.;

/// One linear cost range on an edge (`cost_edge_t`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CostEdge {
    pub start: f64,
    pub end: f64,
    pub factor: f64,
}

impl Default for CostEdge {
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 1.0,
            factor: 1.0,
        }
    }
}

/// User cost factors for one edge (`custom_cost_t`).
#[derive(Debug, Clone, PartialEq)]
pub struct CustomCost {
    pub ranges: Vec<CostEdge>,
    pub avg_factor: f64,
    pub allow_types: u32,
}

impl Default for CustomCost {
    fn default() -> Self {
        Self {
            ranges: Vec::new(),
            avg_factor: 1.0,
            allow_types: K_ALLOW_NONE,
        }
    }
}

const K_MIN_CUSTOM_FACTOR: f64 = f64::EPSILON;

impl CustomCost {
    /// Sorts the ranges, computes `avg_factor` and returns the smallest factor (clamped to
    /// epsilon).
    pub fn sort_and_find_smallest(&mut self) -> f64 {
        if self.ranges.is_empty() {
            return 1.0;
        }
        self.ranges.sort_by(|a, b| {
            a.start
                .partial_cmp(&b.start)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut uncovered = 1.0;
        let mut avg = 0.0;
        let mut min_factor: f64 = 1.0;
        for r in &self.ranges {
            uncovered -= r.end - r.start;
            avg += (r.end - r.start) * r.factor;
            min_factor = min_factor.min(r.factor);
        }
        avg += uncovered * 1.0;
        self.avg_factor = avg.max(K_MIN_CUSTOM_FACTOR);
        min_factor.max(K_MIN_CUSTOM_FACTOR)
    }
}

/// `ranged_default_t`: a value range with a default used when the input is out of range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangedDefault<T> {
    pub min: T,
    pub def: T,
    pub max: T,
}

impl<T: PartialOrd + Copy> RangedDefault<T> {
    /// Returns the value, or the default with `clamped` set when it is out of range.
    pub fn clamp(&self, value: T, clamped: &mut bool) -> T {
        if value < self.min || value > self.max {
            *clamped = true;
            return self.def;
        }
        value
    }
}

pub const K_NO_COST: Cost = Cost::new(0.0, 0.0);
pub const K_DEFAULT_UNIT_SIZE: u32 = 1;
pub const K_MAX_PENALTY: f32 = 12.0 * K_SEC_PER_HOUR;
pub const K_MIN_FACTOR: f32 = 0.1;
pub const K_MAX_FACTOR: f32 = 100_000.0;
pub const K_MAX_FERRY_PENALTY: f32 = 6.0 * K_SEC_PER_HOUR;
pub const K_TC_UNFAVORABLE_PENCIL_POINT_UTURN: f32 = 15.0;
pub const K_TC_UNFAVORABLE_UTURN: f32 = 600.0;
pub const K_TC_NAME_INCONSISTENT_UTURN: f32 = 10.0;
pub const K_MAX_HIGHWAY_BIAS_FACTOR: f32 = 8.0;

pub const K_DISALLOW_NONE: u16 = 0x0;
pub const K_DISALLOW_START_RESTRICTION: u16 = 0x1;
pub const K_DISALLOW_END_RESTRICTION: u16 = 0x2;
pub const K_DISALLOW_SIMPLE_RESTRICTION: u16 = 0x4;
pub const K_DISALLOW_CLOSURE: u16 = 0x8;
pub const K_DISALLOW_SHORTCUT: u16 = 0x10;

pub const K_INV_MEDIAN_SPEED: f32 = 1.0 / 16.0;

/// Seconds per km at each speed (index = kph); index 0 is one hour.
pub const K_SPEED_FACTOR: [f32; 253] = {
    let mut f = [0.0f32; 253];
    f[0] = K_SEC_PER_HOUR;
    let mut s = 1;
    while s <= K_MAX_SPEED_KPH as usize {
        f[s] = (K_SEC_PER_HOUR * 0.001) / s as f32;
        s += 1;
    }
    f
};

pub const K_DENSITY_FACTOR: [f32; 16] = {
    let mut f = [0.0f32; 16];
    let mut d = 0;
    while d < 16 {
        f[d] = 0.85 + (d as f32 * 0.025);
        d += 1;
    }
    f
};

pub const K_TRANS_DENSITY_FACTOR: [f32; 16] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.1, 1.2, 1.3, 1.4, 1.6, 1.9, 2.2, 2.5, 2.8, 3.1, 3.5,
];

pub const K_CURVATURE_STEPS: u32 = 21;
pub const K_NEUTRAL_CURVATURE_STEP: u32 = K_CURVATURE_STEPS / 2;
pub const K_CURVATURE_RURAL_DENSITY: u32 = 3;
pub const K_CURVATURE_URBAN_DENSITY: u32 = 7;
pub const K_MAX_STRAIGHT_ROAD_FACTOR: f32 = 6.0;
pub const K_SUBURBAN_CURVATURE_FACTOR: f32 = 0.1;
pub const K_URBAN_CURVATURE_FACTOR: f32 = 2.0;

/// Strength of the straight-road avoidance for a `use_curvature` step (0 below neutral).
#[must_use]
pub const fn curvature_strength(step: u32) -> f32 {
    if step <= K_NEUTRAL_CURVATURE_STEP {
        return 0.0;
    }
    let t = (step - K_NEUTRAL_CURVATURE_STEP) as f32 / K_NEUTRAL_CURVATURE_STEP as f32;
    t * t
}

const CURVE_N: usize = K_MAX_CURVATURE_FACTOR as usize + 1;

/// `kCurvatureFactor[step][curvature]`.
pub const K_CURVATURE_FACTOR: [[f32; CURVE_N]; K_CURVATURE_STEPS as usize] = {
    let mut out = [[0.0f32; CURVE_N]; K_CURVATURE_STEPS as usize];
    let mut s = 0;
    while s < K_CURVATURE_STEPS as usize {
        let strength = curvature_strength(s as u32);
        let mut c = 0;
        while c < CURVE_N {
            let straightness =
                (K_MAX_CURVATURE_FACTOR - c as u32) as f32 / K_MAX_CURVATURE_FACTOR as f32;
            out[s][c] = 1.0 + K_MAX_STRAIGHT_ROAD_FACTOR * strength * straightness * straightness;
            c += 1;
        }
        s += 1;
    }
    out
};

const K_MAX_TRACK_PENALTY: f32 = 300.0;
const K_MIN_TRACK_FACTOR: f32 = 0.8;
const K_MAX_TRACK_FACTOR: f32 = 4.0;
const K_MAX_LIVING_STREET_PENALTY: f32 = 500.0;
const K_MIN_LIVING_STREET_FACTOR: f32 = 0.8;
const K_MAX_LIVING_STREET_FACTOR: f32 = 3.0;
const K_MIN_LIT_FACTOR: f32 = 1.0;
pub const K_DEFAULT_CLOSURE_FACTOR: f32 = 9.0;
pub const K_DEFAULT_SPEED_PENALTY_FACTOR: f32 = 0.05;

/// The fields of the Costing proto that the base needs, with proto3/oneof defaults applied.
macro_rules! oneof {
    ($o:expr, $field:ident, $enum:ident :: $var:ident) => {
        match &$o.$field {
            Some(opt::$enum::$var(v)) => *v,
            None => Default::default(),
        }
    };
}

fn costing_options(costing: &Costing) -> std::borrow::Cow<'_, CostingOptions> {
    match &costing.has_options {
        Some(HasOptions::Options(o)) => std::borrow::Cow::Borrowed(o),
        None => std::borrow::Cow::Owned(CostingOptions::default()),
    }
}

/// Anything `base_transition_cost` can treat as the predecessor: an `EdgeLabel` forward, the
/// opposing `DirectedEdge` in reverse.
pub trait TransitionPredecessor {
    fn toll(&self) -> bool;
    fn use_type(&self) -> Use;
    fn destonly(&self) -> bool;
}

impl TransitionPredecessor for EdgeLabel {
    fn toll(&self) -> bool {
        EdgeLabel::toll(self)
    }
    fn use_type(&self) -> Use {
        EdgeLabel::use_type(self)
    }
    fn destonly(&self) -> bool {
        EdgeLabel::destonly(self)
    }
}

impl TransitionPredecessor for DirectedEdge {
    fn toll(&self) -> bool {
        DirectedEdge::toll(self)
    }
    fn use_type(&self) -> Use {
        DirectedEdge::use_type(self)
    }
    fn destonly(&self) -> bool {
        DirectedEdge::destonly(self)
    }
}

#[inline]
fn b2f(b: bool) -> f32 {
    f32::from(u8::from(b))
}

/// The protected state of C++ `DynamicCost`, shared by every costing model.
#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct DynamicCostBase {
    pub pass: u32,
    pub allow_transit_connections: bool,
    pub allow_destination_only: bool,
    pub project_on_bss_connection: bool,
    pub travel_mode: TravelMode,
    pub access_mask: u32,
    pub hierarchy_limits: Vec<HierarchyLimits>,
    pub user_exclude_edges: HashMap<GraphId, f32>,
    pub ferry_factor: f32,
    pub rail_ferry_factor: f32,
    pub track_factor: f32,
    pub living_street_factor: f32,
    pub service_factor: f32,
    pub closure_factor: f32,
    pub unlit_factor: f32,
    pub speed_penalty_factor: f32,
    pub curvature_step: u32,
    pub suburban_curvature_factor: f32,
    pub urban_curvature_factor: f32,
    pub country_crossing_cost: Cost,
    pub gate_cost: Cost,
    pub private_access_cost: Cost,
    pub toll_booth_cost: Cost,
    pub ferry_transition_cost: Cost,
    pub bike_share_cost: Cost,
    pub rail_ferry_transition_cost: Cost,
    pub maneuver_penalty: f32,
    pub alley_penalty: f32,
    pub destination_only_penalty: f32,
    pub living_street_penalty: f32,
    pub track_penalty: f32,
    pub service_penalty: f32,
    pub height: f32,
    pub width: f32,
    pub length: f32,
    pub weight: f32,
    pub flow_mask: u8,
    pub restriction_probability: u8,
    pub shortest: bool,
    pub distance_factor: f32,
    pub inv_distance_factor: f32,
    pub ignore_restrictions: bool,
    pub ignore_non_vehicular_restrictions: bool,
    pub ignore_turn_restrictions: bool,
    pub ignore_oneways: bool,
    pub ignore_access: bool,
    pub ignore_closures: bool,
    pub ignore_construction: bool,
    pub top_speed: u32,
    pub fixed_speed: u32,
    pub filter_closures: bool,
    pub penalize_uturns: bool,
    pub exclude_unpaved: bool,
    pub exclude_bridges: bool,
    pub exclude_tunnels: bool,
    pub exclude_tolls: bool,
    pub exclude_highways: bool,
    pub exclude_ferries: bool,
    pub has_excludes: bool,
    pub default_hierarchy_limits: bool,
    pub use_hierarchy_limits: bool,
    pub exclude_cash_only_tolls: bool,
    pub include_hot: bool,
    pub include_hov2: bool,
    pub include_hov3: bool,
    pub is_hgv: bool,
    pub linear_cost_edges: HashMap<GraphId, CustomCost>,
    pub min_linear_cost_factor: f64,
    pub has_allowed_linear_edges: bool,
    /// Timezone-aware evaluation of conditional (timed) restrictions.
    pub conditional_evaluator: Arc<dyn ConditionalEvaluator>,
}

impl std::fmt::Debug for DynamicCostBase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DynamicCostBase")
            .field("travel_mode", &self.travel_mode)
            .field("access_mask", &self.access_mask)
            .field("pass", &self.pass)
            .finish_non_exhaustive()
    }
}

impl DynamicCostBase {
    /// The C++ `DynamicCost` constructor. Fields that the C++ leaves uninitialized until a
    /// model calls `get_base_costs` start at zero.
    #[must_use]
    pub fn new(
        costing: &Costing,
        mode: TravelMode,
        access_mask: u32,
        penalize_uturns: bool,
        conditional_evaluator: Arc<dyn ConditionalEvaluator>,
    ) -> Self {
        let o = costing_options(costing);
        let ignore_closures = oneof!(o, has_ignore_closures, HasIgnoreClosures::IgnoreClosures);
        let filter_closures = !ignore_closures
            && matches!(
                costing.has_filter_closures,
                Some(HasFilterClosures::FilterClosures(true))
            );
        let use_distance = oneof!(o, has_use_distance, HasUseDistance::UseDistance);
        let mut b = Self {
            pass: 0,
            allow_transit_connections: false,
            allow_destination_only: true,
            project_on_bss_connection: false,
            travel_mode: mode,
            access_mask,
            hierarchy_limits: Vec::new(),
            user_exclude_edges: HashMap::new(),
            ferry_factor: 0.0,
            rail_ferry_factor: 0.0,
            track_factor: 0.0,
            living_street_factor: 0.0,
            service_factor: 0.0,
            closure_factor: K_DEFAULT_CLOSURE_FACTOR,
            unlit_factor: 0.0,
            speed_penalty_factor: K_DEFAULT_SPEED_PENALTY_FACTOR,
            curvature_step: 0,
            suburban_curvature_factor: 0.0,
            urban_curvature_factor: 0.0,
            country_crossing_cost: Cost::default(),
            gate_cost: Cost::default(),
            private_access_cost: Cost::default(),
            toll_booth_cost: Cost::default(),
            ferry_transition_cost: Cost::default(),
            bike_share_cost: Cost::default(),
            rail_ferry_transition_cost: Cost::default(),
            maneuver_penalty: 0.0,
            alley_penalty: 0.0,
            destination_only_penalty: 0.0,
            living_street_penalty: 0.0,
            track_penalty: 0.0,
            service_penalty: 0.0,
            height: 0.0,
            width: 0.0,
            length: 0.0,
            weight: 0.0,
            flow_mask: K_DEFAULT_FLOW_MASK,
            restriction_probability: 0,
            shortest: o.shortest,
            distance_factor: use_distance * K_INV_MEDIAN_SPEED,
            inv_distance_factor: 1.0 - use_distance,
            ignore_restrictions: o.ignore_restrictions,
            ignore_non_vehicular_restrictions: o.ignore_non_vehicular_restrictions,
            ignore_turn_restrictions: o.ignore_restrictions || o.ignore_non_vehicular_restrictions,
            ignore_oneways: o.ignore_oneways,
            ignore_access: o.ignore_access,
            ignore_closures,
            ignore_construction: o.ignore_construction,
            top_speed: oneof!(o, has_top_speed, HasTopSpeed::TopSpeed) as u32,
            fixed_speed: o.fixed_speed,
            filter_closures,
            penalize_uturns,
            exclude_unpaved: false,
            exclude_bridges: false,
            exclude_tunnels: false,
            exclude_tolls: false,
            exclude_highways: false,
            exclude_ferries: false,
            has_excludes: false,
            default_hierarchy_limits: true,
            use_hierarchy_limits: true,
            exclude_cash_only_tolls: false,
            include_hot: false,
            include_hov2: false,
            include_hov3: false,
            is_hgv: costing.r#type == proto::costing::Type::Truck as i32,
            linear_cost_edges: HashMap::new(),
            min_linear_cost_factor: 1.0,
            has_allowed_linear_edges: false,
            conditional_evaluator,
        };
        for level in TileHierarchy::levels() {
            match o.hierarchy_limits.get(&u32::from(level.level)) {
                None => b.hierarchy_limits.push(HierarchyLimits {
                    up_transition_count: 0,
                    max_up_transitions: K_UNLIMITED_TRANSITIONS,
                    expand_within_dist: K_MAX_DISTANCE,
                }),
                Some(hl) => {
                    let mut hl = *hl;
                    hl.up_transition_count = 0;
                    b.hierarchy_limits.push(hl);
                }
            }
        }
        b.set_cost_factor_edges(&o);
        b
    }

    /// `SetCostFactorEdges`: user exclusions and linear cost factors from the options.
    pub fn set_cost_factor_edges(&mut self, options: &CostingOptions) {
        self.linear_cost_edges.clear();
        self.min_linear_cost_factor = 1.0;
        self.has_allowed_linear_edges = false;
        for edge in &options.exclude_edges {
            let id = match edge.has_id {
                Some(proto::avoid_edge::HasId::Id(v)) => v,
                None => 0,
            };
            let pct = match edge.has_percent_along {
                Some(proto::avoid_edge::HasPercentAlong::PercentAlong(v)) => v,
                None => 0.0,
            };
            self.user_exclude_edges
                .entry(GraphId::from_value(id))
                .or_insert(pct);
        }
        for e in &options.cost_factor_edges {
            if e.factor == 0.0 {
                self.user_exclude_edges
                    .entry(GraphId::from_value(e.id))
                    .or_insert(e.start as f32);
                continue;
            }
            let cost_edge = self
                .linear_cost_edges
                .entry(GraphId::from_value(e.id))
                .or_default();
            cost_edge.ranges.push(CostEdge {
                start: e.start,
                end: e.end,
                factor: e.factor,
            });
            cost_edge.allow_types |= e.allow_types;
            self.has_allowed_linear_edges |= e.allow_types == K_ALLOW_ALL;
        }
        for cost_factors in self.linear_cost_edges.values_mut() {
            self.min_linear_cost_factor = self
                .min_linear_cost_factor
                .min(cost_factors.sort_and_find_smallest());
        }
    }

    /// `AddUserAvoidEdges` (an existing entry is kept, like `unordered_map::insert`).
    pub fn add_user_avoid_edges(&mut self, exclude_edges: &[AvoidEdge]) {
        for e in exclude_edges {
            self.user_exclude_edges
                .entry(e.id)
                .or_insert(e.percent_along as f32);
        }
    }

    #[must_use]
    pub fn is_user_avoid_edge(&self, edgeid: GraphId) -> bool {
        !self.user_exclude_edges.is_empty() && self.user_exclude_edges.contains_key(&edgeid)
    }

    #[must_use]
    pub fn avoid_as_origin_edge(&self, edgeid: GraphId, percent_along: f32) -> bool {
        self.user_exclude_edges
            .get(&edgeid)
            .is_some_and(|&p| p >= percent_along)
    }

    #[must_use]
    pub fn avoid_as_destination_edge(&self, edgeid: GraphId, percent_along: f32) -> bool {
        self.user_exclude_edges
            .get(&edgeid)
            .is_some_and(|&p| p <= percent_along)
    }

    #[must_use]
    pub fn hierarchy_limits(&self) -> &[HierarchyLimits] {
        &self.hierarchy_limits
    }

    #[must_use]
    pub fn hierarchy_limits_mut(&mut self) -> &mut Vec<HierarchyLimits> {
        &mut self.hierarchy_limits
    }

    pub fn set_hierarchy_limits(&mut self, hierarchy_limits: Vec<HierarchyLimits>) {
        self.hierarchy_limits = hierarchy_limits;
    }

    /// `RelaxHierarchyLimits(using_bidirectional)`.
    pub fn relax_hierarchy_limits(&mut self, using_bidirectional: bool) {
        let relax_factor = if using_bidirectional { 8.0 } else { 16.0 };
        let expansion_within_factor = if using_bidirectional { 2.0 } else { 4.0 };
        for h in &mut self.hierarchy_limits {
            relax_hierarchy_limits(h, relax_factor, expansion_within_factor);
        }
    }

    #[must_use]
    pub fn travel_mode(&self) -> TravelMode {
        self.travel_mode
    }

    pub fn set_travel_mode(&mut self, mode: TravelMode) {
        self.travel_mode = mode;
    }

    #[must_use]
    pub fn is_hgv(&self) -> bool {
        self.is_hgv
    }

    #[must_use]
    pub fn flow_mask(&self) -> u8 {
        self.flow_mask
    }

    #[must_use]
    pub fn has_allowed_linear_edges(&self) -> bool {
        self.has_allowed_linear_edges
    }

    /// `AllowedLinearFeature`.
    #[must_use]
    pub fn allowed_linear_feature(&self, edgeid: GraphId) -> bool {
        self.has_allowed_linear_edges
            && self
                .linear_cost_edges
                .get(&edgeid)
                .is_some_and(|c| c.allow_types == K_ALLOW_ALL)
    }

    /// `MayAccess`.
    #[inline]
    #[must_use]
    pub fn may_access(&self, edge: &DirectedEdge, forward: bool, access_mode: u32) -> bool {
        let access = if forward {
            edge.forwardaccess()
        } else {
            edge.reverseaccess()
        };
        let rev_access = if forward {
            edge.reverseaccess()
        } else {
            edge.forwardaccess()
        };
        (access & access_mode) != 0
            || (self.ignore_oneways && (rev_access & access_mode) != 0)
            || self.has_allowed_linear_edges
    }

    /// `CheckExclusions<FORWARD>`: driving onto an excluded feature from outside it.
    #[inline]
    #[must_use]
    pub fn check_exclusions(&self, forward: bool, edge: &DirectedEdge, pred: &EdgeLabel) -> bool {
        let drive_onto = |condition: bool, pred_condition: bool| {
            forward == condition && pred_condition != condition
        };
        let is_ferry = |u: Use| u == Use::Ferry || u == Use::RailFerry;
        self.has_excludes
            && ((self.exclude_bridges && drive_onto(edge.bridge(), pred.bridge()))
                || (self.exclude_tunnels && drive_onto(edge.tunnel(), pred.tunnel()))
                || (self.exclude_tolls && drive_onto(edge.toll(), pred.toll()))
                || (self.exclude_highways
                    && drive_onto(
                        edge.classification() == RoadClass::Motorway,
                        pred.classification() == RoadClass::Motorway,
                    ))
                || (self.exclude_ferries
                    && drive_onto(is_ferry(edge.use_type()), is_ferry(pred.use_type()))))
    }

    /// `IsConditionalActive`.
    #[must_use]
    pub fn is_conditional_active(
        &self,
        restriction: u64,
        current_time: u64,
        tz_index: u32,
    ) -> bool {
        let td = TimeDomain::from_value(restriction);
        self.conditional_evaluator
            .is_conditional_active(&td.conditional(), current_time, tz_index)
    }

    /// `Restricted`: is the move from `pred` onto `edge` blocked by a complex restriction?
    /// `edge_labels` is the search's label store (indexed by predecessor). `on_reset` receives
    /// the restriction's edges (all but the last) whose status must return to unreached, as
    /// `EdgeStatus::Update(id, kUnreachedOrReset)` does in C++.
    #[allow(clippy::too_many_arguments)]
    pub fn restricted<L: AsRef<EdgeLabel>>(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        edge_labels: &[L],
        tile: &GraphTile,
        edgeid: GraphId,
        forward: bool,
        mut on_reset: Option<&mut dyn FnMut(GraphId)>,
        current_time: u64,
        tz_index: u32,
    ) -> bool {
        if self.ignore_turn_restrictions {
            return false;
        }
        let restricted_here = (forward && (edge.end_restriction() & self.access_mask) != 0)
            || (!forward && (edge.start_restriction() & self.access_mask) != 0);
        if !restricted_here {
            return false;
        }
        let next_predecessor = |label: &EdgeLabel| -> EdgeLabel {
            if label.predecessor() == baldr::K_INVALID_LABEL {
                *label
            } else {
                *edge_labels[label.predecessor() as usize].as_ref()
            }
        };
        let mut reset_edge_status = |ids: &[GraphId]| {
            if let Some(cb) = on_reset.as_mut()
                && let Some((_, rest)) = ids.split_last()
            {
                for &id in rest {
                    cb(id);
                }
            }
        };
        for cr in tile.get_complex_restrictions(forward, edgeid, u64::from(self.access_mask)) {
            let t = cr.restriction_type();
            if (t == RestrictionType::NoProbable || t == RestrictionType::OnlyProbable)
                && (self.restriction_probability == 0
                    || self.restriction_probability > cr.probability())
            {
                continue;
            }
            let mut matched = true;
            let mut next_pred = *pred;
            // the vias plus the from/to edge
            let mut ids =
                [GraphId::INVALID; baldr::complex_restriction::K_MAX_VIAS_PER_RESTRICTION + 1];
            let mut n = 0;
            for via in cr.vias() {
                if via.value != next_pred.edgeid().value {
                    matched = false;
                    break;
                }
                ids[n] = next_pred.edgeid();
                n += 1;
                next_pred = next_predecessor(&next_pred);
            }
            ids[n] = next_pred.edgeid();
            let ids = &ids[..=n];
            let ends_here = (forward && next_pred.edgeid() == cr.from_graphid())
                || (!forward && next_pred.edgeid() == cr.to_graphid());
            if matched && ends_here {
                if current_time != 0 && cr.has_dt() {
                    let cond = baldr::ConditionalTime {
                        dt_type: cr.dt_type(),
                        begin_hrs: cr.begin_hrs(),
                        begin_mins: cr.begin_mins(),
                        end_hrs: cr.end_hrs(),
                        end_mins: cr.end_mins(),
                        dow: cr.dow(),
                        begin_week: cr.begin_week(),
                        begin_month: cr.begin_month(),
                        begin_day_dow: cr.begin_day_dow(),
                        end_week: cr.end_week(),
                        end_month: cr.end_month(),
                        end_day_dow: cr.end_day_dow(),
                    };
                    if self.conditional_evaluator.is_conditional_active(
                        &cond,
                        current_time,
                        tz_index,
                    ) {
                        reset_edge_status(ids);
                        return true;
                    }
                    continue;
                } else if current_time == 0 && cr.has_dt() {
                    return false;
                }
                reset_edge_status(ids);
                return true;
            }
        }
        false
    }

    /// `GetExemptedAccessRestrictions`: the destination-exempt restriction mask of an edge; sets
    /// `edge_destonly` from the edge and from active conditional destination access.
    pub fn get_exempted_access_restrictions(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
        current_time: u64,
        tz_index: u32,
        mut edge_destonly: Option<&mut bool>,
    ) -> u8 {
        let mut mask = 0u8;
        if let Some(d) = edge_destonly.as_deref_mut() {
            *d = if self.is_hgv {
                edge.destonly_hgv()
            } else {
                edge.destonly()
            };
        }
        if self.ignore_restrictions
            || (edge.access_restriction() & u64::from(self.access_mask)) == 0
        {
            return 0;
        }
        for restr in tile.get_access_restrictions(edgeid.id(), self.access_mask) {
            if let Some(d) = edge_destonly.as_deref_mut()
                && restr.access_type() == AccessType::DestinationAllowed
                && current_time != 0
                && self.is_conditional_active(restr.value(), current_time, tz_index)
            {
                *d = true;
            }
            if restr.except_destination() && !self.allow_destination_only {
                mask |= K_ACCESS_RESTRICTION_MASKS[usize::from(restr.access_type().0) & 31];
            }
        }
        mask
    }

    /// `TurnType`: classify an internal-edge turn for u-turn penalties.
    #[must_use]
    pub fn turn_type(
        &self,
        idx: u32,
        node: &NodeInfo,
        edge: &DirectedEdge,
        opp_pred_edge: Option<&DirectedEdge>,
    ) -> InternalTurn {
        if !self.penalize_uturns || !edge.internal() {
            return InternalTurn::NoTurn;
        }
        let turntype = opp_pred_edge.map_or_else(|| edge.turntype(idx), |e| e.turntype(idx));
        if node.drive_on_right() {
            if edge.length() as f32 <= K_SHORT_INTERNAL_LENGTH
                && (turntype == TurnType::SharpLeft || turntype == TurnType::Left)
            {
                return InternalTurn::LeftTurn;
            }
        } else if edge.length() as f32 <= K_SHORT_INTERNAL_LENGTH
            && (turntype == TurnType::SharpRight || turntype == TurnType::Right)
        {
            return InternalTurn::RightTurn;
        }
        InternalTurn::NoTurn
    }

    /// `AddUturnPenalty`.
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    pub fn add_uturn_penalty(
        &self,
        idx: u32,
        node: &NodeInfo,
        edge: &DirectedEdge,
        has_reverse: bool,
        has_left: bool,
        has_right: bool,
        penalize_internal_uturns: bool,
        internal_turn: InternalTurn,
        seconds: &mut f32,
    ) {
        if node.drive_on_right() {
            if has_reverse && !edge.name_consistency_at(idx) {
                *seconds += K_TC_NAME_INCONSISTENT_UTURN;
            } else if has_reverse
                || (penalize_internal_uturns && internal_turn == InternalTurn::LeftTurn && has_left)
            {
                *seconds += K_TC_UNFAVORABLE_UTURN;
            } else if edge.turntype(idx) == TurnType::SharpLeft
                && edge.edge_to_right(idx)
                && !edge.edge_to_left(idx)
                && edge.named()
                && edge.name_consistency_at(idx)
            {
                *seconds *= K_TC_UNFAVORABLE_PENCIL_POINT_UTURN;
            }
        } else if has_reverse && !edge.name_consistency_at(idx) {
            *seconds += K_TC_NAME_INCONSISTENT_UTURN;
        } else if has_reverse
            || (penalize_internal_uturns && internal_turn == InternalTurn::RightTurn && has_right)
        {
            *seconds += K_TC_UNFAVORABLE_UTURN;
        } else if edge.turntype(idx) == TurnType::SharpRight
            && !edge.edge_to_right(idx)
            && edge.edge_to_left(idx)
            && edge.named()
            && edge.name_consistency_at(idx)
        {
            *seconds *= K_TC_UNFAVORABLE_PENCIL_POINT_UTURN;
        }
    }

    /// `PartialEdgeFactor`: cost factor for the `[start, end]` portion of an edge.
    #[must_use]
    #[allow(clippy::float_cmp)]
    pub fn partial_edge_factor(&self, edgeid: GraphId, start: f32, end: f32) -> f64 {
        if self.linear_cost_edges.is_empty() || start == end {
            return 1.0;
        }
        let Some(c) = self.linear_cost_edges.get(&edgeid) else {
            return 1.0;
        };
        let mut partial_factor = 0.0;
        let mut uncovered = 1.0;
        for r in &c.ranges {
            if r.end <= f64::from(start) || r.start >= f64::from(end) {
                continue;
            }
            let fraction = (r.end - f64::from(start).max(r.start)) / f64::from(end - start);
            partial_factor += fraction * r.factor;
            uncovered -= fraction;
        }
        partial_factor + uncovered
    }

    /// `EdgeFactor`: average cost factor of a whole edge.
    #[must_use]
    pub fn edge_factor(&self, edgeid: GraphId) -> f64 {
        if self.linear_cost_edges.is_empty() || !edgeid.is_valid() {
            return 1.0;
        }
        self.linear_cost_edges
            .get(&edgeid)
            .map_or(1.0, |c| c.avg_factor)
    }

    /// `BeeLineTimeEstimate`.
    #[must_use]
    pub fn bee_line_time_estimate(&self, distance_meters: f64, factor: f64) -> u32 {
        if self.fixed_speed == K_DISABLE_FIXED_SPEED {
            ((distance_meters / (f64::from(self.top_speed) * K_KPH_TO_METERS_PER_SEC)) * factor)
                as u32
        } else {
            (distance_meters / (f64::from(self.fixed_speed) * K_KPH_TO_METERS_PER_SEC)
                * factor
                * 0.85) as u32
        }
    }

    /// The base `DynamicCost::Allowed(edge, tile, edgeid, disallow_mask)`, for models that
    /// extend it.
    #[inline]
    #[must_use]
    pub fn allowed_edge_base(&self, edge: &DirectedEdge, disallow_mask: u16) -> bool {
        let access_mask = if self.ignore_access {
            u32::from(K_ALL_ACCESS)
        } else {
            self.access_mask
        };
        let accessible = (edge.forwardaccess() & access_mask) != 0
            || (self.ignore_oneways && (edge.reverseaccess() & access_mask) != 0);
        let assumed_restricted = ((disallow_mask & K_DISALLOW_START_RESTRICTION) != 0
            && edge.start_restriction() != 0)
            || ((disallow_mask & K_DISALLOW_END_RESTRICTION) != 0 && edge.end_restriction() != 0)
            || ((disallow_mask & K_DISALLOW_SIMPLE_RESTRICTION) != 0 && edge.restrictions() != 0)
            || ((disallow_mask & K_DISALLOW_SHORTCUT) != 0 && edge.is_shortcut());
        accessible
            && !assumed_restricted
            && (edge.use_type() != Use::Construction || self.ignore_construction)
    }

    /// The base `IsAccessible`, for models that extend it.
    #[inline]
    #[must_use]
    pub fn is_accessible_base(&self, edge: &DirectedEdge) -> bool {
        (edge.forwardaccess() & self.access_mask) != 0
            || (self.ignore_access && (edge.forwardaccess() & u32::from(K_ALL_ACCESS)) != 0)
            || (self.ignore_oneways && (edge.reverseaccess() & self.access_mask) != 0)
            || (self.ignore_construction && edge.use_type() == Use::Construction)
    }

    /// The base `Allowed(node)`, for models that extend it.
    #[inline]
    #[must_use]
    pub fn allowed_node_base(&self, node: &NodeInfo) -> bool {
        ((u32::from(node.access()) & self.access_mask) != 0 || self.ignore_access)
            && !(self.exclude_cash_only_tolls && node.cash_only_toll())
    }

    /// `EdgeFactor` applied to an `f32` factor the way C++ `factor *= EdgeFactor(id)` does
    /// (in `double`, then narrowed).
    #[inline]
    #[must_use]
    pub fn apply_edge_factor(&self, factor: f32, edgeid: GraphId) -> f32 {
        (f64::from(factor) * self.edge_factor(edgeid)) as f32
    }

    /// `SpeedPenalty`: penalize edges faster than the top speed, using the smoothed (non-live)
    /// speed when the edge speed came from live traffic.
    #[inline]
    #[must_use]
    pub fn speed_penalty(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: u8,
        edge_speed: f32,
    ) -> f32 {
        let mut average_edge_speed = edge_speed;
        // dont use current speed layer for penalties as live speeds might be too low/too high
        if self.top_speed != u32::from(K_MAX_ASSUMED_SPEED)
            && (flow_sources & K_CURRENT_FLOW_MASK) != 0
        {
            let mut tmp = 0u8;
            average_edge_speed = tile.get_speed(
                edge,
                self.flow_mask & !K_CURRENT_FLOW_MASK,
                time_info.second_of_week,
                false,
                Some(&mut tmp),
                0,
            ) as f32;
        }
        if average_edge_speed > self.top_speed as f32 {
            (average_edge_speed - self.top_speed as f32) * self.speed_penalty_factor
        } else {
            0.0
        }
    }

    /// `GraphTile::GetSpeed` with this costing's flow mask and the time info's week second.
    #[inline]
    #[must_use]
    pub fn tile_speed(
        &self,
        tile: &GraphTile,
        edge: &DirectedEdge,
        time_info: &TimeInfo,
        is_truck: bool,
        flow_sources: &mut u8,
    ) -> u32 {
        tile.get_speed(
            edge,
            self.flow_mask,
            time_info.second_of_week,
            is_truck,
            Some(flow_sources),
            time_info.seconds_from_now,
        )
    }

    /// `IsClosed` with this costing's closure settings; `false` when `edge` is not in `tile`.
    #[inline]
    #[must_use]
    pub fn is_closed(&self, edge: &DirectedEdge, tile: &GraphTile) -> bool {
        !self.ignore_closures
            && (self.flow_mask & K_CURRENT_FLOW_MASK) != 0
            && tile.is_closed(edge).unwrap_or(false)
    }

    pub fn set_project_on_bss_connection(&mut self, project_on_bss_connection: bool) {
        self.project_on_bss_connection = project_on_bss_connection;
    }

    #[must_use]
    pub fn default_hierarchy_limits(&self) -> bool {
        self.default_hierarchy_limits
    }

    pub fn set_default_hierarchy_limits(&mut self, default: bool) {
        self.default_hierarchy_limits = default;
    }

    #[must_use]
    pub fn use_hierarchy_limits(&self) -> bool {
        self.use_hierarchy_limits
    }

    /// `base_transition_cost`: node and edge-change costs common to every model.
    #[must_use]
    pub fn base_transition_cost<P: TransitionPredecessor + ?Sized>(
        &self,
        node: &NodeInfo,
        edge: &DirectedEdge,
        pred: &P,
        idx: u32,
        edge_destonly: bool,
        pred_destonly: bool,
    ) -> Cost {
        let nt = node.node_type();
        let mut c = Cost::default();
        c += self.country_crossing_cost * b2f(nt == NodeType::BorderControl);
        c += self.gate_cost * b2f(nt == NodeType::Gate) * b2f(!node.tagged_access());
        c += self.private_access_cost
            * b2f(nt == NodeType::Gate || nt == NodeType::Bollard)
            * b2f(node.private_access());
        c += self.bike_share_cost * b2f(nt == NodeType::BikeShare);
        c += self.toll_booth_cost * b2f(nt == NodeType::TollBooth || (edge.toll() && !pred.toll()));
        c += self.ferry_transition_cost
            * b2f(edge.use_type() == Use::Ferry && pred.use_type() != Use::Ferry);
        c += self.rail_ferry_transition_cost
            * b2f(edge.use_type() == Use::RailFerry && pred.use_type() != Use::RailFerry);
        let is_destonly = edge_destonly
            || if self.is_hgv {
                edge.destonly_hgv()
            } else {
                edge.destonly()
            };
        c.cost +=
            self.destination_only_penalty * b2f(is_destonly && !(pred_destonly || pred.destonly()));
        c.cost += self.alley_penalty
            * b2f(edge.use_type() == Use::Alley && pred.use_type() != Use::Alley);
        c.cost += self.maneuver_penalty * b2f(!edge.link() && !edge.name_consistency_at(idx));
        c.cost += self.living_street_penalty
            * b2f(edge.use_type() == Use::LivingStreet && pred.use_type() != Use::LivingStreet);
        c.cost += self.track_penalty
            * b2f(edge.use_type() == Use::Track && pred.use_type() != Use::Track);
        c.cost += self.service_penalty
            * b2f(edge.use_type() == Use::ServiceRoad && pred.use_type() != Use::ServiceRoad)
            * b2f(!edge.internal());
        c.cost *= b2f(!self.shortest);
        c
    }
}

/// The virtual interface of C++ `DynamicCost`. Required methods are the C++ pure virtuals;
/// provided methods carry the C++ base implementations.
#[allow(clippy::too_many_arguments)]
pub trait DynamicCost: Send + Sync {
    fn base(&self) -> &DynamicCostBase;
    fn base_mut(&mut self) -> &mut DynamicCostBase;

    /// `Allowed(edge, pred, ...)`: may the search continue from `pred` onto `edge` (forward)?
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
    ) -> bool;

    /// `AllowedReverse`: the reverse-search counterpart; `opp_edge` is the opposing edge.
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
    ) -> bool;

    /// `EdgeCost(edge, departure, curr_time)`: cost of a transit edge.
    /// Non-transit models fail like the C++ `std::runtime_error`.
    fn edge_cost_transit(
        &self,
        edge: &DirectedEdge,
        departure: Option<&TransitDeparture>,
        curr_time: u32,
    ) -> crate::error::Result<Cost>;

    /// `EdgeCost(edge, id, tile, time_info, flow_sources)`: cost of traversing an edge at a time;
    /// `flow_sources` receives the speed sources used.
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost;

    /// `AStarCostFactor`.
    fn a_star_cost_factor(&self) -> f32;

    fn allow_multi_pass(&self) -> bool {
        false
    }

    /// `travel_mode()` (non-virtual in C++).
    #[must_use]
    fn travel_mode(&self) -> TravelMode {
        self.base().travel_mode
    }

    #[must_use]
    fn pass(&self) -> u32 {
        self.base().pass
    }

    fn set_pass(&mut self, pass: u32) {
        self.base_mut().pass = pass;
    }

    /// `GetMaxTransferDistanceMM`.
    fn get_max_transfer_distance_mm(&self) -> u32 {
        0
    }

    fn get_mode_factor(&self) -> f32 {
        1.0
    }

    fn access_mode(&self) -> u32 {
        self.base().access_mask
    }

    /// `Allowed(node)`.
    fn allowed_node(&self, node: &NodeInfo) -> bool {
        self.base().allowed_node_base(node)
    }

    /// `Allowed(edge, tile, edgeid, disallow_mask)`: the quick access check used by location
    /// search and path recovery.
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        _tile: &GraphTile,
        _edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        self.base().allowed_edge_base(edge, disallow_mask)
    }

    /// `IsAccessible`.
    fn is_accessible(&self, edge: &DirectedEdge) -> bool {
        self.base().is_accessible_base(edge)
    }

    /// `ModeSpecificAllowed`: model checks of height/weight/... restrictions.
    fn mode_specific_allowed(&self, _restriction: &AccessRestriction) -> bool {
        true
    }

    /// `EdgeCost(edge, edgeid, tile)`: time-independent cost.
    fn edge_cost(&self, edge: &DirectedEdge, edgeid: GraphId, tile: &GraphTile) -> Cost {
        let mut flow_sources = 0u8;
        self.edge_cost_at(edge, edgeid, tile, &TimeInfo::invalid(), &mut flow_sources)
    }

    /// `TransitionCost`: cost of moving from `pred` onto `edge` through `node`.
    fn transition_cost(
        &self,
        _edge: &DirectedEdge,
        _node: &NodeInfo,
        _pred: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        _edge_destonly: bool,
    ) -> Cost {
        Cost::new(0.0, 0.0)
    }

    /// `TransitionCostReverse`. `opp_edge` plays the role of `base_transition_cost`'s `pred`
    /// and `opp_pred_edge` that of its `edge`.
    fn transition_cost_reverse(
        &self,
        _idx: u32,
        _node: &NodeInfo,
        _opp_edge: &DirectedEdge,
        _opp_pred_edge: &DirectedEdge,
        _pred_label: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        _has_measured_speed: bool,
        _internal_turn: InternalTurn,
        _opp_edge_destonly: bool,
    ) -> Cost {
        Cost::new(0.0, 0.0)
    }

    /// `EvaluateRestrictions`: timed, destination and model-specific access restrictions.
    fn evaluate_restrictions(
        &self,
        access_mode: u32,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
        current_time: u64,
        tz_index: u32,
        restriction_idx: &mut u8,
        destonly_access_restr_mask: &mut u8,
        pred_destonly: bool,
        mut edge_destonly: Option<&mut bool>,
    ) -> bool {
        let b = self.base();
        if b.ignore_restrictions || (edge.access_restriction() & u64::from(access_mode)) == 0 {
            return true;
        }
        let mut time_allowed = false;
        let mut time_in_range = false;
        let mut tmp_mask = 0u8;
        for (i, restriction) in tile
            .get_access_restrictions(edgeid.id(), access_mode)
            .enumerate()
        {
            let access_type = restriction.access_type();
            if !b.ignore_non_vehicular_restrictions
                && !time_in_range
                && (access_type == AccessType::TimedAllowed
                    || access_type == AccessType::TimedDenied
                    || access_type == AccessType::DestinationAllowed)
            {
                *restriction_idx = i as u8;
                if current_time != 0 {
                    time_allowed |= access_type == AccessType::TimedAllowed;
                    if b.is_conditional_active(restriction.value(), current_time, tz_index) {
                        if access_type == AccessType::TimedDenied {
                            return false;
                        }
                        if access_type == AccessType::DestinationAllowed {
                            if let Some(d) = edge_destonly.as_deref_mut() {
                                *d = true;
                            }
                            if !b.allow_destination_only && !pred_destonly {
                                return false;
                            }
                        }
                        time_in_range = true;
                    }
                }
            }
            if restriction.except_destination()
                && usize::from(access_type.0) < K_ACCESS_RESTRICTION_MASKS.len()
            {
                let mask = K_ACCESS_RESTRICTION_MASKS[usize::from(access_type.0)];
                tmp_mask |= mask;
                if (*destonly_access_restr_mask & mask) != 0 || b.allow_destination_only {
                    continue;
                }
            }
            if !self.mode_specific_allowed(restriction) {
                return false;
            }
        }
        *destonly_access_restr_mask = tmp_mask;
        !time_allowed || time_in_range
    }

    /// `MeetsAccessRestrictions`.
    fn meets_access_restrictions(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
    ) -> bool {
        let b = self.base();
        if b.ignore_restrictions || (edge.access_restriction() & u64::from(b.access_mask)) == 0 {
            return true;
        }
        tile.get_access_restrictions(edgeid.id(), b.access_mask)
            .filter(|r| !r.except_destination())
            .all(|r| self.mode_specific_allowed(r))
    }

    /// `PartialEdgeCost(edge, edgeid, tile, time_info, flow_sources, start, end)`.
    fn partial_edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
        start: f32,
        end: f32,
    ) -> Cost {
        self.edge_cost_at(edge, GraphId::INVALID, tile, time_info, flow_sources)
            * (end - start).max(f32::EPSILON)
            * self.base().partial_edge_factor(edgeid, start, end) as f32
    }

    /// `PartialEdgeCost(edge, edgeid, tile, start, end)`.
    fn partial_edge_cost(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        start: f32,
        end: f32,
    ) -> Cost {
        self.edge_cost(edge, GraphId::INVALID, tile)
            * (end - start).max(f32::EPSILON)
            * self.base().partial_edge_factor(edgeid, start, end) as f32
    }

    /// `IsClosed`: closed by live traffic (unless closures are ignored or live speeds unused).
    fn is_closed(&self, edge: &DirectedEdge, tile: &GraphTile) -> bool {
        self.base().is_closed(edge, tile)
    }

    fn transfer_cost(&self) -> Cost {
        Cost::new(0.0, 0.0)
    }

    fn default_transfer_cost(&self) -> Cost {
        Cost::new(0.0, 0.0)
    }

    fn unit_size(&self) -> u32 {
        K_DEFAULT_UNIT_SIZE
    }

    fn set_allow_destination_only(&mut self, allow: bool) {
        self.base_mut().allow_destination_only = allow;
    }

    /// `SetAllowTransitConnections`.
    fn set_allow_transit_connections(&mut self, allow: bool) {
        self.base_mut().allow_transit_connections = allow;
    }

    fn travel_type(&self) -> u8 {
        0
    }

    fn wheelchair(&self) -> bool {
        false
    }

    fn bicycle(&self) -> bool {
        false
    }

    /// `AddToExcludeList`.
    fn add_to_exclude_list(&mut self, _tile: &GraphTile) {}

    /// `IsExcluded(tile, edge)`.
    fn is_excluded_edge(&self, _tile: &GraphTile, _edge: &DirectedEdge) -> bool {
        false
    }

    /// `IsExcluded(tile, node)`.
    fn is_excluded_node(&self, _tile: &GraphTile, _node: &NodeInfo) -> bool {
        false
    }

    /// `BSSCost`.
    fn bss_cost(&self) -> Cost {
        K_NO_COST
    }

    fn set_use_tracks(&mut self, use_tracks: f32) {
        let b = self.base_mut();
        b.track_penalty = if use_tracks < 0.5 {
            K_MAX_TRACK_PENALTY * (1.0 - 2.0 * use_tracks)
        } else {
            0.0
        };
        b.track_factor = if use_tracks < 0.5 {
            K_MAX_TRACK_FACTOR - 2.0 * use_tracks * (K_MAX_TRACK_FACTOR - 1.0)
        } else {
            K_MIN_TRACK_FACTOR + 2.0 * (1.0 - use_tracks) * (1.0 - K_MIN_TRACK_FACTOR)
        };
    }

    fn set_use_living_streets(&mut self, use_living_streets: f32) {
        let b = self.base_mut();
        b.living_street_penalty = if use_living_streets < 0.5 {
            K_MAX_LIVING_STREET_PENALTY * (1.0 - 2.0 * use_living_streets)
        } else {
            0.0
        };
        b.living_street_factor = if use_living_streets < 0.5 {
            K_MAX_LIVING_STREET_FACTOR
                - 2.0 * use_living_streets * (K_MAX_LIVING_STREET_FACTOR - 1.0)
        } else {
            K_MIN_LIVING_STREET_FACTOR
                + 2.0 * (1.0 - use_living_streets) * (1.0 - K_MIN_LIVING_STREET_FACTOR)
        };
    }

    fn set_use_lit(&mut self, use_lit: f32) {
        self.base_mut().unlit_factor = if use_lit < 0.5 {
            K_MIN_LIT_FACTOR + 2.0 * use_lit
        } else {
            (K_MIN_LIT_FACTOR - 5.0) + 12.0 * use_lit
        };
    }

    fn set_use_curvature(&mut self, use_curvature: f32) {
        let b = self.base_mut();
        b.curvature_step = (use_curvature * (K_CURVATURE_STEPS - 1) as f32).round() as u32;
        let strength = curvature_strength(b.curvature_step);
        b.suburban_curvature_factor = 1.0 + K_SUBURBAN_CURVATURE_FACTOR * strength;
        b.urban_curvature_factor = K_URBAN_CURVATURE_FACTOR
            * K_CURVATURE_FACTOR[(b.curvature_step as usize).min(K_CURVATURE_STEPS as usize - 1)]
                [0];
    }

    /// `get_base_costs`: model constructors call this after building the base.
    #[allow(clippy::too_many_lines)]
    fn get_base_costs(&mut self, costing: &Costing) {
        let o = costing_options(costing);
        {
            let b = self.base_mut();
            b.alley_penalty = oneof!(o, has_alley_penalty, HasAlleyPenalty::AlleyPenalty);
            b.destination_only_penalty = oneof!(
                o,
                has_destination_only_penalty,
                HasDestinationOnlyPenalty::DestinationOnlyPenalty
            );
            b.maneuver_penalty =
                oneof!(o, has_maneuver_penalty, HasManeuverPenalty::ManeuverPenalty);
            b.restriction_probability = oneof!(
                o,
                has_restriction_probability,
                HasRestrictionProbability::RestrictionProbability
            ) as u8;
            let toll_booth_cost = oneof!(o, has_toll_booth_cost, HasTollBoothCost::TollBoothCost);
            b.toll_booth_cost = Cost::new(
                toll_booth_cost
                    + oneof!(
                        o,
                        has_toll_booth_penalty,
                        HasTollBoothPenalty::TollBoothPenalty
                    ),
                toll_booth_cost,
            );
            let cc = oneof!(
                o,
                has_country_crossing_cost,
                HasCountryCrossingCost::CountryCrossingCost
            );
            b.country_crossing_cost = Cost::new(
                cc + oneof!(
                    o,
                    has_country_crossing_penalty,
                    HasCountryCrossingPenalty::CountryCrossingPenalty
                ),
                cc,
            );
            let gate_cost = oneof!(o, has_gate_cost, HasGateCost::GateCost);
            b.gate_cost = Cost::new(
                gate_cost + oneof!(o, has_gate_penalty, HasGatePenalty::GatePenalty),
                gate_cost,
            );
            b.private_access_cost = Cost::new(
                gate_cost
                    + oneof!(
                        o,
                        has_private_access_penalty,
                        HasPrivateAccessPenalty::PrivateAccessPenalty
                    ),
                gate_cost,
            );
            let bss = oneof!(o, has_bike_share_cost, HasBikeShareCost::BikeShareCost);
            b.bike_share_cost = Cost::new(
                bss + oneof!(
                    o,
                    has_bike_share_penalty,
                    HasBikeSharePenalty::BikeSharePenalty
                ),
                bss,
            );

            let use_ferry = oneof!(o, has_use_ferry, HasUseFerry::UseFerry);
            let ferry_penalty = if use_ferry < 0.5 {
                b.ferry_factor = 10.0 - use_ferry * 18.0;
                (K_MAX_FERRY_PENALTY * (1.0 - use_ferry * 2.0)) as u32 as f32
            } else {
                b.ferry_factor = 1.5 - use_ferry;
                0.0
            };
            let ferry_cost = oneof!(o, has_ferry_cost, HasFerryCost::FerryCost);
            b.ferry_transition_cost = Cost::new(ferry_cost + ferry_penalty, ferry_cost);

            let use_rail_ferry = oneof!(o, has_use_rail_ferry, HasUseRailFerry::UseRailFerry);
            let rail_ferry_penalty = if use_rail_ferry < 0.5 {
                b.rail_ferry_factor = 10.0 - use_rail_ferry * 18.0;
                (K_MAX_FERRY_PENALTY * (1.0 - use_rail_ferry * 2.0)) as u32 as f32
            } else {
                b.rail_ferry_factor = 1.5 - use_rail_ferry;
                0.0
            };
            let rail_ferry_cost = oneof!(o, has_rail_ferry_cost, HasRailFerryCost::RailFerryCost);
            b.rail_ferry_transition_cost =
                Cost::new(rail_ferry_cost + rail_ferry_penalty, rail_ferry_cost);
        }
        self.set_use_tracks(oneof!(o, has_use_tracks, HasUseTracks::UseTracks));
        self.set_use_living_streets(oneof!(
            o,
            has_use_living_streets,
            HasUseLivingStreets::UseLivingStreets
        ));
        self.set_use_lit(o.use_lit);
        self.set_use_curvature(oneof!(o, has_use_curvature, HasUseCurvature::UseCurvature));
        let b = self.base_mut();
        b.service_penalty = oneof!(o, has_service_penalty, HasServicePenalty::ServicePenalty);
        b.service_factor = oneof!(o, has_service_factor, HasServiceFactor::ServiceFactor);
        b.closure_factor = oneof!(o, has_closure_factor, HasClosureFactor::ClosureFactor);
        b.speed_penalty_factor = oneof!(
            o,
            has_speed_penalty_factor,
            HasSpeedPenaltyFactor::SpeedPenaltyFactor
        );
        b.flow_mask = oneof!(o, has_flow_mask, HasFlowMask::FlowMask) as u8;
        b.fixed_speed = o.fixed_speed;
        b.top_speed = if b.fixed_speed == K_DISABLE_FIXED_SPEED {
            oneof!(o, has_top_speed, HasTopSpeed::TopSpeed) as u32
        } else {
            b.fixed_speed
        };
        b.exclude_unpaved = o.exclude_unpaved;
        b.exclude_bridges = o.exclude_bridges;
        b.exclude_tunnels = o.exclude_tunnels;
        b.exclude_tolls = o.exclude_tolls;
        b.exclude_highways = o.exclude_highways;
        b.exclude_ferries = o.exclude_ferries;
        b.has_excludes = b.exclude_bridges
            || b.exclude_tunnels
            || b.exclude_tolls
            || b.exclude_highways
            || b.exclude_ferries;
        b.exclude_cash_only_tolls = o.exclude_cash_only_tolls;
        b.default_hierarchy_limits = o.hierarchy_limits.is_empty();
    }
}

/// `cost_ptr_t`.
pub type CostPtr = Arc<dyn DynamicCost>;

/// `mode_costing_t`: one costing per travel mode.
pub type ModeCosting = [Option<CostPtr>; TravelMode::MaxTravelMode.0 as usize];
