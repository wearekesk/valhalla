//! Port of `valhalla/thor/map_matcher.h` and `src/thor/map_matcher.cc`: forms paths (legs)
//! from the edge segments of a meili match.
//!
//! The meili crate is ported separately, so this module mirrors the parts of its types that
//! `FormPath` reads: [`MatchResult`] and [`EdgeSegment`] carry the C++ fields with the C++
//! types, and the `meili::MapMatcher*` argument is replaced by the graph reader it hands out
//! (`matcher->graphreader()` is all `FormPath` uses of it).

use baldr::datetime::{TzSysInfoCache, get_tz_db, seconds_to_date};
use baldr::{
    GraphId, GraphTilePtr, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL, K_INVALID_RESTRICTION, NodeInfo,
    TimeInfo,
};
use errors::ValhallaError;
use graph_reader::GraphReader;
use midgard::PointLL;
use proto::Options;
use sif::{Cost, EdgeLabel, InternalTurn, ModeCosting, TravelMode};

use crate::pathalgorithm::PathInfo;
use crate::route_matcher::make_time_info_with_default;

/// `meili::MatchResult` (the fields `FormPath` uses plus the plain data ones; `stateid` is left
/// to meili).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchResult {
    /// Coordinate of the match point
    pub lnglat: PointLL,
    /// Distance from measurement to the match point
    pub distance_from: f64,
    /// Which edge this match point stays
    pub edgeid: GraphId,
    /// Percentage distance along the edge
    pub distance_along: f64,
    /// Optional epoch time for this match point copied from original measurement
    pub epoch_time: f64,
    /// Whether this match result is a break point (the start or end of a leg)
    pub is_break_point: bool,
    /// Whether this match result begins a discontinuity
    pub begins_discontinuity: bool,
    /// Whether this match result ends a discontinuity
    pub ends_discontinuity: bool,
    /// Index of the edge segment this match is on
    pub edge_index: usize,
}

/// `meili::kInvalidEdgeIndex`
pub const K_INVALID_EDGE_INDEX: usize = usize::MAX;

impl Default for MatchResult {
    fn default() -> Self {
        Self {
            lnglat: PointLL::default(),
            distance_from: 0.0,
            edgeid: GraphId::INVALID,
            distance_along: 0.0,
            epoch_time: 0.0,
            is_break_point: false,
            begins_discontinuity: false,
            ends_discontinuity: false,
            edge_index: K_INVALID_EDGE_INDEX,
        }
    }
}

/// `meili::EdgeSegment`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EdgeSegment {
    pub edgeid: GraphId,
    pub source: f64,
    pub target: f64,
    pub first_match_idx: i32,
    pub last_match_idx: i32,
    pub restriction_idx: u8,
    pub discontinuity: bool,
}

impl EdgeSegment {
    /// The C++ constructor with its default arguments (`source` 0, `target` 1, no matches).
    #[must_use]
    pub fn new(edgeid: GraphId) -> Self {
        Self {
            edgeid,
            source: 0.0,
            target: 1.0,
            first_match_idx: -1,
            last_match_idx: -1,
            restriction_idx: K_INVALID_RESTRICTION,
            discontinuity: false,
        }
    }
}

/// One formed path: its edges and, per edge, the index of its segment in the `edge_segments`
/// passed to [`MapMatcher::form_path`] (C++ keeps segment pointers).
pub type MatchedPath = (Vec<PathInfo>, Vec<usize>);

#[derive(Debug, Clone, Copy)]
struct Interpolation {
    /// edge id
    edge: GraphId,
    /// distance along the path
    total_distance: f64,
    /// ratio of the distance along the edge
    #[allow(dead_code)]
    edge_distance: f64,
    /// index into the original measurements
    original_index: usize,
    /// seconds from epoch
    epoch_time: f64,
}

fn runtime_error(message: &str) -> ValhallaError {
    ValhallaError::new(499, message)
}

fn location_time(location: &proto::Location) -> f64 {
    match location.has_time {
        Some(proto::location::HasTime::Time(t)) => t,
        None => 0.0,
    }
}

