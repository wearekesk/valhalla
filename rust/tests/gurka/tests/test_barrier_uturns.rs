//! Port of `test/gurka/test_barrier_uturns.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Relations, buildtiles};
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
  A----B----C
       1    |
       D    /
       |   /
       E--F";

        // BD and BE are oneways that lead away, and toward the main road A-B-C
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary"},
            "BD" => {"highway" => "primary"},
            "DE" => {"highway" => "primary"},
            "EF" => {"highway" => "primary"},
            "CF" => {"highway" => "primary"},
        };
        let nodes = gurka::nodes! {"D" => {"barrier" => "fence", "access" => "no"}};
        let layout = map_to_coordinates_default(ascii_map, 25.0);

        buildtiles(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/break_through",
        )
    })
}

#[test]
fn barrier_uturns_break_waypoint() {
    // Check with type="break" for middle waypoint (the default)
    let result1 = gurka::do_action_waypoints(
        Action::Route,
        map(),
        &["A", "1", "F"],
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    );
    gurka::assert::raw::expect_path(&result1, &["AB", "BD", "BD", "BC", "CF"], "");
}

#[test]
fn barrier_uturns_break_thruough_waypoint_into_barrier() {
    // Check with type="break_through" for middle waypoint
    let result1 = gurka::do_action_waypoints(
        Action::Route,
        map(),
        &["A", "1", "F"],
        "auto",
        [("/locations/1/type", "break_through")],
        None,
        None,
        "break",
        None,
    );
    gurka::assert::raw::expect_path(&result1, &["AB", "BD", "BD", "BD", "BC", "CF"], "");
}

/// Algorithms: 0 = current time (`timedep_forward`), 1 = departure time (`timedep_forward`),
/// 2 = arrival time (`timedep_reverse`), 3 = invariant time (`bidirectional_astar`).
#[test]
fn barrier_uturns_forced_heading_into_barrier_with_algorithm() {
    let map = map();
    for param in [0, 1, 2, 3] {
        eprintln!("Algorithms/BarrierUturns param {param}");
        let n1 = map.nodes["1"];
        let f = map.nodes["F"];
        let request = format!(
            r#"{{"locations":[{{"lat":{:.6},"lon":{:.6},"heading":180,"heading_tolerance":45}},{{"lat":{:.6},"lon":{:.6}}}],
             "costing":"auto",
             "date_time": {{ "type": {param}, "value": "2020-10-30T09:00"}},
             "costing_options": {{ "auto": {{ "speed_types": ["constrained"]}}}}}}"#,
            n1.lat(),
            n1.lng(),
            f.lat(),
            f.lng(),
        );
        let result1 = gurka::do_action(Action::Route, map, &request, None, None);
        gurka::assert::raw::expect_path(&result1, &["BD", "BD", "BC", "CF"], "");
    }
}
