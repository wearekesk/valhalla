//! Port of `test/gurka/test_instructions_collapse_merge.cc`.

#![allow(clippy::unreadable_literal)]

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn instructions_collapse_merge() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 1000.0;

        let ascii_map = r"
           A
           |
           N
          /| \
    E----D-|-----------C
    F------|-----G-----H
           |   J
       L---|--<-K-----M
           | I
           |/
           O
           |
           B

    ";

        let ways = gurka::ways! {
            "ANOB" => {"highway" => "primary", "name" => "Main Street"},
            "CDE" => {
                "highway" => "motorway",
                "ref" => "A 76",
                "name" => "Pennsylvania Turnpike",
                "oneway" => "yes",
            },
            "FGH" => {
                "highway" => "motorway",
                "ref" => "A 76",
                "name" => "Pennsylvania Turnpike",
                "oneway" => "yes",
            },
            "LKM" => {"highway" => "motorway", "ref" => "A 70", "name" => "", "oneway" => "yes"},
            "ND" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Pittsburgh",
                "destination:ref" => "A 76 West",
            },
            "NG" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Philadelphia",
                "destination:ref" => "A 76 East",
            },
            "OI" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Philadelphia;Baltimore",
                "destination:ref" => "A 76 East;A 70 East",
            },
            "IJ" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes"},
            "JG" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes"},
            "IK" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Baltimore",
                "destination:ref" => "A 70 East",
            },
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
            "test/data/gurka_instructions_merge",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        instructions_collapse_merge(),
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
fn instructions_collapse_merge_right_ramp_merge() {
    let result = route("A", "E");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRampRight,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Ramp right with collapsed merge
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right to take the A 76 West ramp toward Pittsburgh.",
        "",
        "Turn right to take the A 76 West ramp.",
        "Turn right to take the A 76 West ramp toward Pittsburgh.",
        "Continue for 5 kilometers.",
    );
}

#[test]
fn instructions_collapse_merge_left_ramp_merge() {
    let result = route("A", "H");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRampLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Ramp left with collapsed merge
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left to take the A 76 East ramp toward Philadelphia.",
        "",
        "Turn left to take the A 76 East ramp.",
        "Turn left to take the A 76 East ramp toward Philadelphia.",
        "Continue for 8 kilometers.",
    );
}

#[test]
fn instructions_collapse_merge_right_ramp_left_fork_merge() {
    let result = route("B", "H");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRampRight,
            ManeuverType::KStayLeft,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Right ramp
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right to take the A 76 East/A 70 East ramp toward Philadelphia/Baltimore.",
        "",
        "Turn right to take the A 76 East ramp.",
        "Turn right to take the A 76 East, A 70 East ramp toward Philadelphia, Baltimore.",
        "Continue for 2.5 kilometers.",
    );

    maneuver_index += 1;

    // Keep left with collapsed merge
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep left to take A 76/Pennsylvania Turnpike.",
        "",
        "Keep left to take A 76.",
        "Keep left to take A 76, Pennsylvania Turnpike.",
        "Continue for 8 kilometers.",
    );
}

#[test]
fn instructions_collapse_merge_right_ramp_right_fork_merge() {
    let result = route("B", "M");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRampRight,
            ManeuverType::KStayRight,
            ManeuverType::KDestination,
        ],
    );
    let mut maneuver_index = 1;

    // Right ramp
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn right to take the A 70 East ramp toward Baltimore.",
        "",
        "Turn right to take the A 70 East ramp.",
        "Turn right to take the A 70 East ramp toward Baltimore.",
        "Continue for 2.5 kilometers.",
    );

    maneuver_index += 1;

    // Keep right with collapsed merge
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep right to take A 70 East toward Baltimore.",
        "",
        "Keep right to take A 70 East.",
        "Keep right to take A 70 East toward Baltimore.",
        "Continue for 6 kilometers.",
    );
}
