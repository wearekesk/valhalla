//! Port of `test/gurka/test_access.cc`.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use baldr::{
    K_AUTO_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_MOPED_ACCESS, K_MOTORCYCLE_ACCESS,
    K_TAXI_ACCESS, K_TRUCK_ACCESS,
};
use graph_reader::GraphReader;
use gurka::detail::{
    build_valhalla_request, map_to_coordinates, map_to_coordinates_default, to_lls,
};
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, find_edge};
use midgard::pointll::PointLL;
use proto::options::Action;

const COSTING: [&str; 8] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "bicycle",
    "motor_scooter",
    "motorcycle",
    "pedestrian",
];

fn build_config() -> Vec<(String, String)> {
    vec![(
        "mjolnir.admin".to_owned(),
        format!(
            "{}test/data/netherlands_admin.sqlite",
            test_utils::source_dir()
        ),
    )]
}

fn utrecht() -> PointLL {
    PointLL::new(5.107_937_4, 52.088_717_4)
}

/// `test/data/gurka_access_psv_way` and `test/data/example` are each built by two tests.
fn shared_workdir() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(layout: &NodeLayout, ways: &Ways, nodes: &Nodes, workdir: &str) -> Map {
    gurka::buildtiles(layout, ways, nodes, &Relations::new(), workdir)
}

fn build_with_config(layout: &NodeLayout, ways: &Ways, nodes: &Nodes, workdir: &str) -> Map {
    gurka::buildtiles_with(
        layout,
        ways,
        nodes,
        &Relations::new(),
        workdir,
        build_config(),
    )
}

fn route(map: &Map, waypoints: &[&str], costing: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

/// `gurka::do_action(route, ...)` returning the error message the C++ version throws.
fn try_route(map: &Map, waypoints: &[&str], costing: &str) -> Result<proto::Api, String> {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        costing,
        Vec::<(String, String)>::new(),
        "break",
    );
    let reader =
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").expect("mjolnir"));
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).map_err(|e| e.clone())?;
    let mut api = proto::Api::default();
    actor
        .route(&request, None, Some(&mut api))
        .map_err(|e| e.to_string())?;
    Ok(api)
}

fn expect_path(result: &proto::Api, expected: &[&str]) {
    gurka::assert::raw::expect_path(result, expected, "");
}

fn reader(map: &Map) -> Arc<GraphReader> {
    Arc::new(GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap())
}

/// `findEdge(...)`'s opposing edge's forward access.
fn opposing_access(reader: &GraphReader, layout: &NodeLayout, way: &str, end: &str) -> u32 {
    let (_, _, _, opp) = find_edge(reader, layout, way, end);
    opp.expect("opposing edge").forwardaccess()
}

#[test]
fn standalone_access_psv_way() {
    let _lock = shared_workdir();
    let ascii_map = r"
                            L
                            |
                            |
        A---B---C---D---E---I---J
                |       |       |
                F-------G-------K
                |
                H

        M------N------O
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
        "DE" => {"highway" => "primary"},
        "EG" => {"highway" => "primary"},
        "FG" => {"highway" => "primary"},
        "CF" => {
            "highway" => "primary",
            // access key wins over bus or taxi tag
            "access" => "psv",
            "bike" => "no",
            "bus" => "no",
        },
        "FH" => {"highway" => "primary"},
        "EI" => {"highway" => "bus_guideway"},
        "JI" => {"highway" => "busway"},
        "GK" => {"highway" => "primary"},
        "KJ" => {"highway" => "primary"},
        "LI" => {"highway" => "primary"},
        "MN" => {"highway" => "residential", "access" => "no", "bus" => "permit", "taxi" => "permit"},
        "NO" => {"highway" => "residential", "access" => "no", "bus" => "permit", "taxi" => "permit"},
    };

    let layout = map_to_coordinates(ascii_map, 10.0, utrecht());
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_psv_way",
    );
    for c in COSTING {
        let result = route(&map, &["A", "H"], c);
        if c == "bus" || c == "taxi" {
            expect_path(&result, &["AB", "BC", "CF", "FH"]);
        } else {
            expect_path(&result, &["AB", "BC", "CD", "DE", "EG", "FG", "FH"]);
        }
    }

    for c in COSTING {
        let result = route(&map, &["D", "J"], c);
        if c == "bus" {
            expect_path(&result, &["DE", "EI", "JI"]);
        } else {
            expect_path(&result, &["DE", "EG", "GK", "KJ"]);
        }
    }

    for c in COSTING {
        let result = try_route(&map, &["D", "L"], c);
        if c == "bus" {
            assert!(result.is_ok(), "{c}: {:?}", result.err());
        } else {
            assert!(result.is_err(), "{c}");
        }
    }

    // Test bus=permit overriding access=no
    let result = route(&map, &["M", "O"], "bus");
    expect_path(&result, &["MN", "NO"]);

    // Test taxi=permit overriding access=no
    let result = route(&map, &["M", "O"], "taxi");
    expect_path(&result, &["MN", "NO"]);
}