/// `init_time_info`: from the first shape point's epoch timestamp or local date time, in the
/// timezone of the end node of the first segment edge that has one.
fn init_time_info(
    edge_segments: &[EdgeSegment],
    reader: &GraphReader,
    options: &mut Options,
) -> TimeInfo {
    let mut tile: Option<GraphTilePtr> = None;
    for s in edge_segments {
        if !s.edgeid.is_valid() || !reader.get_graph_tile_reuse(s.edgeid, &mut tile) {
            continue;
        }
        let Some(directededge) = tile
            .as_ref()
            .and_then(|t| t.directed_edges().get(s.edgeid.id() as usize).copied())
        else {
            continue;
        };
        if reader.get_graph_tile_reuse(directededge.endnode(), &mut tile) {
            let Some(nodeinfo) = tile
                .as_ref()
                .and_then(|t| t.node_by_id(directededge.endnode()).ok().copied())
            else {
                continue;
            };
            let Some(tz) = get_tz_db().from_index(nodeinfo.timezone() as usize) else {
                continue;
            };
            let Some(shape0) = options.shape.first_mut() else {
                return TimeInfo::invalid();
            };
            let time = location_time(shape0);
            if shape0.date_time.is_empty() && time != -1.0 {
                shape0.date_time = seconds_to_date(time as u64, Some(tz), false);
            }
            return make_time_info_with_default(reader, shape0, nodeinfo.timezone() as i32);
        }
    }
    TimeInfo::invalid()
}

fn edge_length(reader: &GraphReader, edgeid: GraphId) -> Result<f32, ValhallaError> {
    reader
        .get_graph_tile(edgeid)
        .and_then(|t| t.directed_edges().get(edgeid.id() as usize).map(|e| e.length() as f32))
        .ok_or_else(|| runtime_error("Edge tile is null"))
}

/// `interpolate_matches`: per run of connected edges, the distance along the run and the time
/// of every match point and edge boundary.
fn interpolate_matches(
    matches: &[MatchResult],
    edges: &[EdgeSegment],
    reader: &GraphReader,
) -> Result<Vec<Vec<Interpolation>>, ValhallaError> {
    let mut interpolations: Vec<Vec<Interpolation>> = Vec::with_capacity(edges.len());
    let mut idx = 0usize;
    let mut begin_edge = 0usize;
    let mut end_edge = 1usize;
    while begin_edge < edges.len() {
        // find the end of this block
        while end_edge < edges.len() {
            if !reader.are_edges_connected_forward(
                edges[end_edge - 1].edgeid,
                edges[end_edge].edgeid,
                &mut None,
            ) {
                break;
            }
            end_edge += 1;
        }

        // the distance each point is along the entire trace
        let mut interpolated: Vec<Interpolation> = Vec::with_capacity(matches.len());
        let mut last_idx = idx;
        for segment in begin_edge..end_edge {
            let seg = &edges[segment];
            let edge_length = edge_length(reader, seg.edgeid)?;
            let total_length: f32 = if segment == begin_edge {
                (-edges[0].source * f64::from(edge_length)) as f32
            } else {
                interpolated[interpolated.len() - 1].total_distance as f32
            };
            // the begin node of the edge
            interpolated.push(Interpolation {
                edge: seg.edgeid,
                total_distance: f64::from(total_length),
                edge_distance: 0.0,
                original_index: last_idx,
                epoch_time: -1.0,
            });

            // the match points on this edge
            while idx < matches.len() {
                // skip unroutable ones, we dont know what edge they were on
                if !matches[idx].edgeid.is_valid() {
                    idx += 1;
                    continue;
                } else if matches[idx].edgeid != seg.edgeid {
                    break;
                }
                interpolated.push(Interpolation {
                    edge: seg.edgeid,
                    total_distance: matches[idx].distance_along * f64::from(edge_length)
                        + f64::from(total_length),
                    edge_distance: matches[idx].distance_along,
                    original_index: idx,
                    epoch_time: matches[idx].epoch_time,
                });
                last_idx = idx;
                idx += 1;
            }
            // the end node of the edge
            interpolated.push(Interpolation {
                edge: seg.edgeid,
                total_distance: f64::from(edge_length + total_length),
                edge_distance: 1.0,
                original_index: last_idx,
                epoch_time: -1.0,
            });
        }

        // backfill the time of the points that dont have one
        let len = interpolated.len();
        let mut backfill = 0usize;
        while backfill != len {
            if interpolated[backfill].epoch_time != -1.0 {
                backfill += 1;
                continue;
            }
            // the range that has values (or the ends of the range)
            let left = backfill.saturating_sub(1);
            let mut right = backfill + 1;
            while right != len && interpolated[right].epoch_time == -1.0 {
                right += 1;
            }
            while backfill != right {
                if left != 0 && right != len {
                    // both indices are valid: interpolate
                    let time_diff = interpolated[right].epoch_time - interpolated[left].epoch_time;
                    let distance_diff = (interpolated[right].total_distance
                        - interpolated[left].total_distance)
                        as f32;
                    let distance_ratio: f32 = if distance_diff > 0.0 {
                        ((interpolated[backfill].total_distance - interpolated[left].total_distance)
                            / f64::from(distance_diff)) as f32
                    } else {
                        0.0
                    };
                    interpolated[backfill].epoch_time =
                        interpolated[left].epoch_time + f64::from(distance_ratio) * time_diff;
                } else if left != 0
                    && interpolated[backfill].total_distance == interpolated[left].total_distance
                {
                    // carry the left one forward
                    interpolated[backfill].epoch_time = interpolated[left].epoch_time;
                    interpolated[backfill].original_index = interpolated[left].original_index;
                } else if right != len
                    && interpolated[backfill].total_distance == interpolated[right].total_distance
                {
                    // carry the right one back
                    interpolated[backfill].epoch_time = interpolated[right].epoch_time;
                    interpolated[backfill].original_index = interpolated[right].original_index;
                }
                backfill += 1;
            }
        }

        interpolations.push(interpolated);
        begin_edge = end_edge;
        end_edge += 1;
    }
    Ok(interpolations)
}

