//! Port of `test/gurka/test_instructions_ferry_toward.cc`.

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
          A--B----C--D
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "trunk", "name" => "", "ref" => "A1"},
            "BC" => {
                "motor_vehicle" => "yes",
                "motorcar" => "yes",
                "bicycle" => "yes",
                "foot" => "yes",
                "horse" => "no",
                "duration" => "01:25",
                "route" => "ferry",
                "operator" => "Cape May-Lewes Ferry",
                "name" => "Cape May-Lewes Ferry",
                "ref" => "A1",
                "destination:forward" => "Cape May",
                "destination:backward" => "Lewes",
            },
            "CD" => {"highway" => "trunk", "name" => "", "ref" => "A1"},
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
            "test/data/gurka_instructions_ferry_toward",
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

// Take the ferry toward (forward)
// "3": "Take the ferry toward <TOWARD_SIGN>."
#[test]
fn instructions_ferry_toward_take_ferry_toward_forward() {
    let result = route("A", "D");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KFerryEnter,
            ManeuverType::KFerryExit,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the ferry toward instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Take the ferry toward Cape May.",
        "",
        "Take the ferry toward Cape May.",
        "Take the ferry toward Cape May.",
        "Continue for 3 kilometers.",
    );
}

// Take the ferry toward (backward)
// "3": "Take the ferry toward <TOWARD_SIGN>."
#[test]
fn instructions_ferry_toward_take_ferry_toward_backward() {
    let result = route("D", "A");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KFerryEnter,
            ManeuverType::KFerryExit,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the ferry toward instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Take the ferry toward Lewes.",
        "",
        "Take the ferry toward Lewes.",
        "Take the ferry toward Lewes.",
        "Continue for 3 kilometers.",
    );
}