#[test]
fn standalone_access_psv_node() {
    let _lock = shared_workdir();
    let ascii_map = r"

        A---B---C---D---E
                |       |
                F       |
                |       |
                H-------G
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"}, "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"}, "DE" => {"highway" => "primary"},
        "EG" => {"highway" => "primary"}, "HG" => {"highway" => "primary"},
        "CF" => {"highway" => "primary"}, "FH" => {"highway" => "primary"},
    };

    let nodes = gurka::nodes! {
        "F" => {
            // access tag wins over bus or taxi tag
            "access" => "psv",
            "taxi" => "no",
            "bus" => "no",
        },
    };

    let layout = map_to_coordinates(ascii_map, 10.0, utrecht());
    let map = build_with_config(&layout, &ways, &nodes, "test/data/gurka_access_psv_way");
    for c in COSTING {
        let result = route(&map, &["A", "H"], c);
        if c == "bus" || c == "taxi" {
            expect_path(&result, &["AB", "BC", "CF", "FH"]);
        } else {
            expect_path(&result, &["AB", "BC", "CD", "DE", "EG", "HG"]);
        }
    }
}

fn accessibility_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
    A----B----C
    |    .
    D----E----F
    |    . \
    G----H----I";

        // BE and EH are highway=path, so no cars
        // EI is a shortcut that's not accessible to bikes
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary"},
            "DEF" => {"highway" => "primary"},
            "GHI" => {"highway" => "primary"},
            "ADG" => {"highway" => "motorway"},
            "BE" => {"highway" => "path"},
            "EI" => {"highway" => "path", "bicycle" => "no"},
            "EH" => {"highway" => "path"},
        };
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        build(&layout, &ways, &Nodes::new(), "test/data/accessibility")
    })
}

fn accessibility_check(from: &str, to: &str, costing: &str, steps: &[&str], path: &[&str]) {
    let mut result = route(accessibility_map(), &[from, to], costing);
    gurka::assert::osrm::expect_steps(&mut result, steps, true, "routes");
    expect_path(&result, path);
}

#[test]
fn accessibility_auto1() {
    accessibility_check(
        "C",
        "F",
        "auto",
        &["BC", "ADG", "DEF"],
        &["BC", "AB", "ADG", "DEF", "DEF"],
    );
}

#[test]
fn accessibility_auto2() {
    accessibility_check(
        "C",
        "I",
        "auto",
        &["BC", "ADG", "GHI"],
        &["BC", "AB", "ADG", "ADG", "GHI", "GHI"],
    );
}

#[test]
fn accessibility_walk_uses_shortcut1() {
    accessibility_check(
        "C",
        "F",
        "pedestrian",
        &["BC", "BE", "DEF"],
        &["BC", "BE", "DEF"],
    );
}

#[test]
fn accessibility_walk_uses_both_shortcuts() {
    accessibility_check(
        "C",
        "I",
        "pedestrian",
        &["BC", "BE", "EI"],
        &["BC", "BE", "EI"],
    );
}

#[test]
fn accessibility_bike_uses_shortcut() {
    accessibility_check(
        "C",
        "F",
        "bicycle",
        &["BC", "BE", "DEF"],
        &["BC", "BE", "DEF"],
    );
}

