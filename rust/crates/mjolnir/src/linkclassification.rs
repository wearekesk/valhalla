//! Port of `valhalla/mjolnir/linkclassification.h` / `src/mjolnir/linkclassification.cc`:
//! link (ramp) reclassification and turn channel inference.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use baldr::graphconstants::{K_AUTO_ACCESS, K_MAX_TURN_CHANNEL_LENGTH, RoadClass};
use midgard::{PointLL, Sequence};

use crate::error::{MjolnirError, Result};
use crate::ferry_connections::edge_shape as seq_edge_shape;
use crate::node_expander::{Edge, K_ABSURD_ROAD_CLASS, Node, NodeBundle, collect_node_edges};
use crate::osmdata::{OSMData, OSMWayNodeShape};
use crate::osmway::OSMWay;
use crate::util::get_tag_tokens;

const K_MAX_CLASSIFICATION: u32 = 8;
const K_MAX_LINK_EDGES: usize = 32;
const K_SERVICE_CLASS: u32 = RoadClass::ServiceOther.0 as u32;

struct LinkGraphNode {
    node_index: u32,
    classification: u32,
    bundle: NodeBundle,
    has_exit: bool,
    parents: Vec<u32>,
    parents_edges: Vec<u32>,
    children: Vec<u32>,
    children_edges: Vec<u32>,
    children_reclassified: u32,
}

impl LinkGraphNode {
    fn new(node_index: u32, rc: u32, bundle: NodeBundle) -> Self {
        let has_exit = bundle.node.has_exit_to() || bundle.node.has_ref();
        Self {
            node_index,
            classification: rc,
            bundle,
            has_exit,
            parents: Vec::new(),
            parents_edges: Vec::new(),
            children: Vec::new(),
            children_edges: Vec::new(),
            children_reclassified: 0,
        }
    }
}

fn is_drivable_non_link(edge: &Edge) -> bool {
    !edge.link()
        && ((edge.fwd_access & K_AUTO_ACCESS) != 0 || (edge.rev_access & K_AUTO_ACCESS) != 0)
        && edge.importance() != K_SERVICE_CLASS
}

fn is_drive_forward_link(edge: &Edge) -> bool {
    edge.link() && edge.driveforward()
}

fn get_best_non_link_class(edges: &[(Edge, usize)]) -> u32 {
    let mut bestrc = K_ABSURD_ROAD_CLASS;
    for (e, _) in edges {
        if is_drivable_non_link(e) {
            bestrc = bestrc.min(e.importance());
        }
    }
    bestrc
}

struct Data<'a> {
    nodes: Sequence<Node>,
    edges: Sequence<Edge>,
    ways: Sequence<OSMWay>,
    edge_shapes: Sequence<OSMWayNodeShape>,
    osmdata: &'a OSMData,
}

impl Data<'_> {
    fn edge_shape(&self, edge: &Edge) -> Vec<PointLL> {
        seq_edge_shape(
            &self.edge_shapes,
            edge.llindex_ as usize,
            edge.llcount() as usize,
        )
    }
    fn bundle(&self, idx: usize) -> NodeBundle {
        collect_node_edges(idx, &self.nodes, &self.edges)
    }
}

fn calc_edges_length(data: &Data<'_>, edges: &[u32]) -> f32 {
    let mut total = 0.0f32;
    for &idx in edges {
        let edge = data.edges.get(idx as usize);
        total += midgard::util::length(&data.edge_shape(&edge)) as f32;
    }
    total
}

fn form_exit_nodes(nodes: &Sequence<Node>, edges: &Sequence<Edge>) -> Vec<Vec<usize>> {
    let mut exit_nodes: Vec<Vec<usize>> = vec![Vec::new(); K_MAX_CLASSIFICATION as usize];
    let mut node_itr = 0usize;
    while node_itr < nodes.size() {
        let bundle = collect_node_edges(node_itr, nodes, edges);
        if bundle.node.link_edge() && bundle.node.non_link_edge() {
            for (e, _) in &bundle.node_edges {
                if e.link() && e.driveforward() {
                    let rc = get_best_non_link_class(&bundle.node_edges);
                    if rc < K_MAX_CLASSIFICATION {
                        exit_nodes[rc as usize].push(node_itr);
                    }
                }
            }
        }
        node_itr += bundle.node_count;
    }
    for (rc, v) in exit_nodes.iter().enumerate() {
        tracing::info!("Class: {rc} exit count = {}", v.len());
    }
    exit_nodes
}

