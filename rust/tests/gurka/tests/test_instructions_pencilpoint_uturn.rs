//! Port of `test/gurka/test_instructions_pencilpoint_uturn.cc`.

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn suite_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 10.0;

        let ascii_map = r"
        A---B\
        C---D/ E
    ";

        let ways = gurka::ways! {
            "ABE" => {"highway" => "primary", "name" => "Silverbrook Road", "oneway" => "-1"},
            "CDE" => {"highway" => "primary", "name" => "Silverbrook Road", "oneway" => "yes"},
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.107_937_4, 52.088_717_4),
        );

        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_pencil_point_uturn",
            [(
                "mjolnir.admin",
                format!(
                    "{}test/data/netherlands_admin.sqlite",
                    test_utils::source_dir()
                ),
            )],
        )
    })
}

#[test]
fn instructions_pencil_point_uturn_uturn_left() {
    let result = gurka::do_action_waypoints(
        Action::Route,
        suite_map(),
        &["C", "A"],
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    );

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KUturnLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify left uturn instruction
    // prev2curr_turn_degree=216
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Make a left U-turn to stay on Silverbrook Road.",
        "Make a left U-turn. Then You will arrive at your destination.",
        "Make a left U-turn to stay on Silverbrook Road.",
        "Make a left U-turn to stay on Silverbrook Road. Then You will arrive at your destination.",
        "Continue for 50 meters.",
    );
}
