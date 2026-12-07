//! Port of `test/gurka/test_instructions_keep_ramp_signs.cc`.

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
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
                C--D
          A--B<--G--H
                E--F
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "motorway_link", "name" => "", "ref" => "A 4"},
            "BC" => {
                "highway" => "motorway_link",
                "name" => "",
                "ref" => "A 4",
                "destination" => "Köln",
                "destination:ref" => "A 4",
            },
            "CD" => {"highway" => "motorway_link", "name" => "", "ref" => "A 4"},
            "BE" => {
                "highway" => "motorway_link",
                "name" => "",
                "ref" => "A 61",
                "destination" => "Koblenz",
                "destination:ref" => "A 61",
            },
            "EF" => {"highway" => "motorway_link", "name" => "", "ref" => "A 61"},
            "BG" => {
                "highway" => "motorway_link",
                "name" => "",
                "ref" => "A 4",
                "destination" => "Venlo",
                "destination:ref" => "A 61",
            },
            "GH" => {"highway" => "motorway_link", "name" => "", "ref" => "A 4"},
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
            "test/data/gurka_instructions_keep_ramp_signs",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

fn route(waypoints: &[&str]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map(),
        waypoints,
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn instructions_keep_ramp_signs_keep_right_branch_toward() {
    let result = route(&["A", "F"]);

    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStayRight,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep right to take A 61 toward Koblenz.",
        "",
        "Keep right to take A 61.",
        "Keep right to take A 61 toward Koblenz.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_keep_ramp_signs_keep_left_branch_toward() {
    let result = route(&["A", "D"]);

    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStayLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep left to take A 4 toward Köln.",
        "",
        "Keep left to take A 4.",
        "Keep left to take A 4 toward Köln.",
        "Continue for 4 kilometers.",
    );
}

#[test]
fn instructions_keep_ramp_signs_keep_straight_branch_toward() {
    let result = route(&["A", "H"]);

    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStayStraight,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep straight to take A 61 toward Venlo.",
        "",
        "Keep straight to take A 61.",
        "Keep straight to take A 61 toward Venlo.",
        "Continue for 4 kilometers.",
    );
}
