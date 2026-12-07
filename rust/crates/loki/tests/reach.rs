//! Port of `test/reach.cc` plus synthetic-tile checks of the conservative expansion.

#![allow(clippy::cast_precision_loss)]

mod common;

use std::sync::{Arc, Mutex};

use baldr::{GraphId, K_ALL_ACCESS, K_AUTO_ACCESS};
use graph_reader::GraphReader;
use loki::reach::{DirectedReach, K_INBOUND, K_OUTBOUND, Reach, ReachExpansion, ReachVisitor};
use midgard::PointLL;
use proto::Location;
use sif::CostPtr;

use common::{EdgeSpec, GraphSpec, TestCost};

fn costing() -> CostPtr {
    TestCost::ptr(u32::from(K_AUTO_ACCESS))
}

fn edge_between(reader: &GraphReader, a: PointLL, b: PointLL) -> (GraphId, baldr::DirectedEdge) {
    let from = common::node_id(reader, &a);
    let to = common::node_id(reader, &b);
    let tile = reader.get_graph_tile(from).unwrap();
    let node = *tile.node(from.id() as usize).unwrap();
    for i in 0..node.edge_count() {
        let e = *tile.directededge((node.edge_index() + i) as usize).unwrap();
        if e.endnode() == to {
            return (
                GraphId::new(from.tileid(), from.level(), node.edge_index() + i),
                e,
            );
        }
    }
    panic!("no edge");
}

/// A chain of `n` nodes.
fn chain(n: usize) -> (GraphReader, Vec<PointLL>) {
    let nodes: Vec<PointLL> = (0..n)
        .map(|i| PointLL::new(5.1 + i as f64 * 0.001, 52.1))
        .collect();
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    for i in 1..n {
        spec.road(i - 1, i, "");
    }
    (common::build(&spec), nodes)
}

#[test]
fn reach_chain() {
    let (reader, nodes) = chain(10);
    let (id, edge) = edge_between(&reader, nodes[4], nodes[5]);
    let mut reach = Reach::new();
    // every node of the chain is reachable both ways
    assert_eq!(
        reach.reach(&edge, id, 50, &reader, &costing(), K_INBOUND | K_OUTBOUND),
        DirectedReach::new(10, 10)
    );
    // the limit caps it
    assert_eq!(
        reach.reach(&edge, id, 5, &reader, &costing(), K_INBOUND | K_OUTBOUND),
        DirectedReach::new(5, 5)
    );
    // no reach is needed
    assert_eq!(
        reach.reach(&edge, id, 0, &reader, &costing(), K_INBOUND | K_OUTBOUND),
        DirectedReach::default()
    );
    // only one direction asked for
    assert_eq!(
        reach.reach(&edge, id, 50, &reader, &costing(), K_OUTBOUND),
        DirectedReach::new(10, 1)
    );
}

#[test]
fn reach_one_way_dead_end() {
    // a -> b is one way into a dead end b: no way out of b
    let nodes = vec![
        PointLL::new(5.1, 52.1),
        PointLL::new(5.101, 52.1),
        PointLL::new(5.102, 52.1),
    ];
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    spec.road(0, 1, "");
    spec.edges.push(EdgeSpec::new(1, 2));
    spec.edges.push(EdgeSpec::new(2, 1).access(0));
    let reader = common::build(&spec);
    let (id, edge) = edge_between(&reader, nodes[1], nodes[2]);
    let mut reach = Reach::new();
    let r = reach.reach(&edge, id, 50, &reader, &costing(), K_INBOUND | K_OUTBOUND);
    assert_eq!(r.outbound, 1);
    assert_eq!(r.inbound, 2);
    // the opposing edge is not accessible at all
    let (opp_id, opp) = edge_between(&reader, nodes[2], nodes[1]);
    assert_eq!(
        reach.reach(
            &opp,
            opp_id,
            50,
            &reader,
            &costing(),
            K_INBOUND | K_OUTBOUND
        ),
        DirectedReach::default()
    );
}

/// Records how the exact expansion is driven and reports `nodes` expanded nodes.
struct FakeDijkstras {
    nodes: u32,
    calls: Arc<Mutex<Vec<bool>>>,
}

impl ReachExpansion for FakeDijkstras {
    fn compute(
        &mut self,
        locations: &[Location],
        reader: &GraphReader,
        _costing: &CostPtr,
        forward: bool,
        visitor: &mut dyn ReachVisitor,
    ) {
        self.calls.lock().unwrap().push(forward);
        let edges = &locations[0].correlation.as_ref().unwrap().edges;
        let tile = reader
            .get_graph_tile(GraphId::from_value(edges[0].graph_id))
            .unwrap();
        for i in 0..self.nodes.min(tile.header().nodecount()) {
            if !visitor.should_expand() {
                break;
            }
            visitor.expanding_node(&tile, i);
        }
    }
}

#[test]
fn reach_exact_retries_short_directions() {
    let (reader, nodes) = chain(3);
    let (id, edge) = edge_between(&reader, nodes[0], nodes[1]);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let mut reach = Reach::new().with_exact_expansion(Box::new(FakeDijkstras {
        nodes: 2,
        calls: calls.clone(),
    }));
    // the chain only has 3 nodes, the exact expansion runs both ways (`direction | kOutbound`)
    let r = reach.reach(&edge, id, 50, &reader, &costing(), K_INBOUND | K_OUTBOUND);
    assert_eq!(*calls.lock().unwrap(), vec![true, false]);
    assert_eq!(r, DirectedReach::new(3, 3));
    // the limit is met by the simple expansion so no retry
    calls.lock().unwrap().clear();
    let r = reach.reach(&edge, id, 2, &reader, &costing(), K_INBOUND | K_OUTBOUND);
    assert!(calls.lock().unwrap().is_empty());
    assert_eq!(r, DirectedReach::new(2, 2));
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn reach_check_all_reach() {
    // every edge of utrecht: non zero reach needs auto access, inbound-only reach means a dead
    // end begin node and outbound-only reach a dead end end node
    let reader = common::utrecht_reader();
    let costing = sif::CostFactory::default()
        .create_type(proto::costing::Type::Auto)
        .unwrap();
    let mut reach_finder = Reach::new();
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        for i in 0..tile.header().directededgecount() {
            let edge_id = GraphId::new(tile_id.tileid(), tile_id.level(), i);
            let edge = *tile.directededge(i as usize).unwrap();
            let reach = reach_finder.reach(
                &edge,
                edge_id,
                50,
                &reader,
                &costing,
                K_INBOUND | K_OUTBOUND,
            );
            let begin = reader.get_begin_node_id(&edge, &mut Some(tile.clone()));
            let begin_node = reader.nodeinfo(begin, &mut None).unwrap();
            let end_node = reader.nodeinfo(edge.endnode(), &mut None).unwrap();
            let auto = u32::from(K_AUTO_ACCESS);
            assert!(
                !((reach.outbound > 0 || reach.inbound > 0)
                    && (edge.forwardaccess() & auto) == 0
                    && (edge.reverseaccess() & auto) == 0),
                "This edge should have 0 reach as its not accessible: {}",
                edge_id.value
            );
            assert!(
                !(reach.inbound == 0 && reach.outbound > 0 && costing.allowed_node(&begin_node)),
                "Only outbound reach should mean an edge that leaves a dead end: {}",
                edge_id.value
            );
            assert!(
                !(reach.inbound > 0 && reach.outbound == 0 && costing.allowed_node(&end_node)),
                "Only inbound reach should mean an edge that enters a dead end: {}",
                edge_id.value
            );
        }
    }
    let _ = K_ALL_ACCESS;
}
