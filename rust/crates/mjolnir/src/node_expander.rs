//! Port of `valhalla/mjolnir/node_expander.h` / `src/mjolnir/node_expander.cc`: the `Edge` and
//! `Node` records of `edges.bin` / `nodes.bin` and `collect_node_edges`.

use std::cmp::Ordering;

use baldr::GraphId;
use baldr::bitfield;
use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BUS_ACCESS, K_HOV_ACCESS, K_MOPED_ACCESS, K_MOTORCYCLE_ACCESS, K_TAXI_ACCESS,
    K_TRUCK_ACCESS, K_VEHICULAR_ACCESS, RoadClass, Use,
};
use midgard::Sequence;

use crate::osmnode::OSMNode;
use crate::osmway::OSMWay;

/// `kAbsurdRoadClass`.
pub const K_ABSURD_ROAD_CLASS: u32 = 777_777;

/// An edge of the graph under construction (32 bytes in `edges.bin`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Edge {
    pub wayindex_: u32,
    pub llindex_: u32,
    attributes: u64,
    pub sourcenode_: u32,
    pub targetnode_: u32,
    pub fwd_access: u16,
    pub rev_access: u16,
    _pad: u32,
}

const _: () = assert!(std::mem::size_of::<Edge>() == 32);

bitfield! { Edge {
    attributes: u64 {
        pub llcount -> u32, pub set_llcount: 16,
        pub importance -> u32, pub set_importance: 3,
        pub traffic_signal -> bool, pub set_traffic_signal: 1,
        pub forward_signal -> bool, pub set_forward_signal: 1,
        pub backward_signal -> bool, pub set_backward_signal: 1,
        pub stop_sign -> bool, pub set_stop_sign: 1,
        pub forward_stop -> bool, pub set_forward_stop: 1,
        pub backward_stop -> bool, pub set_backward_stop: 1,
        pub yield_sign -> bool, pub set_yield_sign: 1,
        pub forward_yield -> bool, pub set_forward_yield: 1,
        pub backward_yield -> bool, pub set_backward_yield: 1,
        pub direction -> bool, pub set_direction: 1,
        pub link -> bool, pub set_link: 1,
        pub reclass_link -> bool, pub set_reclass_link: 1,
        pub has_names -> bool, pub set_has_names: 1,
        pub driveforward -> bool, pub set_driveforward: 1,
        pub shortlink -> bool, pub set_shortlink: 1,
        pub drivable_ferry -> bool, pub set_drivable_ferry: 1,
        pub reclass_ferry -> bool, pub set_reclass_ferry: 1,
        pub turn_channel -> bool, pub set_turn_channel: 1,
        pub way_begin -> bool, pub set_way_begin: 1,
        pub way_end -> bool, pub set_way_end: 1,
        pub importance_hierarchy -> u32, pub set_importance_hierarchy: 4,
        spare -> u64, set_spare: 21,
    }
}}

impl Edge {
    /// `Edge{wayindex, llindex}` with every attribute zero.
    pub fn new(wayindex: u32, llindex: u32) -> Self {
        Self {
            wayindex_: wayindex,
            llindex_: llindex,
            ..Self::default()
        }
    }

    pub fn is_valid(&self) -> bool {
        self.llcount() > 0
    }

    /// `Edge::make_edge`.
    pub fn make_edge(wayindex: u32, llindex: u32, way: &OSMWay, infer_turn_channels: bool) -> Self {
        let drive_fwd = way.auto_forward()
            || way.truck_forward()
            || way.bus_forward()
            || way.moped_forward()
            || way.motorcycle_forward()
            || way.hov_forward()
            || way.taxi_forward();
        let drive_rev = way.auto_backward()
            || way.truck_backward()
            || way.bus_backward()
            || way.moped_backward()
            || way.motorcycle_backward()
            || way.hov_backward()
            || way.taxi_backward();
        let mut e = Edge::new(wayindex, llindex);
        e.set_llcount(1);
        e.set_importance(u32::from(way.road_class().0));
        e.set_link(way.link());
        e.set_drivable_ferry((way.ferry() || way.rail()) && (drive_fwd || drive_rev));
        e.set_reclass_link(false);
        e.set_reclass_ferry(false);
        e.set_importance_hierarchy(u32::from(RoadClass::Invalid.0));
        e.set_has_names(
            way.name_index_ != 0
                || way.alt_name_index_ != 0
                || way.official_name_index_ != 0
                || way.ref_index_ != 0
                || way.int_ref_index_ != 0,
        );
        e.set_turn_channel(!infer_turn_channels && way.turn_channel() && !way.link());
        e.fwd_access = 0;
        e.rev_access = 0;
        if way.use_() == Use::EmergencyAccess {
            return e;
        }
        let modes = [
            (way.auto_forward(), way.auto_backward(), K_AUTO_ACCESS),
            (way.truck_forward(), way.truck_backward(), K_TRUCK_ACCESS),
            (way.bus_forward(), way.bus_backward(), K_BUS_ACCESS),
            (way.moped_forward(), way.moped_backward(), K_MOPED_ACCESS),
            (
                way.motorcycle_forward(),
                way.motorcycle_backward(),
                K_MOTORCYCLE_ACCESS,
            ),
            (way.hov_forward(), way.hov_backward(), K_HOV_ACCESS),
            (way.taxi_forward(), way.taxi_backward(), K_TAXI_ACCESS),
        ];
        for (f, b, bit) in modes {
            if f {
                e.fwd_access |= bit;
            }
            if b {
                e.rev_access |= bit;
            }
        }
        e
    }
}

