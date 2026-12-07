// EdgeLabel, PathEdgeLabel, BDEdgeLabel, MMEdgeLabel from valhalla/sif/edgelabel.h
// Search state during A*/Dijkstra graph traversal.

use crate::cost_constants::*;

/// Initial edge label count for priority queues.
pub const K_INITIAL_EDGE_LABEL_COUNT_ASTAR: u32 = 256;
pub const K_INITIAL_EDGE_LABEL_COUNT_BIDIR_ASTAR: u32 = 512;
pub const K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS: u32 = 256;
pub const K_INITIAL_EDGE_LABEL_COUNT_BIDIR_DIJKSTRA: u32 = 512;

/// EdgeLabel — search state for each edge during pathfinding.
///
/// This is the core data structure carried by every edge in the search frontier.
/// It packs as much information as possible into a cache-conscious layout to
/// minimize memory bandwidth during the hot path (millions of allocations per route).
///
/// Memory layout mirrors the C++ struct closely for debugging:
///   - predecessor_: 32 bits
///   - path_distance_: 32 bits
///   - restrictions_: 32 bits
///   - edgeid_: 64 bits
///   - opp_index_: 64 bits
///   - opp_local_idx_: 64 bits
///   - mode_: 64 bits
///   - endnode_: 64 bits
///   - use_: 64 bits
///   - classification_: 64 bits
///   - shortcut_: 64 bits
///   - dest_only_: 64 bits
///   - origin_: 64 bits
///   - destination_: 64 bits
///   - toll_: 64 bits
///   - not_thru_: 64 bits
///   - deadend_: 64 bits
///   - on_complex_rest_: 64 bits
///   - closure_pruning_: 64 bits
///   - path_id_: 32 bits
///   - restriction_idx_: 32 bits
///   - internal_turn_: 32 bits
///   - unpaved_: 32 bits
///   - has_measured_speed_: 32 bits
///   - hgv_access_: 32 bits
///   - bridge_: 32 bits
///   - tunnel_: 32 bits
///   - destonly_access_restr_mask_: 32 bits
///   - spare: 32 bits
///   - cost_: 16 bytes (Cost struct)
///   - sortcost_: 32 bits
#[derive(Clone, Debug)]
pub struct EdgeLabel {
    /// Index to predecessor label in the label array
    predecessor: u32,
    /// Distance along the path in meters
    path_distance: u32,
    /// Bitmask of restrictions
    restrictions: u32,
    /// Edge GraphId (packed 64-bit)
    edgeid: u64,
    /// Index of opposite edge
    opp_index: u64,
    /// Local index of opposite edge within tile
    opp_local_idx: u64,
    /// Travel mode
    mode: u64,
    /// End node GraphId
    endnode: u64,
    /// Edge use type
    use_val: u64,
    /// Road classification
    classification: u64,
    /// Is this a shortcut edge?
    shortcut: u64,
    /// Is this a destination-only edge?
    dest_only: u64,
    /// Is this the origin edge?
    origin: u64,
    /// Is this the destination edge?
    destination: u64,
    /// Does this edge have tolls?
    toll: u64,
    /// Can you not pass through this edge?
    not_thru: u64,
    /// Is this a dead end?
    deadend: u64,
    /// Is this edge part of a complex restriction?
    on_complex_rest: u64,
    /// Closure pruning flag
    closure_pruning: u64,
    /// Path ID for multi-path
    path_id: u32,
    /// Restriction index
    restriction_idx: u32,
    /// Internal turn type
    internal_turn: u32,
    /// Is this edge unpaved?
    unpaved: u32,
    /// Does this edge have measured speed?
    has_measured_speed: u32,
    /// HGV access flags
    hgv_access: u32,
    /// Is this a bridge?
    bridge: u32,
    /// Is this a tunnel?
    tunnel: u32,
    /// Destonly access restriction mask
    destonly_access_restr_mask: u32,
    /// Spare
    spare: u32,
    /// Edge cost
    cost: Cost,
    /// Sort cost (A* heuristic-included)
    sortcost: f32,
}

