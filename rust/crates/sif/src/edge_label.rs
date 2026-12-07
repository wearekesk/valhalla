//! Port of `valhalla/sif/edgelabel.h`: the per-edge search state of the path algorithms.
//!
//! The fields are packed exactly as the C++ bitfields, including their truncation on store
//! (e.g. the 8-bit simple-restriction mask is kept in 7 bits and the shortcut mask in 1).

use baldr::bitfield;
use baldr::graph_id::K_INVALID_GRAPH_ID;
use baldr::{DirectedEdge, GraphId, K_INVALID_LABEL, RoadClass, Use};

use crate::cost_constants::{Cost, InternalTurn, TravelMode};

pub const K_INITIAL_EDGE_LABEL_COUNT_ASTAR: u32 = 2_000_000;
pub const K_INITIAL_EDGE_LABEL_COUNT_BIDIR_ASTAR: u32 = 1_000_000;
pub const K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS: u32 = 4_000_000;
pub const K_INITIAL_EDGE_LABEL_COUNT_BIDIR_DIJKSTRA: u32 = 2_000_000;

/// Label for one edge reached by a search.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EdgeLabel {
    predecessor: u32,
    w0: u32,
    w1: u64,
    w2: u64,
    w3: u32,
    cost: Cost,
    sortcost: f32,
}

bitfield! { EdgeLabel {
    w0: u32 {
        pub path_distance -> u32, set_path_distance_bits: 25,
        pub restrictions -> u32, set_restrictions: 7,
    }
    w1: u64 {
        edgeid_bits -> u64, set_edgeid_bits: 46,
        pub opp_index -> u32, set_opp_index: 7,
        pub opp_local_idx -> u32, set_opp_local_idx: 7,
        pub mode -> TravelMode, pub set_mode: 4,
    }
    w2: u64 {
        endnode_bits -> u64, set_endnode_bits: 46,
        pub use_type -> Use, set_use: 6,
        pub classification -> RoadClass, set_classification: 3,
        pub shortcut -> bool, set_shortcut: 1,
        pub destonly -> bool, set_dest_only: 1,
        pub origin -> bool, set_origin_bit: 1,
        pub destination -> bool, set_destination_bit: 1,
        pub toll -> bool, set_toll: 1,
        pub not_thru -> bool, pub set_not_thru: 1,
        pub deadend -> bool, pub set_deadend: 1,
        pub on_complex_rest -> bool, set_on_complex_rest: 1,
        pub closure_pruning -> bool, set_closure_pruning: 1,
    }
    w3: u32 {
        pub path_id -> u8, set_path_id: 7,
        pub restriction_idx -> u8, set_restriction_idx: 8,
        pub internal_turn -> InternalTurn, set_internal_turn: 2,
        pub unpaved -> bool, set_unpaved: 1,
        pub has_measured_speed -> bool, set_has_measured_speed: 1,
        pub has_hgv_access -> bool, set_hgv_access: 1,
        pub bridge -> bool, set_bridge: 1,
        pub tunnel -> bool, set_tunnel: 1,
        pub destonly_access_restr_mask -> u8, set_destonly_access_restr_mask: 7,
        spare -> u32, set_spare: 3,
    }
}}

impl Default for EdgeLabel {
    fn default() -> Self {
        let mut l = Self {
            predecessor: K_INVALID_LABEL,
            w0: 0,
            w1: 0,
            w2: 0,
            w3: 0,
            cost: Cost::default(),
            sortcost: 0.0,
        };
        l.set_edgeid_bits(K_INVALID_GRAPH_ID);
        l.set_endnode_bits(K_INVALID_GRAPH_ID);
        l
    }
}

impl baldr::double_bucket_queue::SortCost for EdgeLabel {
    #[inline]
    fn sortcost(&self) -> f32 {
        self.sortcost
    }
}

impl AsRef<EdgeLabel> for EdgeLabel {
    fn as_ref(&self) -> &EdgeLabel {
        self
    }
}

