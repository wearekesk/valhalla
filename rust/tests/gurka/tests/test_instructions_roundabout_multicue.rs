//! Port of `test/gurka/test_instructions_roundabout_multicue.cc`.

use std::sync::OnceLock;

use gurka::assert::raw;
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
            I      O
            |      |
            H      N    P
           / \    / \   |
        A-B   E--F   L--M
           \ /    \ /
            C      J
            |      |
            D      K
    ";

        let ways = gurka::ways! {
            "AB" => {
                "highway" => "primary",
                "name" => "Main Street",
                "ref" => "A 1",
                "maxspeed" => "50 mph",
                "destination" => "München;Kürten;Dhünn",
                "destination:ref" => "A 95;B 2;B 300",
            },
            "BCEHB" => {
                "highway" => "primary",
                "oneway" => "yes",
                "junction" => "roundabout",
                "maxspeed" => "50 mph",
                "name" => "",
            },
            "CD" => {"highway" => "primary", "maxspeed" => "50 mph", "name" => "1st Avenue"},
            "EF" => {"highway" => "primary", "maxspeed" => "50 mph", "name" => "Main Street", "ref" => "A 1"},
            "HI" => {"highway" => "primary", "maxspeed" => "50 mph", "name" => ""},
            "FJLNF" => {
                "highway" => "primary",
                "oneway" => "yes",
                "junction" => "roundabout",
                "maxspeed" => "50 mph",
                "name" => "",
            },
            "JK" => {"highway" => "primary", "maxspeed" => "50 mph", "name" => "2nd Avenue"},
            "LM" => {"highway" => "primary", "maxspeed" => "50 mph", "name" => "Main Street", "ref" => "A 1"},
            "NO" => {"highway" => "primary", "maxspeed" => "50 mph", "name" => ""},
            "PM" => {"highway" => "primary", "maxspeed" => "50 mph", "name" => "3rd Avenue"},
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
            "test/data/gurka_roundabout_multicue",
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

#[test]
fn instructions_roundabout_multicue_start_then_enter_roundabout_multicue_ordinal_only() {
    let result = route("A", "I");
    raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 0;

    // Verify the start then enter roundabout multicue
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive east on Main Street/A 1.",
            "Drive east. Then Enter the roundabout and take the 3rd exit.",
            "",
            "Drive east on Main Street, A 1. Then Enter the roundabout and take the 3rd exit.",
            "Continue for 100 meters.",
        ],
    );

    // Verify the enter_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Enter the roundabout and take the 3rd exit.",
            "Enter the roundabout and take the 3rd exit.",
            "Enter the roundabout and take the 3rd exit.",
            "Enter the roundabout and take the 3rd exit.",
            "",
        ],
    );

    // Verify the exit_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Exit the roundabout.",
            "Exit the roundabout. Then You will arrive at your destination.",
            "",
            "Exit the roundabout. Then You will arrive at your destination.",
            "Continue for 200 meters.",
        ],
    );
}

#[test]
fn instructions_roundabout_multicue_start_then_enter_roundabout_multicue_onto_street_name() {
    let result = route("A", "D");
    raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 0;

    // Verify the start then enter roundabout multicue
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Drive east on Main Street/A 1.",
            "Drive east. Then Enter the roundabout and take the 1st exit onto 1st Avenue.",
            "",
            "Drive east on Main Street, A 1. Then Enter the roundabout and take the 1st exit onto 1st Avenue.",
            "Continue for 100 meters.",
        ],
    );

    // Verify the enter_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Enter the roundabout and take the 1st exit onto 1st Avenue.",
            "Enter the roundabout and take the 1st exit.",
            "Enter the roundabout and take the 1st exit onto 1st Avenue.",
            "Enter the roundabout and take the 1st exit onto 1st Avenue.",
            "",
        ],
    );

    // Verify the exit_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Exit the roundabout onto 1st Avenue.",
            "Exit the roundabout. Then You will arrive at your destination.",
            "",
            "Exit the roundabout onto 1st Avenue. Then You will arrive at your destination.",
            "Continue for 200 meters.",
        ],
    );
}

#[test]
fn instructions_roundabout_multicue_turn_then_enter_roundabout_multicue_ordinal_only() {
    let result = route("P", "O");
    raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Verify the turn then enter roundabout multicue
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn right onto Main Street/A 1.",
            "Turn right. Then Enter the roundabout and take the 1st exit.",
            "Turn right onto Main Street.",
            "Turn right onto Main Street, A 1. Then Enter the roundabout and take the 1st exit.",
            "Continue for 200 meters.",
        ],
    );

    // Verify the enter_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Enter the roundabout and take the 1st exit.",
            "Enter the roundabout and take the 1st exit.",
            "Enter the roundabout and take the 1st exit.",
            "Enter the roundabout and take the 1st exit.",
            "",
        ],
    );

    // Verify the exit_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Exit the roundabout.",
            "Exit the roundabout. Then You will arrive at your destination.",
            "",
            "Exit the roundabout. Then You will arrive at your destination.",
            "Continue for 200 meters.",
        ],
    );
}

// Verify that no multicue for exit/enter roundabout
#[test]
fn instructions_roundabout_multicue_exit_then_enter_roundabout_no_multicue() {
    let result = route("P", "A");
    raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Verify the turn then enter roundabout multicue
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Turn right onto Main Street/A 1.",
            "Turn right. Then Enter the roundabout and take the 2nd exit onto Main Street.",
            "Turn right onto Main Street.",
            "Turn right onto Main Street, A 1. Then Enter the roundabout and take the 2nd exit onto Main Street.",
            "Continue for 200 meters.",
        ],
    );

    // Verify the 1st enter_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Enter the roundabout and take the 2nd exit onto Main Street/A 1.",
            "Enter the roundabout and take the 2nd exit.",
            "Enter the roundabout and take the 2nd exit onto Main Street.",
            "Enter the roundabout and take the 2nd exit onto Main Street, A 1.",
            "",
        ],
    );

    // Verify the 1st exit_roundabout instructions
    // NOTE: Should not be a multicue
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Exit the roundabout onto Main Street/A 1.",
            "Exit the roundabout.",
            "",
            "Exit the roundabout onto Main Street, A 1.",
            "Continue for 200 meters.",
        ],
    );

    // Verify the 2nd enter_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Enter the roundabout and take the 2nd exit toward A 95/B 2/München/Kürten.",
            "Enter the roundabout and take the 2nd exit toward A 95, München.",
            "Enter the roundabout and take the 2nd exit toward A 95.",
            "Enter the roundabout and take the 2nd exit toward A 95, München.",
            "",
        ],
    );

    // Verify the 2nd exit_roundabout instructions
    maneuver_index += 1;
    expect_instructions(
        &result,
        maneuver_index,
        [
            "Exit the roundabout toward A 95/B 2/München/Kürten.",
            "Exit the roundabout toward A 95, München. Then You will arrive at your destination.",
            "",
            "Exit the roundabout toward A 95, München. Then You will arrive at your destination.",
            "Continue for 100 meters.",
        ],
    );
}
