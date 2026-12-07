//! Port of `test/gurka/test_indoor.cc`.

#![allow(
    clippy::too_many_lines,
    clippy::float_cmp,
    clippy::cast_possible_truncation
)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use baldr::{K_PEDESTRIAN_ACCESS, NodeType, Use};
use graph_reader::GraphReader;
use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{
    Map, Nodes, Relations, Ways, buildtiles, buildtiles_with, do_action_waypoints, find_edge,
    find_edge_by_nodes, find_node,
};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;
use serde_json::Value;

/// The C++ `build_config{{}}` holds one empty key, which only sets the (unused) config root data.
const BUILD_CONFIG: [(&str, &str); 0] = [];

/// `test/data/gurka_access_psv_way` is shared by two standalone tests.
static PSV_WAY_DIR: Mutex<()> = Mutex::new(());

struct Range {
    start: f32,
    end: f32,
}

impl Range {
    fn new(s: f32, e: f32) -> Self {
        Self { start: s, end: e }
    }

    fn single(s: f32) -> Self {
        Self { start: s, end: s }
    }
}

struct LevelChange {
    index: u64,
    level: f32,
}

fn lc(index: u64, level: f32) -> LevelChange {
    LevelChange { index, level }
}

fn indoor_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
              AzZ-Y-X-W
              |
              B
              |
              C---------x-------y
              |                 |
    D----E----F----G----H---I---J--S--T--U
    |         |         |
    N         K         |
    |         |         |
    O         L         P
              |         |
              M         |
                        |
                        Q
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "corridor", "indoor" => "yes", "level" => "0", "level:ref" => "Parking"},
            "BC" => {"highway" => "steps", "indoor" => "yes", "level" => "0;1"},
            "CF" => {"highway" => "corridor", "indoor" => "yes", "level" => "1", "level:ref" => "Lobby"},

            "DE" => {"highway" => "footway", "level" => "1"},
            "EF" => {"highway" => "corridor", "indoor" => "yes", "level" => "1", "level:ref" => "Lobby"},

            "FK" => {"highway" => "corridor", "indoor" => "yes", "level" => "1", "level:ref" => "Lobby"},
            "KL" => {"highway" => "steps", "conveying" => "yes", "indoor" => "yes", "level" => "1;2"},
            "LM" => {"highway" => "corridor", "indoor" => "yes", "level" => "2"},

            "FG" => {"highway" => "corridor", "indoor" => "yes", "level" => "1", "level:ref" => "Lobby"},
            "GH" => {"highway" => "elevator", "indoor" => "yes", "level" => "1;2"},
            "HI" => {"highway" => "corridor", "indoor" => "yes", "level" => "2"},
            "IJ" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},

            "DN" => {"highway" => "steps"},
            "NO" => {"highway" => "footway"},

            "Cx" => {"highway" => "steps", "indoor" => "yes", "level" => "-1;0-2"},
            "xy" => {"highway" => "steps", "indoor" => "yes", "level" => "2;3"},
            "yJ" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
            "JS" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
            "ST" => {"highway" => "steps", "level" => "3;4"},
            "TU" => {"highway" => "footway", "level" => "4"},
            "AZ" => {"highway" => "steps", "indoor" => "yes", "level" => "0-4"},
            "ZY" => {"highway" => "corridor", "indoor" => "yes", "level" => "4"},
            "YX" => {"highway" => "steps", "indoor" => "yes", "level" => "4;5"},
            "XW" => {"highway" => "steps", "indoor" => "yes", "level" => "5"},
            "HP" => {"highway" => "corridor", "indoor" => "yes", "level" => "2"},
            "PQ" => {"highway" => "corridor", "indoor" => "yes", "level" => "17"},
        };

        let nodes = gurka::nodes! {
            "E" => {"entrance" => "yes", "indoor" => "yes"},
            "I" => {"highway" => "elevator", "indoor" => "yes", "level" => "2;3"},
            "P" => {"highway" => "elevator", "indoor" => "yes", "level" => "1-25"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        buildtiles_with(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/gurka_indoor",
            BUILD_CONFIG,
        )
    })
}

