//! The `odin::EnhancedTripLeg` accessors the serializers use, over the plain `TripLeg`.

use proto::TripLeg;
use proto::trip_leg::Edge;

use crate::pbx::{Msg, default_instance};

fn edge_at(leg: &TripLeg, index: i64) -> &Edge {
    leg.node[index as usize].edge.get()
}

/// `GetPrevEdge(node_index, delta)`: the edge leaving node `node_index - delta`.
#[must_use]
pub fn prev_edge(leg: &TripLeg, node_index: i64, delta: i64) -> Option<&Edge> {
    let index = node_index - delta;
    (index >= 0 && (index as usize) < leg.node.len()).then(|| edge_at(leg, index))
}

/// `GetNextEdge(node_index, delta)`: the edge leaving node `node_index + delta`, never the
/// last node's.
#[must_use]
pub fn next_edge(leg: &TripLeg, node_index: i64, delta: i64) -> Option<&Edge> {
    let index = node_index + delta;
    (index >= 0 && (index as usize) + 1 < leg.node.len()).then(|| edge_at(leg, index))
}

/// `GetCurrEdge(node_index)`
#[must_use]
pub fn curr_edge(leg: &TripLeg, node_index: i64) -> Option<&Edge> {
    next_edge(leg, node_index, 0)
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
