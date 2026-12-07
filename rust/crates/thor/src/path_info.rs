// Path information passed from path algorithms to maneuver generation.
//
// Ported from `valhalla/thor/pathinfo.h`.
// Simple struct carrying edge traversal metadata along a computed path.

use baldr::GraphId;
use sif::Cost;

/// Travel mode constant — matches sif::TravelMode.
const MAX_TRAVEL_MODE: usize = 4;

/// Simple structure to pass path information from PathAlgorithm to
/// TripLegBuilder / Odin maneuver generation.
#[derive(Debug, Clone)]
pub struct PathInfo {
    /// Travel mode along this edge.
    pub mode: u32,
    /// Elapsed cost at the end of the edge including any turn cost.
    pub elapsed_cost: Cost,
    /// Trip ID (0 if not a transit edge).
    pub trip_id: u32,
    /// Directed edge ID.
    pub edgeid: GraphId,
    /// Distance (in meters) from the route start to this edge.
    pub path_distance: f32,
    /// Record which restriction this edge satisfies (-1 if none).
    pub restriction_index: u8,
    /// Turn cost at the beginning of the edge.
    pub transition_cost: Cost,
    /// Indicates if the start node of the edge is an inner node of a
    /// recovered shortcut (false for first/last shortcut nodes).
    pub start_node_is_recovered: bool,
    /// Whether this edge is a shortcut edge.
    pub is_shortcut: bool,
    /// True when this edge is not connected to the previous edge
    /// (e.g. trace matching discontinuity).
    pub is_disconnected: bool,
}

impl PathInfo {
    /// Create a new PathInfo.
    pub fn new(
        mode: u32,
        elapsed_cost: Cost,
        edgeid: GraphId,
        trip_id: u32,
        path_distance: f32,
        restriction_index: u8,
        transition_cost: Cost,
        start_node_is_recovered: bool,
        is_shortcut: bool,
    ) -> Self {
        Self {
            mode,
            elapsed_cost,
            trip_id,
            edgeid,
            path_distance,
            restriction_index,
            transition_cost,
            start_node_is_recovered,
            is_shortcut,
            is_disconnected: false,
        }
    }
}
