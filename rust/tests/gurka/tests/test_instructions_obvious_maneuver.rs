//! Port of `test/gurka/test_instructions_obvious_maneuver.cc`.

#![allow(clippy::unreadable_literal)]

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn instructions_obvious_maneuver() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 1000.0;

        let ascii_map = r"
                                ---I
       C-------                /
       A-------B----D----E----G----H----K----L----M
                         |         |     \---N----O
                         |         |
                         |         |
                         F         J
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "Vine Street", "oneway" => "yes"},
            "BC" => {"highway" => "primary", "name" => "Vine Street", "oneway" => "yes"},
            "BD" => {"highway" => "primary", "name" => "Middletown Road"},
            "DE" => {"highway" => "primary", "name" => "Hanover Street"},
            "EF" => {"highway" => "primary", "name" => "Main Street"},
            "EG" => {"highway" => "primary", "name" => "Hanover Street"},
            "GI" => {"highway" => "primary", "name" => "Hanover Street"},
            "GH" => {"highway" => "primary", "name" => "Maple Street"},
            "HJ" => {"highway" => "primary", "name" => "1st Avenue"},
            "HK" => {"highway" => "motorway", "ref" => "US 322", "name" => "", "oneway" => "yes"},
            "KLM" => {"highway" => "motorway", "ref" => "US 422", "name" => "", "oneway" => "yes"},
            "KN" => {"highway" => "motorway_link", "ref" => "US 322", "name" => "", "oneway" => "yes"},
            "NO" => {"highway" => "motorway", "ref" => "US 322", "name" => "", "oneway" => "yes"},
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.1079374, 52.0887174),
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
            "test/data/gurka_instructions_obvious_maneuver",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        instructions_obvious_maneuver(),
        &[from, to],
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn instructions_obvious_maneuver_ignore_simple_name_change() {
    let result = route("B", "F");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 0;

    // Verify single maneuver prior to the right turn
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Drive east on Middletown Road.",
        "Drive east.",
        "",
        "Drive east on Middletown Road.",
        "Continue for 6 kilometers.",
    );

    // Verify right turn
    maneuver_index += 1;
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right onto Main Street.",
        "Turn right.",
        "Turn right onto Main Street.",
        "Turn right onto Main Street.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_obvious_maneuver_ignore_opposing_same_name_intersecting_edge() {
    let result = route("A", "F");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 0;

    // Verify single maneuver prior to the right turn
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Drive east on Vine Street.",
        "Drive east.",
        "",
        "Drive east on Vine Street.",
        "Continue for 11 kilometers.",
    );

    // Verify right turn
    maneuver_index += 1;
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right onto Main Street.",
        "Turn right.",
        "Turn right onto Main Street.",
        "Turn right onto Main Street.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_obvious_maneuver_ignore_same_name_intersecting_edge() {
    let result = route("D", "J");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 0;

    // Verify start maneuver prior to the turn maneuver
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Drive east on Hanover Street.",
        "Drive east.",
        "",
        "Drive east on Hanover Street.",
        "Continue for 9 kilometers.",
    );

    // Verify right turn
    maneuver_index += 1;
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right onto 1st Avenue.",
        "Turn right.",
        "Turn right onto 1st Avenue.",
        "Turn right onto 1st Avenue.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_obvious_maneuver_not_obvious_because_same_name_intersecting_edge_ramp() {
    let result = route("H", "M");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStayLeft,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 0;

    // Verify start maneuver prior to the continune maneuver
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Drive east on US 322.",
        "Drive east.",
        "",
        "Drive east on US 322.",
        "Continue for 3 kilometers.",
    );

    // Verify continue because of same name intersecting edge
    maneuver_index += 1;
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep left to take US 422.",
        "",
        "Keep left to take US 422.",
        "Keep left to take US 422.",
        "Continue for 6 kilometers.",
    );
}
