//! Port of `test/gurka/test_deadend_barrier.cc`.

use gurka::assert::raw::expect_path;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, buildtiles, do_action_waypoints};
use proto::options::Action;

const GATES: [&str; 4] = ["gate", "yes", "lift_gate", "swing_gate"];
const BOLLARDS: [&str; 3] = ["bollard", "block", "cycle_barrier"];

fn layout_and_ways() -> (NodeLayout, Ways) {
    let gridsize = 100.0;

    let ascii_map = r"
       A-----1----B
    ";

    let layout = map_to_coordinates_default(ascii_map, gridsize);

    let ways = gurka::ways! {
        "A1" => {"highway" => "primary"},
        "1B" => {"highway" => "primary"},
    };
    (layout, ways)
}

fn build(nodes: &Nodes, workdir: &str) -> Map {
    let (layout, ways) = layout_and_ways();
    buildtiles(&layout, &ways, nodes, &Relations::new(), workdir)
}

fn route(map: &Map, costing: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &["A", "B"],
        costing,
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    )
}

/// The C++ `try { route; expect_path({"Unexpected path found"}) } catch (runtime_error)`: a
/// found path fails the test, an error must be "No path could be found for input".
fn expect_no_path(map: &Map, costing: &str) {
    let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| route(map, costing)));
    match attempt {
        Ok(result) => expect_path(&result, &["Unexpected path found"], ""),
        Err(payload) => {
            let what = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or_default();
            assert_eq!(what, "No path could be found for input");
        }
    }
}

#[test]
fn deadend_barrier_denied_access() {
    for barrier in GATES.iter().chain(&BOLLARDS) {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier, "access" => "no"},
        };
        let map = build(&nodes, "test/data/deadend_barrier_no_access");
        expect_no_path(&map, "auto");
    }
}

#[test]
fn deadend_barrier_allowed_access() {
    for barrier in GATES.iter().chain(&BOLLARDS) {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier, "access" => "yes"},
        };
        let map = build(&nodes, "test/data/deadend_barrier_allowed_access");
        let result = route(&map, "auto");
        expect_path(&result, &["A1", "1B"], "");
    }
}

#[test]
fn deadend_barrier_private_access() {
    for barrier in GATES.iter().chain(&BOLLARDS) {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier, "access" => "private"},
        };
        let map = build(&nodes, "test/data/deadend_barrier_private_access");

        // auto
        let result = route(&map, "auto");
        expect_path(&result, &["A1", "1B"], "");

        // pedestrian
        let result = route(&map, "pedestrian");
        expect_path(&result, &["A1", "1B"], "");
    }
}

#[test]
fn gate_barrier_no_info_barrier_access() {
    for barrier in GATES {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier},
        };
        let map = build(&nodes, "test/data/deadend_gate_no_info_access");
        let result = route(&map, "auto");
        expect_path(&result, &["A1", "1B"], "");
    }
}

#[test]
fn gate_barrier_bike_restricted() {
    for barrier in GATES {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier, "bicycle" => "no"},
        };
        let map = build(&nodes, "test/data/deadend_gate_bike_restricted_barrier");

        // auto
        let result = route(&map, "auto");
        expect_path(&result, &["A1", "1B"], "");

        // bicycle
        expect_no_path(&map, "bicycle");
    }
}

#[test]
fn gate_barrier_bike_allowed_no_other_information() {
    for barrier in GATES {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier, "bicycle" => "yes"},
        };
        let map = build(&nodes, "test/data/deadend_gate_bike_allowed_barrier");

        // auto
        let result = route(&map, "auto");
        expect_path(&result, &["A1", "1B"], "");

        // bicycle
        let result = route(&map, "bicycle");
        expect_path(&result, &["A1", "1B"], "");
    }
}

#[test]
fn bollard_barrier_no_info_barrier_access() {
    for barrier in BOLLARDS {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier},
        };
        let map = build(&nodes, "test/data/deadend_bollard_no_info_access");
        expect_no_path(&map, "auto");

        let result = route(&map, "pedestrian");
        expect_path(&result, &["A1", "1B"], "");
    }
}

#[test]
fn bollard_barrier_bike_restricted() {
    for barrier in BOLLARDS {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier, "bicycle" => "no"},
        };
        let map = build(
            &nodes,
            "test/data/deadend_bollarrd_bike_restricted_barrier",
        );

        // auto
        expect_no_path(&map, "auto");

        // bicycle
        expect_no_path(&map, "bicycle");
    }
}

#[test]
fn bollard_barrier_bike_allowed_no_other_information() {
    for barrier in BOLLARDS {
        let nodes = gurka::nodes! {
            "1" => {"barrier" => barrier, "bicycle" => "yes"},
        };
        let map = build(&nodes, "test/data/deadend_bollard_bike_allowed_barrier");

        // auto
        expect_no_path(&map, "auto");

        // bicycle
        let result = route(&map, "bicycle");
        expect_path(&result, &["A1", "1B"], "");
    }
}
