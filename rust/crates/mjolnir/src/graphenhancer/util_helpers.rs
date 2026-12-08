//! The `src/mjolnir/util.cc` helpers the enhancer uses: `GetOpposingEdgeIndex`, `shapes_match`,
//! `ProcessEdgeTransitions` and its stop impact / u-turn logic.

// branch structure and index loops follow util.cc
#![allow(
    clippy::implicit_saturating_sub,
    clippy::if_same_then_else,
    clippy::needless_range_loop
)]

use baldr::graphconstants::{K_AUTO_ACCESS, K_MAX_STOP_IMPACT, RoadClass, Use};
use baldr::node_info::K_MAX_EDGES_PER_NODE;
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo, TurnType};
use midgard::PointLL;
use midgard::util::get_turn_degree;

use super::EnhancerStats;

const AUTO: u32 = K_AUTO_ACCESS as u32;

/// `shapes_match`: the shapes are equal in either direction.
pub fn shapes_match(shape1: &[PointLL], shape2: &[PointLL]) -> bool {
    if shape1.len() != shape2.len() {
        return false;
    }
    if shape1.is_empty() {
        return true;
    }
    if shape1[0] == shape2[0] {
        shape1.iter().zip(shape2).all(|(a, b)| a == b)
    } else if shape1[0] == shape2[shape2.len() - 1] {
        shape1.iter().zip(shape2.iter().rev()).all(|(a, b)| a == b)
    } else {
        tracing::warn!("Neither end of the shape matches");
        false
    }
}

fn shape_of(tile: &GraphTile, edge: &DirectedEdge) -> Vec<PointLL> {
    tile.edgeinfo(edge)
        .ok()
        .and_then(|ei| ei.shape().ok())
        .unwrap_or_default()
}

/// `GetOpposingEdgeIndex`: local index of the opposing edge at the end node.
pub fn get_opposing_edge_index(
    endnodetile: &GraphTile,
    startnode: GraphId,
    tile: &GraphTile,
    edge: &DirectedEdge,
) -> u32 {
    let same_tile = endnodetile.id() == tile.id();
    if let Ok(nodeinfo) = endnodetile.node(edge.endnode().id() as usize) {
        let start = nodeinfo.edge_index() as usize;
        for i in 0..nodeinfo.edge_count() {
            let Ok(de) = endnodetile.directededge(start + i as usize) else {
                break;
            };
            if de.endnode() == startnode && de.length() == edge.length() {
                if same_tile && de.edgeinfo_offset() == edge.edgeinfo_offset() {
                    return i;
                }
                if shapes_match(&shape_of(tile, edge), &shape_of(endnodetile, de)) {
                    return i;
                }
            }
        }
    }
    tracing::error!("Could not find opposing edge index");
    K_MAX_EDGES_PER_NODE
}

fn is_pencil_point_uturn(
    from: usize,
    to: usize,
    edges: &[DirectedEdge],
    node: &NodeInfo,
    turn_degree: u32,
) -> bool {
    let de = &edges[to];
    let fe = &edges[from];
    let from_u = from as u32;
    let short = fe.length() < 50 || de.length() < 50;
    let oneways = (fe.forwardaccess() & AUTO == 0 && fe.reverseaccess() & AUTO != 0)
        && (de.forwardaccess() & AUTO != 0 && de.reverseaccess() & AUTO == 0);
    if node.drive_on_right() {
        ((turn_degree > 179 && turn_degree < 211)
            || (short && turn_degree > 179 && turn_degree < 226))
            && oneways
            && de.edge_to_right(from_u)
            && !de.edge_to_left(from_u)
            && edges[to].name_consistency_at(from_u)
    } else {
        ((turn_degree > 149 && turn_degree < 181)
            || (short && turn_degree > 134 && turn_degree < 181))
            && oneways
            && !de.edge_to_right(from_u)
            && de.edge_to_left(from_u)
            && edges[to].name_consistency_at(from_u)
    }
}

fn is_cycleway_uturn(
    from: usize,
    to: usize,
    edges: &[DirectedEdge],
    node: &NodeInfo,
    turn_degree: u32,
) -> bool {
    if edges[from].use_type() != Use::Cycleway || edges[to].use_type() != Use::Cycleway {
        return false;
    }
    let de = &edges[to];
    let from_u = from as u32;
    let short = edges[from].length() < 50 || de.length() < 50;
    let ok = if node.drive_on_right() {
        (turn_degree > 179 && turn_degree < 211)
            || (short && turn_degree > 179 && turn_degree < 226)
    } else {
        (turn_degree > 149 && turn_degree < 181)
            || (short && turn_degree > 134 && turn_degree < 181)
    };
    ok && de.edge_to_right(from_u) && de.edge_to_left(from_u)
}

