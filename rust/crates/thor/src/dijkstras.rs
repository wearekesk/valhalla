// Dijkstra's algorithm — base class for graph expansion.
//
// Ported from `valhalla/thor/dijkstras.h`.
//
// Provides the core Dijkstra expansion logic used by matrix computation,
// isochrone generation, and other multi-source search operations.
/// Child classes implement `ExpandingNode`, `ShouldExpand`, and
/// `GetExpansionHints` to customize behavior for specific use cases.

use std::vec::Vec;

use baldr::{DoubleBucketQueue, GraphId, GraphReader, TimeInfo, SysInfoCache};
use proto::Options;
use sif::{BDEdgeLabel, CostPtr, MMEdgeLabel, ModeCosting, TravelMode};

use crate::edge_label::{EdgeSet, EdgeStatus};
use crate::bidir_astar::ExpansionType;

/// Dijkstra's algorithm base class for graph traversal.
///
/// This is the foundation for matrix computation, isochrones, and
/// other operations that require expanding from multiple source nodes.
/// The abstract methods must be implemented by child classes to
/// define expansion behavior.
pub struct Dijkstras {
    /// Current travel mode.
    mode_: TravelMode,
    /// Access mode bitmask.
    access_mode_: u32,
    /// For multimodal search.
    date_set_: bool,
    date_before_tile_: bool,
    date_: u32,
    dow_: u32,
    day_: u32,
    max_transfer_distance_: u32,
    max_walking_dist_: u32,
    origin_date_time_: String,
    operators_: std::collections::HashMap<String, u32>,
    processed_tiles_: std::collections::HashSet<u64>,
    /// Current costing model.
    costing_: CostPtr,
    /// Edge labels for search frontier.
    bdedgelabels_: Vec<BDEdgeLabel>,
    mmedgelabels_: Vec<MMEdgeLabel>,
    max_reserved_labels_count_: u32,
    clear_reserved_memory_: bool,
    /// Adjacency list (priority queue).
    adjacencylist_: DoubleBucketQueue<BDEdgeLabel>,
    mmadjacencylist_: DoubleBucketQueue<MMEdgeLabel>,
    /// Edge status tracking.
    edgestatus_: EdgeStatus,
    /// Timezone cache.
    tz_cache_: SysInfoCache,
    /// Expand from each location as independent path.
    multipath_: bool,
}

impl Dijkstras {
    /// Create a new Dijkstra expansion engine.
    pub fn new() -> Self {
        Self {
            mode_: TravelMode::Drive,
            access_mode_: 0,
            date_set_: false,
            date_before_tile_: false,
            date_: 0,
            dow_: 0,
            day_: 0,
            max_transfer_distance_: 0,
            max_walking_dist_: 0,
            origin_date_time_: String::new(),
            operators_: std::collections::HashMap::new(),
            processed_tiles_: std::collections::HashSet::new(),
            costing_: Box::new(sif::AutoCost::new()),
            bdedgelabels_: Vec::new(),
            mmedgelabels_: Vec::new(),
            max_reserved_labels_count_: 256,
            clear_reserved_memory_: true,
            adjacencylist_: DoubleBucketQueue::new(0.0, 1.0, 1.0, &mut Vec::new()),
            mmadjacencylist_: DoubleBucketQueue::new(0.0, 1.0, 1.0, &mut Vec::new()),
            edgestatus_: EdgeStatus::new(),
            tz_cache_: SysInfoCache::new(),
            multipath_: false,
        }
    }

    /// Expand from the given locations using the specified expansion type.
    ///
    /// # Arguments
    /// * `expansion_type` — Forward, reverse, or multimodal expansion.
    /// * `locations` — Locations to expand from.
    /// * `graphreader` — Graph reader.
    /// * `mode_costing` — Costing models.
    /// * `mode` — Travel mode.
    pub fn expand(
        &mut self,
        _expansion_type: ExpansionType,
        _locations: &[proto::Location],
        _graphreader: &GraphReader,
        _mode_costing: &ModeCosting,
        _mode: TravelMode,
    ) {
        // Stub: would initialize adjacency lists and edge labels,
        // then run the expansion loop.
        // The full implementation:
        // 1. Set origin/destination locations in adjacency lists
        // 2. While adjacency list is not empty:
        //    a. Pop lowest-cost edge
        //    b. Expand to neighboring edges
        //    c. Check stopping criteria
    }

    /// Clear all search state.
    pub fn clear(&mut self) {
        self.bdedgelabels_.clear();
        self.mmedgelabels_.clear();
        self.edgestatus_.clear();
        self.adjacencylist_.clear();
        self.mmadjacencylist_.clear();
        self.processed_tiles_.clear();
        self.tz_cache_.clear();
    }

    /// Get the current travel mode.
    pub fn mode(&self) -> TravelMode {
        self.mode_
    }

    /// Set the current travel mode.
    pub fn set_mode(&mut self, mode: TravelMode) {
        self.mode_ = mode;
    }

    /// Get the access mode bitmask.
    pub fn access_mode(&self) -> u32 {
        self.access_mode_
    }

    /// Set the access mode bitmask.
    pub fn set_access_mode(&mut self, mode: u32) {
        self.access_mode_ = mode;
    }

    /// Check if multipath mode is enabled.
    pub fn multipath(&self) -> bool {
        self.multipath_
    }

    /// Set multipath mode.
    pub fn set_multipath(&mut self, enabled: bool) {
        self.multipath_ = enabled;
    }
}