#[test]
fn accessibility_bike_avoids_second_shortcut() {
    accessibility_check(
        "C",
        "I",
        "bicycle",
        &["BC", "BE", "GHI"],
        &["BC", "BE", "EH", "GHI"],
    );
}

#[test]
fn accessibility_walk_avoids_motorway() {
    accessibility_check(
        "A",
        "G",
        "pedestrian",
        &["AB", "BE", "GHI"],
        &["AB", "BE", "EH", "GHI"],
    );
}

#[test]
fn accessibility_auto_uses_motorway() {
    accessibility_check("A", "G", "auto", &["ADG"], &["ADG", "ADG"]);
}

fn multiple_barriers_layout() -> NodeLayout {
    let ascii_map = r"
       C-----2----D
       |          |
       A-----1----B
    ";
    map_to_coordinates_default(ascii_map, 100.0)
}

fn multiple_barriers_ways() -> Ways {
    gurka::ways! {
        "AC2" => {"highway" => "primary"},
        "2DB" => {"highway" => "primary"},
        "A1" => {"highway" => "primary"},
        "1B" => {"highway" => "primary"},
    }
}

fn multiple_barriers_map(nodes: &Nodes, workdir: &str) -> Map {
    build(
        &multiple_barriers_layout(),
        &multiple_barriers_ways(),
        nodes,
        workdir,
    )
}

fn check_auto_path(map: &Map, expected_path: &[&str]) {
    let result = route(map, &["A", "B"], "auto");
    expect_path(&result, expected_path);
}

/// The C++ `try { expect_path(result, {}) } catch (runtime_error) { EXPECT_STREQ(what, msg) }`.
fn expect_no_path_or_error(result: Result<proto::Api, String>, message: &str) {
    match result {
        Ok(result) => {
            gurka::assert::raw::expect_path::<&str>(&result, &[], "Unexpected path found");
        }
        Err(e) => assert_eq!(e, message),
    }
}

#[test]
fn multiple_barriers_denied_barrier_access() {
    let nodes = gurka::nodes! { "1" => {"barrier" => "gate", "access" => "no"} };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_no_access");
    check_auto_path(&map, &["AC2", "2DB"]);
}