/// `GetStopImpact` (`edges[to]` is the directed edge being built).
fn get_stop_impact(
    from: usize,
    to: usize,
    edges: &[DirectedEdge],
    count: usize,
    nodeinfo: &NodeInfo,
    turn_degree: u32,
    stats: &mut EnhancerStats,
) -> u32 {
    if edges[from].roundabout() && edges[to].roundabout() {
        return 0;
    }
    if is_pencil_point_uturn(from, to, edges, nodeinfo, turn_degree) {
        stats.pencilucount += 1;
        return 7;
    }
    if is_cycleway_uturn(from, to, edges, nodeinfo, turn_degree) {
        return 7;
    }

    let mut all_ramps = true;
    let mut found_other_edge = false;
    let mut bestrc = RoadClass::Unclassified;
    for (i, edge) in edges.iter().enumerate().take(count) {
        if i != to && i != from && edge.reverseaccess() & AUTO != 0 {
            if edge.roundabout() {
                let c = u32::from(edge.classification().0) + 2;
                if c < u32::from(bestrc.0) {
                    bestrc = RoadClass(c as u8);
                }
            } else if edge.classification() < bestrc {
                bestrc = edge.classification();
            }
        }
        if i != to && i != from && (edge.reverseaccess() | edge.forwardaccess()) & AUTO != 0 {
            found_other_edge = true;
        }
        if !edge.link() {
            all_ramps = false;
        }
    }
    if !found_other_edge && from != to {
        return 0;
    }

    let mut from_rc = edges[from].classification();
    if from_rc > RoadClass::Unclassified {
        from_rc = RoadClass::Unclassified;
    }
    let fu = edges[from].use_type();
    let tu = edges[to].use_type();
    if fu == Use::TurnChannel && tu == Use::TurnChannel && bestrc < RoadClass::Unclassified {
        return 7;
    }

    let impact = i32::from(from_rc.0) - i32::from(bestrc.0);
    let mut stop_impact: u32 = if impact < -3 { 0 } else { (impact + 3) as u32 };

    let turn_type = TurnType::from_degree(turn_degree);
    let is_sharp = turn_type == TurnType::SharpLeft
        || turn_type == TurnType::SharpRight
        || turn_type == TurnType::Reverse;
    let is_slight = turn_type == TurnType::Straight
        || turn_type == TurnType::SlightRight
        || turn_type == TurnType::SlightLeft;
    let signal_or_stop =
        nodeinfo.traffic_signal() || edges[from].traffic_signal() || edges[from].stop_sign();
    let to_rc = edges[to].classification();
    if all_ramps {
        if is_sharp {
            stop_impact += 2;
        } else if is_slight {
            stop_impact /= 2;
        } else if stop_impact != 0 {
            stop_impact -= 1;
        }
    } else if fu == Use::Ramp && tu == Use::Ramp && bestrc < RoadClass::Unclassified {
        if signal_or_stop {
            stop_impact = 4;
        } else if count > 3 {
            stop_impact += 2;
        }
    } else if fu == Use::Ramp && tu != Use::Ramp && !edges[from].internal() && !edges[to].internal()
    {
        if is_sharp {
            stop_impact += 3;
        } else if is_slight {
            stop_impact += 1;
        } else {
            stop_impact += 2;
        }
    } else if fu == Use::TurnChannel {
        if is_sharp {
            stop_impact += 2;
        } else if tu == Use::Ramp {
            stop_impact += 1;
        } else if is_slight {
            stop_impact /= 2;
        } else if stop_impact != 0 {
            stop_impact -= 1;
        }
    } else if fu == Use::ParkingAisle && tu == Use::ParkingAisle {
        if stop_impact != 0 {
            stop_impact -= 1;
        }
    } else if nodeinfo.drive_on_right()
        && (turn_type == TurnType::SharpLeft || turn_type == TurnType::Left)
        && from_rc != to_rc
        && tu != Use::Ramp
        && tu != Use::TurnChannel
    {
        if signal_or_stop {
            stop_impact += 2;
        } else if (i32::from(from_rc.0) - i32::from(to_rc.0)).abs() > 1 {
            stop_impact += 1;
        }
    } else if !nodeinfo.drive_on_right()
        && (turn_type == TurnType::SharpRight || turn_type == TurnType::Right)
        && from_rc != to_rc
        && tu != Use::Ramp
        && tu != Use::TurnChannel
    {
        if signal_or_stop {
            stop_impact += 2;
        } else if (i32::from(from_rc.0) - i32::from(to_rc.0)).abs() > 1 {
            stop_impact += 1;
        }
    }
    stop_impact.min(K_MAX_STOP_IMPACT)
}

/// `ProcessEdgeTransitions`: turn types, edge to left/right and stop impact from every other
/// incoming edge onto `edges[idx]` (the slice holds the node's outbound edge builders, so the
/// edge being processed aliases `edges[idx]` exactly as in C++).
pub fn process_edge_transitions(
    idx: usize,
    edges: &mut [DirectedEdge],
    ntrans: usize,
    nodeinfo: &NodeInfo,
    stats: &mut EnhancerStats,
) {
    for i in 0..ntrans {
        let from_heading = (nodeinfo.heading(i as u32) + 180) % 360;
        let turn_degree = get_turn_degree(from_heading, nodeinfo.heading(idx as u32));
        edges[idx].set_turntype(i as u32, TurnType::from_degree(turn_degree));

        let mut right_count = 0u32;
        let mut left_count = 0u32;
        if ntrans > 2 {
            for j in 0..ntrans {
                if j == i || j == idx || edges[j].use_type() == Use::Construction {
                    continue;
                }
                let degree = get_turn_degree(from_heading, nodeinfo.heading(j as u32));
                if turn_degree > 180 {
                    if degree > turn_degree || degree < 180 {
                        right_count += 1;
                    } else if degree < turn_degree && degree > 180 {
                        left_count += 1;
                    }
                } else if degree > turn_degree && degree < 180 {
                    right_count += 1;
                } else if degree < turn_degree || degree > 180 {
                    left_count += 1;
                }
            }
        }
        edges[idx].set_edge_to_left(i as u32, left_count > 0);
        edges[idx].set_edge_to_right(i as u32, right_count > 0);

        let stopimpact = get_stop_impact(i, idx, edges, ntrans, nodeinfo, turn_degree, stats);
        edges[idx].set_stopimpact(i as u32, stopimpact);
    }
}
