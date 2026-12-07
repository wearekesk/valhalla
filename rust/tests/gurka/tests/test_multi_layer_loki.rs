//! Port of `test/gurka/test_multi_layer_loki.cc`.

use std::collections::HashMap;
use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use proto::options::Action;

struct Waypoint {
    node: &'static str,
    preferred_layer: Option<i8>,
}

fn wp(node: &'static str, preferred_layer: Option<i8>) -> Waypoint {
    Waypoint {
        node,
        preferred_layer,
    }
}

fn multi_layer_loki() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
                          A
                          H
                          |
                          |
                          B-------E
                          |       |
                          |       |
                          I       |
                          C       |
                          |       |
                          |       |
                          D-------F
                          |
                          |
                          G
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway"},
            "BE" => {"highway" => "motorway"},
            "EF" => {"highway" => "motorway"},
            "FD" => {"highway" => "motorway"},
            "HI" => {"highway" => "motorway", "layer" => "-1"},
            "ID" => {"highway" => "motorway", "layer" => "-1"},
            "DG" => {"highway" => "motorway"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_multi_layer_loki",
            Vec::<(String, String)>::new(),
        )
    })
}

fn route(waypoints: &[Waypoint]) -> proto::Api {
    let mut nodes = Vec::new();
    let mut options = HashMap::new();
    for (index, wp) in waypoints.iter().enumerate() {
        nodes.push(wp.node);
        if let Some(layer) = wp.preferred_layer {
            options.insert(
                format!("/locations/{index}/preferred_layer"),
                layer.to_string(),
            );
            options.insert(format!("/locations/{index}/radius"), "1".to_owned());
        }
    }
    do_action_waypoints(
        Action::Route,
        multi_layer_loki(),
        &nodes,
        "auto",
        &options,
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn multi_layer_loki_test_multilevel_loki() {
    let mut result = route(&[wp("B", Some(-1)), wp("G", None)]);
    gurka::assert::osrm::expect_steps(&mut result, &["HI"], true, "routes");

    let mut result = route(&[wp("B", Some(0)), wp("G", None)]);
    gurka::assert::osrm::expect_steps(&mut result, &["BE", "EF", "FD", "DG"], true, "routes");
    let mut result = route(&[wp("B", None), wp("G", None)]);
    gurka::assert::osrm::expect_steps(&mut result, &["HI"], true, "routes");
}

#[test]
fn multi_layer_loki_test_no_matching_layer() {
    let mut result = route(&[wp("E", Some(-1)), wp("G", None)]);
    gurka::assert::osrm::expect_steps(&mut result, &["EF", "FD", "DG"], true, "routes");
}
