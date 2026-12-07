//! Port of `test/gurka/test_tagged_values.cc`.

use std::sync::OnceLock;

use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, NodeLayout, Nodes, Relations, buildtiles_with, find_edge_by_nodes};
use proto::options::{Action, Format};
use proto::tagged_value::Type as TaggedValueType;

struct TaggedValues {
    map: Map,
    layout: NodeLayout,
}

fn fixture() -> &'static TaggedValues {
    static SUITE: OnceLock<TaggedValues> = OnceLock::new();
    SUITE.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
                          A
                          |
                          |
                          B         E----F
                          | \      /
                          |  C----D
                          G
                          |
                          |
                          H
    ";

        // TODO: does the graphparser make sure we dont ever try to set layer to 0 since its the
        // default
        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway"},
            "BC" => {
                "highway" => "motorway",
                "layer" => "-3",
                "tunnel" => "yes",
                "tunnel:name" => "Fort McHenry Tunnel",
            },
            "CD" => {
                "highway" => "motorway",
                "layer" => "-2",
                "tunnel" => "yes",
                "tunnel:name" => "Fort McHenry Tunnel",
            },
            "DE" => {
                "highway" => "motorway",
                "layer" => "-1",
                "tunnel" => "yes",
                "tunnel:name" => "Fort McHenry Tunnel",
            },
            "EF" => {"highway" => "motorway"},
            "BG" => {"highway" => "motorway", "layer" => "2"},
            "GH" => {"highway" => "motorway"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        // the C++ build_config `{{}}` overrides nothing, not even the default concurrency
        let map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_tagged_values",
            Vec::<(&str, &str)>::new(),
        );
        TaggedValues { map, layout }
    })
}

fn route(map: &Map, waypoints: &[&str]) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

/// `leg.node(i).edge()`: the default edge when the node has none, like a protobuf getter.
fn edge(leg: &proto::TripLeg, i: usize) -> proto::trip_leg::Edge {
    leg.node[i].edge.clone().unwrap_or_default()
}

#[test]
fn tagged_values_layer() {
    let f = fixture();
    let graphreader = GraphReader::new(&f.map.config.get_child("mjolnir").unwrap()).unwrap();

    let get_layer = |from: &str, to: &str| {
        let edge_id = find_edge_by_nodes(&graphreader, &f.layout, from, to).0;
        let mut tile = None;
        graphreader
            .edgeinfo(edge_id, &mut tile)
            .unwrap()
            .layer()
            .unwrap()
    };
    assert_eq!(get_layer("A", "B"), 0);
    assert_eq!(get_layer("B", "C"), -3);
    assert_eq!(get_layer("C", "D"), -2);
    assert_eq!(get_layer("D", "E"), -1);
    assert_eq!(get_layer("B", "G"), 2);
}

fn layer_value(layer: i8) -> Vec<u8> {
    vec![layer.to_ne_bytes()[0]]
}

