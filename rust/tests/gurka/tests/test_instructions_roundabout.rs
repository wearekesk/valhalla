//! Port of `test/gurka/test_instructions_roundabout.cc`.

#![allow(clippy::unreadable_literal, clippy::too_many_lines)]

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn admin() -> String {
    format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    )
}

fn instructions_roundabout() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 100.0;

        let ascii_map = r"
            I
            |
            H
           / \
       A--B   E--F-G
           \ /
            C
            |
            D
    ";

        let ways = gurka::ways! {
            "AB" => {
                "highway" => "primary",
                "name" => "East Governor Road",
                "ref" => "A 1",
                "direction" => "East",
                "destination" => "München;Kürten;Dhünn",
                "destination:ref" => "A 95;B 2;B 300",
            },
            "BCEHB" => {"highway" => "primary", "oneway" => "yes", "junction" => "roundabout", "name" => ""},
            "CD" => {"highway" => "primary", "name" => "Homestead Lane"},
            "EF" => {
                "highway" => "primary",
                "name" => "East Governor Road",
                "ref" => "A 1",
                "direction" => "East",
            },
            "FG" => {"highway" => "primary", "ref" => "A 1", "direction" => "East"},
            "HI" => {"highway" => "primary", "name" => ""},
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.1079374, 52.0887174),
        );
        let admin = admin();
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_roundabouts",
            [
                ("mjolnir.data_processing.use_direction_on_ways", "true"),
                ("mjolnir.admin", admin.as_str()),
            ],
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        instructions_roundabout(),
        &[from, to],
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

/*************************************************************/

// enter_roundabout_verbal
// "0": "Enter the roundabout."
#[test]
fn instructions_roundabout_roundabout_enter_only() {
    let result = route("A", "E");
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KDestination,
        ],
    );

    // TODO: known issue - future update to end on a roundabout
    //  Verify the enter_roundabout instructions
}

// enter_roundabout_verbal
// "1": "Enter the roundabout and take the <ORDINAL_VALUE> exit."
#[test]
fn instructions_roundabout_roundabout_ordinal_only() {
    let result = route("A", "I");
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the enter_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "",
    );

    // Verify the exit_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index + 1,
        "Exit the roundabout.",
        "Exit the roundabout. Then You will arrive at your destination.",
        "",
        "Exit the roundabout. Then You will arrive at your destination.",
        "Continue for 200 meters.",
    );
}

// enter_roundabout_verbal
// "2": "Enter the roundabout and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_STREET_NAMES>."
#[test]
fn instructions_roundabout_roundabout_onto_street_name() {
    let result = route("A", "D");
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the enter_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter the roundabout and take the 1st exit onto Homestead Lane.",
        "Enter the roundabout and take the 1st exit.",
        "Enter the roundabout and take the 1st exit onto Homestead Lane.",
        "Enter the roundabout and take the 1st exit onto Homestead Lane.",
        "",
    );

    // Verify the exit_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index + 1,
        "Exit the roundabout onto Homestead Lane.",
        "Exit the roundabout. Then You will arrive at your destination.",
        "",
        "Exit the roundabout onto Homestead Lane. Then You will arrive at your destination.",
        "Continue for 200 meters.",
    );
}

// enter_roundabout_verbal
// "3": "Enter the roundabout and take the <ORDINAL_VALUE> exit onto
// <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>."
#[test]
fn instructions_roundabout_roundabout_onto_begin_street_name() {
    let result = route("A", "G");
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the enter_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter the roundabout and take the 2nd exit onto East Governor Road/A 1 East.",
        "Enter the roundabout and take the 2nd exit.",
        "Enter the roundabout and take the 2nd exit onto East Governor Road.",
        "Enter the roundabout and take the 2nd exit onto East Governor Road, A 1 East.",
        "",
    );

    // Verify the exit_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index + 1,
        "Exit the roundabout onto East Governor Road/A 1 East. Continue on A 1 East.",
        "Exit the roundabout.",
        "",
        "Exit the roundabout onto East Governor Road, A 1 East.",
        "Continue on A 1 East for 300 meters.",
    );
}

