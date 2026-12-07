//! Port of `test/gurka/test_costing_type_blind.cc`.

use gurka::assert::raw::expect_instructions_at_maneuver_index;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, Ways, buildtiles, do_action_waypoints};
use proto::options::Action;

fn blind_route(map: &Map) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &["A", "D"],
        "pedestrian",
        [("/costing_options/pedestrian/type", "blind")],
        None,
        None,
        "break",
        None,
    )
}

fn build(ascii_map: &str, ways: &Ways, nodes: &Nodes, workdir: &str) -> Map {
    let layout = map_to_coordinates_default(ascii_map, 50.0);
    buildtiles(&layout, ways, nodes, &Relations::new(), workdir)
}

// Make sure we get instructions for passing a bridge
#[test]
fn costing_type_blind_bridge() {
    let ascii_map = r"
        A---B-------C---D
    ";
    let ways = gurka::ways! {
        "AB" => {"name" => "normal street", "highway" => "footway"},
        "BC" => {"name" => "", "highway" => "footway", "bridge" => "yes"},
        "CD" => {"name" => "normal street", "highway" => "footway"},
    };

    let map = build(
        ascii_map,
        &ways,
        &Nodes::new(),
        "test/data/costing_type_blind_bridge",
    );
    let result = blind_route(&map);

    // Verify instructions for start and end maneuvers
    expect_instructions_at_maneuver_index(
        &result,
        1,
        "Continue on the bridge.",
        "",
        "Continue on the bridge.",
        "Continue on the bridge.",
        "Continue for 400 meters.",
    );
}

// Make sure we get instructions for passing a tunnel
#[test]
fn costing_type_blind_tunnel() {
    let ascii_map = r"
        A---B-------C---D
    ";
    let ways = gurka::ways! {
        "AB" => {"name" => "normal street", "highway" => "footway"},
        "BC" => {"name" => "", "highway" => "footway", "tunnel" => "yes"},
        "CD" => {"name" => "normal street", "highway" => "footway"},
    };

    let map = build(
        ascii_map,
        &ways,
        &Nodes::new(),
        "test/data/costing_type_blind_tunnel",
    );
    let result = blind_route(&map);

    // Verify instructions for start and end maneuvers
    expect_instructions_at_maneuver_index(
        &result,
        1,
        "Continue on the tunnel.",
        "",
        "Continue on the tunnel.",
        "Continue on the tunnel.",
        "Continue for 400 meters.",
    );
}

// Make sure we get instructions for passing a traffic sign
#[test]
fn costing_type_blind_traffic_signal() {
    let ascii_map = r"
            E
            |
        A---B-------C---D
            |
            F
    ";
    let ways = gurka::ways! {
        "AB" => {"name" => "normal street", "highway" => "footway"},
        "BC" => {"name" => "", "highway" => "footway"},
        "CD" => {"name" => "normal street", "highway" => "footway"},
        "BE" => {"name" => "crossing street", "highway" => "secondary"},
        "BF" => {"name" => "crossing street", "highway" => "secondary"},
    };

    let nodes = gurka::nodes! {"B" => {"highway" => "traffic_signals"}};

    let map = build(
        ascii_map,
        &ways,
        &nodes,
        "test/data/costing_type_blind_traffic_sign",
    );
    let result = blind_route(&map);

    // Verify instructions for start and end maneuvers
    expect_instructions_at_maneuver_index(
        &result,
        1,
        "Pass traffic signals on crossing street.",
        "",
        "",
        "Pass traffic signals on crossing street.",
        "",
    );
}

#[test]
fn costing_type_blind_bollard() {
    let ascii_map = r"
        A---B-------C---D
    ";
    let ways = gurka::ways! {
        "AB" => {"name" => "normal street", "highway" => "footway"},
        "BC" => {"name" => "normal street", "highway" => "footway"},
        "CD" => {"name" => "normal street", "highway" => "footway"},
    };

    let nodes = gurka::nodes! {"B" => {"barrier" => "bollard"}};

    let map = build(
        ascii_map,
        &ways,
        &nodes,
        "test/data/costing_type_blind_bollard",
    );
    let result = blind_route(&map);

    // Verify instructions for start and end maneuvers
    expect_instructions_at_maneuver_index(
        &result,
        1,
        "Pass the bollards.",
        "",
        "",
        "Pass the bollards.",
        "",
    );
}
