//! Port of `test/gurka/test_instructions_road_fork.cc`.

#![allow(clippy::unreadable_literal)]

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn instructions_road_fork1() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 1000.0;

        //  Location: 50.883388, 4.712684
        let ascii_map = r"
                ---C
          A--B<
                ---D
    ";

        let ways = gurka::ways! {
            "AB" => {
                "highway" => "secondary",
                "name" => "Diestsevest",
                "ref" => "R23",
                "oneway" => "yes",
                "lanes" => "2",
                "turn:lanes" => "through|slight_right",
            },
            "BC" => {
                "highway" => "secondary",
                "name" => "Oostertunnel",
                "ref" => "R23",
                "oneway" => "yes",
                "lanes" => "1",
            },
            "BD" => {
                "highway" => "residential",
                "name" => "Diestsevest",
                "oneway" => "yes",
                "lanes" => "1",
            },
        };

        let layout = map_to_coordinates(
            ascii_map,
            gridsize_metres,
            PointLL::new(5.1079374, 52.0887174),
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
            "test/data/gurka_instructions_road_fork_1",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

fn route(map: &Map, from: &str, to: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        "auto",
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

// Keep left
#[test]
fn instructions_road_fork1_keep_left() {
    let result = route(instructions_road_fork1(), "A", "C");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStayLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the keep left toward instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep left to take Oostertunnel/R23.",
        "",
        "Keep left to take Oostertunnel.",
        "Keep left to take Oostertunnel, R23.",
        "Continue for 4 kilometers.",
    );
}

// Keep right
#[test]
fn instructions_road_fork1_keep_right() {
    let result = route(instructions_road_fork1(), "A", "D");

    // Verify maneuver types
    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KStayRight,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    // Verify the right right toward instructions
    gurka::assert::raw::expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Keep right to stay on Diestsevest.",
        "",
        "Keep right to stay on Diestsevest.",
        "Keep right to stay on Diestsevest.",
        "Continue for 4 kilometers.",
    );
}
