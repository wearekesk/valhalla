//! Port of `test/gurka/test_instructions_turn_toward.cc`.

#![allow(clippy::too_many_arguments)]

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 25.0;

        let ascii_map = r"
              GH
              ||
              ||
              ||
              ||
         I----JK----L
         M----NO----P----A----B----C
              ||             /|\
              ||       D----- | -----F
              ||              |
              ||              |
              QR              E
    ";

        let ways = gurka::ways! {
            "ABC" => {"highway" => "primary", "name" => "Main Street"},
            "BE" => {
                "highway" => "primary",
                "name" => "1st Avenue",
                "destination" => "Baltimore;Washington",
            },
            "BD" => {
                "highway" => "primary",
                "name" => "Lincoln Avenue",
                "destination" => "Pittsburgh;Columbus",
            },
            "BF" => {
                "highway" => "primary",
                "name" => "Jefferson Avenue",
                "destination" => "Philadelphia;New York",
            },
            "MNOPA" => {"highway" => "primary", "oneway" => "yes", "ref" => "A2"},
            "GJNQ" => {"highway" => "primary", "oneway" => "yes", "ref" => "B2"},
            "RO" => {"highway" => "primary", "oneway" => "yes", "ref" => "A1"},
            "OK" => {
                "highway" => "primary",
                "oneway" => "yes",
                "ref" => "A1",
                "destination" => "Internal",
            },
            "KH" => {
                "highway" => "primary",
                "oneway" => "yes",
                "ref" => "B1",
                "destination" => "Little Italy",
                "destination:ref" => "B1;C1",
            },
            "LK" => {"highway" => "primary", "oneway" => "yes", "ref" => "N1"},
            "KJ" => {"highway" => "primary", "oneway" => "yes", "ref" => "A1"},
            "JI" => {
                "highway" => "primary",
                "oneway" => "yes",
                "ref" => "A1",
                "destination" => "Lancaster",
            },
        };

        let nodes = gurka::nodes! {
            "J" => {"highway" => "traffic_signals", "name" => "Mannenbashi East"},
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
            &nodes,
            &Relations::new(),
            "test/data/gurka_instructions_turn_toward",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

/// Routes `from` -> `to` and checks the start / `maneuver` / destination maneuvers and the
/// instructions of the middle one.
fn check(
    from: &str,
    to: &str,
    maneuver: ManeuverType,
    text: &str,
    verbal_succinct: &str,
    verbal_alert: &str,
    verbal_pre: &str,
    verbal_post: &str,
) {
    let result = do_action_waypoints(
        Action::Route,
        map(),
        &[from, to],
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    );

    expect_maneuvers(
        &result,
        &[ManeuverType::KStart, maneuver, ManeuverType::KDestination],
    );
    let maneuver_index = 1;

    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        text,
        verbal_succinct,
        verbal_alert,
        verbal_pre,
        verbal_post,
    );
}

#[test]
fn instructions_turn_toward_turn_right_toward() {
    check(
        "A",
        "E",
        ManeuverType::KRight,
        "Turn right toward Baltimore/Washington.",
        "Turn right toward Baltimore, Washington. Then You will arrive at your destination.",
        "Turn right toward Baltimore.",
        "Turn right toward Baltimore, Washington. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );
}

#[test]
fn instructions_turn_toward_sharp_right_toward() {
    check(
        "A",
        "D",
        ManeuverType::KSharpRight,
        "Make a sharp right toward Pittsburgh/Columbus.",
        "Make a sharp right toward Pittsburgh, Columbus. Then You will arrive at your destination.",
        "Make a sharp right toward Pittsburgh.",
        "Make a sharp right toward Pittsburgh, Columbus. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );
}

#[test]
fn instructions_turn_toward_bear_right_toward() {
    check(
        "A",
        "F",
        ManeuverType::KSlightRight,
        "Bear right toward Philadelphia/New York.",
        "Bear right toward Philadelphia, New York. Then You will arrive at your destination.",
        "Bear right toward Philadelphia.",
        "Bear right toward Philadelphia, New York. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );
}

#[test]
fn instructions_turn_toward_turn_right_toward_ignore_junction_name() {
    check(
        "G",
        "I",
        ManeuverType::KRight,
        "Turn right toward Lancaster.",
        "Turn right toward Lancaster. Then You will arrive at your destination.",
        "Turn right toward Lancaster.",
        "Turn right toward Lancaster. Then You will arrive at your destination.",
        "Continue for 80 meters.",
    );
}

#[test]
fn instructions_turn_toward_turn_left_toward() {
    check(
        "C",
        "E",
        ManeuverType::KLeft,
        "Turn left toward Baltimore/Washington.",
        "Turn left toward Baltimore, Washington. Then You will arrive at your destination.",
        "Turn left toward Baltimore.",
        "Turn left toward Baltimore, Washington. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );
}

#[test]
fn instructions_turn_toward_sharp_left_toward() {
    check(
        "C",
        "F",
        ManeuverType::KSharpLeft,
        "Make a sharp left toward Philadelphia/New York.",
        "Make a sharp left toward Philadelphia, New York. Then You will arrive at your destination.",
        "Make a sharp left toward Philadelphia.",
        "Make a sharp left toward Philadelphia, New York. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );
}

#[test]
fn instructions_turn_toward_bear_left_toward() {
    check(
        "C",
        "D",
        ManeuverType::KSlightLeft,
        "Bear left toward Pittsburgh/Columbus.",
        "Bear left toward Pittsburgh, Columbus. Then You will arrive at your destination.",
        "Bear left toward Pittsburgh.",
        "Bear left toward Pittsburgh, Columbus. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );
}

#[test]
fn instructions_turn_toward_turn_left_toward_using_internal_edge() {
    check(
        "M",
        "H",
        ManeuverType::KLeft,
        "Turn left toward B1/C1/Little Italy.",
        "Turn left toward B1, Little Italy. Then You will arrive at your destination.",
        "Turn left toward B1.",
        "Turn left toward B1, Little Italy. Then You will arrive at your destination.",
        "Continue for 200 meters.",
    );
}

#[test]
fn instructions_turn_toward_left_uturn_toward_using_internal_edges() {
    check(
        "M",
        "I",
        ManeuverType::KUturnLeft,
        "Make a left U-turn toward Lancaster.",
        "Make a left U-turn toward Lancaster. Then You will arrive at your destination.",
        "Make a left U-turn toward Lancaster.",
        "Make a left U-turn toward Lancaster. Then You will arrive at your destination.",
        "Continue for 100 meters.",
    );
}
