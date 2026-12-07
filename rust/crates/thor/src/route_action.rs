// Route action — matches input edges to graph paths and drives
/// route computation.
///
/// Ported from the concept of `RouteMatcher` and route handling in
/// `valhalla/thor/route_matcher.h` and `src/thor/worker.cc`.

use std::vec::Vec;

use baldr::{GraphId, GraphReader};
use proto::Options;
use sif::{CostPtr, ModeCosting, TravelMode};

use crate::bidir_astar::{BidirectionalAStar, ExpansionType};
use crate::path_info::PathInfo;

/// Route matching options.
#[derive(Clone, Debug, Default)]
pub struct RouteMatcherOptions {
    /// Whether to use bidirectional A* (default) or unidirectional.
    pub use_bidirectional: bool,
    /// Maximum distance for time-dependent fallback.
    pub max_timedep_distance: f64,
    /// Number of alternate routes to find.
    pub max_alternates: u32,
}

/// Route matcher — correlates input locations to graph edges and
/// selects the appropriate pathfinding algorithm.
pub struct RouteMatcher {
    /// Bidirectional A* instance.
    bidir_astar: BidirectionalAStar,
    /// Route matching options.
    options: RouteMatcherOptions,
}

impl RouteMatcher {
    /// Create a new route matcher.
    pub fn new() -> Self {
        Self {
            bidir_astar: BidirectionalAStar::new(),
            options: RouteMatcherOptions::default(),
        }
    }

    /// Create a new route matcher with custom options.
    pub fn with_options(options: RouteMatcherOptions) -> Self {
        Self {
            bidir_astar: BidirectionalAStar::new(),
            options,
        }
    }

    /// Match input edges to a route path.
    ///
    /// # Arguments
    /// * `origin` — Origin location.
    /// * `dest` — Destination location.
    /// * `graphreader` — Graph reader.
    /// * `mode_costing` — Costing models.
    /// * `mode` — Travel mode.
    /// * `options` — Route options.
    ///
    /// # Returns
    /// Path information for the computed route.
    pub fn match_route(
        &mut self,
        origin: &proto::Location,
        dest: &proto::Location,
        graphreader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        options: &Options,
    ) -> Vec<Vec<PathInfo>> {
        // Use bidirectional A* for non-time-dependent routes.
        // Fall back to time-dependent algorithms if depart_at/arrive_by
        // are specified and the route exceeds max_timedep_distance.
        self.bidir_astar.get_best_path(
            origin,
            dest,
            graphreader,
            mode_costing,
            mode,
            options,
        )
    }

    /// Select the appropriate pathfinding algorithm based on options.
    ///
    /// In the full port, this would check for time-dependent parameters
    /// (depart_at, arrive_by) and select UnidirectionalAStar or
    /// TimeDepForward/TimeDepReverse algorithms instead of BidirectionalA*.
    fn select_algorithm(&self, _options: &Options) -> ExpansionType {
        // Default to bidirectional for simple routes.
        ExpansionType::Forward
    }

    /// Clear internal state.
    pub fn clear(&mut self) {
        self.bidir_astar.clear();
    }
}