impl EdgeLabel {
    /// The main constructor; `destonly` overrides the edge's own flag when true.
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    #[must_use]
    pub fn new(
        predecessor: u32,
        edgeid: GraphId,
        edge: &DirectedEdge,
        cost: Cost,
        sortcost: f32,
        mode: TravelMode,
        path_distance: u32,
        restriction_idx: u8,
        closure_pruning: bool,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
        path_id: u8,
        destonly: bool,
        hgv_access: bool,
        destonly_access_restr_mask: u8,
    ) -> Self {
        debug_assert!(path_id <= baldr::K_MAX_MULTI_PATH_ID);
        let mut l = Self {
            predecessor,
            w0: 0,
            w1: 0,
            w2: 0,
            w3: 0,
            cost,
            sortcost,
        };
        l.set_path_distance_bits(path_distance);
        l.set_restrictions(edge.restrictions());
        l.set_edgeid_bits(edgeid.value);
        l.set_opp_index(edge.opp_index());
        l.set_opp_local_idx(edge.opp_local_idx());
        l.set_mode(mode);
        l.set_endnode_bits(edge.endnode().value);
        l.set_use(edge.use_type());
        l.set_classification(edge.classification());
        l.set_shortcut(edge.shortcut() & 1 != 0);
        l.set_dest_only(if destonly { destonly } else { edge.destonly() });
        l.set_toll(edge.toll());
        l.set_not_thru(edge.not_thru());
        l.set_deadend(edge.deadend());
        l.set_on_complex_rest(
            edge.part_of_complex_restriction()
                || edge.start_restriction() != 0
                || edge.end_restriction() != 0,
        );
        l.set_closure_pruning(closure_pruning);
        l.set_path_id(path_id);
        l.set_restriction_idx(restriction_idx);
        l.set_internal_turn(internal_turn);
        l.set_unpaved(edge.unpaved());
        l.set_has_measured_speed(has_measured_speed);
        l.set_hgv_access(hgv_access);
        l.set_bridge(edge.bridge());
        l.set_tunnel(edge.tunnel());
        l.set_destonly_access_restr_mask(destonly_access_restr_mask);
        l
    }

    /// Update with a better path to this edge.
    pub fn update(
        &mut self,
        predecessor: u32,
        cost: Cost,
        sortcost: f32,
        path_distance: u32,
        restriction_idx: u8,
    ) {
        self.predecessor = predecessor;
        self.cost = cost;
        self.sortcost = sortcost;
        self.set_path_distance_bits(path_distance);
        self.set_restriction_idx(restriction_idx);
    }

    #[inline]
    #[must_use]
    pub fn predecessor(&self) -> u32 {
        self.predecessor
    }

    #[inline]
    #[must_use]
    pub fn edgeid(&self) -> GraphId {
        GraphId::from_value(self.edgeid_bits())
    }

    #[inline]
    #[must_use]
    pub fn endnode(&self) -> GraphId {
        GraphId::from_value(self.endnode_bits())
    }

    #[inline]
    #[must_use]
    pub fn cost(&self) -> &Cost {
        &self.cost
    }

    #[inline]
    #[must_use]
    pub fn sortcost(&self) -> f32 {
        self.sortcost
    }

    /// `SetSortCost`.
    #[inline]
    pub fn set_sortcost(&mut self, sortcost: f32) {
        self.sortcost = sortcost;
    }

    pub fn set_origin(&mut self) {
        self.set_origin_bit(true);
    }

    pub fn set_destination(&mut self) {
        self.set_destination_bit(true);
    }

    /// `operator<`: by sort cost.
    #[inline]
    #[must_use]
    pub fn sorts_before(&self, other: &Self) -> bool {
        self.sortcost < other.sortcost
    }
}

/// `EdgeLabel` plus the transition cost onto the edge, used when forming paths.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct PathEdgeLabel {
    pub base: EdgeLabel,
    transition_cost: Cost,
}

impl PathEdgeLabel {
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    #[must_use]
    pub fn new(
        predecessor: u32,
        edgeid: GraphId,
        edge: &DirectedEdge,
        cost: Cost,
        sortcost: f32,
        mode: TravelMode,
        path_distance: u32,
        transition_cost: Cost,
        restriction_idx: u8,
        closure_pruning: bool,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
        path_id: u8,
        destonly: bool,
        hgv_access: bool,
    ) -> Self {
        Self {
            base: EdgeLabel::new(
                predecessor,
                edgeid,
                edge,
                cost,
                sortcost,
                mode,
                path_distance,
                restriction_idx,
                closure_pruning,
                has_measured_speed,
                internal_turn,
                path_id,
                destonly,
                hgv_access,
                0,
            ),
            transition_cost,
        }
    }

