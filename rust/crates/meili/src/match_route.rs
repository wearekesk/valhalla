//! `src/meili/match_route.cc`: edge segments of a match from the routes between its states.

use graph_reader::{GraphReader, GraphTilePtr};

use crate::error::{Error, Result};
use crate::map_matcher::MapMatcher;
use crate::match_result::{EdgeSegment, MatchResult};
use crate::state::{State, StateContainer};

/// `ValidateRoute` (debug builds): successive segments are on the same edge and touch, or on
/// connected edges.
fn validate_route(graphreader: &GraphReader, segments: &[EdgeSegment]) -> bool {
    let mut tile: Option<GraphTilePtr> = None;
    for (i, pair) in segments.windows(2).enumerate() {
        let (prev_segment, segment) = (&pair[0], &pair[1]);
        if prev_segment.edgeid == segment.edgeid {
            if prev_segment.target != segment.source {
                tracing::error!("CASE 1: Found disconnected segments at {}", i + 1);
                tracing::error!("{prev_segment}");
                tracing::error!("{segment}");
                return false;
            }
        } else if !(prev_segment.target == 1.0
            && segment.source == 0.0
            && graphreader.are_edges_connected_forward(
                prev_segment.edgeid,
                segment.edgeid,
                &mut tile,
            ))
        {
            tracing::error!("CASE 2: Found disconnected segments at {}", i + 1);
            tracing::error!("{prev_segment}");
            tracing::error!("{segment}");
            return false;
        }
    }
    true
}

/// `MergeRoute`: append the segments of the route from `source` to `target` to `route`. A
/// node to node route (no edge traversed) becomes a zero length segment on `target_result`'s
/// edge. Returns false (and leaves `route` alone) when there is no route.
///
/// # Errors
/// A label with an invalid edge or range (C++ `EdgeSegment` throws).
pub fn merge_route(
    source: &State,
    target: &State,
    route: &mut Vec<EdgeSegment>,
    target_result: &MatchResult,
) -> Result<bool> {
    let labels: Vec<_> = source.route_begin(target).collect();
    if labels.is_empty() {
        return Ok(false);
    }

    // the last label (first edge of the route) is a dummy or the previous pair's last label
    let mut segments = Vec::with_capacity(labels.len() - 1);
    for label in &labels[..labels.len() - 1] {
        segments.push(EdgeSegment::new(
            label.edgeid(),
            f64::from(label.source()),
            f64::from(label.target()),
            -1,
            -1,
            false,
            i32::from(label.restriction_idx()),
        )?);
    }

    // the source and target are the same location: a trivial route
    if segments.is_empty() {
        segments.push(EdgeSegment::simple(
            target_result.edgeid,
            target_result.distance_along,
            target_result.distance_along,
        )?);
    }

    route.extend(segments.into_iter().rev());
    Ok(true)
}

/// `cut_segments`: split the segments between two matched results at interpolated break
/// points and record which results lie on which segment.
///
/// # Errors
/// A result's edge is not on the route (`std::logic_error`).
pub fn cut_segments(
    match_results: &[MatchResult],
    first_idx: i32,
    last_idx: i32,
    segments: &mut [EdgeSegment],
    new_segments: &mut Vec<EdgeSegment>,
) -> Result<()> {
    let mut first_segment = 0usize;
    let mut search_segment = 0usize;
    let mut prev_idx = first_idx;
    for curr_idx in (first_idx + 1)..=last_idx {
        let curr_match = &match_results[curr_idx as usize];
        let prev_match = &match_results[prev_idx as usize];
        let prev_gt_curr = prev_match.distance_along > curr_match.distance_along + 1e-3;
        let is_loop = prev_match.edgeid == curr_match.edgeid && prev_gt_curr;
        search_segment += usize::from(is_loop);
        while search_segment < segments.len()
            && segments[search_segment].edgeid != curr_match.edgeid
        {
            search_segment += 1;
        }
        if search_segment >= segments.len() {
            return Err(Error::Logic(
                "In meili::cutsegments(), unexpectedly unable to locate target edge.".into(),
            ));
        }

        // an interpolated point that is not a break: only mark the segment
        if !curr_match.is_break_point && curr_idx != last_idx {
            let s = &mut segments[search_segment];
            if s.first_match_idx < 0 {
                s.first_match_idx = curr_idx;
            }
            s.last_match_idx = curr_idx;
            continue;
        }

        // close the previous edge
        let old_size = new_segments.len();
        new_segments.extend_from_slice(&segments[first_segment..=search_segment]);
        new_segments[old_size].first_match_idx = prev_idx;
        new_segments[old_size].source = if prev_match.has_state() {
            segments[first_segment].source
        } else {
            prev_match.distance_along
        };
        let last = new_segments.last_mut().expect("just extended");
        last.last_match_idx = curr_idx;
        last.target = if curr_match.has_state() {
            segments[search_segment].target
        } else {
            curr_match.distance_along
        };
        first_segment = search_segment;
        prev_idx = curr_idx;
    }
    Ok(())
}

/// `ConstructRoute` over a state container.
///
/// # Errors
/// See [`merge_route`] and [`cut_segments`].
pub fn construct_route_in(
    container: &StateContainer,
    graphreader: &GraphReader,
    match_results: &[MatchResult],
) -> Result<Vec<EdgeSegment>> {
    if match_results.is_empty() {
        return Ok(Vec::new());
    }

    let mut route: Vec<EdgeSegment> = Vec::new();
    let mut segments: Vec<EdgeSegment> = Vec::new();
    let mut new_segments: Vec<EdgeSegment> = Vec::new();
    let mut prev_match: Option<&MatchResult> = None;
    let mut prev_idx: i32 = -1;
    for (curr_idx, m) in match_results.iter().enumerate() {
        let curr_idx = curr_idx as i32;
        // unmatched or interpolated
        if !m.edgeid.is_valid() || !m.has_state() {
            continue;
        }

        if let Some(prev) = prev_match.filter(|p| p.has_state()) {
            let prev_state = container.state(prev.stateid);
            let state = container.state(m.stateid);

            segments.clear();
            if !merge_route(prev_state, state, &mut segments, m)? {
                // only a discontinuity if this is not the start of the route
                if let Some(last) = route.last_mut() {
                    last.discontinuity = true;
                }
                prev_idx = curr_idx;
                prev_match = Some(m);
                continue;
            }

            new_segments.clear();
            cut_segments(
                match_results,
                prev_idx,
                curr_idx,
                &mut segments,
                &mut new_segments,
            )?;

            // merge the route's last segment with the first new one when on the same edge
            if !prev.is_break_point
                && let Some(back) = route.last()
                && !back.discontinuity
                && back.edgeid == new_segments[0].edgeid
            {
                let back = route.pop().expect("checked above");
                let front = &mut new_segments[0];
                front.source = back.source;
                if back.first_match_idx != -1 {
                    front.first_match_idx = back.first_match_idx;
                }
                if front.last_match_idx == -1 {
                    front.last_match_idx = back.last_match_idx;
                }
            }

            debug_assert!(validate_route(graphreader, &new_segments));
            route.extend_from_slice(&new_segments);
        }

        prev_match = Some(m);
        prev_idx = curr_idx;
    }
    Ok(route)
}

/// `ConstructRoute`: the edge segments of a match.
///
/// # Errors
/// See [`construct_route_in`].
pub fn construct_route(
    mapmatcher: &MapMatcher,
    match_results: &[MatchResult],
) -> Result<Vec<EdgeSegment>> {
    let container = mapmatcher.state_container();
    construct_route_in(&container, mapmatcher.graphreader(), match_results)
}