#[test]
fn multiple_barriers_allowed_barrier_access() {
    let nodes = gurka::nodes! { "1" => {"barrier" => "gate", "access" => "yes"} };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_allowed_access");
    check_auto_path(&map, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_allowed_vehicle_barrier_access() {
    let nodes = gurka::nodes! { "1" => {"barrier" => "gate", "motor_vehicle" => "yes"} };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_vehicle_allowed");
    check_auto_path(&map, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_no_info_barrier_access() {
    let nodes = gurka::nodes! { "1" => {"barrier" => "gate"} };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_no_access_info");
    check_auto_path(&map, &["AC2", "2DB"]);
}

#[test]
fn multiple_barriers_two_barriers() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "gate"},
        "2" => {"barrier" => "gate"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_two_gates");
    check_auto_path(&map, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_closed_long_route() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "gate", "motor_vehicle" => "no"},
        "2" => {"barrier" => "gate"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_closed_long");
    check_auto_path(&map, &["AC2", "2DB"]);
}

#[test]
fn multiple_barriers_closed_short_route() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "gate"},
        "2" => {"barrier" => "gate", "motor_vehicle" => "no"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_closed_short");
    check_auto_path(&map, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_both_closed() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "gate", "motor_vehicle" => "no"},
        "2" => {"barrier" => "gate", "access" => "no"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_both_closed");
    expect_no_path_or_error(
        try_route(&map, &["A", "B"], "auto"),
        "No path could be found for input",
    );
}

#[test]
fn multiple_barriers_both_private() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "gate", "access" => "private"},
        "2" => {"barrier" => "gate", "access" => "private"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_both_private");
    check_auto_path(&map, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_shortest_private() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "gate", "access" => "private"},
        "2" => {"barrier" => "gate", "access" => "yes"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_one_private");
    check_auto_path(&map, &["AC2", "2DB"]);
}

#[test]
fn multiple_barriers_bollard_private() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "bollard", "access" => "private"},
        "2" => {"barrier" => "bollard", "access" => "yes"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_bollard_one_private");
    check_auto_path(&map, &["AC2", "2DB"]);
}

#[test]
fn multiple_barriers_bollard_private_motor_vehicle() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "bollard", "motor_vehicle" => "private"},
        "2" => {"barrier" => "bollard", "access" => "yes"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_bollard_private_motor_vehicle");
    check_auto_path(&map, &["AC2", "2DB"]);
}

#[test]
fn multiple_barriers_bollard_private_and_no_info() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "bollard", "motor_vehicle" => "private"},
        "2" => {"barrier" => "bollard"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_bollard_private_no_info");
    check_auto_path(&map, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_bollard_both_private() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "bollard", "access" => "private"},
        "2" => {"barrier" => "bollard", "access" => "private"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_bollard_both_private");
    check_auto_path(&map, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_bollard_no_access_information() {
    let nodes = gurka::nodes! {
        "1" => {"barrier" => "bollard", "access" => "no"},
        "2" => {"barrier" => "bollard"},
    };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_bollard_no_access_info");
    expect_no_path_or_error(
        try_route(&map, &["A", "B"], "auto"),
        "No path could be found for input",
    );
}

#[test]
fn multiple_barriers_cycle_barrier() {
    let nodes = gurka::nodes! { "1" => {"barrier" => "cycle_barrier"} };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_cycle_barrier");
    let result = route(&map, &["A", "B"], "bicycle");
    expect_path(&result, &["A1", "1B"]);
}

#[test]
fn multiple_barriers_barrier_wall() {
    let nodes = gurka::nodes! { "1" => {"barrier" => "fence"} };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_wall");
    check_auto_path(&map, &["AC2", "2DB"]);
}

#[test]
fn multiple_barriers_barrier_wall_with_access() {
    let nodes = gurka::nodes! { "1" => {"barrier" => "debris", "motor_vehicle" => "yes"} };
    let map = multiple_barriers_map(&nodes, "test/data/multiple_barrier_wall_with_access");
    check_auto_path(&map, &["A1", "1B"]);
}

fn accessible_barriers_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
        B-----1---C
        |          \
        |           \
        M-----2------N
        |             \
        A-----3--------D
        |             /
        F-----4------E
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"}, "B1C" => {"highway" => "primary"},
            "CD" => {"highway" => "primary"}, "AM" => {"highway" => "primary"},
            "M2" => {"highway" => "primary"}, "2N" => {"highway" => "primary"},
            "ND" => {"highway" => "primary"}, "A3D" => {"highway" => "primary"},
            "AF" => {"highway" => "primary"}, "F4" => {"highway" => "primary"},
            "4E" => {"highway" => "primary"}, "ED" => {"highway" => "primary"},
        };

        let nodes = gurka::nodes! {
            // gate is opened
            "1" => {"barrier" => "gate", "access" => "yes"},
            // access is not specified, huge penalty is added.
            "2" => {"barrier" => "gate"},
            // access is private. Penalty is added because of privateness.
            "3" => {"barrier" => "gate", "access" => "private"},
            // gate is opened for bicycle only.
            "4" => {"barrier" => "lift_gate", "access" => "no", "bicycle" => "yes"},
        };

        let layout = map_to_coordinates_default(ascii_map, 100.0);
        build(&layout, &ways, &nodes, "test/data/accessible_barriers")
    })
}

#[test]
fn accessible_barriers_auto() {
    let result = route(accessible_barriers_map(), &["A", "D"], "auto");
    expect_path(&result, &["AB", "B1C", "B1C", "CD"]);
}

#[test]
fn accessible_barriers_bicycle() {
    let result = route(accessible_barriers_map(), &["A", "D"], "bicycle");
    expect_path(&result, &["AF", "F4", "4E", "ED"]);
}

#[test]
fn accessible_barriers_pedestrian() {
    let result = route(accessible_barriers_map(), &["A", "D"], "pedestrian");
    expect_path(&result, &["AM", "M2", "2N", "ND"]);
}