#[test]
fn tagged_values_tunnel() {
    let f = fixture();
    let result = route(&f.map, &["A", "F"]);

    let routes = &result.trip.as_ref().unwrap().routes;
    assert_eq!(routes[0].legs.len(), 1);
    let leg = &routes[0].legs[0];
    assert!(!edge(leg, 0).tunnel);

    for (i, layer) in [(1, -3i8), (2, -2), (3, -1)] {
        let e = edge(leg, i);
        assert!(e.tunnel);
        assert_eq!(e.tagged_value[0].r#type(), TaggedValueType::KLayer);
        assert_eq!(e.tagged_value[0].value, layer_value(layer));
        assert_eq!(e.tagged_value[1].r#type(), TaggedValueType::KTunnel);
        assert_eq!(e.tagged_value[1].value, b"Fort McHenry Tunnel".to_vec());
    }

    assert!(!edge(leg, 4).tunnel);

    assert!(!edge(leg, 5).tunnel);
}

#[test]
fn tagged_values_no_tunnel() {
    let f = fixture();
    let result = route(&f.map, &["A", "H"]);

    let routes = &result.trip.as_ref().unwrap().routes;
    assert_eq!(routes[0].legs.len(), 1);
    let leg = &routes[0].legs[0];
    assert!(!edge(leg, 0).tunnel);
    assert!(!edge(leg, 1).tunnel);
    assert!(!edge(leg, 2).tunnel);
}

#[test]
fn tagged_values_test_taking_tunnel() {
    let f = fixture();
    let mut result = route(&f.map, &["A", "F"]);
    let d = gurka::convert_to_json(&mut result, Format::Osrm).unwrap();

    let steps = d["routes"][0]["legs"][0]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 6);

    let intersections = |i: usize| steps[i]["intersections"].as_array().unwrap();

    // First step AB has no tunnels
    for intersection in intersections(0) {
        assert!(intersection.get("tunnel_name").is_none());
        assert_eq!(intersection["classes"][0], "motorway");
    }

    // Second, third and fourth steps BC, CD, DE are tunnel
    for step_index in 1..=3 {
        for intersection in intersections(step_index) {
            assert!(intersection.get("tunnel_name").is_some());
            assert_eq!(intersection["tunnel_name"], "Fort McHenry Tunnel");
            assert_eq!(intersection["classes"][0], "tunnel");
            assert_eq!(intersection["classes"][1], "motorway");
        }
    }

    // Fifth step EF is not tunnel
    for intersection in intersections(4) {
        assert!(intersection.get("tunnel_name").is_none());
        assert_eq!(intersection["classes"][0], "motorway");
    }

    // Sixth step is arrival
    for intersection in intersections(5) {
        assert!(intersection.get("tunnel_name").is_none());
    }
}

#[test]
fn tagged_values_test_bypass_tunnel() {
    let f = fixture();
    let mut result = route(&f.map, &["A", "H"]);
    let d = gurka::convert_to_json(&mut result, Format::Osrm).unwrap();

    for route in d["routes"].as_array().unwrap() {
        for leg in route["legs"].as_array().unwrap() {
            for step in leg["steps"].as_array().unwrap() {
                for intersection in step["intersections"].as_array().unwrap() {
                    assert!(intersection.get("tunnel_name").is_none());
                }
            }
        }
    }
}

// Test that we can create tiles that store osm node ids for all nodes used
#[test]
fn tagged_values_standalone_test_osm_node_ids() {
    let gridsize = 50.0;

    let ascii_map = r"
      ABCDEFG---HIJKLMNOP---QRSTUV---WXYZ
  ";
    let ways = gurka::ways! {
        "ABCDEFG" => {"highway" => "primary"},
        "GH" => {"highway" => "primary"},
        "HIJKLMNOP" => {"highway" => "primary"},
        "PQ" => {"highway" => "primary"},
        "QRSTUV" => {"highway" => "primary"},
        "VW" => {"highway" => "primary"},
        "WXYZ" => {"highway" => "primary"},
    };
    let nodes = gurka::nodes! {
        "A" => {"osm_id" => "987653"},
        "B" => {"osm_id" => "987654"},
        "C" => {"osm_id" => "987655"},
        "D" => {"osm_id" => "987656"},
        "E" => {"osm_id" => "987657"},
        "F" => {"osm_id" => "3"},
        "G" => {"osm_id" => "789"},
        "H" => {"osm_id" => "98765432"},
        "I" => {"osm_id" => "98765431"},
        "J" => {"osm_id" => "98765430"},
        "K" => {"osm_id" => "98765429"},
        "L" => {"osm_id" => "98765428"},
        "M" => {"osm_id" => "300"},
        "N" => {"osm_id" => "987661"},
        "O" => {"osm_id" => "400"},
        "P" => {"osm_id" => "987662"},
        "Q" => {"osm_id" => "500000"},
        "R" => {"osm_id" => "987663"},
        "S" => {"osm_id" => "600"},
        "T" => {"osm_id" => "987664"},
        "U" => {"osm_id" => "700"},
        "V" => {"osm_id" => "987665"},
        "W" => {"osm_id" => "800000"},
        "X" => {"osm_id" => (u64::MAX - 1).to_string()},
        "Y" => {"osm_id" => u64::MAX.to_string()},
        "Z" => {"osm_id" => "1"},
    };

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = buildtiles_with(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/gurka_tagged_value_osm_node_ids",
        [("mjolnir.keep_all_osm_node_ids", "true")],
    );

    // check that all nodes have correct ids
    let graph_reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    for w in ways.keys() {
        let first = &w[..1];
        let last = &w[w.len() - 1..];
        let edge_id = find_edge_by_nodes(&graph_reader, &layout, first, last).0;
        let mut tile = None;
        let ei = graph_reader.edgeinfo(edge_id, &mut tile).unwrap();
        let ids = ei.osm_node_ids().unwrap();
        assert!(
            ids.len() == w.len(),
            "way {w} has {} OSM node ids, expected {}",
            ids.len(),
            w.len()
        );
        for (n, id) in w.chars().zip(&ids) {
            let osm_id = &nodes[&n.to_string()]["osm_id"];
            assert!(
                *osm_id == id.to_string(),
                "way {w} has OSM node id {id} which does not match expected {osm_id}"
            );
        }
    }
}
