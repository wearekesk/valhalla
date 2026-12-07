//! Port of `test/gurka/test_avoid_pencilpoint_uturns.cc`.

use gurka::detail::map_to_coordinates;
use gurka::{Nodes, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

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
#[allow(clippy::too_many_lines)]
fn standalone_avoid_pencil_point_uturns() {
    let gridsize_metres = 10.0;

    let ascii_map = r"

        A---B\
        C---D/ E---F---G
                   |   |
                   I---H
    ";

    let ways = gurka::ways! {
        "ABE" => {"highway" => "primary", "name" => "Silverbrook Road", "oneway" => "-1"},
        "CDE" => {"highway" => "primary", "name" => "Silverbrook Road", "oneway" => "yes"},
        "EFG" => {"highway" => "primary", "name" => "Silverbrook Road"},
        "GHIF" => {"highway" => "secondary", "name" => "4th Street"},
    };

    let build_config = [(
        "mjolnir.admin".to_owned(),
        format!(
            "{}test/data/netherlands_admin.sqlite",
            test_utils::source_dir()
        ),
    )];

    let layout = map_to_coordinates(
        ascii_map,
        gridsize_metres,
        PointLL::new(5.107_937_4, 52.088_717_4),
    );
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_avoid_pencil_point_uturns",
        build_config,
    );

    for c in COSTING {
        let result = gurka::do_action_waypoints(
            Action::Route,
            &map,
            &["C", "A"],
            c,
            NO_OPTIONS,
            None,
            None,
            "break",
            None,
        );

        if c == "bicycle" {
            // Verify maneuver types
            gurka::assert::raw::expect_maneuvers(
                &result,
                &[
                    ManeuverType::KStart,
                    ManeuverType::KUturnLeft,
                    ManeuverType::KDestination,
                ],
            );

            let maneuver_index = 1;

            // Verify the left uturn instructions
            gurka::assert::raw::expect_instructions_at_maneuver_index(
                &result,
                maneuver_index,
                "Make a left U-turn to stay on Silverbrook Road.",
                "Make a left U-turn. Then You will arrive at your destination.",
                "Make a left U-turn to stay on Silverbrook Road.",
                "Make a left U-turn to stay on Silverbrook Road. Then You will arrive at your destination.",
                "Continue for 50 meters.",
            );
        } else if c == "pedestrian" {
            // Verify maneuver types
            gurka::assert::raw::expect_maneuvers(
                &result,
                &[
                    ManeuverType::KStart,
                    ManeuverType::KSharpLeft,
                    ManeuverType::KDestination,
                ],
            );

            let maneuver_index = 1;

            // Verify the sharp left instructions
            gurka::assert::raw::expect_instructions_at_maneuver_index(
                &result,
                maneuver_index,
                "Make a sharp left to stay on Silverbrook Road.",
                "Make a sharp left.",
                "Make a sharp left to stay on Silverbrook Road.",
                "Make a sharp left to stay on Silverbrook Road.",
                "Continue for 50 meters.",
            );
        } else {
            // Verify maneuver types
            gurka::assert::raw::expect_maneuvers(
                &result,
                &[
                    ManeuverType::KStart,
                    ManeuverType::KRight,
                    ManeuverType::KLeft,
                    ManeuverType::KDestination,
                ],
            );

            let maneuver_index = 1;

            // Verify the avoiding the pencil point uturn and turn around via 4th instructions
            gurka::assert::raw::expect_instructions_at_maneuver_index(
                &result,
                maneuver_index,
                "Turn right onto 4th Street.",
                "Turn right. Then Turn left onto Silverbrook Road.",
                "Turn right onto 4th Street.",
                "Turn right onto 4th Street. Then Turn left onto Silverbrook Road.",
                "Continue for 70 meters.",
            );
        }
    }
}
