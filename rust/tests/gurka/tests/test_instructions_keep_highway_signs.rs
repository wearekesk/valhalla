//! Port of `test/gurka/test_instructions_keep_highway_signs.cc`.

#![allow(clippy::too_many_arguments)]

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, Ways, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn build(ascii_map: &str, ways: &Ways, workdir: &str) -> Map {
    let gridsize_metres = 1000.0;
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
        ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        [("mjolnir.admin", admin.as_str())],
    )
}

/// Routes `from` -> `to` and checks the start / `maneuver` / destination maneuvers and the
/// instructions of the middle one.
fn check(
    map: &Map,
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
        map,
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

fn signs_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
                C--D      J--K
          A--B<--G--H--I<--N--O
                E--F      L--M
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway", "name" => "", "ref" => "A1"},
            "BC" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "B1",
                "destination" => "Harrisburg;Lancaster",
                "destination:ref" => "B1",
            },
            "CD" => {"highway" => "motorway", "name" => "", "ref" => "B1"},
            "BE" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "B2",
                "destination" => "Baltimore;Washington",
                "destination:ref" => "B2",
            },
            "EF" => {"highway" => "motorway", "name" => "", "ref" => "B2"},
            "BG" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "B3",
                "destination" => "New York;Philadelphia",
                "destination:ref" => "B3",
            },
            "GH" => {"highway" => "motorway", "name" => "", "ref" => "B3"},
            "HI" => {"highway" => "motorway", "name" => "", "ref" => "B3"},
            "IJ" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "C1",
                "junction:ref" => "22A",
                "destination" => "Harrisburg;Lancaster",
                "destination:ref" => "C1",
            },
            "JK" => {"highway" => "motorway", "name" => "", "ref" => "C1"},
            "IL" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "C2",
                "junction:ref" => "22C",
                "destination" => "Baltimore;Washington",
                "destination:ref" => "C2",
            },
            "LM" => {"highway" => "motorway", "name" => "", "ref" => "C2"},
            "IN" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "C3",
                "junction:ref" => "22B",
                "destination" => "New York;Philadelphia",
                "destination:ref" => "C3",
            },
            "NO" => {"highway" => "motorway", "name" => "", "ref" => "C3"},
        };
        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_keep_highway_signs",
        )
    })
}