fn reader(map: &Map) -> GraphReader {
    GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap()
}

fn route(
    map: &Map,
    waypoints: &[&str],
    options: &[(&str, &str)],
    response: Option<&mut String>,
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "pedestrian",
        options.iter().copied(),
        None,
        response,
        "break",
        None,
    )
}

/// The JSON response has a `level_changes` member and it indicates level changes as expected.
fn check_level_changes(json: &str, expected: &[LevelChange]) {
    let doc: Value = serde_json::from_str(json).unwrap();
    let summary = &doc["trip"]["legs"][0]["summary"];
    assert!(summary.get("level_changes").is_some());
    let level_changes = summary["level_changes"].as_array().unwrap();
    assert_eq!(level_changes.len(), expected.len());
    for (change, expected_entry) in level_changes.iter().zip(expected) {
        let change_entry = change.as_array().unwrap();
        assert_eq!(change_entry.len(), 2);
        assert_eq!(change_entry[0].as_u64().unwrap(), expected_entry.index);
        assert_eq!(
            change_entry[1].as_f64().unwrap() as f32,
            expected_entry.level
        );
    }
}

#[test]
fn indoor_node_info() {
    let map = indoor_map();
    let graphreader = reader(map);

    let node_id = find_node(&graphreader, &map.nodes, "E");
    let node = graphreader.nodeinfo(node_id, &mut None).unwrap();
    assert_eq!(node.node_type(), NodeType::BuildingEntrance);
    assert!(node.access() & K_PEDESTRIAN_ACCESS != 0);

    let node_id = find_node(&graphreader, &map.nodes, "I");
    let node = graphreader.nodeinfo(node_id, &mut None).unwrap();
    assert_eq!(node.node_type(), NodeType::Elevator);
    assert!(node.access() & K_PEDESTRIAN_ACCESS != 0);
}

#[test]
fn indoor_directed_edge() {
    let map = indoor_map();
    let graphreader = reader(map);
    let ped = u32::from(K_PEDESTRIAN_ACCESS);

    let de = find_edge_by_nodes(&graphreader, &map.nodes, "B", "C").1;
    assert_eq!(de.use_type(), Use::Steps);
    assert!(de.forwardaccess() & ped != 0);
    assert!(de.reverseaccess() & ped != 0);

    let de = find_edge_by_nodes(&graphreader, &map.nodes, "G", "H").1;
    assert_eq!(de.use_type(), Use::Elevator);
    assert!(de.forwardaccess() & ped != 0);
    assert!(de.reverseaccess() & ped != 0);

    let de = find_edge_by_nodes(&graphreader, &map.nodes, "K", "L").1;
    assert_eq!(de.use_type(), Use::Escalator);
    assert!(de.forwardaccess() & ped != 0);
    assert!(de.reverseaccess() & ped != 0);

    let de = find_edge_by_nodes(&graphreader, &map.nodes, "D", "E").1;
    assert!(!de.indoor());
    assert!(de.forwardaccess() & ped != 0);
    assert!(de.reverseaccess() & ped != 0);

    let de = find_edge_by_nodes(&graphreader, &map.nodes, "E", "F").1;
    assert!(de.indoor());
    assert!(de.forwardaccess() & ped != 0);
    assert!(de.reverseaccess() & ped != 0);
}

#[test]
fn indoor_elevator_penalty() {
    let map = indoor_map();
    // first route should take the elevator node
    let result = route(map, &["E", "J"], &[], None);
    gurka::assert::raw::expect_path(&result, &["EF", "FG", "GH", "HI", "IJ"], "");

    // second route should take the stairs because we gave the elevator a huge penalty
    let result = route(
        map,
        &["E", "J"],
        &[("/costing_options/pedestrian/elevator_penalty", "3600")],
        None,
    );
    gurka::assert::raw::expect_path(&result, &["EF", "CF", "Cx", "xy", "yJ"], "");
}

