//! Port of `valhalla/loki/linear_cost_factors.h` and `src/loki/linear_cost_factors.cc`:
//! resolving `cost_factor_lines` into the edges (and edge ranges) they cover.

use baldr::GraphId;
use errors::ValhallaError;
use proto::{CostFactorEdge, LinearFeatureCost, Options, costing};
use sif::{ModeCosting, TravelMode};

use crate::graph::GraphAccess;

/// First and last edges of a cost factor line covering less than this are dropped (meters).
const K_MIN_COST_FACTOR_EDGE_LENGTH: f64 = 1.0;

/// The part of `thor::PathInfo` the edge walk result is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathInfo {
    pub edgeid: GraphId,
    pub is_shortcut: bool,
}

/// `thor::RouteMatcher::FormPath` (Wave 3): edge walks the line's shape between its two
/// correlated locations, returning the legs or `None` when the walk fails.
pub trait RouteMatcher: Send + Sync {
    fn form_path(
        &self,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        reader: &dyn GraphAccess,
        line: &LinearFeatureCost,
        use_timestamps: bool,
        use_shortcuts: bool,
    ) -> Option<Vec<Vec<PathInfo>>>;
}

/// The options of the request's costing (`options.mutable_costings()->find(costing_type)`).
fn costing_options(options: &mut Options) -> &mut costing::Options {
    let ty = options.costing_type;
    let c = options.costings.entry(ty).or_default();
    if !matches!(c.has_options, Some(costing::HasOptions::Options(_))) {
        c.has_options = Some(costing::HasOptions::Options(costing::Options::default()));
    }
    match c.has_options.as_mut() {
        Some(costing::HasOptions::Options(o)) => o,
        _ => unreachable!("set above"),
    }
}

fn directededge_length(reader: &dyn GraphAccess, id: GraphId) -> Option<u32> {
    reader.directededge(id, &mut None).map(|e| e.length())
}

/// `add_shortcut`: adds the shortcut containing `cost_factor`'s edge.
fn add_shortcut(
    reader: &dyn GraphAccess,
    shortcut: GraphId,
    out: &mut Vec<CostFactorEdge>,
    cost_factor: &CostFactorEdge,
) {
    // allow applies to the whole edge
    if cost_factor.allow_types != 0 && cost_factor.factor != 1.0 {
        out.push(CostFactorEdge {
            id: shortcut.value,
            allow_types: cost_factor.allow_types,
            ..Default::default()
        });
        return;
    }
    let edge = GraphId::from_value(cost_factor.id);
    // it's part of a shortcut
    let constituents = reader.recover_shortcut(shortcut);
    let (Some(shortcut_length), Some(current_length)) = (
        directededge_length(reader, shortcut),
        directededge_length(reader, edge),
    ) else {
        return;
    };

    // walk the base edges until we find ours
    let mut accumulated_length: u64 = 0;
    let mut tile = None;
    for constituent in constituents {
        if edge == constituent {
            break;
        }
        let Some(de) = reader.directededge(constituent, &mut tile) else {
            break;
        };
        accumulated_length += u64::from(de.length());
    }
    let shortcut_length = f64::from(shortcut_length);
    let current_length = f64::from(current_length);
    out.push(CostFactorEdge {
        id: shortcut.value,
        factor: cost_factor.factor,
        start: (accumulated_length as f64 + current_length * cost_factor.start) / shortcut_length,
        end: (accumulated_length as f64 + current_length * cost_factor.end) / shortcut_length,
        allow_types: 0,
    });
}

