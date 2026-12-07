//! Port of `test/gurka/test_instructions_bear.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 1000.0;

        let ascii_map = r"
             G
             |    C--D
          A--B<
             |    E--F
             H
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "9th Street"},
            "BC" => {"highway" => "primary", "name" => "Hayes Street"},
            "CD" => {"highway" => "primary", "name" => "Hayes Street"},
            "BE" => {"highway" => "primary", "name" => "Larkin Street"},
            "EF" => {"highway" => "primary", "name" => "Larkin Street"},
            "HBG" => {"highway" => "primary", "name" => "Market Street", "oneway" => "yes"},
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
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_bear",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map(),
        &[from, to],
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    )
}

// Keep right
#[test]
fn instructions_bear_keep_right_branch_toward() {
    let result = route("A", "F");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KSlightRight,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the keep right toward instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Bear right onto Larkin Street.",
        "Bear right.",
        "Bear right onto Larkin Street.",
        "Bear right onto Larkin Street.",
        "Continue for 5 kilometers.",
    );
}

// Keep left
#[test]
fn instructions_bear_keep_left_branch_toward() {
    let result = route("A", "D");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KSlightLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the keep left toward instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Bear left onto Hayes Street.",
        "Bear left.",
        "Bear left onto Hayes Street.",
        "Bear left onto Hayes Street.",
        "Continue for 5 kilometers.",
    );
}
