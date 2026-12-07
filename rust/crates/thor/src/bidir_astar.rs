// Bidirectional A* pathfinding algorithm.
//
// Ported from `valhalla/thor/bidirectional_astar.h`.
//
// Finds least-cost paths by expanding search trees from both origin
// and destination simultaneously, connecting them at a candidate
// bridge edge.

use std::vec::Vec;

use baldr::{DoubleBucketQueue, GraphId, GraphReader, GraphTilePtr, TimeInfo};
use midgard::PointLL;
use proto::Options;
use sif::{BDEdgeLabel, CostPtr, ModeCosting, TravelMode};

use crate::astar_heuristic::AStarHeuristic;
use crate::edge_label::{EdgeSet, EdgeStatus};
use crate::path_info::PathInfo;

/// Hierarchy limits for a single direction's search frontier.
#[derive(Clone, Debug, Default)]
pub struct HierarchyLimits {
    /// Maximum hierarchy level allowed in forward search.
    pub max_level: u8,
    /// Minimum road class allowed.
    pub min_road_class: u8,
}

/// Candidate connection — a pair of edges (forward + reverse) where the
/// two search trees meet. Used to evaluate and select the best bridge.
#[derive(Clone, Debug)]
pub struct CandidateConnection {
    /// Forward edge ID.
    pub edgeid: GraphId,
    /// Reverse (opposing) edge ID.
    pub opp_edgeid: GraphId,
    /// Combined cost through this connection.
    pub cost: f32,
}

impl PartialEq for CandidateConnection {
    fn eq(&self, other: &Self) -> bool {
        self.cost == other.cost
    }
}

impl Eq for CandidateConnection {}

impl PartialOrd for CandidateConnection {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cost.total_cmp(&other.cost))
    }
}

impl Ord for CandidateConnection {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.cost.total_cmp(&other.cost)
    }
}

/// Expansion direction — which tree is expanding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ExpansionType {
    Forward = 0,
    Reverse = 1,
    Multimodal = 2,
}

/// Bidirectional A* algorithm for finding least-cost paths.
///
/// This is the primary pathfinding algorithm for non-time-dependent routes.
/// It maintains two search trees (forward from origin, reverse from destination)
/// and connects them when a candidate bridge edge is found.
pub struct BidirectionalAStar {
    /// Access mode bitmask from the costing model.
    access_mode_: u32,
    /// Current travel mode.
    mode_: TravelMode,
    /// Current travel type (vehicle subtype).
    travel_type_: u8,
    /// Costing model for the current travel mode.
    costing_: CostPtr,
    /// Hierarchy limits for forward/reverse search.
    hierarchy_limits_forward_: Vec<HierarchyLimits>,
    hierarchy_limits_reverse_: Vec<HierarchyLimits>,
    /// Whether to ignore hierarchy limits.
    ignore_hierarchy_limits_: bool,
    /// A* heuristic for forward and reverse searches.
    cost_diff_: f32,
    astarheuristic_forward_: AStarHeuristic,
    astarheuristic_reverse_: AStarHeuristic,
    /// Edge labels for forward and reverse search frontiers.
    edgelabels_forward_: Vec<BDEdgeLabel>,
    edgelabels_reverse_: Vec<BDEdgeLabel>,
    /// Adjacency lists (priority queues) for both directions.
    adjacencylist_forward_: DoubleBucketQueue<BDEdgeLabel>,
    adjacencylist_reverse_: DoubleBucketQueue<BDEdgeLabel>,
    /// Edge status tracking for both directions.
    edgestatus_forward_: EdgeStatus,
    edgestatus_reverse_: EdgeStatus,
    /// Best connection cost threshold and iteration limit.
    cost_threshold_: f32,
    iterations_threshold_: u32,
    desired_paths_count_: u32,
    best_connections_: Vec<CandidateConnection>,
    /// Threshold to extend search after first connection found.
    threshold_delta_: f32,
    /// Cost extension for finding alternative routes.
    alternative_cost_extend_: f32,
    /// Maximum additional iterations after first connection.
    alternative_iterations_delta_: u32,
    /// Extended search flag.
    extended_search_: bool,
    /// Pruning disabled at origin/destination.
    pruning_disabled_at_origin_: bool,
    pruning_disabled_at_destination_: bool,
}