    #[must_use]
    pub fn transition_cost(&self) -> Cost {
        self.transition_cost
    }
}

/// Bidirectional search label: adds the opposing edge, transition cost and distance to goal.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct BDEdgeLabel {
    pub base: EdgeLabel,
    transition_cost: Cost,
    w: u64,
    distance: f32,
}

bitfield! { BDEdgeLabel {
    w: u64 {
        opp_edgeid_bits -> u64, set_opp_edgeid_bits: 63,
        pub not_thru_pruning -> bool, set_not_thru_pruning: 1,
    }
}}

impl BDEdgeLabel {
    /// Constructor with sort cost and distance (path distance 0).
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    #[must_use]
    pub fn new(
        predecessor: u32,
        edgeid: GraphId,
        oppedgeid: GraphId,
        edge: &DirectedEdge,
        cost: Cost,
        sortcost: f32,
        dist: f32,
        mode: TravelMode,
        transition_cost: Cost,
        not_thru_pruning: bool,
        closure_pruning: bool,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
        restriction_idx: u8,
        path_id: u8,
        destonly: bool,
        hgv_access: bool,
        destonly_access_restr_mask: u8,
    ) -> Self {
        let mut l = Self {
            base: EdgeLabel::new(
                predecessor,
                edgeid,
                edge,
                cost,
                sortcost,
                mode,
                0,
                restriction_idx,
                closure_pruning,
                has_measured_speed,
                internal_turn,
                path_id,
                destonly,
                hgv_access,
                destonly_access_restr_mask,
            ),
            transition_cost,
            w: 0,
            distance: dist,
        };
        l.set_opp_edgeid_bits(oppedgeid.value);
        l.set_not_thru_pruning(not_thru_pruning);
        l
    }

    /// Constructor for Dijkstra-style expansion: sort cost is `cost.cost`, distance 0.
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    #[must_use]
    pub fn with_path_distance(
        predecessor: u32,
        edgeid: GraphId,
        oppedgeid: GraphId,
        edge: &DirectedEdge,
        cost: Cost,
        mode: TravelMode,
        transition_cost: Cost,
        path_distance: u32,
        not_thru_pruning: bool,
        closure_pruning: bool,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
        restriction_idx: u8,
        path_id: u8,
        destonly: bool,
        hgv_access: bool,
        destonly_access_restr_mask: u8,
    ) -> Self {
        let mut l = Self {
            base: EdgeLabel::new(
                predecessor,
                edgeid,
                edge,
                cost,
                cost.cost,
                mode,
                path_distance,
                restriction_idx,
                closure_pruning,
                has_measured_speed,
                internal_turn,
                path_id,
                destonly,
                hgv_access,
                destonly_access_restr_mask,
            ),
            transition_cost,
            w: 0,
            distance: 0.0,
        };
        l.set_opp_edgeid_bits(oppedgeid.value);
        l.set_not_thru_pruning(not_thru_pruning);
        l
    }

    /// Constructor for unidirectional searches: no transition cost, an opposing edge id of 0 and
    /// not-thru pruning from the edge.
    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    #[must_use]
    pub fn without_opposing(
        predecessor: u32,
        edgeid: GraphId,
        edge: &DirectedEdge,
        cost: Cost,
        sortcost: f32,
        dist: f32,
        mode: TravelMode,
        restriction_idx: u8,
        closure_pruning: bool,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
        path_id: u8,
        destonly: bool,
        hgv_access: bool,
        destonly_access_restr_mask: u8,
    ) -> Self {
        let mut l = Self {
            base: EdgeLabel::new(
                predecessor,
                edgeid,
                edge,
                cost,
                sortcost,
                mode,
                0,
                restriction_idx,
                closure_pruning,
                has_measured_speed,
                internal_turn,
                path_id,
                destonly,
                hgv_access,
                destonly_access_restr_mask,
            ),
            transition_cost: Cost::default(),
            w: 0,
            distance: dist,
        };
        l.set_not_thru_pruning(!edge.not_thru());
        l
    }

    pub fn update(
        &mut self,
        predecessor: u32,
        cost: Cost,
        sortcost: f32,
        tc: Cost,
        restriction_idx: u8,
    ) {
        self.base.predecessor = predecessor;
        self.base.cost = cost;
        self.base.sortcost = sortcost;
        self.transition_cost = tc;
        self.base.set_restriction_idx(restriction_idx);
    }

