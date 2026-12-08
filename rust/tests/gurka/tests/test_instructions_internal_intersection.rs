//! Port of `test/gurka/test_instructions_internal_intersection.cc`.

// casts mirror the C++ conversions of the original test
#![allow(clippy::cast_possible_wrap, clippy::cast_sign_loss)]

use std::sync::OnceLock;

use gurka::assert::raw;
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;
use valhalla::odin::enhanced_trip_path::{EnhancedTripLeg, EnhancedTripLegEdge};

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 10.0;

        let ascii_map = r"
              E D
              | |
              | |
              | |
              | |
         L----F-C----K
              | |
         I----G-B----J
              | |
              | |
              | |
              | |
              H A
    ";

        let ways = gurka::ways! {
            "AB" => {
                "highway" => "primary",
                "oneway" => "yes",
                "name" => "Broken Land Parkway",
                "lanes" => "3",
                "turn:lanes" => "left|through|through",
            },
            "BC" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "CD" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "EF" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "FG" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "GH" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "IG" => {"highway" => "primary", "oneway" => "yes", "name" => "Patuxent Woods Drive"},
            "GB" => {"highway" => "primary", "oneway" => "yes", "name" => "Snowden River Parkway"},
            "BJ" => {"highway" => "primary", "oneway" => "yes", "name" => "Snowden River Parkway"},
            "KC" => {"highway" => "primary", "oneway" => "yes", "name" => "Snowden River Parkway"},
            "CF" => {"highway" => "primary", "oneway" => "yes", "name" => "Snowden River Parkway"},
            "FL" => {"highway" => "primary", "oneway" => "yes", "name" => "Patuxent Woods Drive"},
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.107_937_4, 52.088_717_4),
        );

        let admin = format!(
            "{}test/data/netherlands_admin.sqlite",
            test_utils::source_dir()
        );
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_internal_intersection",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map(),
        &[from, to],
        "auto",
        [] as [(&str, &str); 0],
        None,
        None,
        "break",
        None,
    )
}

fn expect_instructions(result: &proto::Api, maneuver_index: i32, expected: [&str; 5]) {
    raw::expect_instructions_at_maneuver_index(
        result,
        maneuver_index,
        expected[0],
        expected[1],
        expected[2],
        expected[3],
        expected[4],
    );
}

const START_LEFT_DESTINATION: [ManeuverType; 3] = [
    ManeuverType::KStart,
    ManeuverType::KLeft,
    ManeuverType::KDestination,
];

// Drive north and turn left
#[test]
fn instructions_internal_intersection_drive_north_broken_land_parkway_turn_left_patuxent_woods_drive()
 {
    let mut result = route("A", "L");

    // Verify path
    raw::expect_path(
        &result,
        &[
            "Broken Land Parkway",
            "Broken Land Parkway",
            "Snowden River Parkway",
            "Patuxent Woods Drive",
        ],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(&result, &START_LEFT_DESTINATION);

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 2, 4]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive north on Broken Land Parkway.",
            "Drive north. Then Turn left onto Patuxent Woods Drive.",
            "",
            "Drive north on Broken Land Parkway. Then Turn left onto Patuxent Woods Drive.",
            "Continue for 70 meters.",
        ],
    );

    // Verify the turn left onto Patuxent Woods Drive instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn left onto Patuxent Woods Drive.",
            "Turn left. Then You will arrive at your destination.",
            "Turn left onto Patuxent Woods Drive.",
            "Turn left onto Patuxent Woods Drive. Then You will arrive at your destination.",
            "Continue for 40 meters.",
        ],
    );

    // Verify that the turn lane info is copied to the straight internal edge
    let maneuver = result.directions.as_ref().unwrap().routes[0].legs[0].maneuver
        [maneuver_index as usize]
        .clone();
    assert_eq!(maneuver.r#type(), ManeuverType::KLeft);
    let etl = &mut result.trip.as_mut().unwrap().routes[0].legs[0];
    let prev_edge = etl.get_prev_edge(maneuver.begin_path_index as i32);
    let prev_edge = prev_edge.expect("prev edge");
    assert_eq!(prev_edge.turn_lanes.len(), 3);
    assert_eq!(
        prev_edge.turn_lanes_to_string(),
        "[ *left* ACTIVE | through | through ]"
    );
}

