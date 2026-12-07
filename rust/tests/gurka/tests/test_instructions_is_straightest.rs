//! Port of `test/gurka/test_instructions_is_straightest.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 1000.0;

        let ascii_map = r"
                                    C--------------------D
         A-------B------------------E
                                    \---------------F
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "Belair Road", "ref" => "US 1", "oneway" => "yes"},
            "BC" => {"highway" => "primary", "name" => "Belair Road", "ref" => "US 1", "oneway" => "yes"},
            "CD" => {"highway" => "primary", "name" => "Belair Road", "ref" => "US 1", "oneway" => "yes"},
            "BE" => {
                "highway" => "motorway_link",
                "name" => "",
                "destination" => "Essex",
                "destination:ref" => "I 695 South",
            },
            "EF" => {"highway" => "motorway_link", "name" => ""},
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
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_instructions_is_straightest",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

#[test]
fn instructions_is_straightest_single_straight() {
    let result = do_action_waypoints(
        Action::Route,
        map(),
        &["A", "D"],
        "auto",
        std::iter::empty::<(&str, &str)>(),
        None,
        None,
        "break",
        None,
    );

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[ManeuverType::KStart, ManeuverType::KDestination],
    );
    let maneuver_index = 0;

    // Verify single straight instructions
    // prev2curr_turn_degree=355
    // straightest_xedge_turn_degree=0
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Drive east on Belair Road/US 1.",
        "Drive east.",
        "",
        "Drive east on Belair Road, US 1.",
        "Continue for 30 kilometers.",
    );
}
