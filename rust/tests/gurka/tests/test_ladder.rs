//! Port of `test/gurka/test_ladder.cc`.

use baldr::{K_PEDESTRIAN_ACCESS, K_WHEELCHAIR_ACCESS, Use};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles, find_edge_by_nodes};
use proto::options::Action;
use proto::trip_leg::Use as TripLegUse;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn ladder_map(workdir: &str) -> Map {
    let ascii_map = r"
      A---B---C---D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "footway"},
        "BC" => {"highway" => "ladder"},
        "CD" => {"highway" => "footway"},
    };
    let layout = map_to_coordinates_default(ascii_map, 10.0);
    buildtiles(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        workdir,
    )
}

#[test]
fn ladder_pedestrian_access() {
    let map = ladder_map("test/data/gurka_ladder");

    let result = gurka::do_action_waypoints(
        Action::Route,
        &map,
        &["A", "D"],
        "pedestrian",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    );

    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], "");

    let nodes = &result.trip.as_ref().unwrap().routes[0].legs[0].node;
    let found_ladder = nodes.iter().any(|n| {
        n.edge
            .as_ref()
            .is_some_and(|e| e.r#use() == TripLegUse::KLadderUse)
    });
    assert!(found_ladder);

    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let (_, edge) = find_edge_by_nodes(&reader, &map.nodes, "B", "C");

    assert_eq!(edge.use_type(), Use::Ladder);
    assert_ne!(edge.forwardaccess() & u32::from(K_PEDESTRIAN_ACCESS), 0);
    assert_eq!(edge.forwardaccess() & u32::from(K_WHEELCHAIR_ACCESS), 0);
}

#[test]
fn ladder_wheelchair_access() {
    let map = ladder_map("test/data/gurka_ladder_wheelchair");

    let request = gurka::detail::build_valhalla_request(
        &["locations"],
        &[gurka::detail::to_lls(&map.nodes, &["A", "D"])],
        "pedestrian",
        [("/costing_options/pedestrian/type", "wheelchair")],
        "break",
    );
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    assert!(actor.route(&request, None, None).is_err());
}
