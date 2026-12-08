//! Port of `test/gurka/test_instructions_collapse_double_turn.cc`.

use std::sync::OnceLock;

use gurka::assert::{osrm, raw};
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = "
                            E
                            |
                       A    D
                       |    |
                       |    |
                       B----C----F
                       |    |
                       G----H----I
\t\t\t    ";
        let ways = gurka::ways! {
            "AG" => {"highway" => "motorway_link"},
            "BG" => {"highway" => "motorway_link"},
            "GH" => {"highway" => "primary", "oneway" => "yes", "name" => "South River Road"},
            "HI" => {"highway" => "primary", "oneway" => "yes", "name" => "South River Road"},
            "HC" => {"highway" => "tertiary", "internal_intersection" => "false"},
            "CD" => {"highway" => "motorway_link"},
            "DE" => {"highway" => "trunk", "name" => "US 322"},
            "CB" => {"highway" => "primary", "oneway" => "yes", "name" => "South River Road"},
            "FC" => {"highway" => "primary", "oneway" => "yes", "name" => "South River Road"},
        };
        let layout = map_to_coordinates_default(ascii_map, 10.0);
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_collapse_double_turn",
            [(
                "mjolnir.data_processing.infer_internal_intersections",
                "false",
            )],
        )
    })
}

// Drive north and turn left

#[test]
fn instructions_collapse_double_turn_collapse_to_one_left() {
    let mut result = do_action_waypoints(
        Action::Route,
        map(),
        &["A", "E"],
        "auto",
        [] as [(&str, &str); 0],
        None,
        None,
        "break",
        None,
    );
    // Verify steps
    osrm::expect_steps(
        &mut result,
        &["AG", "South River Road", "CD"],
        true,
        "routes",
    );

    // Verify maneuver types
    raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KLeft,
            ManeuverType::KRampLeft,
            ManeuverType::KDestination,
        ],
    );

    // Verify maneuver begin path indexes
    raw::expect_maneuver_begin_path_indexes(&result, &[0, 1, 2, 5]);

    let mut maneuver_index = 1;

    // Verify the L turn instructions
    raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left onto South River Road.",
        "Turn left. Then Turn left to take the ramp.",
        "Turn left onto South River Road.",
        "Turn left onto South River Road. Then Turn left to take the ramp.",
        "Continue for 50 meters.",
    );

    maneuver_index = 2;

    // Verify the L turn instructions
    raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left to take the ramp.",
        "",
        "Turn left to take the ramp.",
        "Turn left to take the ramp. Then, in 70 meters, You will arrive at your destination.",
        "Continue for 70 meters.",
    );
}