// Start on internal edge - Drive north and turn left
#[test]
fn instructions_internal_intersection_start_internal_drive_north_broken_land_parkway_turn_left_patuxent_woods_drive()
 {
    let result = route("B", "L");

    // Verify path
    raw::expect_path(
        &result,
        &[
            "Broken Land Parkway",
            "Snowden River Parkway",
            "Patuxent Woods Drive",
        ],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(&result, &START_LEFT_DESTINATION);

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 1, 3]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive north on Broken Land Parkway.",
            "Drive north. Then Turn left onto Patuxent Woods Drive.",
            "",
            "Drive north on Broken Land Parkway. Then Turn left onto Patuxent Woods Drive.",
            "Continue for 20 meters.",
        ],
    );

    // Verify the turn left onto Patuxent Woods Drive instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn left onto Patuxent Woods Drive.",
            "Turn left. Then You will arrive at your destination.",
            "Turn left onto Patuxent Woods Drive.",
            "Turn left onto Patuxent Woods Drive. Then You will arrive at your destination.",
            "Continue for 40 meters.",
        ],
    );
}

// Drive north and turn left - end on internal
#[test]
fn instructions_internal_intersection_drive_north_broken_land_parkway_turn_left_snowden_river_parkway_end_internal()
 {
    let result = route("A", "F");

    // Verify path
    raw::expect_path(
        &result,
        &[
            "Broken Land Parkway",
            "Broken Land Parkway",
            "Snowden River Parkway",
        ],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(&result, &START_LEFT_DESTINATION);

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 2, 3]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive north on Broken Land Parkway.",
            "Drive north. Then Turn left onto Snowden River Parkway.",
            "",
            "Drive north on Broken Land Parkway. Then Turn left onto Snowden River Parkway.",
            "Continue for 70 meters.",
        ],
    );

    // Verify the turn left onto Snowden River Parkway instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn left onto Snowden River Parkway.",
            "Turn left. Then You will arrive at your destination.",
            "Turn left onto Snowden River Parkway.",
            "Turn left onto Snowden River Parkway. Then You will arrive at your destination.",
            "Continue for 10 meters.",
        ],
    );
}

// Drive north and turn left - Start and end on internal
#[test]
fn instructions_internal_intersection_start_internal_drive_north_broken_land_parkway_turn_left_snowden_river_parkway_end_internal()
 {
    let result = route("B", "F");

    // Verify path
    raw::expect_path(
        &result,
        &["Broken Land Parkway", "Snowden River Parkway"],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(&result, &START_LEFT_DESTINATION);

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 1, 2]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive north on Broken Land Parkway.",
            "Drive north. Then Turn left onto Snowden River Parkway.",
            "",
            "Drive north on Broken Land Parkway. Then Turn left onto Snowden River Parkway.",
            "Continue for 20 meters.",
        ],
    );

    // Verify the turn left onto Snowden River Parkway instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn left onto Snowden River Parkway.",
            "Turn left. Then You will arrive at your destination.",
            "Turn left onto Snowden River Parkway.",
            "Turn left onto Snowden River Parkway. Then You will arrive at your destination.",
            "Continue for 10 meters.",
        ],
    );
}

// Drive south and turn left
#[test]
fn instructions_internal_intersection_drive_south_broken_land_parkway_turn_left_snowden_river_parkway()
 {
    let result = route("E", "J");

    // Verify path
    raw::expect_path(
        &result,
        &[
            "Broken Land Parkway",
            "Broken Land Parkway",
            "Snowden River Parkway",
            "Snowden River Parkway",
        ],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(&result, &START_LEFT_DESTINATION);

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 2, 4]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive south on Broken Land Parkway.",
            "Drive south. Then Turn left onto Snowden River Parkway.",
            "",
            "Drive south on Broken Land Parkway. Then Turn left onto Snowden River Parkway.",
            "Continue for 70 meters.",
        ],
    );

    // Verify the turn left onto Snowden River Parkway instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn left onto Snowden River Parkway.",
            "Turn left. Then You will arrive at your destination.",
            "Turn left onto Snowden River Parkway.",
            "Turn left onto Snowden River Parkway. Then You will arrive at your destination.",
            "Continue for 40 meters.",
        ],
    );
}