// enter_roundabout_verbal
// "4": "Enter the roundabout and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>."
#[test]
fn instructions_roundabout_roundabout_toward() {
    let result = route("I", "A");
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the enter_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter the roundabout and take the 1st exit toward A 95/B 2/München/Kürten.",
        "Enter the roundabout and take the 1st exit toward A 95, München.",
        "Enter the roundabout and take the 1st exit toward A 95.",
        "Enter the roundabout and take the 1st exit toward A 95, München.",
        "",
    );

    // Verify the exit_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index + 1,
        "Exit the roundabout toward A 95/B 2/München/Kürten.",
        "Exit the roundabout toward A 95, München. Then You will arrive at your destination.",
        "",
        "Exit the roundabout toward A 95, München. Then You will arrive at your destination.",
        "Continue for 200 meters.",
    );
}

#[test]
fn instructions_roundabout_roundabout_exit_suppressed() {
    let map = instructions_roundabout();
    let from = map.nodes["A"];
    let to = map.nodes["I"];
    let request = format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],"costing":"auto","roundabout_exits":false}}"#,
        from.lat(),
        from.lng(),
        to.lat(),
        to.lng()
    );
    let result = do_action(Action::Route, map, &request, None, None);

    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the enter_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Continue for 200 meters.",
    );

    // Verify the exit_roundabout is suppressed
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index + 1,
        "You have arrived at your destination.",
        "",
        "You will arrive at your destination.",
        "You have arrived at your destination.",
        "",
    );
}

/*************************************************************/
#[test]
fn instructions_roundabout_regression_turn_channel_roundabout_exit_regression() {
    // Regression test for roundabout exit that is also a turn channel
    // https://www.openstreetmap.org/query?lat=48.62346&lon=2.46777#map=18/48.62310/2.46813
    let ascii_map = r"
    K---L--------O---P
    1   \       /
         M     N
         \    /2
    A     E--F
    |    /    \
    B---D      G---J
    |    \    /
    C     I--H

  ";

    let ways = gurka::ways! {
        "ABC" => {"highway" => "service"},
        "BD" => {"highway" => "tertiary"},
        "DIHGFED" => {"highway" => "secondary", "junction" => "roundabout", "name" => ""},
        "GJ" => {"highway" => "secondary"},
        "KLOP" => {"highway" => "trunk", "oneway" => "yes", "name" => "La Francilienne"},
        "LME" => {
            "highway" => "trunk_link",
            "oneway" => "yes",
            "destination" => "Corbeil-Esses-Centre; Z.I. de l'Apport Paris;Ports",
            "junction:ref" => "30",
        },
        "FNO" => {"highway" => "trunk_link", "oneway" => "yes", "name" => ""},
    };

    let nodes = gurka::nodes! {
        "L" => {
            "highway" => "motorway_junction",
            "ref" => "30",
            "exit_to" => "Corbeil-Essonnes centre",
        },
    };

    let gridsize = 10.0;
    let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(5.1079374, 52.0887174));

    let admin = admin();
    let map = buildtiles_with(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        "test/data/gurka_roundabouts_regression",
        [("mjolnir.admin", admin.as_str())],
    );

    let from = map.nodes["1"];
    let to = map.nodes["2"];
    let request = format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}},{{"lat":{:.6},"lon":{:.6}}}],"costing":"auto"}}"#,
        from.lat(),
        from.lng(),
        to.lat(),
        to.lng()
    );

    let result = do_action(Action::Route, &map, &request, None, None);
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KExitRight,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestinationRight,
        ],
    );
    let maneuver_index = 2;

    // Verify the enter_roundabout instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "",
    );

    let maneuver_index = 4;
    // Verify the exit_roundabout is suppressed
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Your destination is on the right.",
        "",
        "Your destination will be on the right.",
        "Your destination is on the right.",
        "",
    );
}
