//! Port of `test/gurka/test_stopimpact.cc`.

use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{NodeLayout, Relations, buildtiles, find_edge_by_nodes};

/// The stop impact of the transition `from_node -> via_node -> to_node`.
fn get_stop_impact(
    reader: &GraphReader,
    nodes: &NodeLayout,
    from_node: &str,
    via_node: &str,
    to_node: &str,
) -> u32 {
    let (_, inbound_edge) = find_edge_by_nodes(reader, nodes, from_node, via_node);
    let (_, outbound_edge) = find_edge_by_nodes(reader, nodes, via_node, to_node);
    outbound_edge.stopimpact(inbound_edge.opp_local_idx())
}

fn build(ascii_map: &str, ways: &gurka::Ways, workdir: &str) -> (gurka::Map, GraphReader) {
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        workdir,
    );
    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    (map, reader)
}

#[test]
fn stop_impact_motorway_way_change_no_intersection() {
    let ascii_map = r"
      A-----------B-----------C
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "oneway" => "yes"},
        "BC" => {"highway" => "motorway", "oneway" => "yes"},
    };
    let (map, reader) = build(ascii_map, &ways, "test/data/gurka_stopimpact_motorway");
    assert_eq!(get_stop_impact(&reader, &map.nodes, "A", "B", "C"), 0);
}

#[test]
fn stop_impact_residential_way_change_no_intersection() {
    let ascii_map = r"
      A-----------B-----------C
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
    };
    let (map, reader) = build(ascii_map, &ways, "test/data/gurka_stopimpact_residential");
    assert_eq!(get_stop_impact(&reader, &map.nodes, "A", "B", "C"), 0);
}

#[test]
fn stop_impact_real_intersection() {
    let ascii_map = r"
               D        F
               |        |
      A--------B--------C
               |        |
               E        G
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "BD" => {"highway" => "cycleway"},
        "BE" => {"highway" => "cycleway"},
        "CF" => {"highway" => "residential"},
        "CG" => {"highway" => "residential"},
    };
    let (map, reader) = build(ascii_map, &ways, "test/data/gurka_stopimpact_intersection");
    assert_eq!(get_stop_impact(&reader, &map.nodes, "A", "B", "C"), 0);
    // Some positive stopimpact expected
    assert!(get_stop_impact(&reader, &map.nodes, "D", "B", "E") > 0);
    assert!(get_stop_impact(&reader, &map.nodes, "F", "C", "G") > 0);
}

#[test]
fn stop_impact_real_intersection_same_road_class() {
    let ascii_map = r"
               D
               |
      A--------B--------C
               |
               E
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "BD" => {"highway" => "residential"},
        "BE" => {"highway" => "residential"},
    };
    let (map, reader) = build(
        ascii_map,
        &ways,
        "test/data/gurka_stopimpact_intersection_same_roadclass",
    );
    assert!(get_stop_impact(&reader, &map.nodes, "A", "B", "C") > 0);
    assert!(get_stop_impact(&reader, &map.nodes, "D", "B", "E") > 0);
}

#[test]
fn stop_impact_one_way_cross_street() {
    let ascii_map = r"
      A-----------B-----------C
                  |
                  D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "BD" => {"highway" => "residential", "oneway" => "yes"},
    };
    let (map, reader) = build(ascii_map, &ways, "test/data/gurka_stopimpact_oneway_cross");
    // It isn't clear that this _should_ be true - in fact A-B-C could probably have 0 stopimpact;
    // this test is to verify existing behavior hasn't changed.
    assert!(get_stop_impact(&reader, &map.nodes, "A", "B", "C") > 0);
}