#[derive(Default, Clone)]
struct WayTags {
    refs: Vec<String>,
    dest_refs: Vec<String>,
}

impl WayTags {
    fn is_empty(&self) -> bool {
        self.refs.is_empty() && self.dest_refs.is_empty()
    }
    fn parse(way: &OSMWay, osmdata: &OSMData) -> Self {
        let mut t = WayTags::default();
        if way.destination_ref_index_ != 0 {
            t.dest_refs = get_tag_tokens(
                &osmdata.name_offset_map.name(way.destination_ref_index_),
                ';',
            );
        }
        if way.ref_index_ != 0 {
            t.refs = get_tag_tokens(&osmdata.name_offset_map.name(way.ref_index_), ';');
        }
        t
    }
}

fn match_refs(a: &str, b: &str) -> bool {
    let sz = a.len().min(b.len());
    sz != 0 && a.as_bytes()[..sz] == b.as_bytes()[..sz]
}

fn is_the_same_road(a: &WayTags, b: &WayTags) -> bool {
    !a.refs.is_empty() && !b.refs.is_empty() && match_refs(&a.refs[0], &b.refs[0])
}

fn is_the_same_road3(a: &WayTags, b: &WayTags, c: &WayTags) -> bool {
    is_the_same_road(a, b) && is_the_same_road(b, c)
}

fn is_destination_ref(r: &str, link: &WayTags) -> bool {
    !r.is_empty() && link.dest_refs.iter().any(|d| match_refs(r, d))
}

fn is_destination_road(road: &WayTags, link: &WayTags) -> bool {
    !road.refs.is_empty() && is_destination_ref(&road.refs[0], link)
}

fn has_common_destination(l1: &WayTags, l2: &WayTags) -> bool {
    l1.dest_refs.iter().any(|d| is_destination_ref(d, l2))
}

fn has_common_destination3(l1: &WayTags, l2: &WayTags, l3: &WayTags) -> bool {
    l1.dest_refs
        .iter()
        .any(|d| is_destination_ref(d, l2) && is_destination_ref(d, l3))
}

fn is_destination_node(node: &NodeBundle, link: &WayTags, data: &Data<'_>) -> bool {
    if link.is_empty() {
        return false;
    }
    for (e, _) in &node.node_edges {
        if is_drivable_non_link(e) {
            let road = WayTags::parse(&data.ways.get(e.wayindex_ as usize), data.osmdata);
            if is_the_same_road(&road, link) || is_destination_road(&road, link) {
                return true;
            }
        }
    }
    false
}

fn check_if_node_leads_to_destination(
    node_idx: usize,
    root_link_tags: &WayTags,
    already_visited: &HashSet<usize>,
    data: &Data<'_>,
) -> bool {
    let _ = data.bundle(node_idx);
    let mut visited = already_visited.clone();
    let mut queue = VecDeque::new();
    queue.push_back(node_idx);
    while let Some(idx) = queue.pop_front() {
        if !visited.insert(idx) {
            continue;
        }
        let bundle = data.bundle(idx);
        if is_destination_node(&bundle, root_link_tags, data) {
            return true;
        }
        for (e, _) in &bundle.node_edges {
            if !is_drive_forward_link(e) {
                continue;
            }
            let end = if e.sourcenode_ as usize == idx {
                e.targetnode_
            } else {
                e.sourcenode_
            };
            queue.push_back(end as usize);
        }
    }
    false
}

