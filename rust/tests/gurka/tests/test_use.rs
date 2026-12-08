//! Port of `test/gurka/test_use.cc`.
#![allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{
    Map, Nodes, Relations, assert, buildtiles, buildtiles_with, convert_to_json,
    do_action_waypoints, find_edge_by_nodes,
};
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::{Action, Format};
use proto::trip_leg::Use as TripUse;

const NO_OPTS: [(&str, &str); 0] = [];

fn use_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;
        let ascii_map = r"
                          A
                          |
                          |
                          B
                          | \
                          |  C
                          D
                          |
                          |
                          E
                          | \
                          |  F
                          G
  ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway"},
            "BC" => {
                "highway" => "motorway_link",
                "service" => "rest_area",
                "destination" => "Bear Peak Rest Area",
            },
            "BD" => {"highway" => "motorway"},
            "DE" => {"highway" => "motorway"},
            "EF" => {
                "highway" => "motorway_link",
                "service" => "rest_area",
                "amenity" => "yes",
                "destination" => "Bear Peak Service Area",
            },
            "EG" => {"highway" => "motorway"},
        };
        let layout = map_to_coordinates_default(ascii_map, gridsize_metres);
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_use",
            [
                ("mjolnir.concurrency", "1"),
                ("mjolnir.data_processing.use_rest_area", "true"),
            ],
        )
    })
}

fn route(map: &Map, from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        NO_OPTS,
        None,
        None,
        "",
        None,
    )
}

fn edge_use(result: &proto::Api, node: usize) -> i32 {
    result.trip.as_ref().unwrap().routes[0].legs[0].node[node]
        .edge
        .as_ref()
        .unwrap()
        .r#use
}

#[test]
fn use_edge_use() {
    let result = route(use_map(), "A", "C");

    // rest_area
    assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
    assert_eq!(edge_use(&result, 1), TripUse::KRestAreaUse as i32); // BC

    // service_area
    let result = route(use_map(), "A", "F");
    assert_eq!(edge_use(&result, 3), TripUse::KServiceAreaUse as i32); // EF
}

fn osrm_steps(result: &mut proto::Api, expected_steps: usize) -> Vec<serde_json::Value> {
    let d = convert_to_json(result, Format::Osrm).unwrap();
    assert_eq!(d["routes"].as_array().unwrap().len(), 1);
    assert_eq!(d["routes"][0]["legs"].as_array().unwrap().len(), 1);
    let steps = d["routes"][0]["legs"][0]["steps"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(steps.len(), expected_steps);
    steps
}

fn intersections(step: &serde_json::Value) -> &Vec<serde_json::Value> {
    step["intersections"].as_array().unwrap()
}

fn has_rest_stop(intersection: &serde_json::Value) -> bool {
    intersection.get("rest_stop").is_some()
}

fn check_passing(result: &mut proto::Api, rest_type: &str, rest_name: &str) {
    let steps = osrm_steps(result, 2);

    assert::raw::expect_maneuvers(result, &[ManeuverType::KStart, ManeuverType::KDestination]);

    // Expect only the second intersection of the first step to have rest_stop
    let mut step_idx = 0;
    assert_eq!(intersections(&steps[step_idx]).len(), 2);
    assert!(!has_rest_stop(&intersections(&steps[step_idx])[0]));
    assert!(has_rest_stop(&intersections(&steps[step_idx])[1]));
    assert_eq!(
        intersections(&steps[step_idx])[1]["rest_stop"]["type"],
        rest_type
    );
    assert_eq!(
        intersections(&steps[step_idx])[1]["rest_stop"]["name"],
        rest_name
    );

    // Expect no rest stops on last step
    step_idx += 1;
    assert_eq!(intersections(&steps[step_idx]).len(), 1);
    assert!(!has_rest_stop(&intersections(&steps[step_idx])[0]));
}

fn check_entering(result: &mut proto::Api, toward: &str) {
    let steps = osrm_steps(result, 3);

    assert::raw::expect_maneuvers(
        result,
        &[
            ManeuverType::KStart,
            ManeuverType::KLeft,
            ManeuverType::KDestination,
        ],
    );

    // Expect no rest stops on first step
    let mut step_idx = 0;
    assert_eq!(intersections(&steps[step_idx]).len(), 1);
    assert!(!has_rest_stop(&intersections(&steps[step_idx])[0]));

    // Expect no rest stops on second step
    step_idx += 1;
    assert_eq!(intersections(&steps[step_idx]).len(), 1);
    assert!(!has_rest_stop(&intersections(&steps[step_idx])[0]));

    // Verify the second maneuver instructions
    let turn = format!("Turn left toward {toward}.");
    let turn_then = format!("Turn left toward {toward}. Then You will arrive at your destination.");
    assert::raw::expect_instructions_at_maneuver_index(
        result,
        step_idx as i32,
        &turn,
        &turn_then,
        &turn,
        &turn_then,
        "Continue for 400 meters.",
    );

    // Expect no rest stops on third step
    step_idx += 1;
    assert_eq!(intersections(&steps[step_idx]).len(), 1);
    assert!(!has_rest_stop(&intersections(&steps[step_idx])[0]));
}

#[test]
fn use_test_passing_rest_area() {
    let mut result = route(use_map(), "A", "D");
    check_passing(&mut result, "rest_area", "Bear Peak Rest Area");
}

#[test]
fn use_test_entering_rest_area() {
    let mut result = route(use_map(), "A", "C");
    check_entering(&mut result, "Bear Peak Rest Area");
}

#[test]
fn use_test_passing_service_area() {
    let mut result = route(use_map(), "D", "G");
    check_passing(&mut result, "service_area", "Bear Peak Service Area");
}

#[test]
fn use_test_entering_service_area() {
    let mut result = route(use_map(), "D", "F");
    check_entering(&mut result, "Bear Peak Service Area");
}

fn bicycle_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 10.0;
        let ascii_map = r"
      A--B--C--D
      |        |
      |        |
      E--F--G--H
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "residential", "cyclestreet" => "yes"},
            "BC" => {"highway" => "living_street", "cyclestreet" => "designated"},
            "CD" => {"highway" => "unclassified", "bicycle_road" => "yes"},
            "AE" => {"highway" => "unclassified", "bicycle_road" => "designated"},
            "EFGH" => {"highway" => "unclassified", "bicycle_road" => "no"},
            "HD" => {"highway" => "unclassified", "cyclestreet" => "no"},
        };
        let layout = map_to_coordinates_default(ascii_map, gridsize);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/cyclestreet_use",
        )
    })
}

#[test]
fn bicycle_use_cycle_street_use() {
    let map = bicycle_map();
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let cyclestreet_edges = [
        ("A", "B"),
        ("B", "A"),
        ("C", "D"),
        ("D", "C"),
        ("A", "E"),
        ("E", "A"),
    ];
    for (from, to) in cyclestreet_edges {
        let (_, edge) = find_edge_by_nodes(&reader, &map.nodes, from, to);
        assert_eq!(
            edge.use_type(),
            baldr::Use::CycleStreet,
            "expected cycle street, got {:?}",
            edge.use_type()
        );
    }

    let non_cyclestreet_edges = [("E", "H"), ("H", "E"), ("H", "D"), ("D", "H")];
    for (from, to) in non_cyclestreet_edges {
        let (_, edge) = find_edge_by_nodes(&reader, &map.nodes, from, to);
        assert_ne!(
            edge.use_type(),
            baldr::Use::CycleStreet,
            "expected  {:?} got cycle street",
            edge.use_type()
        );
    }
}
