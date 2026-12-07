//! Port of `valhalla/thor/alternates.h` / `src/thor/alternates.cc`: viability tests for
//! alternate paths (limited sharing, bounded stretch, local optimality) after M. Kobitzsch,
//! Alternative Route Techniques (2015).

use std::collections::HashSet;

use baldr::GraphId;
use midgard::PointLL;
use proto::Location;
use sif::Cost;

use crate::bidirectional_astar::CandidateConnection;
use crate::pathalgorithm::{PathInfo, correlated_edges, path_edge_ll};

/// stretch threshold
const K_AT_MOST_LONGER: f32 = 1.25;
const K_AT_MOST_LONGER_DETOUR: f32 = 2.0;
/// sharing threshold
const K_AT_MOST_SHARED: f32 = 0.75;

/// `get_max_sharing`: how much of an alternate may be shared with a better path, growing with
/// the origin-destination distance.
#[must_use]
pub fn get_max_sharing(origin: &Location, destination: &Location) -> f32 {
    let from: PointLL = path_edge_ll(&correlated_edges(origin)[0]);
    let to: PointLL = path_edge_ll(&correlated_edges(destination)[0]);
    let distance = from.distance(&to) as f32;

    if distance < 10000.0 {
        return 0.6;
    }
    if distance < 100_000.0 {
        return 0.6 + (K_AT_MOST_SHARED - 0.6) * (distance - 10000.0) / (100_000.0 - 10000.0);
    }
    K_AT_MOST_SHARED
}

/// `get_at_most_longer`: the allowed stretch of an alternate given the optimal cost.
#[must_use]
pub fn get_at_most_longer(optimal_cost: f64) -> f64 {
    if optimal_cost < 10. * 60. {
        return 2.;
    }
    if optimal_cost < 5. * 3600. {
        const A: f64 = 1.210_679_94e+00;
        const B: f64 = 7.229_415_76e+02;
        const C: f64 = -1.457_262_21e+05;
        return A + B / optimal_cost + C / (optimal_cost * optimal_cost);
    }
    f64::from(K_AT_MOST_LONGER)
}

/// `filter_alternates_by_stretch`: sorts the connections by cost and drops those costing more
/// than the allowed stretch of the best.
pub fn filter_alternates_by_stretch(connections: &mut Vec<CandidateConnection>) {
    crate::stdsort::std_sort(connections, |a, b| a.cost < b.cost);
    let at_most_longer = get_at_most_longer(f64::from(connections[0].cost)) as f32;
    let max_cost = connections[0].cost * at_most_longer;
    // std::lower_bound with operator<(float): first connection not less than max_cost
    let new_end = connections.partition_point(|c| c.cost < max_cost);
    connections.truncate(new_end);
}

#[inline]
fn get_segment_cost(path: &[PathInfo], first: usize, last: usize) -> Cost {
    let mut cost = path[last].elapsed_cost - path[first].transition_cost;
    if first > 0 {
        cost -= path[first - 1].elapsed_cost;
    }
    cost
}

/// `find_diff_segment`: the index ranges where the two paths differ.
#[must_use]
pub fn find_diff_segment(
    path_1: &[PathInfo],
    path_2: &[PathInfo],
) -> ((usize, usize), (usize, usize)) {
    let mut idx_1_first = 0usize;
    let mut idx_2_first = 0usize;

    while idx_1_first < path_1.len()
        && idx_2_first < path_2.len()
        && path_1[idx_1_first].edgeid == path_2[idx_2_first].edgeid
    {
        idx_1_first += 1;
        idx_2_first += 1;
    }
    if idx_1_first == path_1.len() {
        return (
            (idx_1_first, idx_1_first),
            (idx_2_first, idx_2_first.max(path_2.len().wrapping_sub(1))),
        );
    } else if idx_2_first == path_2.len() {
        return (
            (idx_1_first, idx_1_first.max(path_1.len().wrapping_sub(1))),
            (idx_2_first, idx_2_first),
        );
    }

    let mut idx_1_last = path_1.len() - 1;
    let mut idx_2_last = path_2.len() - 1;
    while idx_1_last > idx_1_first
        && idx_2_last > idx_2_first
        && path_1[idx_1_last].edgeid == path_2[idx_2_last].edgeid
    {
        idx_1_last -= 1;
        idx_2_last -= 1;
    }

    ((idx_1_first, idx_1_last), (idx_2_first, idx_2_last))
}

/// `validate_alternate_by_stretch`: the detour of the candidate may cost at most twice the
/// part of the optimal path it replaces.
#[must_use]
pub fn validate_alternate_by_stretch(
    optimal_path: &[PathInfo],
    candidate_path: &[PathInfo],
) -> bool {
    let (unique_optimal_segment, unique_candidate_segment) =
        find_diff_segment(optimal_path, candidate_path);

    if unique_optimal_segment.0 == optimal_path.len() {
        if unique_candidate_segment.0 < candidate_path.len() {
            tracing::debug!("Candidate alternate rejected by local stretch");
            return false;
        }
        return true;
    }

    let optimal_segment_cost = get_segment_cost(
        optimal_path,
        unique_optimal_segment.0,
        unique_optimal_segment.1,
    );
    let candidate_segment_cost = get_segment_cost(
        candidate_path,
        unique_candidate_segment.0,
        unique_candidate_segment.1,
    );

    if K_AT_MOST_LONGER_DETOUR * optimal_segment_cost.cost < candidate_segment_cost.cost {
        tracing::debug!("Candidate alternate rejected by local stretch");
        return false;
    }
    true
}

/// `validate_alternate_by_sharing`: the candidate may share at most `at_most_shared` of the
/// length of every path already chosen. `shared_edgeids` caches the edge sets of `paths`.
pub fn validate_alternate_by_sharing(
    shared_edgeids: &mut Vec<HashSet<GraphId>>,
    paths: &[Vec<PathInfo>],
    candidate_path: &[PathInfo],
    at_most_shared: f32,
) -> bool {
    if paths.len() > shared_edgeids.len() {
        shared_edgeids.resize_with(paths.len(), HashSet::new);
    }

    for (i, path) in paths.iter().enumerate() {
        let shared = &mut shared_edgeids[i];
        if shared.is_empty() {
            for pi in path {
                shared.insert(pi.edgeid);
            }
        }

        let mut shared_length = 0.0f32;
        for (k, cpi) in candidate_path.iter().enumerate() {
            let length = if k == 0 {
                cpi.path_distance
            } else {
                cpi.path_distance - candidate_path[k - 1].path_distance
            };
            if shared.contains(&cpi.edgeid) {
                shared_length += length;
            }
        }

        if shared_length > at_most_shared * path.last().map_or(0.0, |p| p.path_distance) {
            tracing::debug!("Candidate alternate rejected by sharing");
            return false;
        }
    }

    tracing::debug!("Candidate alternate accepted");
    true
}

/// `validate_alternate_by_local_optimality`: not implemented upstream (always true).
#[must_use]
pub fn validate_alternate_by_local_optimality(_path: &[PathInfo]) -> bool {
    true
}