#[test]
fn indoor_elevator_maneuver() {
    let map = indoor_map();
    let result = route(map, &["F", "J"], &[], None);
    gurka::assert::raw::expect_path(&result, &["FG", "GH", "HI", "IJ"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KElevatorEnter,
            ManeuverType::KContinue,
            ManeuverType::KElevatorEnter,
            ManeuverType::KDestination,
        ],
    );

    // Verify single maneuver prior to elevator
    let mut maneuver_index = 0;
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Walk east on FG.",
        "Walk east.",
        "",
        "Walk east on FG.",
        "Continue for 500 meters.",
    );

    // Verify elevator as a way instructions
    maneuver_index += 1;
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Take the elevator to Level 2.",
        "",
        "",
        "",
        "",
    );

    // Verify elevator as a node instructions
    maneuver_index += 2;
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Take the elevator to Level 3.",
        "",
        "Take the elevator to Level 3.",
        "Take the elevator to Level 3.",
        "Continue for 400 meters.",
    );
}

#[test]
fn indoor_indoor_steps_maneuver() {
    let map = indoor_map();
    let result = route(map, &["F", "A"], &[], None);
    gurka::assert::raw::expect_path(&result, &["CF", "BC", "AB"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStepsEnter,
            ManeuverType::KContinue,
            ManeuverType::KDestination,
        ],
    );

    // Verify steps instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Take the stairs to Parking.",
        "",
        "Take the stairs to Parking.",
        "Take the stairs to Parking.",
        "Continue for 200 meters.",
    );
}

#[test]
fn indoor_outdoor_steps_maneuver() {
    let map = indoor_map();
    let result = route(map, &["E", "O"], &[], None);
    gurka::assert::raw::expect_path(&result, &["DE", "DN", "NO"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStepsEnter,
            ManeuverType::KContinue,
            ManeuverType::KDestination,
        ],
    );

    // Verify steps instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Take the stairs.",
        "",
        "Take the stairs.",
        "Take the stairs.",
        "Continue for 200 meters.",
    );
}

#[test]
fn indoor_escalator_maneuver() {
    let map = indoor_map();
    let result = route(map, &["F", "M"], &[], None);
    gurka::assert::raw::expect_path(&result, &["FK", "KL", "LM"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KEscalatorEnter,
            ManeuverType::KContinue,
            ManeuverType::KDestination,
        ],
    );

    // Verify escalator instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Take the escalator to Level 2.",
        "",
        "",
        "",
        "",
    );
}

#[test]
fn indoor_enter_building_maneuver() {
    let map = indoor_map();
    let result = route(map, &["D", "F"], &[], None);
    gurka::assert::raw::expect_path(&result, &["DE", "EF"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KBuildingEnter,
            ManeuverType::KDestination,
        ],
    );

    // Verify enter building instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Enter the building, and continue on EF.",
        "",
        "",
        "",
        "",
    );
}

#[test]
fn indoor_exit_building_maneuver() {
    let map = indoor_map();
    let result = route(map, &["F", "D"], &[], None);
    gurka::assert::raw::expect_path(&result, &["EF", "DE"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KBuildingExit,
            ManeuverType::KDestination,
        ],
    );

    // Verify exit building instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Exit the building, and continue on DE.",
        "",
        "",
        "",
        "",
    );
}

#[test]
fn indoor_combine_steps_maneuvers() {
    let map = indoor_map();
    let result = route(
        map,
        &["F", "J"],
        &[("/costing_options/pedestrian/elevator_penalty", "3600")],
        None,
    );
    gurka::assert::raw::expect_path(&result, &["CF", "Cx", "xy", "yJ"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStepsEnter,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );

    // Verify steps instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Take the stairs to Level 3.",
        "",
        "Take the stairs to Level 3.",
        "Take the stairs to Level 3.",
        "Continue for 2 kilometers.",
    );
}

