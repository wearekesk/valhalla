//! Port of `test/gurka/test_instructions_named_roundabout.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, assert, buildtiles_with, do_action, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

const NO_OPTS: [(&str, &str); 0] = [];

fn map() -> &'static Map {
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
            "AB" => {"highway" => "primary",
                     "name" => "East Governor Road",
                     "ref" => "A 1",
                     "direction" => "East",
                     "destination" => "München;Kürten;Dhünn",
                     "destination:ref" => "A 95;B 2;B 300"},
            "BCEHB" => {"highway" => "primary",
                        "oneway" => "yes",
                        "junction" => "roundabout",
                        "name" => "Dupont Circle"},
            "CD" => {"highway" => "primary", "name" => "Homestead Lane"},
            "EF" => {"highway" => "primary",
                     "name" => "East Governor Road",
                     "ref" => "A 1",
                     "direction" => "East"},
            "FG" => {"highway" => "primary", "ref" => "A 1", "direction" => "East"},
            "HI" => {"highway" => "primary", "name" => ""},
        };
        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.107_937_4, 52.088_717_4),
        );
        let admin = format!(
            "{}test/data/netherlands_admin.sqlite",
            gurka::test_utils::source_dir()
        );
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_named_roundabouts",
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
        map(),
        &[from, to],
        "auto",
        NO_OPTS,
        None,
        None,
        "break",
        None,
    )
}

/*************************************************************/

// enter_roundabout_verbal
// "8": "Enter <STREET_NAMES>"
#[test]
fn instructions_named_roundabout_roundabout_enter_only() {
    let result = route("A", "E");
    assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KDestination,
        ],
    );

    // TODO: known issue - future update to end on a roundabout
}

// enter_roundabout_verbal
// 9": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit."
#[test]
fn instructions_named_roundabout_roundabout_ordinal_only() {
    let result = route("A", "I");
    assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Verify the enter_roundabout instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter Dupont Circle and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter Dupont Circle and take the 3rd exit.",
        "Enter Dupont Circle and take the 3rd exit.",
        "",
    );

    // Verify the exit_roundabout instructions
    maneuver_index += 1;
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Exit the roundabout.",
        "Exit the roundabout. Then You will arrive at your destination.",
        "",
        "Exit the roundabout. Then You will arrive at your destination.",
        "Continue for 200 meters.",
    );
}

// enter_roundabout_verbal
// "10": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto <ROUNDABOUT_EXIT_STREET_NAMES>."
#[test]
fn instructions_named_roundabout_roundabout_onto_street_name() {
    let result = route("A", "D");
    assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Verify the enter_roundabout instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter Dupont Circle and take the 1st exit onto Homestead Lane.",
        "Enter the roundabout and take the 1st exit.",
        "Enter Dupont Circle and take the 1st exit onto Homestead Lane.",
        "Enter Dupont Circle and take the 1st exit onto Homestead Lane.",
        "",
    );

    // Verify the exit_roundabout instructions
    maneuver_index += 1;
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Exit the roundabout onto Homestead Lane.",
        "Exit the roundabout. Then You will arrive at your destination.",
        "",
        "Exit the roundabout onto Homestead Lane. Then You will arrive at your destination.",
        "Continue for 200 meters.",
    );
}

// enter_roundabout_verbal
// "11": Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit onto
// <ROUNDABOUT_EXIT_BEGIN_STREET_NAMES>."
#[test]
fn instructions_named_roundabout_roundabout_onto_begin_street_name() {
    let result = route("A", "G");
    assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Verify the enter_roundabout instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter Dupont Circle and take the 2nd exit onto East Governor Road/A 1 East.",
        "Enter the roundabout and take the 2nd exit.",
        "Enter Dupont Circle and take the 2nd exit onto East Governor Road.",
        "Enter Dupont Circle and take the 2nd exit onto East Governor Road, A 1 East.",
        "",
    );

    // Verify the exit_roundabout instructions
    maneuver_index += 1;
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Exit the roundabout onto East Governor Road/A 1 East. Continue on A 1 East.",
        "Exit the roundabout.",
        "",
        "Exit the roundabout onto East Governor Road, A 1 East.",
        "Continue on A 1 East for 300 meters.",
    );
}

// enter_roundabout_verbal
// "12": "Enter <STREET_NAMES> and take the <ORDINAL_VALUE> exit toward <TOWARD_SIGN>."
#[test]
fn instructions_named_roundabout_roundabout_toward() {
    let result = route("I", "A");
    assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KRoundaboutExit,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Verify the enter_roundabout instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter Dupont Circle and take the 1st exit toward A 95/B 2/München/Kürten.",
        "Enter the roundabout and take the 1st exit toward A 95, München.",
        "Enter Dupont Circle and take the 1st exit toward A 95.",
        "Enter Dupont Circle and take the 1st exit toward A 95, München.",
        "",
    );

    // Verify the exit_roundabout instructions
    maneuver_index += 1;
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Exit the roundabout toward A 95/B 2/München/Kürten.",
        "Exit the roundabout toward A 95, München. Then You will arrive at your destination.",
        "",
        "Exit the roundabout toward A 95, München. Then You will arrive at your destination.",
        "Continue for 200 meters.",
    );
}

#[test]
fn instructions_named_roundabout_roundabout_exit_suppressed() {
    let map = map();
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

    assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRoundaboutEnter,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Verify the enter_roundabout instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Enter Dupont Circle and take the 3rd exit.",
        "Enter the roundabout and take the 3rd exit.",
        "Enter Dupont Circle and take the 3rd exit.",
        "Enter Dupont Circle and take the 3rd exit.",
        "Continue for 200 meters.",
    );

    // Verify the exit_roundabout is suppressed
    maneuver_index += 1;
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "You have arrived at your destination.",
        "",
        "You will arrive at your destination.",
        "You have arrived at your destination.",
        "",
    );
}