// Drive east and turn left
#[test]
fn instructions_internal_intersection_drive_east_patuxent_woods_drive_turn_left_broken_land_parkway()
 {
    let result = route("I", "D");

    // Verify path
    raw::expect_path(
        &result,
        &[
            "Patuxent Woods Drive",
            "Snowden River Parkway",
            "Broken Land Parkway",
            "Broken Land Parkway",
        ],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(&result, &START_LEFT_DESTINATION);

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 2, 4]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive east on Patuxent Woods Drive.",
            "Drive east. Then Turn left onto Broken Land Parkway.",
            "",
            "Drive east on Patuxent Woods Drive. Then Turn left onto Broken Land Parkway.",
            "Continue for 40 meters.",
        ],
    );

    // Verify the turn left onto Broken Land Parkway instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn left onto Broken Land Parkway.",
            "Turn left. Then You will arrive at your destination.",
            "Turn left onto Broken Land Parkway.",
            "Turn left onto Broken Land Parkway. Then You will arrive at your destination.",
            "Continue for 70 meters.",
        ],
    );
}

// Drive west and turn left
#[test]
fn instructions_internal_intersection_drive_west_snowden_river_parkway_turn_left_broken_land_parkway()
 {
    let result = route("K", "H");

    // Verify path
    raw::expect_path(
        &result,
        &[
            "Snowden River Parkway",
            "Snowden River Parkway",
            "Broken Land Parkway",
            "Broken Land Parkway",
        ],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(&result, &START_LEFT_DESTINATION);

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 2, 4]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive west on Snowden River Parkway.",
            "Drive west. Then Turn left onto Broken Land Parkway.",
            "",
            "Drive west on Snowden River Parkway. Then Turn left onto Broken Land Parkway.",
            "Continue for 40 meters.",
        ],
    );

    // Verify the turn left onto Broken Land Parkway instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn left onto Broken Land Parkway.",
            "Turn left. Then You will arrive at your destination.",
            "Turn left onto Broken Land Parkway.",
            "Turn left onto Broken Land Parkway. Then You will arrive at your destination.",
            "Continue for 70 meters.",
        ],
    );
}

// Drive north and make a left u-turn
#[test]
fn instructions_internal_intersection_drive_north_broken_land_parkway_uturn_left_broken_land_parkway()
 {
    let result = route("A", "H");

    // Verify path
    raw::expect_path(
        &result,
        &[
            "Broken Land Parkway",
            "Broken Land Parkway",
            "Snowden River Parkway",
            "Broken Land Parkway",
            "Broken Land Parkway",
        ],
        "",
    );

    // Verify maneuver types
    raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KUturnLeft,
            ManeuverType::KDestination,
        ],
    );

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 2, 5]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive north on Broken Land Parkway.",
            "Drive north. Then Make a left U-turn at Snowden River Parkway.",
            "",
            "Drive north on Broken Land Parkway. Then Make a left U-turn at Snowden River Parkway.",
            "Continue for 70 meters.",
        ],
    );

    // Verify the left u-turn at Snowden River Parkway onto Broken Land Parkway instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Make a left U-turn at Snowden River Parkway to stay on Broken Land Parkway.",
            "Make a left U-turn. Then You will arrive at your destination.",
            "Make a left U-turn at Snowden River Parkway.",
            "Make a left U-turn at Snowden River Parkway to stay on Broken Land Parkway. Then You will arrive at your destination.",
            "Continue for 80 meters.",
        ],
    );
}
