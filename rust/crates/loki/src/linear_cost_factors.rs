// Linear cost factor edges — resolve user-supplied linear features to graph edges.
//
// Ported from `valhalla/loki/linear_cost_factors.h` + `src/loki/linear_cost_factors.cc`.
//
/// Used for the `cost_factor_lines` request parameter: given a polyline and a
/// cost factor (e.g., 0.5 for a 50% speed discount), find all graph edges
/// along that line and apply the factor.
//
// This module depends on `thor::RouteMatcher::FormPath` which is not yet ported.
use baldr::{GraphId, GraphReader};

/// Add cost factor edges to the request options.
///
/// Walks each cost factor line, finds matching edges in the graph, and adds
/// them to the costing options with the specified factor.
///
/// # Arguments
/// * `mode_costing` — costing model for walking the lines
/// * `mode` — travel mode
/// * `reader` — graph reader
/// * `options` — request options (mutated to add cost factor edges)
/// * `min_allowed_factor` — minimum factor the config admits
/// * `max_allowed_edges` — max edges the config allows
///
/// Currently a stub — the full implementation requires `thor::RouteMatcher`.
pub fn add_cost_factor_edges(
    _mode_costing: &crate::sif::mode_costing_t,
    _mode: crate::sif::TravelMode,
    _reader: &mut GraphReader,
    _options: &mut proto::Options,
    _min_allowed_factor: f64,
    _max_allowed_edges: u64,
) {
    // Stub: in the full implementation, this would:
    // 1. For each cost_factor_line in options:
    //    a. Call RouteMatcher::FormPath to find edges along the line
    //    b. For each edge, create a CostFactorEdge with the factor and start/end percent
    //    c. If the edge is part of a shortcut, recover the base edges too
    //  d. Respect max_allowed_edges and min_allowed_factor limits

    tracing::debug!("add_cost_factor_edges: stubbed — thor not yet ported");
}

/// Shortcut: expand a shortcut edge into its base edge constituents and apply
/// the cost factor to each constituent.
///
/// # Arguments
/// * `reader` — graph reader
/// * `shortcut` — GraphId of the shortcut edge
/// * `options` — costing options to append to
/// * `cost_factor` — the cost factor edge to process
fn add_shortcut(
    _reader: &mut GraphReader,
    _shortcut: GraphId,
    _options: &mut proto::Options,
    _cost_factor: &proto::CostFactorEdge,
) {
    // Stub: in the full implementation, this would:
    // 1. Call reader.GetShortcut(shortcut) to get base edge IDs
    // 2. Walk the base edges until we find the original edge
    // 3. Create CostFactorEdge entries for each base edge with start/end positions
    //    mapped to the shortcut's length
}