#[test]
fn instructions_keep_highway_signs_keep_right_branch_toward() {
    check(
        signs_map(),
        "A",
        "F",
        ManeuverType::KStayRight,
        "Keep right to take B2 toward Baltimore/Washington.",
        "",
        "Keep right to take B2.",
        "Keep right to take B2 toward Baltimore, Washington.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_keep_highway_signs_keep_left_branch_toward() {
    check(
        signs_map(),
        "A",
        "D",
        ManeuverType::KStayLeft,
        "Keep left to take B1 toward Harrisburg/Lancaster.",
        "",
        "Keep left to take B1.",
        "Keep left to take B1 toward Harrisburg, Lancaster.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_keep_highway_signs_keep_straight_branch_toward() {
    check(
        signs_map(),
        "A",
        "H",
        ManeuverType::KStayStraight,
        "Keep straight to take B3 toward New York/Philadelphia.",
        "",
        "Keep straight to take B3.",
        "Keep straight to take B3 toward New York, Philadelphia.",
        "Continue for 4 kilometers.",
    );
}

// "5": "Keep <RELATIVE_DIRECTION> to take exit <NUMBER_SIGN> toward <TOWARD_SIGN>."
#[test]
fn instructions_keep_highway_signs_keep_right_exit_number_branch_toward() {
    check(
        signs_map(),
        "H",
        "M",
        ManeuverType::KStayRight,
        "Keep right to take exit 22C onto C2 toward Baltimore/Washington.",
        "",
        "Keep right to take exit 22C.",
        "Keep right to take exit 22C onto C2 toward Baltimore, Washington.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_keep_highway_signs_keep_left_exit_number_branch_toward() {
    check(
        signs_map(),
        "H",
        "K",
        ManeuverType::KStayLeft,
        "Keep left to take exit 22A onto C1 toward Harrisburg/Lancaster.",
        "",
        "Keep left to take exit 22A.",
        "Keep left to take exit 22A onto C1 toward Harrisburg, Lancaster.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_keep_highway_signs_keep_straight_exit_number_branch_toward() {
    check(
        signs_map(),
        "H",
        "O",
        ManeuverType::KStayStraight,
        "Keep straight to take exit 22B onto C3 toward New York/Philadelphia.",
        "",
        "Keep straight to take exit 22B.",
        "Keep straight to take exit 22B onto C3 toward New York, Philadelphia.",
        "Continue for 4 kilometers.",
    );
}

fn four_lanes_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        //  Location: 42.4909166, -83.4193516
        let ascii_map = r"
                ---C--D--E
          A--B<         F---------\G--H
                ---I--J
    ";
        let ways = gurka::ways! {
            "AB" => {
                "highway" => "motorway",
                "name" => "Walter P Reuther Freeway",
                "ref" => "I 696 West",
                "oneway" => "yes",
                "lanes" => "4",
                "turn:lanes" => "slight_left|slight_left|slight_right|slight_right",
            },
            "BC" => {
                "highway" => "motorway",
                "name" => "Walter P Reuther Freeway",
                "ref" => "I 696 West",
                "oneway" => "yes",
                "lanes" => "2",
                "destination" => "Lansing",
                "destination:ref" => "I 96 West",
            },
            "CD" => {
                "highway" => "motorway",
                "name" => "Walter P Reuther Freeway",
                "ref" => "I 696 West",
                "oneway" => "yes",
                "lanes" => "2",
            },
            "DE" => {
                "highway" => "motorway",
                "name" => "Walter P Reuther Freeway",
                "ref" => "I 696 West",
                "oneway" => "yes",
                "lanes" => "2",
            },
            "EG" => {
                "highway" => "motorway",
                "name" => "Walter P Reuther Freeway",
                "ref" => "I 696 West",
                "oneway" => "yes",
                "lanes" => "2",
            },
            "FG" => {"highway" => "motorway", "name" => "", "ref" => "I 96 West", "oneway" => "yes"},
            "GH" => {"highway" => "motorway", "name" => "", "ref" => "I 96 West", "oneway" => "yes"},
            "BI" => {
                "highway" => "motorway_link",
                "name" => "",
                "oneway" => "yes",
                "lanes" => "2",
                "destination" => "Toledo",
                "destination:ref" => "I 96 East;I 275",
                "junction:ref" => "1",
            },
            "IJ" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes", "lanes" => "2"},
        };
        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_keep_highway_signs_4lanes_to_2and2",
        )
    })
}

#[test]
fn instructions_keep_highway4_lanes_to2_and2_keep_left_branch_toward() {
    check(
        four_lanes_map(),
        "A",
        "H",
        ManeuverType::KStayLeft,
        "Keep left to stay on I 696 West/Walter P Reuther Freeway toward Lansing.",
        "",
        "Keep left to stay on I 696 West.",
        "Keep left to stay on I 696 West, Walter P Reuther Freeway toward Lansing.",
        "Continue for 16 kilometers.",
    );
}

#[test]
fn instructions_keep_highway4_lanes_to2_and2_keep_right_exit_branch_toward() {
    check(
        four_lanes_map(),
        "A",
        "J",
        ManeuverType::KStayRight,
        "Keep right to take exit 1 onto I 96 East/I 275 toward Toledo.",
        "",
        "Keep right to take exit 1.",
        "Keep right to take exit 1 onto I 96 East, I 275 toward Toledo.",
        "Continue for 6 kilometers.",
    );
}