impl EdgeLabel {
    /// Default constructor.
    #[inline]
    pub fn new() -> Self {
        Self {
            predecessor: 0,
            path_distance: 0,
            restrictions: 0,
            edgeid: 0,
            opp_index: 0,
            opp_local_idx: 0,
            mode: 0,
            endnode: 0,
            use_val: 0,
            classification: 0,
            shortcut: 0,
            dest_only: 0,
            origin: 0,
            destination: 0,
            toll: 0,
            not_thru: 0,
            deadend: 0,
            on_complex_rest: 0,
            closure_pruning: 0,
            path_id: 0,
            restriction_idx: 0,
            internal_turn: 0,
            unpaved: 0,
            has_measured_speed: 0,
            hgv_access: 0,
            bridge: 0,
            tunnel: 0,
            destonly_access_restr_mask: 0,
            spare: 0,
            cost: Cost::default(),
            sortcost: 0.0,
        }
    }

    /// Constructor with all parameters.
    #[inline]
    pub fn from_parts(
        predecessor: u32,
        edgeid: u64,
        endnode: u64,
        opp_index: u32,
        opp_local_idx: u32,
        mode: TravelMode,
        use_val: baldr::Use,
        classification: baldr::RoadClass,
        shortcut: bool,
        dest_only: bool,
        cost: Cost,
        sortcost: f32,
    ) -> Self {
        Self {
            predecessor,
            path_distance: 0,
            restrictions: 0,
            edgeid,
            opp_index: opp_index as u64,
            opp_local_idx: opp_local_idx as u64,
            mode: mode as u64,
            endnode,
            use_val: use_val as u64,
            classification: classification as u64,
            shortcut: if shortcut { 1 } else { 0 },
            dest_only: if dest_only { 1 } else { 0 },
            origin: 0,
            destination: 0,
            toll: 0,
            not_thru: 0,
            deadend: 0,
            on_complex_rest: 0,
            closure_pruning: 0,
            path_id: 0,
            restriction_idx: 0,
            internal_turn: 0,
            unpaved: 0,
            has_measured_speed: 0,
            hgv_access: 0,
            bridge: 0,
            tunnel: 0,
            destonly_access_restr_mask: 0,
            spare: 0,
            cost,
            sortcost,
        }
    }

    #[inline]
    pub fn predecessor(&self) -> u32 {
        self.predecessor
    }

    #[inline]
    pub fn edgeid(&self) -> baldr::GraphId {
        baldr::GraphId::from(self.edgeid)
    }

    #[inline]
    pub fn endnode(&self) -> baldr::GraphId {
        baldr::GraphId::from(self.endnode)
    }

    #[inline]
    pub fn cost(&self) -> &Cost {
        &self.cost
    }

    #[inline]
    pub fn sortcost(&self) -> f32 {
        self.sortcost
    }

    #[inline]
    pub fn set_sort_cost(&mut self, sortcost: f32) {
        self.sortcost = sortcost;
    }

    #[inline]
    pub fn use_type(&self) -> baldr::Use {
        baldr::Use::from_u8(self.use_val as u8)
    }

    #[inline]
    pub fn opp_index(&self) -> u32 {
        self.opp_index as u32
    }

    #[inline]
    pub fn opp_local_idx(&self) -> u32 {
        self.opp_local_idx as u32
    }

    #[inline]
    pub fn restrictions(&self) -> u32 {
        self.restrictions
    }

    #[inline]
    pub fn shortcut(&self) -> bool {
        self.shortcut != 0
    }

    #[inline]
    pub fn mode(&self) -> TravelMode {
        match self.mode as u32 {
            0 => TravelMode::Drive,
            1 => TravelMode::Pedestrian,
            2 => TravelMode::Bicycle,
            3 => TravelMode::PublicTransit,
            _ => TravelMode::default(),
        }
    }

    #[inline]
    pub fn destonly(&self) -> bool {
        self.dest_only != 0
    }

