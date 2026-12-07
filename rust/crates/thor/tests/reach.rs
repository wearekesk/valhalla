//! Port of `check_all_reach` of `test/reach.cc`. `loki::Reach` derives from `thor::Dijkstras`
//! and falls back to its exact expansion whenever the conservative one stays below the limit,
//! so the check needs thor's [`DijkstrasReach`].

mod common;

use baldr::{GraphId, K_AUTO_ACCESS};
use loki::reach::{K_INBOUND, K_OUTBOUND, Reach};
use thor::dijkstras::DijkstrasReach;

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn reach_check_all_reach() {
    // every edge of utrecht: non zero reach needs auto access, inbound-only reach means a dead
    // end begin node and outbound-only reach a dead end end node
    let reader = common::utrecht_reader();
    let costing = sif::CostFactory::default()
        .create_type(proto::costing::Type::Auto)
        .unwrap();
    let mut reach_finder = Reach::new().with_exact_expansion(Box::new(DijkstrasReach::default()));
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
}
