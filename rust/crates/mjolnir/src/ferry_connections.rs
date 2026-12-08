//! Port of `valhalla/mjolnir/ferry_connections.h` / `src/mjolnir/ferry_connections.cc`.

use std::collections::HashMap;
use std::path::Path;

use baldr::graphconstants::{K_VEHICULAR_ACCESS, RoadClass, Use};
use midgard::{PointLL, Sequence};

use crate::cxx::PriorityQueue;
use crate::error::Result;
use crate::node_expander::{Edge, K_ABSURD_ROAD_CLASS, Node, NodeBundle, collect_node_edges};
use crate::osmdata::OSMWayNodeShape;
use crate::osmway::OSMWay;
use crate::util::{BuildStats, Counter};

pub const K_UNREACHED: u32 = 0;
pub const K_PERMANENT: u32 = 1;
pub const K_TEMPORARY: u32 = 2;
pub const K_FERRY_UP_CLASS: u32 = RoadClass::Primary.0 as u32;
const K_INVALID_INDEX: u32 = u32::MAX;

/// `NodeLabel`.
#[derive(Debug, Clone, Copy)]
pub struct NodeLabel {
    pub cost: f32,
    pub node_index: u32,
    pub pred_node_index: u32,
    pub way_index: u32,
    pub dest_only: bool,
    pub access: u16,
}

/// `NodeStatusInfo`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NodeStatusInfo {
    pub set: u32,
    pub index: u32,
}

/// `GetBestNonFerryClass`.
pub fn get_best_non_ferry_class(edges: &[(Edge, usize)]) -> u32 {
    let mut bestrc = K_ABSURD_ROAD_CLASS;
    for (e, _) in edges {
        let fwd = e.fwd_access & K_VEHICULAR_ACCESS;
        let rev = e.rev_access & K_VEHICULAR_ACCESS;
        if !e.drivable_ferry()
            && !e.link()
            && !e.reclass_ferry()
            && (fwd != 0 || rev != 0)
            && e.importance() < bestrc
        {
            bestrc = e.importance();
        }
    }
    bestrc
}

pub(crate) fn edge_shape(
    edge_shapes: &Sequence<OSMWayNodeShape>,
    idx: usize,
    count: usize,
) -> Vec<PointLL> {
    (0..count)
        .map(|i| edge_shapes.get(idx + i).latlng())
        .collect()
}

struct Seqs {
    ways: Sequence<OSMWay>,
    edge_shapes: Sequence<OSMWayNodeShape>,
    edges: Sequence<Edge>,
    nodes: Sequence<Node>,
}