#[test]
fn indoor_steps_start_maneuver() {
    let map = indoor_map();
    let result = route(
        map,
        &["B", "C"],
        &[
            ("/locations/0/search_filter/level", "0"),
            ("/locations/1/search_filter/level", "1"),
        ],
        None,
    );
    gurka::assert::raw::expect_path(&result, &["BC"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[ManeuverType::KStepsEnter, ManeuverType::KDestination],
    );
}

// Dont combine maneuvers if there is a level change
#[test]
fn indoor_outdoor_steps_level_change() {
    let map = indoor_map();
    let result = route(map, &["J", "U"], &[], None);
    gurka::assert::raw::expect_path(&result, &["JS", "ST", "TU"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStepsEnter,
            ManeuverType::KContinue,
            ManeuverType::KDestination,
        ],
    );

    // Verify steps instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Take the stairs to Level 4.",
        "",
        "Take the stairs to Level 4.",
        "Take the stairs to Level 4.",
        "Continue for 300 meters.",
    );
}

#[test]
fn indoor_steps_level_changes() {
    let map = indoor_map();
    // get a route via steps and check the level changelog
    let mut route_json = String::new();
    let result = route(
        map,
        &["A", "J"],
        &[("/costing_options/pedestrian/elevator_penalty", "3600")],
        Some(&mut route_json),
    );
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "Cx", "xy", "yJ"], "");
    check_level_changes(&route_json, &[lc(0, 0.0), lc(4, 3.0)]);
}

#[test]
fn indoor_edge_elevator_level_changes() {
    let map = indoor_map();
    // get a route via an edge-modeled elevator and check the level changelog
    let mut route_json = String::new();
    let result = route(map, &["F", "I"], &[], Some(&mut route_json));
    gurka::assert::raw::expect_path(&result, &["FG", "GH", "HI"], "");
    check_level_changes(&route_json, &[lc(0, 1.0), lc(2, 2.0)]);
}

#[test]
fn indoor_node_elevator_level_changes() {
    let map = indoor_map();
    // get a route via a node-modeled elevator and check the level changelog
    let mut route_json = String::new();
    let result = route(map, &["H", "J"], &[], Some(&mut route_json));
    gurka::assert::raw::expect_path(&result, &["HI", "IJ"], "");
    check_level_changes(&route_json, &[lc(0, 2.0), lc(1, 3.0)]);
}

#[test]
fn indoor_node_elevator_penalty() {
    let map = indoor_map();
    let mut route_json = String::new();
    let result1 = route(map, &["H", "J"], &[], Some(&mut route_json));
    gurka::assert::raw::expect_path(&result1, &["HI", "IJ"], "");

    let result2 = route(map, &["H", "Q"], &[], Some(&mut route_json));
    gurka::assert::raw::expect_path(&result2, &["HP", "PQ"], "");

    // compare cost
    let last_cost = |r: &proto::Api| {
        let nodes = &r.trip.as_ref().unwrap().routes[0].legs[0].node;
        nodes[nodes.len() - 1]
            .cost
            .unwrap()
            .elapsed_cost
            .unwrap()
            .cost
    };
    assert!(last_cost(&result1) < last_cost(&result2));
}

#[test]
fn indoor_multi_level_start_end() {
    let map = indoor_map();
    let mut res = String::new();
    let result = route(
        map,
        &["S", "U"],
        &[
            ("/locations/0/search_filter/level", "3"),
            ("/locations/1/search_filter/level", "4"),
        ],
        Some(&mut res),
    );
    gurka::assert::raw::expect_path(&result, &["ST", "TU"], "");
    check_level_changes(&res, &[lc(0, 3.0), lc(1, 4.0)]);
}