// Check that MTB tags override SAC scale and allow bicycle access
#[test]
fn mtb_access_check_mtb_access() {
    let ascii_map = r"A----B----C";
    let ways = gurka::ways! {
        "AB" => {
            "highway" => "cycleway",
            "sac_scale" => "mountain_hiking",
            "mtb:scale:uphill" => "2",
            "foot" => "designated",
        },
        "BC" => {
            "highway" => "cycleway",
            "sac_scale" => "mountain_hiking",
            "mtb:scale:uphill" => "2",
            "foot" => "designated",
        },
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(&layout, &ways, &Nodes::new(), "test/data/mtb_access");

    let mut result = route(&map, &["A", "C"], "bicycle");
    gurka::assert::osrm::expect_steps(&mut result, &["AB"], true, "routes");
    expect_path(&result, &["AB", "BC"]);
}

fn validate_path(result: &proto::Api, expected_names: &[&str]) {
    let trip = result.trip.as_ref().expect("trip");
    assert_eq!(trip.routes[0].legs.len(), 1);
    expect_path(result, expected_names);
}

#[test]
fn standalone_node_access() {
    let ascii_map = r"
      A----B----C----D------------E
           |         |            |
           F         G            H
           |         |            |
           I----J----K------------L
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"}, "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"}, "DE" => {"highway" => "residential"},
        "BF" => {"highway" => "residential"}, "DG" => {"highway" => "residential"},
        "EH" => {"highway" => "residential"}, "FI" => {"highway" => "residential"},
        "GK" => {"highway" => "residential"}, "HL" => {"highway" => "residential"},
        "IJ" => {"highway" => "residential"}, "JK" => {"highway" => "residential"},
        "KL" => {"highway" => "residential"},
    };

    let nodes = gurka::nodes! {
        "F" => {"motor_vehicle" => "no"},
        "G" => {"motorcar" => "no"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(&layout, &ways, &nodes, "test/data/gurka_node_access");

    for c in COSTING {
        let result = route(&map, &["A", "I"], c);
        if c == "auto" || c == "taxi" {
            validate_path(
                &result,
                &["AB", "BC", "CD", "DE", "EH", "HL", "KL", "JK", "IJ"],
            );
        } else if c == "bicycle" || c == "pedestrian" {
            validate_path(&result, &["AB", "BF", "FI"]);
        } else {
            validate_path(&result, &["AB", "BC", "CD", "DG", "GK", "JK", "IJ"]);
        }
    }
}

#[test]
fn standalone_route_on_private_access() {
    let ascii_map = r"
        A---B---C---D
            |   |   |
            E   F   G
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {"highway" => "primary"},
        "CD" => {"highway" => "primary"},
        "BE" => {"highway" => "service", "access" => "private"},
        "CF" => {"highway" => "service", "access" => "private", "service" => "driveway"},
        "DG" => {"highway" => "service", "access" => "private", "service" => "parking_aisle"},
    };

    let layout = map_to_coordinates(ascii_map, 10.0, utrecht());
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_route_on_private_access",
    );

    for c in COSTING {
        let result = route(&map, &["A", "E"], c);
        expect_path(&result, &["AB", "BE"]);

        let result = route(&map, &["A", "F"], c);
        expect_path(&result, &["AB", "BC", "CF"]);

        let result = route(&map, &["A", "G"], c);
        expect_path(&result, &["AB", "BC", "CD", "DG"]);
    }
}

