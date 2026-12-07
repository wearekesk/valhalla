//! Port of `test/gurka/test_node_type.cc`.

use std::sync::OnceLock;

use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles_with};
use proto::options::Action;
use proto::trip_leg::node::Type as NodeType;
use serde_json::Value;

const NO_OPTIONS: [(&str, &str); 0] = [];

const BUILD_CONFIG: [(&str, &str); 1] = [("mjolnir.data_processing.use_admin_db", "true")];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
                          A
                          |
                          |
                          B----E
                          |
                          |
                          C
                          |
                          |
                          D----F
  ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway"},
            "BC" => {"highway" => "motorway"},
            "CD" => {"highway" => "motorway"},
            "BE" => {"highway" => "motorway"},
            "DF" => {"highway" => "motorway"},
        };

        let nodes = gurka::nodes! {
            "B" => {"barrier" => "toll_booth"},
            "D" => {"highway" => "toll_gantry"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        buildtiles_with(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/gurka_node_type",
            BUILD_CONFIG,
        )
    })
}

#[test]
fn node_type_toll() {
    let map = map();
    let result = gurka::do_action_waypoints(
        Action::Route,
        map,
        &["A", "E"],
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    );

    let route = &result.trip.as_ref().unwrap().routes[0];
    assert_eq!(route.legs.len(), 1);
    let leg = &route.legs[0];
    assert_eq!(leg.node[1].r#type(), NodeType::KTollBooth); // AE

    let result = gurka::do_action_waypoints(
        Action::Route,
        map,
        &["A", "F"],
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    );
    let leg = &result.trip.as_ref().unwrap().routes[0].legs[0];
    assert_eq!(leg.node[3].r#type(), NodeType::KTollGantry); // AF
}

/// The osrm route between two nodes through a fresh actor, parsed.
fn osrm_route(from: &str, to: &str) -> Value {
    let map = map();
    let locations = format!(
        r#"{{"lon":{:.6},"lat":{:.6}}},{{"lon":{:.6},"lat":{:.6}}}"#,
        map.nodes[from].lng(),
        map.nodes[from].lat(),
        map.nodes[to].lng(),
        map.nodes[to].lat()
    );

    let reader =
        std::sync::Arc::new(GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let json = actor
        .route(
            &format!(r#"{{"costing":"auto","format":"osrm","locations":[{locations}]}}"#),
            None,
            None,
        )
        .unwrap();

    // get the osrm json
    serde_json::from_slice(&json).expect("osrm json")
}

/// Every `toll_collection` type in the intersections of the osrm route.
fn toll_collection_types(d: &Value) -> Vec<Value> {
    let mut types = Vec::new();
    for route in d["routes"].as_array().unwrap() {
        for leg in route["legs"].as_array().unwrap() {
            for step in leg["steps"].as_array().unwrap() {
                for intersection in step["intersections"].as_array().unwrap() {
                    if let Some(tc) = intersection.get("toll_collection") {
                        assert!(tc.is_object());
                        assert!(tc["type"].is_string());
                        types.push(tc["type"].clone());
                    }
                }
            }
        }
    }
    types
}

#[test]
fn node_type_test_toll_response() {
    let d = osrm_route("A", "E");
    for t in toll_collection_types(&d) {
        assert_eq!(t, "toll_booth");
        assert_ne!(t, "toll_gantry");
    }
}

#[test]
fn node_type_test_toll_response2() {
    let d = osrm_route("C", "F");
    for t in toll_collection_types(&d) {
        assert_ne!(t, "toll_booth");
        assert_eq!(t, "toll_gantry");
    }
}