fn can_go_through_node(
    node: &NodeBundle,
    node_idx: usize,
    inbound_link: &WayTags,
    root_link: &WayTags,
    visited: &HashSet<usize>,
    data: &Data<'_>,
) -> bool {
    if !has_common_destination(root_link, inbound_link)
        && !is_the_same_road(root_link, inbound_link)
    {
        return false;
    }
    let mut has_common_dest = false;
    for (e, _) in &node.node_edges {
        if is_drive_forward_link(e) {
            let link = WayTags::parse(&data.ways.get(e.wayindex_ as usize), data.osmdata);
            if is_the_same_road3(&link, inbound_link, root_link) {
                return true;
            }
            if !has_common_dest && has_common_destination3(&link, inbound_link, root_link) {
                has_common_dest = true;
            }
        }
    }
    has_common_dest && check_if_node_leads_to_destination(node_idx, root_link, visited, data)
}

struct LinkGraphBuilder<'d, 'a> {
    data: &'d Data<'a>,
    root_link: WayTags,
    graph: Vec<LinkGraphNode>,
    processed: HashMap<usize, u32>,
    in_progress: HashSet<usize>,
}

impl<'d, 'a> LinkGraphBuilder<'d, 'a> {
    fn new(data: &'d Data<'a>) -> Self {
        Self {
            data,
            root_link: WayTags::default(),
            graph: Vec::new(),
            processed: HashMap::new(),
            in_progress: HashSet::new(),
        }
    }

    fn build(mut self, exit_node: usize, classification: u32) -> Result<Vec<LinkGraphNode>> {
        let exit_bundle = self.data.bundle(exit_node);
        let edges = exit_bundle.node_edges.clone();
        self.graph.push(LinkGraphNode::new(
            exit_node as u32,
            classification,
            exit_bundle,
        ));
        self.in_progress.insert(exit_node);
        for (e, idx) in &edges {
            if !is_drive_forward_link(e) || e.reclass_link() {
                continue;
            }
            if e.importance() <= u32::from(RoadClass::Trunk.0) {
                self.root_link =
                    WayTags::parse(&self.data.ways.get(e.wayindex_ as usize), self.data.osmdata);
            }
            self.expand_link(e, *idx as u32, 0)?;
        }
        Ok(self.graph)
    }

    fn expand_link(&mut self, in_edge: &Edge, in_edge_idx: u32, parent: u32) -> Result<()> {
        let end_node = if in_edge.sourcenode_ == self.graph[parent as usize].node_index {
            in_edge.targetnode_
        } else {
            in_edge.sourcenode_
        } as usize;
        if self.in_progress.contains(&end_node) {
            return Ok(());
        }
        if let Some(&g) = self.processed.get(&end_node) {
            return self.add_graph_edge(parent, g, in_edge_idx);
        }
        let bundle = self.data.bundle(end_node);
        let rc = get_best_non_link_class(&bundle.node_edges);
        let graph_idx = self.graph.len() as u32;
        let non_link = bundle.node.non_link_edge();
        self.graph
            .push(LinkGraphNode::new(end_node as u32, rc, bundle));
        self.add_graph_edge(parent, graph_idx, in_edge_idx)?;

        if non_link && rc <= u32::from(RoadClass::Residential.0) {
            let edge_tags = WayTags::parse(
                &self.data.ways.get(in_edge.wayindex_ as usize),
                self.data.osmdata,
            );
            let b = &self.graph[graph_idx as usize].bundle;
            if edge_tags.is_empty()
                || is_destination_node(b, &self.root_link, self.data)
                || !can_go_through_node(
                    b,
                    end_node,
                    &edge_tags,
                    &self.root_link,
                    &self.in_progress,
                    self.data,
                )
            {
                return Ok(());
            }
        }
        self.expand_graph_node(graph_idx)
    }

    fn expand_graph_node(&mut self, graph_idx: u32) -> Result<()> {
        let node_index = self.graph[graph_idx as usize].node_index as usize;
        let edges = self.graph[graph_idx as usize].bundle.node_edges.clone();
        self.processed.remove(&node_index);
        self.in_progress.insert(node_index);
        for (e, idx) in &edges {
            if !is_drive_forward_link(e) {
                continue;
            }
            if e.reclass_link() {
                let g = &mut self.graph[graph_idx as usize];
                g.classification = g.classification.min(e.importance());
            } else {
                self.expand_link(e, *idx as u32, graph_idx)?;
            }
        }
        self.in_progress.remove(&node_index);
        self.processed.insert(node_index, graph_idx);
        Ok(())
    }