#[test]
fn standalone_access_forward_backward() {
    let ascii_map = r"
          A--B--C-D-E
                |   |
                F   |
                |   |
                H---G
    ";

    let ways = gurka::ways! {
        "ABCDE" => {"highway" => "primary"},
        "CFH" => {
            "highway" => "primary",
            "motor_vehicle:forward" => "no",
            "vehicle:backward" => "yes",
            "foot:forward" => "no",
            "foot:backward" => "yes",
            "bicycle:forward" => "no",
        },
        "HG" => {"highway" => "primary"},
        "EG" => {
            "highway" => "primary",
            "vehicle:forward" => "yes",
            "motor_vehicle:backward" => "no",
            "foot:forward" => "yes",
            "foot:backward" => "no",
            "bicycle:backward" => "no",
        },
    };

    let layout = map_to_coordinates(ascii_map, 10.0, utrecht());
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_motor_vehicle",
    );

    for c in COSTING {
        // no problem forward for everyone
        let result = route(&map, &["D", "G"], c);
        expect_path(&result, &["ABCDE", "EG"]);

        // reverse need to go around
        let result = route(&map, &["G", "D"], c);
        expect_path(&result, &["HG", "CFH", "ABCDE"]);

        // no problem reverse for everyone
        let result = route(&map, &["G", "F"], c);
        expect_path(&result, &["HG", "CFH"]);

        // forward need to go around
        let result = route(&map, &["F", "G"], c);
        expect_path(&result, &["CFH", "ABCDE", "EG"]);
    }
}

fn has(access: u32, mode: u16) -> bool {
    access & u32::from(mode) != 0
}

#[test]
fn standalone_mode_overrides_backward() {
    let ascii_map = r"
    A----B----C----D----E----F
  ";

    let ways = gurka::ways! {
        "AB" => {
            "highway" => "primary",
            "vehicle:backward" => "no",
            "bus:backward" => "designated",
            "taxi:backward" => "yes",
            "hgv:backward" => "designated",
        },
        "BC" => {"highway" => "primary", "vehicle:backward" => "yes", "bus:backward" => "no"},
        "CD" => {"highway" => "primary", "vehicle:backward" => "no", "psv:backward" => "yes"},
        "DE" => {"highway" => "primary", "oneway" => "yes", "hgv:backward" => "yes"},
        "EF" => {
            "highway" => "primary",
            "motorcar:backward" => "no",
            "motorcycle:backward" => "no",
            "moped:backward" => "no",
        },
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_mode_backward",
    );
    let reader = reader(&map);

    let ba = opposing_access(&reader, &layout, "AB", "B");
    assert!(!has(ba, K_AUTO_ACCESS));
    assert!(has(ba, K_BUS_ACCESS));
    assert!(has(ba, K_TAXI_ACCESS));
    assert!(has(ba, K_TRUCK_ACCESS));

    let cb = opposing_access(&reader, &layout, "BC", "C");
    assert!(has(cb, K_AUTO_ACCESS));
    assert!(!has(cb, K_BUS_ACCESS));

    let dc = opposing_access(&reader, &layout, "CD", "D");
    assert!(!has(dc, K_AUTO_ACCESS));
    assert!(has(dc, K_BUS_ACCESS));
    assert!(has(dc, K_TAXI_ACCESS));

    let ed = opposing_access(&reader, &layout, "DE", "E");
    assert!(!has(ed, K_AUTO_ACCESS));
    assert!(has(ed, K_TRUCK_ACCESS));

    let fe = opposing_access(&reader, &layout, "EF", "F");
    assert!(!has(fe, K_AUTO_ACCESS));
    assert!(!has(fe, K_MOTORCYCLE_ACCESS));
    assert!(!has(fe, K_MOPED_ACCESS));
    assert!(has(fe, K_TRUCK_ACCESS));
}