/// `thor::MapMatcher`.
#[derive(Debug, Clone, Copy, Default)]
pub struct MapMatcher;

impl MapMatcher {
    /// `FormPath`: the legs of a match. A new leg starts at the first segment, after a
    /// discontinuity and at a break point. `reader` is `matcher->graphreader()`.
    ///
    /// # Errors
    /// Missing tiles (C++ dereferences null) and a mode without costing.
    pub fn form_path(
        reader: &GraphReader,
        results: &[MatchResult],
        edge_segments: &[EdgeSegment],
        mode_costing: &ModeCosting,
        mode: TravelMode,
        options: &mut Options,
    ) -> Result<Vec<MatchedPath>, ValhallaError> {
        // the epoch timestamp of the trace point or a local date time
        let mut tz_cache = TzSysInfoCache::default();
        let time_info = init_time_info(edge_segments, reader, options);

        // Interpolate match results if using timestamps for elapsed time
        let mut interpolations: Vec<Vec<Interpolation>> = Vec::new();
        let mut last_interp_index = 0usize;
        let mut use_timestamps = options.use_timestamps;
        if use_timestamps {
            interpolations = interpolate_matches(results, edge_segments, reader)?;
            // a discontinuity: fall back to using costing
            if interpolations.len() == 1 {
                last_interp_index = interpolations[0][interpolations[0].len() - 1].original_index;
            } else {
                use_timestamps = false;
            }
        }

        let costing = mode_costing
            .get(mode.0 as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| runtime_error("No costing for the travel mode"))?;

        let mut elapsed = Cost::default();
        let mut accumulated_elapsed = Cost::default();
        let mut paths: Vec<MatchedPath> = Vec::new();
        let mut pred = EdgeLabel::default();
        let mut prev_segment: Option<&EdgeSegment> = None;
        let mut tile: Option<GraphTilePtr> = None;
        let mut nodeinfo: Option<NodeInfo> = None;

        let mut interpolated_index = 0usize;
        let mut num_segments = edge_segments.len();
        for (segment_index, edge_segment) in edge_segments.iter().enumerate() {
            // Get the directed edge
            let edge_id = edge_segment.edgeid;
            reader.get_graph_tile_reuse(edge_id, &mut tile);
            let edge_tile = tile
                .clone()
                .ok_or_else(|| runtime_error("Edge tile is null"))?;
            let directededge = *edge_tile
                .directededge_by_id(edge_id)
                .map_err(|e| runtime_error(&e.to_string()))?;

            // Check if connected to prior edge
            let disconnected =
                prev_segment.is_some_and(|p| p.edgeid.is_valid() && p.discontinuity);

            let break_point = edge_segment.first_match_idx >= 0
                && results[edge_segment.first_match_idx as usize].is_break_point;
            let new_leg = disconnected || prev_segment.is_none() || break_point;

            // What time it is right now, the first iteration is a no-op
            let offset_time_info = match &nodeinfo {
                Some(n) => time_info.forward(
                    accumulated_elapsed.secs + elapsed.secs,
                    n.timezone() as i32,
                    Some(&mut tz_cache),
                ),
                None => time_info,
            };

            if new_leg {
                // set the date on the leg if we need to
                if offset_time_info.valid
                    && prev_segment.is_some()
                    && let Ok(i) = usize::try_from(edge_segment.first_match_idx)
                    && let Some(loc) = options.shape.get_mut(i)
                {
                    loc.date_time = offset_time_info.date_time();
                }

                paths.push((
                    Vec::with_capacity(num_segments),
                    Vec::with_capacity(num_segments),
                ));

                // remember the total elapsed time so far
                accumulated_elapsed += elapsed;
                elapsed = Cost::default();
            }

            // the cost of traversing the node, there is no turn cost the first time
            let mut transition_cost = Cost::default();
            if elapsed.secs > 0.0
                && let Some(n) = &nodeinfo
            {
                transition_cost =
                    costing.transition_cost(&directededge, n, &pred, &edge_tile, reader, false);
                elapsed += transition_cost;
            }

            // Time along the edge, handling partial distance along the first and last edge
            let mut flow_sources = 0u8;
            elapsed += costing.partial_edge_cost_at(
                &directededge,
                edge_id,
                &edge_tile,
                &offset_time_info,
                &mut flow_sources,
                edge_segment.source as f32,
                edge_segment.target as f32,
            );

            // Use the timestamp at the interpolation that no longer matches the edge (or the
            // last interpolation if the edge matches the rest of them)
            if use_timestamps {
                let mut idx = last_interp_index;
                let front = &interpolations[0];
                for (i, interp) in front.iter().enumerate().skip(interpolated_index) {
                    if interp.edge != edge_id {
                        idx = interp.original_index;
                        interpolated_index = i;
                        break;
                    }
                }
                elapsed.secs = (results[idx].epoch_time - results[0].epoch_time) as f32;
            }

            let turn = match &nodeinfo {
                Some(n) => costing
                    .base()
                    .turn_type(pred.opp_local_idx(), n, &directededge, None),
                None => InternalTurn::NoTurn,
            };

            // Update the predecessor for transition costing in the next round
            pred = EdgeLabel::new(
                K_INVALID_LABEL,
                edge_id,
                &directededge,
                elapsed,
                0.0,
                mode,
                0,
                K_INVALID_RESTRICTION,
                true,
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                turn,
                0,
                directededge.destonly() || (costing.base().is_hgv() && directededge.destonly_hgv()),
                false,
                0,
            );
            let path = paths.last_mut().expect("a leg was started above");
            path.0.push(PathInfo::with_all(
                mode,
                elapsed,
                edge_id,
                0,
                0.0,
                edge_segment.restriction_idx,
                transition_cost,
                false,
                false,
            ));
            path.1.push(segment_index);
            num_segments -= 1;

            // Update the prior edge and nodeinfo
            prev_segment = Some(edge_segment);
            let prior_node = directededge.endnode();
            let end_tile = reader
                .get_graph_tile(prior_node)
                .ok_or_else(|| runtime_error("End node tile is null"))?;
            nodeinfo = Some(
                *end_tile
                    .node_by_id(prior_node)
                    .map_err(|e| runtime_error(&e.to_string()))?,
            );
        }

        Ok(paths)
    }
}