    fn add_graph_edge(&mut self, from: u32, to: u32, edge_idx: u32) -> Result<()> {
        let f = &mut self.graph[from as usize];
        f.children.push(to);
        f.children_edges.push(edge_idx);
        if f.children.len() >= K_MAX_LINK_EDGES {
            let ll = f.bundle.node.latlng();
            return Err(MjolnirError::Runtime(format!(
                "Exceeding kMaxLinkEdges in ReclassifyLinks at location {:.6},{:.6}",
                ll.lng(),
                ll.lat()
            )));
        }
        let t = &mut self.graph[to as usize];
        t.parents.push(from);
        t.parents_edges.push(edge_idx);
        Ok(())
    }
}

struct RoadName {
    way_id: u64,
    names: Vec<String>,
    refs: Vec<String>,
}

impl RoadName {
    fn new(data: &Data<'_>, edge: &Edge) -> Self {
        let way = data.ways.get(edge.wayindex_ as usize);
        Self {
            names: get_tag_tokens(&data.osmdata.name_offset_map.name(way.name_index_), ';'),
            refs: get_tag_tokens(&data.osmdata.name_offset_map.name(way.ref_index_), ';'),
            way_id: way.way_id(),
        }
    }
    fn equal(l: &[String], r: &[String]) -> bool {
        !l.is_empty() && !r.is_empty() && !l[0].is_empty() && !r[0].is_empty() && l[0] == r[0]
    }
    fn same(&self, rhs: &RoadName) -> bool {
        self.way_id == rhs.way_id
            || Self::equal(&self.names, &rhs.names)
            || Self::equal(&self.refs, &rhs.refs)
    }
}

fn is_edge_drivable_in_direction(from_node: u32, edge: &Edge, forward: bool) -> bool {
    let fa = (edge.fwd_access & K_AUTO_ACCESS) != 0;
    let ra = (edge.rev_access & K_AUTO_ACCESS) != 0;
    if forward {
        (edge.sourcenode_ == from_node && fa) || (edge.targetnode_ == from_node && ra)
    } else {
        (edge.sourcenode_ == from_node && ra) || (edge.targetnode_ == from_node && fa)
    }
}

fn end_node(from_node: u32, edge: &Edge) -> u32 {
    if from_node == edge.sourcenode_ {
        edge.targetnode_
    } else {
        edge.sourcenode_
    }
}

fn go_towards_intersection(
    start_node: u32,
    start_edge_idx: usize,
    forward: bool,
    length_stop_threshold: f64,
    data: &Data<'_>,
) -> Vec<u32> {
    let start_edge = data.edges.get(start_edge_idx);
    let mut node = end_node(start_node, &start_edge);
    let mut prev_edge = start_edge;
    let mut nodes = vec![start_node, node];
    let mut visited: HashSet<u32> = [start_node, node].into_iter().collect();
    let mut current_length = midgard::util::length(&data.edge_shape(&start_edge));

    while current_length < length_stop_threshold {
        let mut next_found = false;
        let bundle = data.bundle(node as usize);
        let candidates: Vec<(Edge, usize)> = bundle
            .node_edges
            .iter()
            .filter(|(e, _)| {
                !e.link()
                    && is_edge_drivable_in_direction(node, e, forward)
                    && !visited.contains(&end_node(node, e))
            })
            .copied()
            .collect();
        let mut chosen: Option<Edge> = None;
        if candidates.len() == 1 {
            chosen = Some(candidates[0].0);
        } else if candidates.len() > 1 {
            let prev_name = RoadName::new(data, &prev_edge);
            let name_candidates: Vec<&(Edge, usize)> = candidates
                .iter()
                .filter(|(e, _)| prev_name.same(&RoadName::new(data, e)))
                .collect();
            if let Some(c) = name_candidates.first() {
                chosen = Some(c.0);
            }
        }
        if let Some(e) = chosen {
            next_found = true;
            node = end_node(node, &e);
            visited.insert(node);
            prev_edge = e;
            nodes.push(node);
            current_length += midgard::util::length(&data.edge_shape(&e));
        }
        if !next_found {
            break;
        }
    }
    nodes
}

