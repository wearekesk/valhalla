//! Port of `test/gurka/test_instructions_collapse_merge_toward.cc`.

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
        let gridsize_metres = 1000.0;

        let ascii_map = r"
           G
           |
         A------B--C--D
           |  < I---J
           | H
           |/
           E
           |
           |
           F
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway", "name" => "", "oneway" => "yes"},
            "BC" => {
                "highway" => "motorway",
                "name" => "",
                "oneway" => "yes",
                "destination" => "Harrisburg;Lancaster",
                "destination:ref" => "A6",
            },
            "CD" => {"highway" => "motorway", "name" => "", "oneway" => "yes"},
            "EH" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes"},
            "HB" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes"},
            "HI" => {"highway" => "motorway_link", "name" => "", "oneway" => "yes"},
            "FE" => {"highway" => "primary", "name" => "Main Street"},
            "EG" => {"highway" => "primary", "name" => "Main Street"},
            "IJ" => {"highway" => "primary", "name" => "1st Avenue", "oneway" => "yes"},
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
            "test/data/gurka_instructions_merge_toward",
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

// Merge left toward
// "5" : "Merge <RELATIVE_DIRECTION> toward <TOWARD_SIGN>."
#[test]
fn instructions_collapse_merge_toward_merge_left_toward() {
    let result = gurka::do_action_waypoints(
        Action::Route,
        suite_map(),
        &["F", "D"],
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
            ManeuverType::KRampRight,
            ManeuverType::KStayLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 2;

    // Verify left fork and collapsed merge
    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep left to take A6 toward Harrisburg/Lancaster.",
        "",
        "Keep left to take A6.",
        "Keep left to take A6 toward Harrisburg, Lancaster.",
        "Continue for 6 kilometers.",
    );
}
