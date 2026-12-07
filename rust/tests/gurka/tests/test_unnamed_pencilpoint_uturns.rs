//! Port of `test/gurka/test_unnamed_pencilpoint_uturns.cc`.

use gurka::assert::raw;
use gurka::detail::map_to_coordinates;
use gurka::{Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

const COSTING: [&str; 8] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "bicycle",
    "motor_scooter",
    "motorcycle",
    "pedestrian",
];

#[test]
fn standalone_unnamed_pencil_point_uturns() {
    let gridsize_metres = 10.0;

    let ascii_map = r"

        A---B\
        C---D/ E---F---G
                   |   |
                   I---H
    ";

    let ways = gurka::ways! {
        "ABE" => {"highway" => "primary", "name" => "", "oneway" => "-1"},
        "CDE" => {"highway" => "primary", "name" => "", "oneway" => "yes"},
        "EFG" => {"highway" => "primary", "name" => "Silverbrook Road"},
        "GHIF" => {"highway" => "secondary", "name" => "4th Street"},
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
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_avoid_pencil_point_uturns",
        [("mjolnir.admin", admin.as_str())],
    );

    for c in COSTING {
        let result = do_action_waypoints(
            Action::Route,
            &map,
            &["C", "A"],
            c,
            [] as [(&str, &str); 0],
            None,
            None,
            "break",
            None,
        );

        // Verify maneuver types
        raw::expect_maneuvers(
            &result,
            &[
                ManeuverType::KStart,
                ManeuverType::KSharpLeft,
                ManeuverType::KDestination,
            ],
        );

        let maneuver_index = 1;

        // Verify that it takes the sharp left turn
        if c == "pedestrian" {
            raw::expect_instructions_at_maneuver_index(
                &result,
                maneuver_index,
                "Make a sharp left.",
                "Make a sharp left.",
                "Make a sharp left.",
                "Make a sharp left.",
                "Continue for 50 meters.",
            );
        } else {
            raw::expect_instructions_at_maneuver_index(
                &result,
                maneuver_index,
                "Make a sharp left.",
                "Make a sharp left. Then You will arrive at your destination.",
                "Make a sharp left.",
                "Make a sharp left. Then You will arrive at your destination.",
                "Continue for 50 meters.",
            );
        }
    }
}