const K_INVALID_EDGE: usize = usize::MAX;

struct SlipLaneInput {
    first_node: u32,
    last_node: u32,
    fork_edge: usize,
    merge_edge: usize,
}

fn is_slip_lane(data: &Data<'_>, input: &SlipLaneInput, traverse_threshold: f64) -> bool {
    let forward_nodes = go_towards_intersection(
        input.first_node,
        input.fork_edge,
        true,
        traverse_threshold,
        data,
    );
    let reverse_nodes = go_towards_intersection(
        input.last_node,
        input.merge_edge,
        false,
        traverse_threshold,
        data,
    );
    reverse_nodes.iter().any(|n| forward_nodes.contains(n))
}

fn get_slip_lane_input(data: &Data<'_>, link_edges: &[u32]) -> SlipLaneInput {
    let edge_heading = |from_node: u32, edge: &Edge| -> f64 {
        let shape = data.edge_shape(edge);
        if edge.sourcenode_ == from_node {
            shape[0].heading(&shape[1])
        } else {
            shape[shape.len() - 1].heading(&shape[shape.len() - 2])
        }
    };
    let find_closest = |node: u32, edge: &Edge, forward: bool| -> usize {
        let mut min_angle_delta = 360.0f64;
        let mut best = K_INVALID_EDGE;
        let origin = edge_heading(node, edge);
        let bundle = data.bundle(node as usize);
        for (to, idx) in &bundle.node_edges {
            if to.link() || !is_edge_drivable_in_direction(node, to, forward) {
                continue;
            }
            let nh = edge_heading(node, to);
            let abs_delta = (origin - nh).abs();
            let delta = abs_delta.min(360.0 - abs_delta);
            if delta < min_angle_delta {
                min_angle_delta = delta;
                best = *idx;
            }
        }
        best
    };
    let first_link = data
        .edges
        .get(*link_edges.last().expect("link edges") as usize);
    let first_node = if (first_link.fwd_access & K_AUTO_ACCESS) != 0 {
        first_link.sourcenode_
    } else {
        first_link.targetnode_
    };
    let fork_edge = find_closest(first_node, &first_link, true);
    let last_link = data.edges.get(link_edges[0] as usize);
    let last_node = if (last_link.fwd_access & K_AUTO_ACCESS) != 0 {
        last_link.targetnode_
    } else {
        last_link.sourcenode_
    };
    let merge_edge = find_closest(last_node, &last_link, false);
    SlipLaneInput {
        first_node,
        last_node,
        fork_edge,
        merge_edge,
    }
}

fn is_turn_channel(data: &Data<'_>, link_edges: &[u32]) -> bool {
    let bidirectional = link_edges.iter().any(|&i| {
        let e = data.edges.get(i as usize);
        let w = data.ways.get(e.wayindex_ as usize);
        w.auto_forward() && w.auto_backward()
    });
    if bidirectional {
        return false;
    }
    let total_length = calc_edges_length(data, link_edges);
    if total_length < K_MAX_TURN_CHANNEL_LENGTH {
        return true;
    }
    let input = get_slip_lane_input(data, link_edges);
    if input.fork_edge != K_INVALID_EDGE && input.merge_edge != K_INVALID_EDGE {
        return is_slip_lane(data, &input, f64::from(2.0 * total_length));
    }
    false
}

