//! Port of `transition_misscount` of `test/reach.cc` (it builds its graph with gurka).

use gurka::detail::map_to_coordinates_default;
use gurka::{Nodes, Relations, buildtiles, find_edge_by_nodes};
use loki::reach::{K_INBOUND, K_OUTBOUND, Reach};
use thor::dijkstras::DijkstrasReach;

#[test]
fn reach_transition_misscount() {
    let ascii_map = r"
      b--c--d
      |  |  |
      |  |  |
      a--f--e
      |  |  |
      |  |  |
      g--h--i
    ";
    let mut ways = gurka::Ways::new();
    ways.insert(
        "abcdefaghie".into(),
        gurka::tags! {"highway" => "residential"},
    );
    ways.insert("cfh".into(), gurka::tags! {"highway" => "tertiary"});

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/wrong_reach",
    );

    let costing = sif::costing::CostFactory::default()
        .create_type(proto::costing::Type::Auto)
        .unwrap();

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let (id, edge) = find_edge_by_nodes(&reader, &map.nodes, "a", "f");

    // C++ `Reach` is a `thor::Dijkstras`, so its exact retry expansion is always available
    let reach = Reach::new()
        .with_exact_expansion(Box::new(DijkstrasReach::default()))
        .reach(&edge, id, 50, &reader, &costing, K_INBOUND | K_OUTBOUND);

    // all edges should have the same in/outbound reach
    assert_eq!(reach.inbound, reach.outbound);

    // they all should be 7. there are only 5 obvious graph nodes above but we insert 2 more
    // at d and g because the path the way makes loops back on itself
    assert_eq!(reach.inbound, 7);
    assert_eq!(reach.outbound, 7);
}