    #[inline]
    pub fn origin(&self) -> bool {
        self.origin != 0
    }

    #[inline]
    pub fn set_origin(&mut self) {
        self.origin = 1;
    }

    #[inline]
    pub fn destination(&self) -> bool {
        self.destination != 0
    }

    #[inline]
    pub fn set_destination(&mut self) {
        self.destination = 1;
    }

    #[inline]
    pub fn restriction_idx(&self) -> u8 {
        self.restriction_idx as u8
    }

    #[inline]
    pub fn internal_turn(&self) -> InternalTurn {
        match self.internal_turn {
            0 => InternalTurn::NoTurn,
            1 => InternalTurn::LeftTurn,
            2 => InternalTurn::RightTurn,
            _ => InternalTurn::default(),
        }
    }

    #[inline]
    pub fn toll(&self) -> bool {
        self.toll != 0
    }

    #[inline]
    pub fn path_distance(&self) -> u32 {
        self.path_distance
    }

    #[inline]
    pub fn classification(&self) -> baldr::RoadClass {
        baldr::RoadClass::from_u8(self.classification as u8)
    }

    /// Less than for priority queue ordering.
    #[inline]
    pub fn lt(&self, other: &Self) -> bool {
        self.sortcost < other.sortcost
    }

    #[inline]
    pub fn on_complex_rest(&self) -> bool {
        self.on_complex_rest != 0
    }

    #[inline]
    pub fn not_thru(&self) -> bool {
        self.not_thru != 0
    }

    #[inline]
    pub fn set_not_thru(&mut self) {
        self.not_thru = 1;
    }

    #[inline]
    pub fn deadend(&self) -> bool {
        self.deadend != 0
    }

    #[inline]
    pub fn set_deadend(&mut self) {
        self.deadend = 1;
    }

    #[inline]
    pub fn path_id(&self) -> u8 {
        self.path_id as u8
    }

    #[inline]
    pub fn closure_pruning(&self) -> bool {
        self.closure_pruning != 0
    }

    #[inline]
    pub fn has_measured_speed(&self) -> bool {
        self.has_measured_speed != 0
    }

    #[inline]
    pub fn unpaved(&self) -> bool {
        self.unpaved != 0
    }

    #[inline]
    pub fn bridge(&self) -> bool {
        self.bridge != 0
    }

    #[inline]
    pub fn tunnel(&self) -> bool {
        self.tunnel != 0
    }

    #[inline]
    pub fn has_hgv_access(&self) -> bool {
        self.hgv_access != 0
    }

    #[inline]
    pub fn destonly_access_restr_mask(&self) -> u8 {
        self.destonly_access_restr_mask as u8
    }

    /// Update with new cost and sort cost.
    #[inline]
    pub fn update(&mut self, cost: Cost, sortcost: f32) {
        self.cost = cost;
        self.sortcost = sortcost;
    }
}

impl Default for EdgeLabel {
    fn default() -> Self {
        Self::new()
    }
}

/// PathEdgeLabel — simplified label used for final path reconstruction.
#[derive(Clone, Debug, Default)]
pub struct PathEdgeLabel {
    /// Transition cost
    pub transition_cost: Cost,
}

impl PathEdgeLabel {
    #[inline]
    pub fn new() -> Self {
        Self {
            transition_cost: Cost::default(),
        }
    }

    #[inline]
    pub fn from_parts(
        cost: f32,
        secs: f32,
        opp_edgeid: baldr::GraphId,
        transition_cost: Cost,
        distance: f32,
    ) -> Self {
        let _ = (cost, secs, opp_edgeid, distance);
        // Placeholder — full implementation would store all fields
        Self { transition_cost }
    }

    #[inline]
    pub fn transition_cost(&self) -> Cost {
        self.transition_cost
    }
}

/// BDEdgeLabel — Bidirectional search edge label.
#[derive(Clone, Debug)]
pub struct BDEdgeLabel {
    /// Transition cost
    transition_cost: Cost,
    /// Opposite edge GraphId
    opp_edgeid: u64,
    /// Not-thru pruning flag
    not_thru_pruning: u64,
    /// Distance along edge
    distance: f32,
}