fn three_lanes_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        // Location: 41.6915626, -83.5111575
        let ascii_map = r"
                ---C--D
          A--B<
                ---E--F
    ";
        let ways = gurka::ways! {
            "AB" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "I 75 South",
                "oneway" => "yes",
                "lanes" => "3",
                "turn:lanes" => "slight_left|slight_left;through|through",
            },
            "BC" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "I 75 South",
                "oneway" => "yes",
                "lanes" => "2",
                "destination" => "Dayton",
                "destination:ref" => "I 75 South",
            },
            "CD" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "I 75 South",
                "oneway" => "yes",
                "lanes" => "2",
            },
            "BE" => {
                "highway" => "motorway_link",
                "name" => "",
                "lanes" => "2",
                "oneway" => "yes",
                "destination" => "Cleveland",
                "destination:ref" => "I 280 South",
                "junction:ref" => "208",
            },
            "EF" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes", "lanes" => "2"},
        };
        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_keep_highway_signs_3lanes_to_2and2",
        )
    })
}

#[test]
fn instructions_keep_highway3_lanes_to2_and2_keep_left_branch_toward() {
    check(
        three_lanes_map(),
        "A",
        "D",
        ManeuverType::KStayLeft,
        "Keep left to stay on I 75 South toward Dayton.",
        "",
        "Keep left to stay on I 75 South.",
        "Keep left to stay on I 75 South toward Dayton.",
        "Continue for 6 kilometers.",
    );
}

#[test]
fn instructions_keep_highway3_lanes_to2_and2_keep_right_exit_branch_toward() {
    check(
        three_lanes_map(),
        "A",
        "F",
        ManeuverType::KStayRight,
        "Keep right to take exit 208 onto I 280 South toward Cleveland.",
        "",
        "Keep right to take exit 208.",
        "Keep right to take exit 208 onto I 280 South toward Cleveland.",
        "Continue for 6 kilometers.",
    );
}

fn two_lanes_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        //  Location: 37.7831899, -121.1946650
        let ascii_map = r"
                ---C--D
          A--B<
                ---E--F
    ";
        let ways = gurka::ways! {
            "AB" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "CA 120",
                "oneway" => "yes",
                "lanes" => "2",
                "turn:lanes" => "through|slight_right",
            },
            "BC" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "CA 120",
                "oneway" => "yes",
                "lanes" => "1",
                "destination" => "Sacramento;Yosemite;Sonora",
                "destination:ref" => "CA 99 North;CA 120",
            },
            "CD" => {
                "highway" => "motorway",
                "name" => "",
                "ref" => "CA 120",
                "oneway" => "yes",
                "lanes" => "1",
            },
            "BE" => {
                "highway" => "motorway_link",
                "name" => "",
                "lanes" => "1",
                "oneway" => "yes",
                "destination" => "Modesto;Fresno",
                "destination:ref" => "CA 99 South",
                "junction:ref" => "6",
            },
            "EF" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes", "lanes" => "1"},
        };
        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_keep_highway_signs_2lanes_to_1and1",
        )
    })
}

#[test]
fn instructions_keep_highway2_lanes_to1_and1_keep_left_branch_toward() {
    check(
        two_lanes_map(),
        "A",
        "D",
        ManeuverType::KStayLeft,
        "Keep left to stay on CA 120 toward Sacramento/Yosemite/Sonora.",
        "",
        "Keep left to stay on CA 120.",
        "Keep left to stay on CA 120 toward Sacramento, Yosemite.",
        "Continue for 6 kilometers.",
    );
}

#[test]
fn instructions_keep_highway2_lanes_to1_and1_keep_right_exit_branch_toward() {
    check(
        two_lanes_map(),
        "A",
        "F",
        ManeuverType::KStayRight,
        "Keep right to take exit 6 onto CA 99 South toward Modesto/Fresno.",
        "",
        "Keep right to take exit 6.",
        "Keep right to take exit 6 onto CA 99 South toward Modesto, Fresno.",
        "Continue for 6 kilometers.",
    );
}