    pub fn update_with_distance(
        &mut self,
        predecessor: u32,
        cost: Cost,
        sortcost: f32,
        tc: Cost,
        path_distance: u32,
        restriction_idx: u8,
    ) {
        self.update(predecessor, cost, sortcost, tc, restriction_idx);
        self.base.set_path_distance_bits(path_distance);
    }

    #[must_use]
    pub fn distance(&self) -> f32 {
        self.distance
    }

    #[must_use]
    pub fn transition_cost(&self) -> Cost {
        self.transition_cost
    }

    #[must_use]
    pub fn opp_edgeid(&self) -> GraphId {
        GraphId::from_value(self.opp_edgeid_bits())
    }

    /// Takes a float like the C++ (truncated toward zero, then to 25 bits).
    pub fn set_path_distance(&mut self, distance: f32) {
        self.base.set_path_distance_bits(distance as u32);
    }
}

/// Multimodal (transit) search label.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct MMEdgeLabel {
    pub base: EdgeLabel,
    transition_cost: Cost,
    prior_stopid: GraphId,
    tripid: u32,
    w: u32,
    walking_distance: u32,
    distance: f32,
}

bitfield! { MMEdgeLabel {
    w: u32 {
        pub blockid -> u32, set_blockid: 21,
        pub transit_operator -> u32, set_transit_operator: 10,
        pub has_transit -> bool, set_has_transit: 1,
    }
}}

impl MMEdgeLabel {
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        predecessor: u32,
        edgeid: GraphId,
        edge: &DirectedEdge,
        cost: Cost,
        sortcost: f32,
        dist: f32,
        mode: TravelMode,
        path_distance: u32,
        walking_distance: u32,
        tripid: u32,
        prior_stopid: GraphId,
        blockid: u32,
        transit_operator: u32,
        has_transit: bool,
        transition_cost: Cost,
        restriction_idx: u8,
        path_id: u8,
        destonly: bool,
    ) -> Self {
        let mut l = Self {
            base: EdgeLabel::new(
                predecessor,
                edgeid,
                edge,
                cost,
                sortcost,
                mode,
                path_distance,
                restriction_idx,
                true,
                false,
                InternalTurn::NoTurn,
                path_id,
                destonly,
                false,
                0,
            ),
            transition_cost,
            prior_stopid,
            tripid,
            w: 0,
            walking_distance,
            distance: dist,
        };
        l.set_blockid(blockid);
        l.set_transit_operator(transit_operator);
        l.set_has_transit(has_transit);
        l
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        predecessor: u32,
        cost: Cost,
        sortcost: f32,
        path_distance: u32,
        walking_distance: u32,
        tripid: u32,
        blockid: u32,
        transition_cost: Cost,
        restriction_idx: u8,
    ) {
        self.base.predecessor = predecessor;
        self.base.cost = cost;
        self.base.sortcost = sortcost;
        self.base.set_path_distance_bits(path_distance);
        self.walking_distance = walking_distance;
        self.tripid = tripid;
        self.set_blockid(blockid);
        self.transition_cost = transition_cost;
        self.base.set_restriction_idx(restriction_idx);
    }

    #[must_use]
    pub fn distance(&self) -> f32 {
        self.distance
    }

    #[must_use]
    pub fn transition_cost(&self) -> Cost {
        self.transition_cost
    }

    #[must_use]
    pub fn prior_stopid(&self) -> GraphId {
        self.prior_stopid
    }

    #[must_use]
    pub fn tripid(&self) -> u32 {
        self.tripid
    }

    #[must_use]
    pub fn walking_distance(&self) -> u32 {
        self.walking_distance
    }
}

macro_rules! derived_label {
    ($($t:ty),*) => {$(
        impl std::ops::Deref for $t {
            type Target = EdgeLabel;
            fn deref(&self) -> &EdgeLabel { &self.base }
        }
        impl std::ops::DerefMut for $t {
            fn deref_mut(&mut self) -> &mut EdgeLabel { &mut self.base }
        }
        impl AsRef<EdgeLabel> for $t {
            fn as_ref(&self) -> &EdgeLabel { &self.base }
        }
        impl baldr::double_bucket_queue::SortCost for $t {
            #[inline]
            fn sortcost(&self) -> f32 { self.base.sortcost }
        }
    )*};
}
derived_label!(PathEdgeLabel, BDEdgeLabel, MMEdgeLabel);