#[allow(clippy::too_many_lines)]
fn shortest_path(
    start_node_idx: u32,
    node_idx: u32,
    s: &mut Seqs,
    inbound: bool,
    first_edge_destonly: bool,
) -> (u32, bool) {
    let mut edge_count = 0u32;
    let mut overall_access_before: u16 = K_VEHICULAR_ACCESS;
    let mut overall_access_after: u16 = 0;
    while overall_access_after != K_VEHICULAR_ACCESS
        && overall_access_before != overall_access_after
    {
        overall_access_before = overall_access_after;
        let access_filter = K_VEHICULAR_ACCESS ^ overall_access_before;
        let mut node_status: HashMap<u32, NodeStatusInfo> = HashMap::new();
        let mut node_labels: Vec<NodeLabel> = Vec::new();
        let mut adjset = PriorityQueue::new(|a: &(f32, u32), b: &(f32, u32)| a.0 > b.0);

        let mut nodelabel_index = 0u32;
        node_labels.push(NodeLabel {
            cost: 0.0,
            node_index: node_idx,
            pred_node_index: node_idx,
            way_index: 0,
            dest_only: first_edge_destonly,
            access: K_VEHICULAR_ACCESS,
        });
        node_status.insert(
            node_idx,
            NodeStatusInfo {
                set: K_TEMPORARY,
                index: nodelabel_index,
            },
        );
        adjset.push((0.0, nodelabel_index));
        nodelabel_index += 1;

        let mut n = 0u32;
        let mut last_label_idx = K_INVALID_INDEX;
        while let Some((current_cost, label_idx)) = adjset.pop() {
            let expand_node_idx = node_labels[label_idx as usize].node_index;
            let pred_destonly = node_labels[label_idx as usize].dest_only;
            let mut current_access = node_labels[label_idx as usize].access;
            if node_status.entry(expand_node_idx).or_default().set == K_PERMANENT {
                continue;
            }
            let expanded_bundle = collect_node_edges(expand_node_idx as usize, &s.nodes, &s.edges);
            current_access &= expanded_bundle.node.access() as u16;
            if current_access & access_filter == 0 {
                continue;
            }
            if get_best_non_ferry_class(&expanded_bundle.node_edges) <= K_FERRY_UP_CLASS {
                last_label_idx = label_idx;
                if n > 400 {
                    break;
                }
            }
            n += 1;
            node_status.insert(
                expand_node_idx,
                NodeStatusInfo {
                    set: K_PERMANENT,
                    index: label_idx,
                },
            );

            for (edge, _) in &expanded_bundle.node_edges {
                if edge.drivable_ferry()
                    || edge.sourcenode_ == start_node_idx
                    || edge.targetnode_ == start_node_idx
                {
                    continue;
                }
                let w = s.ways.get(edge.wayindex_ as usize);
                if w.use_() != Use::Other
                    && w.use_() != Use::ServiceRoad
                    && w.use_().0 > Use::TurnChannel.0
                {
                    continue;
                }
                let forward = edge.sourcenode_ == expand_node_idx;
                let mut access = current_access;
                if forward == inbound {
                    access &= edge.rev_access;
                } else {
                    access &= edge.fwd_access;
                }
                if access & access_filter == 0 {
                    continue;
                }
                let endnode = if forward {
                    edge.targetnode_
                } else {
                    edge.sourcenode_
                };
                if node_status.entry(endnode).or_default().set == K_PERMANENT
                    || endnode == expand_node_idx
                {
                    continue;
                }
                let penalized = if first_edge_destonly {
                    !pred_destonly && w.destination_only()
                } else {
                    w.destination_only()
                };
                let penalty: f32 = if penalized { 300.0 } else { 0.0 };
                let shape = edge_shape(
                    &s.edge_shapes,
                    edge.llindex_ as usize,
                    edge.llcount() as usize,
                );
                let len = midgard::util::length(&shape);
                let cost = (f64::from(current_cost)
                    + (len * f64::from(3.6f32)) / f64::from(w.speed())
                    + f64::from(penalty)) as f32;
                let st = *node_status.entry(endnode).or_default();
                if st.set == K_TEMPORARY && node_labels[st.index as usize].cost < cost {
                    continue;
                }
                node_labels.push(NodeLabel {
                    cost,
                    node_index: endnode,
                    pred_node_index: expand_node_idx,
                    way_index: edge.wayindex_,
                    dest_only: w.destination_only(),
                    access,
                });
                node_status.insert(
                    endnode,
                    NodeStatusInfo {
                        set: K_TEMPORARY,
                        index: nodelabel_index,
                    },
                );
                adjset.push((cost, nodelabel_index));
                nodelabel_index += 1;
            }
        }

        if last_label_idx == K_INVALID_INDEX {
            return (0, false);
        }
        overall_access_after |= node_labels[last_label_idx as usize].access;

        loop {
            let node_lab = node_labels[last_label_idx as usize];
            let idx = node_lab.node_index;
            let pred_node = node_lab.pred_node_index;
            let way_index = node_lab.way_index;
            let bundle2 = collect_node_edges(idx as usize, &s.nodes, &s.edges);
            for (edge, eidx) in &bundle2.node_edges {
                if edge.wayindex_ != way_index {
                    continue;
                }
                if edge.sourcenode_ == pred_node || edge.targetnode_ == pred_node {
                    let mut update_edge = s.edges.get(*eidx);
                    if update_edge.importance() > K_FERRY_UP_CLASS {
                        update_edge.set_importance_hierarchy(K_FERRY_UP_CLASS);
                        update_edge.set_reclass_ferry(true);
                        s.edges.set(*eidx, update_edge);
                        edge_count += 1;
                    }
                }
            }
            if pred_node == node_idx {
                break;
            }
            last_label_idx = node_status.entry(pred_node).or_default().index;
        }
    }
    (edge_count, true)
}

fn short_ferry(node_index: u32, bundle: &NodeBundle, s: &Seqs) -> bool {
    let mut short_edge = false;
    for (edge, _) in &bundle.node_edges {
        if !edge.drivable_ferry() {
            continue;
        }
        let endnode = if edge.sourcenode_ == node_index {
            edge.targetnode_
        } else {
            edge.sourcenode_
        };
        let bundle2 = collect_node_edges(endnode as usize, &s.nodes, &s.edges);
        for (e2, _) in &bundle.node_edges {
            if e2.llindex_ != edge.llindex_ && e2.drivable_ferry() {
                return false;
            }
        }
        for (e2, _) in &bundle2.node_edges {
            if e2.llindex_ != edge.llindex_ && e2.drivable_ferry() {
                return false;
            }
        }
        if bundle2.node.non_ferry_edge() {
            let shape = edge_shape(
                &s.edge_shapes,
                edge.llindex_ as usize,
                edge.llcount() as usize,
            );
            if midgard::util::length(&shape) < 2000.0 {
                short_edge = true;
            }
        } else {
            short_edge = false;
        }
    }
    short_edge
}