#[test]
fn indoor_trivial_multi_level() {
    let map = indoor_map();
    let mut res = String::new();
    let result = route(
        map,
        &["S", "T"],
        &[
            ("/locations/0/search_filter/level", "3"),
            ("/locations/1/search_filter/level", "4"),
        ],
        Some(&mut res),
    );
    gurka::assert::raw::expect_path(&result, &["ST"], "");
    check_level_changes(&res, &[lc(0, 3.0), lc(1, 4.0)]);
}

const SNAP_OPTIONS: [(&str, &str); 4] = [
    ("/locations/0/node_snap_tolerance", "0"),
    ("/locations/1/node_snap_tolerance", "0"),
    ("/locations/0/radius", "1"),
    ("/locations/1/radius", "1"),
];

fn utrecht() -> PointLL {
    PointLL::new(5.107_937_4, 52.088_717_4)
}

fn build(layout: &gurka::NodeLayout, ways: &Ways, nodes: &Nodes, workdir: &str) -> Map {
    buildtiles_with(
        layout,
        ways,
        nodes,
        &Relations::new(),
        workdir,
        BUILD_CONFIG,
    )
}

#[test]
fn stand_alone_elevator_multi_cue_instructions() {
    let _dir = PSV_WAY_DIR.lock().unwrap_or_else(PoisonError::into_inner);
    let gridsize_metres = 1.0;

    let ascii_map = r"
             E
             |
             |
      A---B--C---D
             |
             |
             F
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "corridor", "indoor" => "yes", "level" => "0"},
        "BC" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
        "CD" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
        "CE" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
        "CF" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
    };

    let nodes = gurka::nodes! {
        "B" => {"highway" => "elevator", "indoor" => "yes"},
    };

    let layout = map_to_coordinates(ascii_map, gridsize_metres, utrecht());
    let map = build(&layout, &ways, &nodes, "test/data/gurka_access_psv_way");

    let result = route(&map, &["A", "F"], &SNAP_OPTIONS, None);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CF"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KElevatorEnter,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );

    // Verify steps instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Take the elevator to Level 3.",
        "",
        "Take the elevator to Level 3.",
        "Take the elevator to Level 3. Then Turn right onto CF.",
        "Continue for less than 10 meters.",
    );
}

#[test]
fn standalone_multi_edge_steps() {
    let gridsize_metres = 1.0;

    let ascii_map = r"
              E
              |
      z---A---B--C---D---x
                 |
                 F
    ";

    let ways = gurka::ways! {
        "zA" => {"highway" => "footway", "level" => "0"},
        "ABCD" => {"highway" => "steps", "level" => "1;2;3;4"},
        "BE" => {"highway" => "corridor", "indoor" => "yes", "level" => "2"},
        "CF" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
        "Dx" => {"highway" => "footway", "level" => "4"},
    };

    let layout = map_to_coordinates(ascii_map, gridsize_metres, utrecht());
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_multi_edge_steps",
    );

    let result = route(&map, &["z", "x"], &SNAP_OPTIONS, None);
    gurka::assert::raw::expect_path(&result, &["zA", "ABCD", "ABCD", "ABCD", "Dx"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStepsEnter,
            ManeuverType::KContinue,
            ManeuverType::KDestination,
        ],
    );

    // Verify steps instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Take the stairs to Level 4.",
        "",
        "Take the stairs to Level 4.",
        "Take the stairs to Level 4. Then Continue on Dx.",
        "Continue for less than 10 meters.",
    );
}

