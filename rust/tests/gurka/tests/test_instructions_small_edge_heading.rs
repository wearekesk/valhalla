//! Port of `test/gurka/test_instructions_small_edge_heading.cc`.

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
        let gridsize_metres = 1.0;

        let ascii_map = r"
            C------------------------------B------------------------------A
            F------------------------------E------------------------------D
                                          /
                                         |
                                         |
                                         |
                                         |
                                         G
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "residential", "name" => "Perczel Miklós utca", "oneway" => "yes"},
            "BC" => {"highway" => "residential", "name" => "Perczel Miklós utca", "oneway" => "yes"},
            "DE" => {"highway" => "footway", "name" => ""},
            "EF" => {"highway" => "footway", "name" => ""},
            "BE" => {"highway" => "residential", "name" => "Boltív köz"},
            "EG" => {"highway" => "residential", "name" => "Boltív köz"},
        };

        let layout =
            map_to_coordinates(ascii_map, gridsize_metres, PointLL::new(5.107_937_4, 52.088_717_4));

        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_small_edge_heading",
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
fn instructions_small_edge_heading_left_turn() {
    let result = gurka::do_action_waypoints(
        Action::Route,
        suite_map(),
        &["A", "G"],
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
            ManeuverType::KLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify left turn
    // NOTE: old code had "Keep straight to take Boltív köz."
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left onto Boltív köz.",
        "Turn left. Then You will arrive at your destination.",
        "Turn left onto Boltív köz.",
        "Turn left onto Boltív köz. Then You will arrive at your destination.",
        "Continue for less than 10 meters.",
    );
}