fn path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `ReclassifyFerryConnections`: upgrades the edges along the shortest paths from ferries to
/// primary (or better) roads.
pub fn reclassify_ferry_connections(
    ways_file: &Path,
    edge_shapes_file: &Path,
    nodes_file: &Path,
    edges_file: &Path,
) -> Result<()> {
    tracing::info!("Reclassifying ferry connection graph edges...");
    let mut s = Seqs {
        ways: Sequence::open(&path(ways_file), false)?,
        edge_shapes: Sequence::open(&path(edge_shapes_file), false)?,
        edges: Sequence::open(&path(edges_file), false)?,
        nodes: Sequence::open(&path(nodes_file), false)?,
    };
    let mut ferry_endpoint_count = 0u32;
    let mut total_count = 0u32;
    let mut node_itr = 0usize;
    while node_itr < s.nodes.size() {
        let bundle = collect_node_edges(node_itr, &s.nodes, &s.edges);
        let pos = node_itr as u32;
        if bundle.node.ferry_edge()
            && bundle.node.non_ferry_edge()
            && get_best_non_ferry_class(&bundle.node_edges) > K_FERRY_UP_CLASS
            && !short_ferry(pos, &bundle, &s)
        {
            let mut inbound_path_found = false;
            let mut outbound_path_found = false;
            let ll = s.nodes.get(node_itr).node.latlng();
            for (edge, eidx) in &bundle.node_edges {
                let fwd = edge.fwd_access & K_VEHICULAR_ACCESS;
                let rev = edge.rev_access & K_VEHICULAR_ACCESS;
                if edge.drivable_ferry() || (fwd == 0 && rev == 0) {
                    continue;
                }
                let end_node_idx = if edge.sourcenode_ == pos {
                    edge.targetnode_
                } else {
                    edge.sourcenode_
                };
                let remove_destonly = s.ways.get(edge.wayindex_ as usize).destination_only();
                if fwd == rev {
                    let ret1 = shortest_path(pos, end_node_idx, &mut s, true, remove_destonly);
                    total_count += ret1.0;
                    if ret1.1 {
                        inbound_path_found = true;
                    }
                    let ret2 = shortest_path(pos, end_node_idx, &mut s, false, remove_destonly);
                    total_count += ret2.0;
                    if ret2.1 {
                        outbound_path_found = true;
                    }
                    let mut update_edge = s.edges.get(*eidx);
                    if ret1.1 && ret2.1 && update_edge.importance() > K_FERRY_UP_CLASS {
                        update_edge.set_importance_hierarchy(K_FERRY_UP_CLASS);
                        update_edge.set_reclass_ferry(remove_destonly);
                        s.edges.set(*eidx, update_edge);
                        total_count += 1;
                    }
                } else {
                    let inbound = if edge.sourcenode_ == pos {
                        rev != 0
                    } else {
                        fwd != 0
                    };
                    let ret = shortest_path(pos, end_node_idx, &mut s, inbound, remove_destonly);
                    total_count += ret.0;
                    if ret.1 {
                        let mut update_edge = s.edges.get(*eidx);
                        if update_edge.importance() > K_FERRY_UP_CLASS {
                            update_edge.set_importance_hierarchy(K_FERRY_UP_CLASS);
                            update_edge.set_reclass_ferry(remove_destonly);
                            s.edges.set(*eidx, update_edge);
                            total_count += 1;
                        }
                        if inbound {
                            inbound_path_found = true;
                        } else {
                            outbound_path_found = true;
                        }
                    }
                }
                ferry_endpoint_count += 1;
            }
            if !inbound_path_found && !outbound_path_found {
                tracing::debug!(
                    "Reclassification fails in both directions to ferry at LL ={},{}",
                    ll.lat(),
                    ll.lng()
                );
                BuildStats::get().increment(Counter::FailedFerryReclassBoth);
            } else if !inbound_path_found {
                tracing::debug!(
                    "Reclassification fails inbound to ferry at LL ={},{}",
                    ll.lat(),
                    ll.lng()
                );
                BuildStats::get().increment(Counter::FailedFerryReclassInbound);
            } else if !outbound_path_found {
                tracing::debug!(
                    "Reclassification fails outbound from ferry at LL ={},{}",
                    ll.lat(),
                    ll.lng()
                );
                BuildStats::get().increment(Counter::FailedFerryReclassOutbound);
            }
        }
        node_itr += bundle.node_count;
    }
    tracing::info!(
        "Finished ReclassifyFerryEdges: ferry_endpoint_count = {ferry_endpoint_count}, {total_count} edges reclassified"
    );
    Ok(())
}