fn levels_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;
        let ascii_map = r"
    A-z-B-y-C-x-D-w-E-v-F-u-G-t-H-s-I-r-J
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "corridor", "indoor" => "yes", "level" => "1", "level:ref" => "Parking"},
            "BC" => {"highway" => "corridor", "indoor" => "yes", "level" => "0", "level:ref" => "Lobby"},
            "CD" => {"highway" => "corridor", "indoor" => "yes", "level" => "2", "level:ref" => "2nd Floor"},
            "DE" => {"highway" => "corridor", "indoor" => "yes", "level" => "100"},
            "EF" => {"highway" => "corridor", "indoor" => "yes", "level" => "12;14"},
            "FG" => {"highway" => "corridor", "indoor" => "yes", "level" => "-1;0"},
            "GH" => {"highway" => "corridor", "indoor" => "yes", "level" => "85.5;12"},
            "HI" => {"highway" => "corridor", "indoor" => "yes", "level" => "-2;-1;0-3"},
            "IJ" => {"highway" => "corridor", "indoor" => "yes", "level" => "0-2.5"},
        };
        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_levels",
        )
    })
}

#[test]
fn test_levels_edge_info_includes() {
    let map = levels_map();
    let graphreader = reader(map);

    let values: [([&str; 2], Vec<f32>); 9] = [
        (["A", "B"], vec![1.0]),
        (["B", "C"], vec![0.0]),
        (["C", "D"], vec![2.0]),
        (["D", "E"], vec![100.0]),
        (["E", "F"], vec![12.0, 14.0]),
        (["F", "G"], vec![-1.0, 0.0]),
        (["G", "H"], vec![85.5, 12.0]),
        (
            ["H", "I"],
            vec![
                -2.0, -1.0, 0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0,
            ],
        ),
        (
            ["I", "J"],
            vec![0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5],
        ),
    ];

    for (way, levels) in &values {
        let edge_id = find_edge_by_nodes(&graphreader, &map.nodes, way[0], way[1]).0;
        let mut tile = None;
        let edgeinfo = graphreader.edgeinfo(edge_id, &mut tile).unwrap();
        let mut i = -2.0f32;
        while i <= 100.0 {
            let expected_includes_level = levels.contains(&i);
            let includes = edgeinfo.includes_level(i).unwrap();
            assert_eq!(includes, expected_includes_level, "Failing level {i}\n");
            i += 0.25;
        }
    }
}

#[test]
fn test_levels_edge_info_json() {
    let map = levels_map();
    let graphreader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut json = String::new();
    let locs = [
        "z", // AB
        "y", // BC
        "x", // CD
        "w", // DE
        "v", // EF
        "u", // FG
        "t", // GH
        "s", // HI
        "r", // IJ
    ];
    let _result = do_action_waypoints(
        Action::Locate,
        map,
        &locs,
        "pedestrian",
        std::iter::empty::<(&str, &str)>(),
        Some(graphreader),
        Some(&mut json),
        "break",
        None,
    );

    let expected_levels_map: HashMap<&str, Vec<Range>> = HashMap::from([
        ("z", vec![Range::single(1.0)]),
        ("y", vec![Range::single(0.0)]),
        ("x", vec![Range::single(2.0)]),
        ("w", vec![Range::single(100.0)]),
        ("v", vec![Range::single(12.0), Range::single(14.0)]),
        ("u", vec![Range::single(-1.0), Range::single(0.0)]),
        ("t", vec![Range::single(12.0), Range::single(85.5)]),
        (
            "s",
            vec![
                Range::single(-2.0),
                Range::single(-1.0),
                Range::new(0.0, 3.0),
            ],
        ),
        ("r", vec![Range::new(0.0, 2.5)]),
    ]);
    let response: Value = serde_json::from_str(&json).expect("bad json response");

    assert_eq!(response.as_array().unwrap().len(), 9);

    for (i, name) in locs.iter().enumerate() {
        let edges = response
            .pointer(&format!("/{i}/edges"))
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(edges.len(), 2);
        let expected_levels = &expected_levels_map[name];
        for edge_ix in 0..2 {
            let actual_levels = response
                .pointer(&format!("/{i}/edges/{edge_ix}/edge_info/levels"))
                .unwrap()
                .as_array()
                .unwrap();
            assert_eq!(actual_levels.len(), expected_levels.len());
            for (j, expected_level) in expected_levels.iter().enumerate() {
                let ptr = response
                    .pointer(&format!("/{i}/edges/{edge_ix}/edge_info/levels/{j}"))
                    .unwrap();
                if expected_level.start == expected_level.end {
                    assert_eq!(expected_level.start, ptr.as_f64().unwrap() as f32);
                    continue;
                }
                let actual_level = ptr.as_array().unwrap();
                assert_eq!(actual_level.len(), 2);
                for k in 0..2 {
                    let expected_level_value = if k == 0 {
                        expected_level.start
                    } else {
                        expected_level.end
                    };
                    let actual_level_value = response
                        .pointer(&format!("/{i}/edges/{edge_ix}/edge_info/levels/{j}/{k}"))
                        .unwrap()
                        .as_f64()
                        .unwrap() as f32;
                    assert_eq!(actual_level_value, expected_level_value);
                }
            }
        }
    }
}

