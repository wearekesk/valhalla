//! The `odin::EnhancedTripLeg` accessors the serializers use, with the serializers' index types.

use proto::TripLeg;
use proto::trip_leg::Edge;

use odin::enhanced_trip_path::EnhancedTripLeg;

use crate::pbx::default_instance;

/// `GetPrevEdge(node_index, delta)`: the edge leaving node `node_index - delta`.
#[must_use]
pub fn prev_edge(leg: &TripLeg, node_index: i64, delta: i64) -> Option<&Edge> {
    leg.get_prev_edge_delta(node_index as i32, delta as i32)
}

/// `GetNextEdge(node_index, delta)`: the edge leaving node `node_index + delta`, never the
/// last node's.
#[must_use]
pub fn next_edge(leg: &TripLeg, node_index: i64, delta: i64) -> Option<&Edge> {
    leg.get_next_edge_delta(node_index as i32, delta as i32)
}

/// `GetCurrEdge(node_index)`
#[must_use]
pub fn curr_edge(leg: &TripLeg, node_index: i64) -> Option<&Edge> {
    leg.get_curr_edge(node_index as i32)
}

/// `GetCountryCode(node_index)`
#[must_use]
pub fn country_code(leg: &TripLeg, node_index: usize) -> &str {
    let admin_index = leg.node[node_index].admin_index as usize;
    leg.admin
        .get(admin_index)
        .unwrap_or_else(|| default_instance::<proto::trip_leg::Admin>())
        .country_code
        .as_str()
}