/// `add_cost_factor_edges`: adds the edges of every line to the costing options and returns
/// the indices of the lines that could not be edge walked (the caller warns about them).
pub fn add_cost_factor_edges(
    matcher: &dyn RouteMatcher,
    mode_costing: &ModeCosting,
    mode: TravelMode,
    reader: &dyn GraphAccess,
    options: &mut Options,
    min_allowed_factor: f64,
    max_allowed_edges: u64,
) -> Result<Vec<usize>, ValhallaError> {
    // keep track of how many edges we're adding
    let mut edge_count: u64 = 0;
    let mut failed_lines = Vec::new();
    let mut added: Vec<CostFactorEdge> = Vec::new();

    let lines = options.cost_factor_lines.clone();
    for (line_idx, line) in lines.iter().enumerate() {
        let Some(legs) = matcher.form_path(mode_costing, mode, reader, line, false, true) else {
            failed_lines.push(line_idx);
            continue;
        };
        let start_edges = line
            .locations
            .first()
            .and_then(|l| l.correlation.clone())
            .map_or_default(|c| c.edges);
        let end_edges = line
            .locations
            .get(1)
            .and_then(|l| l.correlation.clone())
            .map_or_default(|c| c.edges);
        for leg in &legs {
            for (i, path_info) in leg.iter().enumerate() {
                if edge_count > max_allowed_edges {
                    costing_options(options).cost_factor_edges.extend(added);
                    return Err(ValhallaError::from_code(234));
                }
                let is_first = i == 0;
                let is_last = i == leg.len() - 1;
                if is_first && is_last {
                    // trivial path
                    edge_count += 1;
                    let mut e = CostFactorEdge {
                        id: path_info.edgeid.value,
                        factor: line.cost_factor,
                        allow_types: line.allow_types,
                        ..Default::default()
                    };
                    if let Some(pe) = start_edges
                        .iter()
                        .find(|pe| pe.graph_id == path_info.edgeid.value)
                    {
                        e.start = pe.percent_along;
                    }
                    if let Some(pe) = end_edges
                        .iter()
                        .find(|pe| pe.graph_id == path_info.edgeid.value)
                    {
                        e.end = pe.percent_along;
                    }
                    added.push(e);
                    let shortcut = reader.get_shortcut(path_info.edgeid);
                    if shortcut.is_valid() {
                        add_shortcut(reader, shortcut, &mut added, &e);
                    }
                } else if is_first || is_last {
                    // beginning or end edge
                    let edges = if is_last { &end_edges } else { &start_edges };
                    if let Some(pe) = edges
                        .iter()
                        .find(|pe| pe.graph_id == path_info.edgeid.value)
                    {
                        let start = if is_first { pe.percent_along } else { 0.0 };
                        let end = if is_last { pe.percent_along } else { 1.0 };
                        // an endpoint just off a node also correlates to the adjacent edges, skip
                        // those small parts
                        if let Some(len) = directededge_length(reader, path_info.edgeid)
                            && f64::from(len) * (end - start) < K_MIN_COST_FACTOR_EDGE_LENGTH
                        {
                            continue;
                        }
                        edge_count += 1;
                        let e = CostFactorEdge {
                            id: path_info.edgeid.value,
                            // apply the minimum allowed value specified in the config
                            factor: line.cost_factor.max(min_allowed_factor),
                            allow_types: line.allow_types,
                            start,
                            end,
                        };
                        added.push(e);
                        let shortcut = reader.get_shortcut(path_info.edgeid);
                        if shortcut.is_valid() {
                            add_shortcut(reader, shortcut, &mut added, &e);
                        }
                    }
                } else {
                    // intermediate edges
                    edge_count += 1;
                    let e = CostFactorEdge {
                        id: path_info.edgeid.value,
                        factor: line.cost_factor.max(min_allowed_factor),
                        allow_types: line.allow_types,
                        start: 0.0,
                        end: 1.0,
                    };
                    added.push(e);
                    if path_info.is_shortcut {
                        // if it's a shortcut, also add all of its constituent edges
                        for constituent in reader.recover_shortcut(path_info.edgeid) {
                            edge_count += 1;
                            added.push(CostFactorEdge {
                                id: constituent.value,
                                factor: line.cost_factor.max(min_allowed_factor),
                                allow_types: line.allow_types,
                                start: 0.0,
                                end: 1.0,
                            });
                        }
                    } else {
                        // if it's not a shortcut, it may be part of one
                        let shortcut = reader.get_shortcut(path_info.edgeid);
                        if shortcut.is_valid() {
                            add_shortcut(reader, shortcut, &mut added, &e);
                        }
                    }
                }
            }
        }
    }
    costing_options(options).cost_factor_edges.extend(added);
    Ok(failed_lines)
}
