// DynamicCost from valhalla/sif/dynamiccost.h
// Core costing interface — Allowed(), EdgeCost(), TransitionCost() called
// millions of times per route. This is the hottest path in Valhalla.

use crate::cost_constants::*;
use crate::edge_label::EdgeLabel;

/// Cost edge for custom costing ranges.
#[derive(Clone, Debug, Default)]
pub struct CostEdge {
    pub start: f64,
    pub end: f64,
    pub factor: f64,
}

/// Custom cost with range-based factors.
#[derive(Clone, Debug, Default)]
pub struct CustomCost {
    pub ranges: Vec<CostEdge>,
    pub avg_factor: f64,
    pub allow_types: u32,
}

impl CustomCost {
    /// Sort ranges and find smallest factor.
    pub fn sort_and_find_smallest(&mut self) -> f64 {
        self.ranges.sort_by(|a, b| {
            a.start
                .partial_cmp(&b.start)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        self.ranges
            .iter()
            .map(|r| r.factor)
            .fold(f64::MAX, f64::min)
    }
}

/// Ranged default for configurable cost values.
#[derive(Clone, Copy, Debug)]
pub struct RangedDefault<T> {
    pub min: T,
    pub def: T,
    pub max: T,
}

impl<T: Ord + Copy> RangedDefault<T> {
    /// Apply the value, clamping to [min, max], using def as default.
    pub fn clamp(&self, value: T) -> T {
        if value < self.min {
            self.min
        } else if value > self.max {
            self.max
        } else {
            value
        }
    }

    /// Get the value, using def if none provided.
    pub fn value(&self, override_val: Option<T>) -> T {
        match override_val {
            Some(v) => self.clamp(v),
            None => self.def,
        }
    }
}

impl Default for RangedDefault<f32> {
    fn default() -> Self {
        Self {
            min: 0.0,
            def: 1.0,
            max: 100.0,
        }
    }
}

/// Type alias for the costing type mapping.
/// Note: We can't use vec![] in const context, so use &'static [CostingType] slices.
pub const K_COSTING_TYPE_MAPPING: &[(CostingType, &'static [CostingType])] = &[
    (
        CostingType::Multimodal,
        &[CostingType::Pedestrian, CostingType::Auto],
    ),
    (
        CostingType::Bikeshare,
        &[CostingType::Bicycle, CostingType::Pedestrian],
    ),
    (
        CostingType::AutoPedestrian,
        &[CostingType::Auto, CostingType::Pedestrian],
    ),
];

/// No-cost sentinel value.
pub const K_NO_COST: Cost = Cost::new();

/// Default unit size for pathfinding.
pub const K_DEFAULT_UNIT_SIZE: u32 = 32;

// --- DynamicCost: Core Costing Engine ---

/// DynamicCost — the main costing class that evaluates edges during search.
///
/// This class is instantiated once per routing request and holds all
/// costing-specific state: penalties, factors, vehicle dimensions,
/// hierarchy limits, etc.
///
/// The three hot methods are:
/// - `allowed()` — can we traverse this edge?
/// - `edge_cost()` — what's the cost of traversing it?
/// - `transition_cost()` — what's the turn penalty?
#[derive(Debug)]
pub struct DynamicCost {
    /// Current pass count (for multi-pass routing)
    pass: u32,
    /// Allow multi-pass routing
    allow_multi_pass: bool,
    /// Allow transit connections
    allow_transit_connections: bool,
    /// Allow destination-only edges
    allow_destination_only: bool,
    /// Project on BSS connection edge
    project_on_bss_connection: bool,
    /// Travel mode
    travel_mode: TravelMode,
    /// Travel type (vehicle/pedestrian/bicycle specific)
    travel_type: u8,
    /// Access mask for this costing type
    pub(crate) access_mask: u32,
    /// Vehicle dimensions (for HGV)
    pub(crate) height: f32,
    pub(crate) width: f32,
    pub(crate) length: f32,
    pub(crate) weight: f32,
    /// Is this an HGV?
    pub(crate) is_hgv: bool,
    /// Is this a wheelchair?
    wheelchair: bool,
    /// Is this a bicycle?
    pub(crate) bicycle: bool,
    /// Hierarchy limits
    hierarchy_limits: Vec<HierarchyLimits>,
    /// Default hierarchy limits
    default_hierarchy_limits: bool,
    /// Use hierarchy limits
    use_hierarchy_limits: bool,
    /// Cost factors
    ferry_factor: f32,
    rail_ferry_factor: f32,
    track_factor: f32,
    living_street_factor: f32,
    service_factor: f32,
    closure_factor: f32,
    unlit_factor: f32,
    speed_penalty_factor: f32,
    /// Base costs
    country_crossing_cost: Cost,
    gate_cost: Cost,
    private_access_cost: Cost,
    toll_booth_cost: Cost,
    ferry_transition_cost: Cost,
    bike_share_cost: Cost,
    rail_ferry_transition_cost: Cost,
    /// Penalties
    maneuver_penalty: f32,
    alley_penalty: f32,
    destination_only_penalty: f32,
    living_street_penalty: f32,
    track_penalty: f32,
    service_penalty: f32,
    /// Current cost state during edge evaluation
    flow_mask: u8,
    restriction_probability: u8,
    /// Routing flags
    shortest: bool,
    distance_factor: f32,
    inv_distance_factor: f32,
    ignore_restrictions: bool,
    ignore_non_vehicular_restrictions: bool,
    ignore_turn_restrictions: bool,
    ignore_oneways: bool,
    ignore_access: bool,
    ignore_closures: bool,
    ignore_construction: bool,
    /// Speed settings
    top_speed: u32,
    fixed_speed: u32,
    /// Exclude flags
    filter_closures: bool,
    penalize_uturns: bool,
    exclude_unpaved: bool,
    exclude_bridges: bool,
    exclude_tunnels: bool,
    exclude_tolls: bool,
    exclude_highways: bool,
    exclude_ferries: bool,
    has_excludes: bool,
    exclude_cash_only_tolls: bool,
    include_hot: bool,
    include_hov2: bool,
    include_hov3: bool,
    /// User avoid edges
    user_exclude_edges: std::collections::HashMap<baldr::GraphId, f32>,
    /// Linear cost edges
    linear_cost_edges: std::collections::HashMap<baldr::GraphId, CustomCost>,
    min_linear_cost_factor: f64,
    has_allowed_linear_edges: bool,
    /// Track if edge is closed
    is_closed: bool,
}

impl DynamicCost {
    /// Create a new DynamicCost with default values.
    pub fn new() -> Self {
        Self {
            pass: 0,
            allow_multi_pass: false,
            allow_transit_connections: false,
            allow_destination_only: false,
            project_on_bss_connection: false,
            travel_mode: TravelMode::Drive,
            travel_type: 0,
            access_mask: baldr::constants::K_ALL_ACCESS as u32,
            height: 0.0,
            width: 0.0,
            length: 0.0,
            weight: 0.0,
            is_hgv: false,
            wheelchair: false,
            bicycle: false,
            hierarchy_limits: Vec::new(),
            default_hierarchy_limits: true,
            use_hierarchy_limits: true,
            ferry_factor: 1.0,
            rail_ferry_factor: 1.0,
            track_factor: 1.0,
            living_street_factor: 1.0,
            service_factor: 1.0,
            closure_factor: 1.0,
            unlit_factor: 1.0,
            speed_penalty_factor: 1.0,
            country_crossing_cost: Cost::new(),
            gate_cost: Cost::new(),
            private_access_cost: Cost::new(),
            toll_booth_cost: Cost::new(),
            ferry_transition_cost: Cost::new(),
            bike_share_cost: Cost::new(),
            rail_ferry_transition_cost: Cost::new(),
            maneuver_penalty: 5.0,
            alley_penalty: 30.0,
            destination_only_penalty: 20.0,
            living_street_penalty: 10.0,
            track_penalty: 15.0,
            service_penalty: 10.0,
            flow_mask: 0,
            restriction_probability: 0,
            shortest: false,
            distance_factor: 1.0,
            inv_distance_factor: 1.0,
            ignore_restrictions: false,
            ignore_non_vehicular_restrictions: false,
            ignore_turn_restrictions: false,
            ignore_oneways: false,
            ignore_access: false,
            ignore_closures: false,
            ignore_construction: false,
            top_speed: 0,
            fixed_speed: 0,
            filter_closures: false,
            penalize_uturns: true,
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
            user_exclude_edges: std::collections::HashMap::new(),
            linear_cost_edges: std::collections::HashMap::new(),
            min_linear_cost_factor: f64::MAX,
            has_allowed_linear_edges: false,
            is_closed: false,
        }
    }

    // --- Core Hot Path Methods ---

    /// Check if an edge is accessible in the forward direction.
    /// This is called for every edge during search — keep it fast.
    #[inline]
    pub fn allowed(&self, edge: &EdgeLabel) -> bool {
        // Check if edge is closed
        if self.is_closed {
            return false;
        }

        // Check access mask — does this vehicle type have access?
        if !self.ignore_access {
            // In the full implementation, this would check the edge's access
            // bits against the costing's access_mask
        }

        // Check destination-only edges
        if !self.allow_destination_only && edge.destonly() {
            return false;
        }

        // Check hierarchy limits
        if self.use_hierarchy_limits && !self.default_hierarchy_limits {
            // Would check hierarchy_limits_ against edge's hierarchy level
        }

        // Check exclusions
        if self.should_exclude_edge(edge) {
            return false;
        }

        // Check user-avoid edges
        if self.is_user_avoid_edge(edge) {
            return false;
        }

        true
    }

    /// Check if an edge is accessible in the reverse direction.
    #[inline]
    pub fn allowed_reverse(&self, edge: &EdgeLabel) -> bool {
        self.allowed(edge)
    }

    /// Compute the cost of traversing an edge.
    /// This is the primary costing function — called millions of times.
    pub fn edge_cost(&self, edge: &EdgeLabel) -> Cost {
        let base_cost = self.compute_base_edge_cost(edge);
        let turn_cost = self.compute_turn_cost(edge);
        let speed_penalty = self.speed_penalty(edge);

        Cost::from_parts(base_cost + turn_cost + speed_penalty, edge.cost().secs)
    }

    /// Compute the transition cost (turn penalty) from predecessor to current edge.
    pub fn transition_cost(&self, predecessor: &EdgeLabel, current: &EdgeLabel) -> Cost {
        if self.ignore_restrictions {
            return Cost::default();
        }

        // Check for U-turn
        if self.penalize_uturns {
            if self.is_uturn(predecessor, current) {
                return Cost::from_parts(K_TC_UNFAVORABLE_UTURN, 0.0);
            }
        }

        // Check name consistency
        let name_inconsistent = self.is_name_inconsistent(predecessor, current);
        if name_inconsistent {
            return Cost::from_parts(K_TC_NAME_INCONSISTENT_UTURN, 0.0);
        }

        Cost::default()
    }

    /// Compute reverse transition cost.
    pub fn transition_cost_reverse(&self, predecessor: &EdgeLabel, current: &EdgeLabel) -> Cost {
        self.transition_cost(predecessor, current)
    }

    /// Check if a turn is restricted.
    pub fn restricted(&self, _current: &EdgeLabel) -> bool {
        if self.ignore_turn_restrictions {
            return false;
        }
        // Would check turn restrictions from the graph
        false
    }

    /// Evaluate time-dependent restrictions.
    pub fn evaluate_restrictions(&self, _edge: &EdgeLabel) -> bool {
        // Would check conditional access restrictions with time domains
        true
    }

    // --- Internal Methods ---

    /// Compute the base edge cost.
    fn compute_base_edge_cost(&self, edge: &EdgeLabel) -> f32 {
        let cost = edge.cost().cost;

        // Apply distance factor
        let mut base_cost = cost * self.distance_factor;

        // Apply speed penalty factor
        base_cost *= self.speed_penalty_factor;

        // Apply linear cost factors if present
        if self.has_allowed_linear_edges {
            if let Some(custom) = self.linear_cost_edges.get(&edge.edgeid()) {
                base_cost *= custom.avg_factor as f32;
            }
        }

        // Apply closure factor
        if edge.closure_pruning() {
            base_cost *= self.closure_factor;
        }

        base_cost
    }

    /// Compute the turn penalty cost.
    fn compute_turn_cost(&self, _edge: &EdgeLabel) -> f32 {
        // In the full implementation, this would compute:
        // - Turn type (left, right, sharp, U-turn)
        // - Name consistency penalty
        // - Destination-only penalty
        // - Ferry transition penalty
        0.0
    }

    /// Compute speed penalty based on edge speed vs vehicle top speed.
    fn speed_penalty(&self, edge: &EdgeLabel) -> f32 {
        if self.top_speed == 0 {
            return 0.0;
        }

        let edge_speed = edge.cost().secs.max(0.001); // Avoid division by zero
        let edge_distance = edge.cost().cost.max(1.0); // Distance in meters
        let speed_kph = (edge_distance / edge_speed) * 3.6;

        if speed_kph > self.top_speed as f32 {
            // Penalty for exceeding top speed
            let ratio = speed_kph / self.top_speed as f32;
            return (ratio - 1.0) * 10.0;
        }

        0.0
    }

    /// Check if the edge should be excluded based on flags.
    fn should_exclude_edge(&self, edge: &EdgeLabel) -> bool {
        if self.exclude_unpaved && edge.unpaved() {
            return true;
        }
        if self.exclude_bridges && edge.bridge() {
            return true;
        }
        if self.exclude_tunnels && edge.tunnel() {
            return true;
        }
        if self.exclude_ferries && edge.use_type() == baldr::Use::Ferry {
            return true;
        }
        false
    }

    /// Check if this edge is in the user-avoid list.
    fn is_user_avoid_edge(&self, edge: &EdgeLabel) -> bool {
        self.user_exclude_edges.contains_key(&edge.edgeid())
    }

    /// Check if the turn from predecessor to current is a U-turn.
    fn is_uturn(&self, _predecessor: &EdgeLabel, _current: &EdgeLabel) -> bool {
        // In the full implementation, this would check:
        // - Same edge?
        // - Opposite direction?
        // - Intersection type?
        false
    }

    /// Check if names are inconsistent between predecessor and current edges.
    fn is_name_inconsistent(&self, _predecessor: &EdgeLabel, _current: &EdgeLabel) -> bool {
        // In the full implementation, this would compare street names
        false
    }

    // --- Getters/Setters ---

    #[inline]
    pub fn pass(&self) -> u32 {
        self.pass
    }

    #[inline]
    pub fn set_pass(&mut self, pass: u32) {
        self.pass = pass;
    }

    #[inline]
    pub fn travel_mode(&self) -> TravelMode {
        self.travel_mode
    }

    #[inline]
    pub fn set_travel_mode(&mut self, mode: TravelMode) {
        self.travel_mode = mode;
    }

    #[inline]
    pub fn travel_type(&self) -> u8 {
        self.travel_type
    }

    #[inline]
    pub fn is_hgv(&self) -> bool {
        self.is_hgv
    }

    #[inline]
    pub fn wheelchair(&self) -> bool {
        self.wheelchair
    }

    #[inline]
    pub fn bicycle(&self) -> bool {
        self.bicycle
    }

    #[inline]
    pub fn hierarchy_limits(&self) -> &Vec<HierarchyLimits> {
        &self.hierarchy_limits
    }

    #[inline]
    pub fn set_allow_destination_only(&mut self) {
        self.allow_destination_only = true;
    }

    #[inline]
    pub fn set_allow_transit_connections(&mut self) {
        self.allow_transit_connections = true;
    }

    #[inline]
    pub fn set_project_on_bss_connection(&mut self, project: bool) {
        self.project_on_bss_connection = project;
    }

    #[inline]
    pub fn maneuver_penalty(&self) -> f32 {
        self.maneuver_penalty
    }

    #[inline]
    pub fn alley_penalty(&self) -> f32 {
        self.alley_penalty
    }

    #[inline]
    pub fn destination_only_penalty(&self) -> f32 {
        self.destination_only_penalty
    }

    #[inline]
    pub fn unit_size(&self) -> u32 {
        K_DEFAULT_UNIT_SIZE
    }

    #[inline]
    pub fn max_penalty(&self) -> f32 {
        K_MAX_PENALTY
    }

    #[inline]
    pub fn a_star_cost_factor(&self) -> f32 {
        // A* heuristic weighting factor
        1.0
    }
}

impl Default for DynamicCost {
    fn default() -> Self {
        Self::new()
    }
}

// --- Implement CostModel trait for DynamicCost ---

impl crate::cost_constants::CostModel for DynamicCost {
    #[inline]
    fn allowed(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        self.allowed(edge)
    }

    #[inline]
    fn allowed_reverse(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        self.allowed_reverse(edge)
    }

    #[inline]
    fn edge_cost(&self, edge: &crate::edge_label::EdgeLabel) -> Cost {
        self.edge_cost(edge)
    }

    #[inline]
    fn transition_cost(
        &self,
        predecessor: &crate::edge_label::EdgeLabel,
        current: &crate::edge_label::EdgeLabel,
    ) -> Cost {
        self.transition_cost(predecessor, current)
    }

    #[inline]
    fn transition_cost_reverse(
        &self,
        predecessor: &crate::edge_label::EdgeLabel,
        current: &crate::edge_label::EdgeLabel,
    ) -> Cost {
        self.transition_cost_reverse(predecessor, current)
    }

    #[inline]
    fn restricted(&self, current: &crate::edge_label::EdgeLabel) -> bool {
        self.restricted(current)
    }

    #[inline]
    fn evaluate_restrictions(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        self.evaluate_restrictions(edge)
    }

    #[inline]
    fn travel_mode(&self) -> TravelMode {
        self.travel_mode()
    }

    #[inline]
    fn maneuver_penalty(&self) -> f32 {
        self.maneuver_penalty()
    }

    #[inline]
    fn alley_penalty(&self) -> f32 {
        self.alley_penalty()
    }

    #[inline]
    fn destination_only_penalty(&self) -> f32 {
        self.destination_only_penalty()
    }

    #[inline]
    fn set_project_on_bss_connection(&mut self, project: bool) {
        self.set_project_on_bss_connection(project)
    }

    #[inline]
    fn travel_type(&self) -> u8 {
        self.travel_type()
    }

    #[inline]
    fn is_hgv(&self) -> bool {
        self.is_hgv()
    }

    #[inline]
    fn wheelchair(&self) -> bool {
        self.wheelchair()
    }

    #[inline]
    fn bicycle(&self) -> bool {
        self.bicycle()
    }

    #[inline]
    fn access_mask(&self) -> u32 {
        self.access_mask
    }

    #[inline]
    fn height(&self) -> f32 {
        self.height
    }

    #[inline]
    fn width(&self) -> f32 {
        self.width
    }

    #[inline]
    fn length(&self) -> f32 {
        self.length
    }

    #[inline]
    fn weight(&self) -> f32 {
        self.weight
    }

    #[inline]
    fn distance_factor(&self) -> f32 {
        self.distance_factor
    }
}

/// Hierarchy limits for a specific hierarchy level.
#[derive(Clone, Debug)]
pub struct HierarchyLimits {
    /// Minimum edge length to allow at this level
    pub min_edge_length: f32,
    /// Maximum edge length to allow at this level
    pub max_edge_length: f32,
    /// Minimum number of edges at this level
    pub min_edges: u32,
    /// Maximum number of edges at this level
    pub max_edges: u32,
}

impl HierarchyLimits {
    pub fn new() -> Self {
        Self {
            min_edge_length: 0.0,
            max_edge_length: f32::MAX,
            min_edges: 0,
            max_edges: u32::MAX,
        }
    }
}

impl Default for HierarchyLimits {
    fn default() -> Self {
        Self::new()
    }
}

/// Parse base costing options from a JSON value.
/// This is the Rust equivalent of ParseBaseCostOptions in C++.
pub fn parse_base_cost_options(_costing: &mut DynamicCost, _options: Option<&serde_json::Value>) {
    // In the full implementation, this would parse:
    // - ferry_cost, use_ferry
    // - rail_ferry_cost, use_rail_ferry
    // - service_penalty, service_factor
    // - use_tracks, use_living_streets, use_lit
    // - closure_factor, speed_penalty_factor
    // - exclude_unpaved, exclude_bridges, exclude_tunnels, etc.
    // - height, width, length, weight
    let _ = _options;
}

/// Parse costing-specific options.
pub fn parse_costing(
    _costing: &mut DynamicCost,
    _options: Option<&serde_json::Value>,
    _cost_type: CostingType,
) {
    // In the full implementation, this would parse model-specific options:
    // - auto: height, width, length, weight, hgv, etc.
    // - bicycle: bicycle_type, etc.
    // - pedestrian: pedestrian_type, etc.
    // - truck: height, width, length, weight, hazmat, etc.
    let (_costing, _options, _cost_type) = (_costing, _options, _cost_type);
}
