//! Port of `test/gurka/test_instructions_keep_nonhighway_signs.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, assert, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

const NO_OPTS: [(&str, &str); 0] = [];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 1000.0;
        let ascii_map = r"
                  C--D      J--K
          A--B<--G--H--I<--N--O
                  E--F      L--M
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "", "ref" => "A1"},
            "BC" => {"highway" => "primary",
                     "name" => "",
                     "ref" => "B1",
                     "destination" => "Harrisburg;Lancaster",
                     "destination:ref" => "B1"},
            "CD" => {"highway" => "primary", "name" => "", "ref" => "B1"},
            "BE" => {"highway" => "primary",
                     "name" => "",
                     "ref" => "B2",
                     "destination" => "Baltimore;Washington",
                     "destination:ref" => "B2"},
            "EF" => {"highway" => "primary", "name" => "", "ref" => "B2"},
            "BG" => {"highway" => "primary",
                     "name" => "",
                     "ref" => "B3",
                     "destination" => "New York;Philadelphia",
                     "destination:ref" => "B3"},
            "GH" => {"highway" => "primary", "name" => "", "ref" => "B3"},
            "HI" => {"highway" => "primary", "name" => "", "ref" => "B3"},
            "IJ" => {"highway" => "primary",
                     "name" => "",
                     "ref" => "C1",
                     "junction:ref" => "22A",
                     "destination" => "Harrisburg;Lancaster",
                     "destination:ref" => "C1"},
            "JK" => {"highway" => "primary", "name" => "", "ref" => "C1"},
            "IL" => {"highway" => "primary",
                     "name" => "",
                     "ref" => "C2",
                     "junction:ref" => "22C",
                     "destination" => "Baltimore;Washington",
                     "destination:ref" => "C2"},
            "LM" => {"highway" => "primary", "name" => "", "ref" => "C2"},
            "IN" => {"highway" => "primary",
                     "name" => "",
                     "ref" => "C3",
                     "junction:ref" => "22B",
                     "destination" => "New York;Philadelphia",
                     "destination:ref" => "C3"},
            "NO" => {"highway" => "primary", "name" => "", "ref" => "C3"},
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
            "test/data/gurka_instructions_keep_nonhighway_signs",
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
        NO_OPTS,
        None,
        None,
        "break",
        None,
    )
}

fn expect_keep(result: &proto::Api, keep: ManeuverType) {
    assert::raw::expect_maneuvers(
        result,
        &[ManeuverType::KStart, keep, ManeuverType::KDestination],
    );
}

///////////////////////////////////////////////////////////////////////////////
// Keep right
#[test]
fn instructions_keep_non_highway_signs_keep_right_branch_toward() {
    let result = route("A", "F");

    // Verify maneuver types
    expect_keep(&result, ManeuverType::KStayRight);
    let maneuver_index = 1;

    // Verify the keep right toward instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep right to take B2 toward Baltimore/Washington.",
        "",
        "Keep right to take B2.",
        "Keep right to take B2 toward Baltimore, Washington.",
        "Continue for 5 kilometers.",
    );
}

///////////////////////////////////////////////////////////////////////////////
// Keep left
#[test]
fn instructions_keep_non_highway_signs_keep_left_branch_toward() {
    let result = route("A", "D");

    // Verify maneuver types
    expect_keep(&result, ManeuverType::KStayLeft);
    let maneuver_index = 1;

    // Verify the keep left toward instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep left to take B1 toward Harrisburg/Lancaster.",
        "",
        "Keep left to take B1.",
        "Keep left to take B1 toward Harrisburg, Lancaster.",
        "Continue for 5 kilometers.",
    );
}

///////////////////////////////////////////////////////////////////////////////
// Keep straight
#[test]
fn instructions_keep_non_highway_signs_keep_straight_branch_toward() {
    let result = route("A", "H");

    // Verify maneuver types
    expect_keep(&result, ManeuverType::KStayStraight);
    let maneuver_index = 1;

    // Verify the keep straight toward instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep straight to take B3 toward New York/Philadelphia.",
        "",
        "Keep straight to take B3.",
        "Keep straight to take B3 toward New York, Philadelphia.",
        "Continue for 4 kilometers.",
    );
}

///////////////////////////////////////////////////////////////////////////////
// Keep right to take exit number
#[test]
fn instructions_keep_non_highway_signs_keep_right_exit_number_branch_toward() {
    let result = route("H", "M");

    // Verify maneuver types
    expect_keep(&result, ManeuverType::KStayRight);
    let maneuver_index = 1;

    // Verify the keep right to take exit number toward instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep right to take exit 22C onto C2 toward Baltimore/Washington.",
        "",
        "Keep right to take exit 22C.",
        "Keep right to take exit 22C onto C2 toward Baltimore, Washington.",
        "Continue for 5 kilometers.",
    );
}

///////////////////////////////////////////////////////////////////////////////
// Keep left to take exit number
#[test]
fn instructions_keep_non_highway_signs_keep_left_exit_number_branch_toward() {
    let result = route("H", "K");

    // Verify maneuver types
    expect_keep(&result, ManeuverType::KStayLeft);
    let maneuver_index = 1;

    // Verify the keep left to take exit number toward instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep left to take exit 22A onto C1 toward Harrisburg/Lancaster.",
        "",
        "Keep left to take exit 22A.",
        "Keep left to take exit 22A onto C1 toward Harrisburg, Lancaster.",
        "Continue for 5 kilometers.",
    );
}

///////////////////////////////////////////////////////////////////////////////
// Keep straight to take exit number
#[test]
fn instructions_keep_non_highway_signs_keep_straight_exit_number_branch_toward() {
    let result = route("H", "O");

    // Verify maneuver types
    expect_keep(&result, ManeuverType::KStayStraight);
    let maneuver_index = 1;

    // Verify the keep straight to take exit number toward instructions
    assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep straight to take exit 22B onto C3 toward New York/Philadelphia.",
        "",
        "Keep straight to take exit 22B.",
        "Keep straight to take exit 22B onto C3 toward New York, Philadelphia.",
        "Continue for 4 kilometers.",
    );
}