impl BidirectionalAStar {
    /// Create a new BidirectionalAStar algorithm.
    pub fn new() -> Self {
        Self {
            access_mode_: 0,
            mode_: TravelMode::Drive,
            travel_type_: 0,
            costing_: Box::new(sif::AutoCost::new()),
            hierarchy_limits_forward_: Vec::new(),
            hierarchy_limits_reverse_: Vec::new(),
            ignore_hierarchy_limits_: false,
            cost_diff_: 0.0,
            astarheuristic_forward_: AStarHeuristic::new(),
            astarheuristic_reverse_: AStarHeuristic::new(),
            edgelabels_forward_: Vec::new(),
            edgelabels_reverse_: Vec::new(),
            adjacencylist_forward_: DoubleBucketQueue::new(0.0, 1.0, 1.0, &mut Vec::new()),
            adjacencylist_reverse_: DoubleBucketQueue::new(0.0, 1.0, 1.0, &mut Vec::new()),
            edgestatus_forward_: EdgeStatus::new(),
            edgestatus_reverse_: EdgeStatus::new(),
            cost_threshold_: f32::MAX,
            iterations_threshold_: 0,
            desired_paths_count_: 1,
            best_connections_: Vec::new(),
            threshold_delta_: 0.0,
            alternative_cost_extend_: 0.0,
            alternative_iterations_delta_: 0,
            extended_search_: false,
            pruning_disabled_at_origin_: false,
            pruning_disabled_at_destination_: false,
        }
    }

    /// Form the best path between origin and destination.
    ///
    /// This is the main entry point for bidirectional A* search.
    /// In the full port, this would parse locations, set up costing,
    /// run the search, and reconstruct the path.
    ///
    /// # Arguments
    /// * `origin` — Origin location from the API request.
    /// * `dest` — Destination location.
    /// * `graphreader` — Graph reader for tile access.
    /// * `mode_costing` — Costing models per travel mode.
    /// * `mode` — Travel mode to use.
    /// * `options` — Route options (alternates, etc.).
    pub fn get_best_path(
        &mut self,
        _origin: &proto::Location,
        _dest: &proto::Location,
        _graphreader: &GraphReader,
        _mode_costing: &ModeCosting,
        _mode: TravelMode,
        _options: &Options,
    ) -> Vec<Vec<PathInfo>> {
        // Stub: would compute the actual path here.
        // The full implementation would:
        // 1. Correlate origin/dest to graph edges via loki
        // 2. Initialize A* heuristics
        // 3. Set origin/destination edges in adjacency lists
        // 4. Expand both search trees until they connect
        // 5. Form and return the path
        Vec::new()
    }

    /// Get the name of this algorithm.
    pub fn name(&self) -> &'static str {
        "bidirectional_a*"
    }

    /// Clear temporary search state.
    pub fn clear(&mut self) {
        self.edgelabels_forward_.clear();
        self.edgelabels_reverse_.clear();
        self.edgestatus_forward_.clear();
        self.edgestatus_reverse_.clear();
        self.best_connections_.clear();
        self.adjacencylist_forward_.clear();
        self.adjacencylist_reverse_.clear();
    }

    /// Initialize A* heuristics and adjacency lists.
    fn init(&mut self, origll: PointLL, destll: PointLL) {
        // Set up heuristics with destination point.
        self.astarheuristic_forward_.init(destll, self.cost_diff_);
        self.astarheuristic_reverse_.init(origll, self.cost_diff_);
        // In production, adjacency lists would be sized based on tile edge counts.
    }

    /// Set origin edges in the forward adjacency list.
    fn set_origin(
        &mut self,
        _graphreader: &GraphReader,
        _origin: &proto::Location,
        _time_info: &TimeInfo,
    ) {
        // Stub: would find edges near the origin and add them to the
        // forward adjacency list with initial costs.
    }

    /// Set destination edges in the reverse adjacency list.
    fn set_destination(
        &mut self,
        _graphreader: &GraphReader,
        _dest: &proto::Location,
        _time_info: &TimeInfo,
    ) {
        // Stub: would find edges near the destination and add them to the
        // reverse adjacency list with initial costs.
    }
}