#[test]
fn standalone_mode_overrides_forward() {
    let ascii_map = r"
    A----B----C----D----E----F
  ";

    let ways = gurka::ways! {
        "AB" => {
            "highway" => "primary",
            "vehicle:forward" => "no",
            "bus:forward" => "designated",
            "taxi:forward" => "yes",
            "hgv:forward" => "designated",
        },
        "BC" => {"highway" => "primary", "vehicle:forward" => "yes", "bus:forward" => "no"},
        "CD" => {"highway" => "primary", "vehicle:forward" => "no", "psv:forward" => "yes"},
        "DE" => {"highway" => "primary", "hgv:forward" => "no"},
        "EF" => {
            "highway" => "primary",
            "motorcar:forward" => "no",
            "motorcycle:forward" => "no",
            "mofa:forward" => "no",
        },
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_mode_forward",
    );
    let reader = reader(&map);

    let ab = opposing_access(&reader, &layout, "AB", "A");
    assert!(!has(ab, K_AUTO_ACCESS));
    assert!(has(ab, K_BUS_ACCESS));
    assert!(has(ab, K_TAXI_ACCESS));
    assert!(has(ab, K_TRUCK_ACCESS));

    let bc = opposing_access(&reader, &layout, "BC", "B");
    assert!(has(bc, K_AUTO_ACCESS));
    assert!(!has(bc, K_BUS_ACCESS));

    let cd = opposing_access(&reader, &layout, "CD", "C");
    assert!(!has(cd, K_AUTO_ACCESS));
    assert!(has(cd, K_BUS_ACCESS));
    assert!(has(cd, K_TAXI_ACCESS));

    let de = opposing_access(&reader, &layout, "DE", "D");
    assert!(has(de, K_AUTO_ACCESS));
    assert!(!has(de, K_TRUCK_ACCESS));

    let ef = opposing_access(&reader, &layout, "EF", "E");
    assert!(!has(ef, K_AUTO_ACCESS));
    assert!(!has(ef, K_MOTORCYCLE_ACCESS));
    assert!(!has(ef, K_MOPED_ACCESS));
    assert!(has(ef, K_TRUCK_ACCESS));
}

#[test]
fn standalone_via_ferrata() {
    let _lock = shared_workdir();
    let ascii_map = r"A----B----C";
    let ways = gurka::ways! {
        "AB" => {"highway" => "via_ferrata", "sac_scale" => "hiking"},
        "BC" => {"highway" => "via_ferrata", "sac_scale" => "hiking"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(&layout, &ways, &Nodes::new(), "test/data/example");

    let result = route(&map, &["A", "C"], "pedestrian");
    expect_path(&result, &["AB", "BC"]);
}

#[test]
fn standalone_via_ferrata_default() {
    let _lock = shared_workdir();
    let ascii_map = r"A----B----C";
    let ways = gurka::ways! {
        "AB" => {"highway" => "via_ferrata"},
        "BC" => {"highway" => "via_ferrata"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(&layout, &ways, &Nodes::new(), "test/data/example");

    expect_no_path_or_error(
        try_route(&map, &["A", "C"], "pedestrian"),
        "No suitable edges near location",
    );
}

#[test]
fn standalone_access_ferry() {
    let ascii_map = r"
    A---B---C
        |   |
        |   |
        |   |
        D---E---F
                |
                |
                |
                G---H
    ";

    let ways = gurka::ways! {
        "ABC" => {"highway" => "primary"},
        "BD" => {
            "route" => "ferry",
            // this combination of tags disables only pedestrian and bicycle access
            "access" => "no",
            "motor_vehicle" => "yes",
        },
        "CE" => {
            "route" => "ferry",
            "access" => "no",
            "foot" => "yes",
            "bicycle" => "yes",
        },
        "DEF" => {"highway" => "primary"},
        "FG" => {
            "route" => "ferry",
            // and this combination disables bus, taxi, truck access
            "access" => "no",
            "motorcar" => "yes",
            "motorcycle" => "yes",
            "foot" => "yes",
            "bicycle" => "yes",
        },
        "GH" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates(ascii_map, 10.0, utrecht());
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_ferry",
    );

    for c in COSTING {
        let result = route(&map, &["A", "F"], c);
        // `motor_vehicle` in the first ferry includes everything except bicycle and pedestrian
        if c == "bicycle" || c == "pedestrian" {
            // second ferry
            expect_path(&result, &["ABC", "ABC", "CE", "DEF"]);
        } else {
            // first ferry
            expect_path(&result, &["ABC", "BD", "DEF", "DEF"]);
        }
    }

    // Route should fail for costing that cannot use the third ferry
    for c in COSTING {
        let result = try_route(&map, &["D", "H"], c);
        if c == "auto" || c == "bicycle" || c == "motorcycle" || c == "pedestrian" {
            assert!(result.is_ok(), "{c}: {:?}", result.err());
        } else {
            assert!(result.is_err(), "{c}");
        }
    }
}

#[test]
fn standalone_disused_ferry() {
    let ascii_map = r"
    A---B---C---D
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BC" => {
            "disused:route" => "ferry",
            "motor_vehicle" => "yes",
            "vehicle" => "yes",
            "foot" => "yes",
        },
        "CD" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates(ascii_map, 100.0, utrecht());
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_disused_ferry",
    );

    // Route should fail for all costings due to disused ferry
    for c in COSTING {
        assert!(try_route(&map, &["A", "D"], c).is_err(), "{c}");
    }
}

#[test]
fn standalone_highway_pedestrian() {
    let ascii_map = r"
    A---B---C---D
       / \
      /   \
     G     E---F
      \
       \
        J
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "service"},
        "BC" => {"highway" => "pedestrian"},
        "CD" => {"highway" => "service"},

        // all allowed
        "BE" => {"highway" => "pedestrian", "vehicle" => "yes"},
        "EF" => {"highway" => "service"},

        // strange way to allow all except bicycles
        "BG" => {"highway" => "pedestrian", "vehicle" => "no", "motor_vehicle" => "yes"},
        "GJ" => {"highway" => "service"},
    };

    let layout = map_to_coordinates(ascii_map, 100.0, utrecht());
    let map = build_with_config(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_highway_pedestrian",
    );

    for c in COSTING {
        // All except pedestrian costing should fail due to highway=pedestrian
        let result = try_route(&map, &["A", "D"], c);
        if c == "pedestrian" {
            assert!(result.is_ok(), "{c}: {:?}", result.err());
        } else {
            assert!(result.is_err(), "{c}");
        }

        // highway:pedestrian + vehicle=yes enables all costings
        let result = try_route(&map, &["A", "F"], c);
        assert!(result.is_ok(), "{c}: {:?}", result.err());

        // highway:pedestrian + vehicle=no + motor_vehicle=yes enabless all except bicycles
        let result = try_route(&map, &["A", "J"], c);
        if c == "bicycle" {
            assert!(result.is_err(), "{c}");
        } else {
            assert!(result.is_ok(), "{c}: {:?}", result.err());
        }
    }
}