/// `Edge::operator<`, the ordering of a node's edges in `node_bundle::node_edges`.
pub fn edge_less(a: &Edge, b: &Edge) -> bool {
    if a.targetnode_ == b.targetnode_
        && a.sourcenode_ == b.sourcenode_
        && a.sourcenode_ == a.targetnode_
    {
        return false;
    }
    let d = a.driveforward();
    let od = b.driveforward();
    if d == od {
        if a.importance() == b.importance() {
            if a.has_names() == b.has_names() {
                a.llindex_ < b.llindex_
            } else {
                a.has_names() && !b.has_names()
            }
        } else {
            a.importance() < b.importance()
        }
    } else {
        d && !od
    }
}

/// A node record of `nodes.bin` (56 bytes).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Node {
    pub node: OSMNode,
    pub start_of: u32,
    pub end_of: u32,
    pub graph_id: GraphId,
    pub sort_key: u32,
    _pad: u32,
}

const _: () = assert!(std::mem::size_of::<Node>() == 56);

impl Node {
    pub fn new(
        node: OSMNode,
        start_of: u32,
        end_of: u32,
        graph_id: GraphId,
        sort_key: u32,
    ) -> Self {
        Self {
            node,
            start_of,
            end_of,
            graph_id,
            sort_key,
            _pad: 0,
        }
    }
    pub fn is_start(&self) -> bool {
        self.start_of != u32::MAX
    }
    pub fn is_end(&self) -> bool {
        self.end_of != u32::MAX
    }
}

/// `node_bundle`: a node merged from its duplicates plus the edges that touch it, keyed like the
/// C++ `std::map<Edge, size_t>` (entries equivalent under [`edge_less`] are kept once, first
/// insert wins).
#[derive(Debug, Clone)]
pub struct NodeBundle {
    pub node: OSMNode,
    pub start_of: u32,
    pub end_of: u32,
    pub graph_id: GraphId,
    pub sort_key: u32,
    pub node_count: usize,
    pub link_count: usize,
    pub non_link_count: usize,
    pub driveforward_count: usize,
    pub node_edges: Vec<(Edge, usize)>,
}

impl NodeBundle {
    fn new(n: &Node) -> Self {
        Self {
            node: n.node,
            start_of: n.start_of,
            end_of: n.end_of,
            graph_id: n.graph_id,
            sort_key: n.sort_key,
            node_count: 0,
            link_count: 0,
            non_link_count: 0,
            driveforward_count: 0,
            node_edges: Vec::new(),
        }
    }

    /// `std::map::emplace` with the `Edge::operator<` ordering.
    pub fn insert_edge(&mut self, edge: Edge, idx: usize) {
        let pos = self
            .node_edges
            .partition_point(|(e, _)| edge_less(e, &edge));
        if let Some((e, _)) = self.node_edges.get(pos)
            && !edge_less(&edge, e)
        {
            return;
        }
        self.node_edges.insert(pos, (edge, idx));
    }

    fn add(&mut self, edge: Edge, edge_idx: u32) {
        self.insert_edge(edge, edge_idx as usize);
        let n = &mut self.node;
        n.set_link_edge(n.link_edge() || edge.link());
        n.set_ferry_edge(n.ferry_edge() || edge.drivable_ferry());
        n.set_shortlink(n.shortlink() || edge.shortlink());
    }

    fn count(&mut self, edge: &Edge) {
        if (edge.fwd_access & K_VEHICULAR_ACCESS) != 0
            || (edge.rev_access & K_VEHICULAR_ACCESS) != 0
        {
            let v = self.node.non_ferry_edge() || !edge.drivable_ferry();
            self.node.set_non_ferry_edge(v);
        }
        if edge.link() {
            self.link_count += 1;
        } else {
            self.non_link_count += 1;
        }
        if edge.driveforward() {
            self.driveforward_count += 1;
        }
    }
}

/// `collect_node_edges`: merges the duplicates of the node at `node_pos` and gathers its edges.
pub fn collect_node_edges(
    node_pos: usize,
    nodes: &Sequence<Node>,
    edges: &Sequence<Edge>,
) -> NodeBundle {
    let first = nodes.get(node_pos);
    let mut bundle = NodeBundle::new(&first);
    let osmid = bundle.node.osmid_;
    let end = nodes.size();
    let mut itr = node_pos;
    while itr < end {
        let node = nodes.get(itr);
        if node.node.osmid_ != osmid {
            break;
        }
        bundle.node_count += 1;
        if node.is_start() {
            let mut edge = edges.get(node.start_of as usize);
            edge.set_driveforward((edge.fwd_access & K_AUTO_ACCESS) != 0);
            bundle.add(edge, node.start_of);
            if edge.driveforward() || (edge.rev_access & K_AUTO_ACCESS) != 0 {
                let v = bundle.node.non_link_edge() || !edge.link();
                bundle.node.set_non_link_edge(v);
            }
            bundle.count(&edge);
        }
        if node.is_end() {
            let mut edge = edges.get(node.end_of as usize);
            edge.set_driveforward((edge.rev_access & K_AUTO_ACCESS) != 0);
            bundle.add(edge, node.end_of);
            if (edge.fwd_access & K_AUTO_ACCESS) != 0 || edge.driveforward() {
                let v = bundle.node.non_link_edge() || !edge.link();
                bundle.node.set_non_link_edge(v);
            }
            bundle.count(&edge);
        }
        itr += 1;
    }
    bundle
}

/// Total order helper used where the C++ compares `Edge`s via `std::map` keys.
pub fn edge_cmp(a: &Edge, b: &Edge) -> Ordering {
    if edge_less(a, b) {
        Ordering::Less
    } else if edge_less(b, a) {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}