fn reclassify_link_graph(
    link_graph: &mut [LinkGraphNode],
    exit_classification: u32,
    data: &mut Data<'_>,
    reclassify_links: bool,
    infer_turn_channels: bool,
) -> (u32, u32) {
    let mut reclass_count = 0u32;
    let mut tc_count = 0u32;
    let mut leaves: VecDeque<usize> = (0..link_graph.len())
        .filter(|&i| link_graph[i].children.is_empty())
        .collect();
    while let Some(leaf_idx) = leaves.pop_front() {
        let parents = link_graph[leaf_idx].parents.clone();
        for &first_parent in &parents {
            let mut parent_idx = first_parent as usize;
            let mut link_edges: Vec<u32> = Vec::new();
            let mut current_idx = leaf_idx;
            let mut has_fork = false;
            let mut has_exit = link_graph[current_idx].has_exit;
            let mut ends_have_non_link = link_graph[current_idx].bundle.non_link_count > 0;
            while !link_graph[current_idx].parents.is_empty() {
                let cur = &link_graph[current_idx];
                if let Some(i) = cur.parents.iter().position(|&p| p as usize == parent_idx) {
                    link_edges.push(cur.parents_edges[i]);
                }
                let leaf_class = link_graph[leaf_idx].classification;
                let parent = &mut link_graph[parent_idx];
                parent.children_reclassified += 1;
                if parent.bundle.link_count > 2 {
                    has_fork = true;
                }
                if parent.has_exit {
                    has_exit = true;
                }
                if parent.classification != K_ABSURD_ROAD_CLASS
                    || parent.children.len() > 1
                    || parent.parents.len() != 1
                {
                    parent.classification = parent.classification.min(leaf_class);
                    if parent.children_reclassified as usize == parent.children.len() {
                        leaves.push_back(parent_idx);
                    }
                    current_idx = parent_idx;
                    break;
                }
                current_idx = parent_idx;
                parent_idx = link_graph[current_idx].parents[0] as usize;
            }
            ends_have_non_link =
                ends_have_non_link && link_graph[current_idx].bundle.non_link_count > 0;
            let mut leaf_classification = link_graph[leaf_idx].classification;
            if leaf_classification == K_ABSURD_ROAD_CLASS {
                if link_graph[current_idx].classification == K_ABSURD_ROAD_CLASS {
                    continue;
                }
                leaf_classification = link_graph[current_idx].classification;
            }
            let rc = exit_classification.max(leaf_classification);
            if rc == K_ABSURD_ROAD_CLASS {
                tracing::error!("Trying to reclassify to invalid road class!");
                continue;
            }
            let mut turn_channel = false;
            if infer_turn_channels
                && rc > u32::from(RoadClass::Trunk.0)
                && !has_fork
                && !has_exit
                && ends_have_non_link
            {
                turn_channel = is_turn_channel(data, &link_edges);
            }
            for &edge_idx in &link_edges {
                let mut edge = data.edges.get(edge_idx as usize);
                if reclassify_links && rc > edge.importance() {
                    if rc < u32::from(RoadClass::Unclassified.0) {
                        edge.set_importance(rc);
                    } else {
                        edge.set_importance(u32::from(RoadClass::Tertiary.0));
                    }
                    reclass_count += 1;
                }
                if turn_channel {
                    edge.set_turn_channel(true);
                    tc_count += 1;
                }
                edge.set_reclass_link(true);
                data.edges.set(edge_idx as usize, edge);
            }
        }
    }
    (reclass_count, tc_count)
}

fn path(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `ReclassifyLinks`: downgrade link edges to the class of the roads they connect and infer
/// turn channels.
pub fn reclassify_links(
    ways_file: &Path,
    nodes_file: &Path,
    edges_file: &Path,
    edge_shapes_file: &Path,
    osmdata: &OSMData,
    reclassify_links: bool,
    infer_turn_channels: bool,
) -> Result<()> {
    tracing::info!("Reclassifying_V2 link graph edges...");
    let mut data = Data {
        nodes: Sequence::open(&path(nodes_file), false)?,
        edges: Sequence::open(&path(edges_file), false)?,
        ways: Sequence::open(&path(ways_file), false)?,
        edge_shapes: Sequence::open(&path(edge_shapes_file), false)?,
        osmdata,
    };
    let exit_nodes = form_exit_nodes(&data.nodes, &data.edges);
    let mut reclass_count = 0u32;
    let mut tc_count = 0u32;
    for (classification, list) in exit_nodes.iter().enumerate() {
        for &node in list {
            let mut link_graph = LinkGraphBuilder::new(&data).build(node, classification as u32)?;
            let counts = reclassify_link_graph(
                &mut link_graph,
                classification as u32,
                &mut data,
                reclassify_links,
                infer_turn_channels,
            );
            reclass_count += counts.0;
            tc_count += counts.1;
        }
    }
    tracing::info!(
        "Finished with {reclass_count} link edges reclassified.  Turn channel count = {tc_count}"
    );
    Ok(())
}