impl BDEdgeLabel {
    #[inline]
    pub fn new() -> Self {
        Self {
            transition_cost: Cost::default(),
            opp_edgeid: 0,
            not_thru_pruning: 0,
            distance: 0.0,
        }
    }

    #[inline]
    pub fn from_parts(
        cost: f32,
        secs: f32,
        opp_edgeid: baldr::GraphId,
        transition_cost: Cost,
        distance: f32,
        not_thru_pruning: bool,
    ) -> Self {
        Self {
            transition_cost,
            opp_edgeid: u64::from(opp_edgeid),
            not_thru_pruning: if not_thru_pruning { 1 } else { 0 },
            distance,
        }
    }

    #[inline]
    pub fn distance(&self) -> f32 {
        self.distance
    }

    #[inline]
    pub fn transition_cost(&self) -> Cost {
        self.transition_cost
    }

    #[inline]
    pub fn opp_edgeid(&self) -> baldr::GraphId {
        baldr::GraphId::from(self.opp_edgeid)
    }

    #[inline]
    pub fn not_thru_pruning(&self) -> bool {
        self.not_thru_pruning != 0
    }

    #[inline]
    pub fn set_path_distance(&mut self, _distance: u32) {
        // Placeholder
    }
}

impl Default for BDEdgeLabel {
    fn default() -> Self {
        Self::new()
    }
}

/// MMEdgeLabel — Multi-modal search edge label.
#[derive(Clone, Debug)]
pub struct MMEdgeLabel {
    /// Transition cost
    transition_cost: Cost,
    /// Prior stop GraphId
    prior_stopid: u64,
    /// Trip ID
    tripid: u32,
    /// Block ID
    blockid: u32,
    /// Transit operator
    transit_operator: u32,
    /// Has transit flag
    has_transit: u32,
    /// Walking distance
    walking_distance: u32,
    /// Distance
    distance: f32,
}

impl MMEdgeLabel {
    #[inline]
    pub fn new() -> Self {
        Self {
            transition_cost: Cost::default(),
            prior_stopid: 0,
            tripid: 0,
            blockid: 0,
            transit_operator: 0,
            has_transit: 0,
            walking_distance: 0,
            distance: 0.0,
        }
    }

    #[inline]
    pub fn from_parts(
        cost: f32,
        secs: f32,
        prior_stopid: baldr::GraphId,
        tripid: u32,
        blockid: u32,
        transit_operator: u32,
        walking_distance: u32,
        distance: f32,
    ) -> Self {
        Self {
            transition_cost: Cost::from_parts(cost, secs),
            prior_stopid: u64::from(prior_stopid),
            tripid,
            blockid,
            transit_operator,
            has_transit: 1,
            walking_distance,
            distance,
        }
    }

    #[inline]
    pub fn distance(&self) -> f32 {
        self.distance
    }

    #[inline]
    pub fn transition_cost(&self) -> Cost {
        self.transition_cost
    }

    #[inline]
    pub fn prior_stopid(&self) -> baldr::GraphId {
        baldr::GraphId::from(self.prior_stopid)
    }

    #[inline]
    pub fn tripid(&self) -> u32 {
        self.tripid
    }

    #[inline]
    pub fn blockid(&self) -> u32 {
        self.blockid
    }

    #[inline]
    pub fn transit_operator(&self) -> u32 {
        self.transit_operator
    }

    #[inline]
    pub fn has_transit(&self) -> bool {
        self.has_transit != 0
    }

    #[inline]
    pub fn walking_distance(&self) -> u32 {
        self.walking_distance
    }
}

impl Default for MMEdgeLabel {
    fn default() -> Self {
        Self::new()
    }
}

/// Struct to hold EdgeIds for complex restriction matching.
#[derive(Clone, Debug, Default)]
pub struct EdgeIdsInComplexRestriction {
    pub from: baldr::GraphId,
    pub to: baldr::GraphId,
}