#[test]
fn standalone_service_emergency_access() {
    let ascii_map = r"
    A----B----C
         |
    F----E----D
  ";

    let layout = map_to_coordinates_default(ascii_map, 100.0);

    let build_map = |service: &str, dir: &str| {
        let mut ways = gurka::ways! {
            "ABC" => {"highway" => "motorway", "oneway" => "yes"},
            "DEF" => {"highway" => "motorway", "oneway" => "yes"},
            "BE" => {"highway" => "service"},
        };
        if !service.is_empty() {
            ways.get_mut("BE")
                .unwrap()
                .insert("service".to_owned(), service.to_owned());
        }
        build_with_config(&layout, &ways, &Nodes::new(), &format!("test/data/{dir}"))
    };

    // a plain service road lets auto turn around between the carriageways
    let plain_map = build_map("", "gurka_access_service_plain");
    let result = route(&plain_map, &["A", "F"], "auto");
    expect_path(&result, &["ABC", "BE", "DEF"]);

    let map = build_map("emergency_access", "gurka_access_service_emergency");
    assert!(try_route(&map, &["A", "F"], "auto").is_err());

    let reader = reader(&map);
    for end_node in ["B", "E"] {
        let (_, edge, _, _) = find_edge(&reader, &layout, "BE", end_node);
        let access = edge.expect("edge").forwardaccess();
        assert!(has(access, K_EMERGENCY_ACCESS), "{end_node}");
        assert!(!has(access, K_AUTO_ACCESS), "{end_node}");
    }
}

#[test]
fn combined_restriction_tag_values_denied_combined_value_access() {
    let ascii_map = r"
        A---B
     ";
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "motor_vehicle" => "forestry;agricultural"},
    };
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/combined_restriction_tag_values",
    );
    expect_no_path_or_error(
        try_route(&map, &["A", "B"], "auto"),
        "No suitable edges near location",
    );
}
