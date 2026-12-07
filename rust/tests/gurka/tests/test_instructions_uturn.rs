//! Port of `test/gurka/test_instructions_uturn.cc`.

use std::sync::OnceLock;

use gurka::assert::raw::{
    expect_instructions_at_maneuver_index, expect_maneuver_begin_path_indexes, expect_maneuvers,
    expect_path,
};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn suite_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = "
                            M N
                            | |
           D C              | |
           | |              | |
           | |              | |
           | |         R----L-O----S
           | |              | |
      G----E-B----H----I----K-P----T
           | |              | |
           | |              | |
           | |              | |
           | |              | |
           F A              J Q
\t";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary"},
            "DE" => {"highway" => "primary"},
            "EF" => {"highway" => "primary"},
            "HB" => {"highway" => "secondary"},
            "BE" => {"highway" => "secondary", "internal_intersection" => "true"},
            "EG" => {"highway" => "secondary"},
            "QP" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "PO" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "ON" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "ML" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "LK" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "KJ" => {"highway" => "primary", "oneway" => "yes", "name" => "Broken Land Parkway"},
            "IK" => {"highway" => "primary", "oneway" => "yes", "name" => "Patuxent Woods Drive"},
            "KP" => {
                "highway" => "primary",
                "oneway" => "yes",
                "name" => "Snowden River Parkway",
                "internal_intersection" => "false",
            },
            "OL" => {
                "highway" => "primary",
                "oneway" => "yes",
                "name" => "Snowden River Parkway",
                "internal_intersection" => "false",
            },
            "PT" => {"highway" => "primary", "oneway" => "yes", "name" => "Snowden River Parkway"},
            "OS" => {"highway" => "primary", "oneway" => "yes", "name" => "Snowden River Parkway"},
            "LR" => {"highway" => "primary", "oneway" => "yes", "name" => "Patuxent Woods Drive"},
        };

        let layout = map_to_coordinates(ascii_map, 10.0, PointLL::new(5.107_937_4, 52.088_717_4));
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_uturn",
            [
                (
                    "mjolnir.admin",
                    format!(
                        "{}test/data/netherlands_admin.sqlite",
                        test_utils::source_dir()
                    ),
                ),
                (
                    "mjolnir.data_processing.infer_internal_intersections",
                    "false".to_owned(),
                ),
            ],
        )
    })
}

fn route(from: &str, to: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        suite_map(),
        &[from, to],
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    )
}

// Drive north and turn left at internal intersection
#[test]
fn instructions_uturn_l_uturn() {
    let mut result = route("A", "F");
    // Verify steps
    gurka::assert::osrm::expect_steps(&mut result, &["AB", "EF"], true, "routes");

    // Verify maneuver types
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KUturnLeft,
            ManeuverType::KDestination,
        ],
    );

    // Verify maneuver begin path indexes
    expect_maneuver_begin_path_indexes(&result, &[0, 1, 3]);

    let maneuver_index = 1;

    // Verify the L U-turn instructions
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Make a left U-turn at BE onto EF.",
        "Make a left U-turn. Then You will arrive at your destination.",
        "Make a left U-turn at BE.",
        "Make a left U-turn at BE onto EF. Then You will arrive at your destination.",
        "Continue for 60 meters.",
    );
}

// Drive north and make a left u-turn
#[test]
fn instructions_uturn_l_uturn2() {
    let result = route("Q", "J");

    // Verify path
    expect_path(
        &result,
        &[
            "Broken Land Parkway",
            "Broken Land Parkway",
            "Snowden River Parkway",
            "Broken Land Parkway",
            "Broken Land Parkway",
        ],
        "",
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

    // Verify maneuver begin path indexes
    expect_maneuver_begin_path_indexes(&result, &[0, 2, 5]);

    let mut maneuver_index = 0;

    // Verify start distance includes internal edge
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Drive north on Broken Land Parkway.",
        "Drive north. Then Make a left U-turn at Snowden River Parkway.",
        "",
        "Drive north on Broken Land Parkway. Then Make a left U-turn at Snowden River Parkway.",
        "Continue for 70 meters.",
    );

    // Verify the left u-turn at Snowden River Parkway onto Broken Land Parkway instructions
    maneuver_index += 1;
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Make a left U-turn at Snowden River Parkway to stay on Broken Land Parkway.",
        "Make a left U-turn. Then, in 80 meters, You will arrive at your destination.",
        "Make a left U-turn at Snowden River Parkway.",
        "Make a left U-turn at Snowden River Parkway to stay on Broken Land Parkway. Then, in 80 meters, You will arrive at your destination.",
        "Continue for 80 meters.",
    );
}