#[test]
fn stand_alone_generic_level_change() {
    let _dir = PSV_WAY_DIR.lock().unwrap_or_else(PoisonError::into_inner);
    let gridsize_metres = 1.0;

    let ascii_map = r"
      A---B---C---D
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "corridor", "indoor" => "yes", "level" => "0"},
        "BC" => {"highway" => "corridor", "indoor" => "yes", "level" => "0;1"},
        "CD" => {"highway" => "corridor", "indoor" => "yes", "level" => "1"},
    };

    let layout = map_to_coordinates(ascii_map, gridsize_metres, utrecht());
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        "test/data/gurka_access_psv_way",
    );

    let result = route(&map, &["A", "D"], &SNAP_OPTIONS, None);
    gurka::assert::raw::expect_path(&result, &["AB", "BC", "CD"], "");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KLevelChange,
            ManeuverType::KContinue,
            ManeuverType::KDestination,
        ],
    );

    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        1,
        "Continue to Level 1.",
        "",
        "",
        "",
        "",
    );
}

#[test]
fn stand_alone_elevator_node_reverse_search_across_tiles() {
    let gridsize_metres = 100.0;

    // C and D lie west of the prime meridian, A, B and E east of it, so the tile boundary cuts the
    // corridor CA in half: the elevator node A and its neighbour C end up in different tiles.
    let ascii_map = r"
      C---A---B
      |       |
      |       |
      |       |
      |       |
      D-------E
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "corridor", "indoor" => "yes", "level" => "3"},
        "CA" => {"highway" => "corridor", "indoor" => "yes", "level" => "0"},
        "CD" => {"highway" => "corridor", "indoor" => "yes"},
        "DE" => {"highway" => "corridor", "indoor" => "yes"},
        "EB" => {"highway" => "corridor", "indoor" => "yes"},
    };

    let nodes = gurka::nodes! {
        "A" => {"highway" => "elevator", "indoor" => "yes"},
    };

    let layout = map_to_coordinates(ascii_map, gridsize_metres, PointLL::new(-0.001, 0.01));
    let map = build(
        &layout,
        &ways,
        &nodes,
        "test/data/gurka_elevator_cross_tile",
    );

    // both directions of CA, one per tile
    let reader = reader(&map);
    assert_ne!(
        find_edge(&reader, &layout, "CA", "A").0.tileid(),
        find_edge(&reader, &layout, "CA", "C").0.tileid()
    );
    assert_eq!(
        reader
            .nodeinfo(find_node(&reader, &layout, "A"), &mut None)
            .unwrap()
            .node_type(),
        NodeType::Elevator
    );

    // arrive_by walks the search backwards from C: over the elevator node A it needs the levels of
    // CA, which the tile of A does not hold. The penalty then pushes the route around via D and E.
    let result = route(
        &map,
        &["B", "C"],
        &[
            ("/date_time/type", "2"),
            ("/date_time/value", "2024-01-01T10:00"),
            ("/costing_options/pedestrian/elevator_penalty", "400"),
        ],
        None,
    );
    gurka::assert::raw::expect_path(&result, &["EB", "DE", "CD"], "");
}
