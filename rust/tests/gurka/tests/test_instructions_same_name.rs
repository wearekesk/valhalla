//! Port of `test/gurka/test_instructions_same_name.cc`.

use std::sync::OnceLock;

use gurka::assert::raw::{expect_instructions_at_maneuver_index, expect_maneuvers};
use gurka::detail::map_to_coordinates;
use gurka::{Map, Nodes, Relations, Ways, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

fn build(ascii_map: &str, ways: &Ways, workdir: &str) -> Map {
    let gridsize_metres = 1000.0;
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
        ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        [("mjolnir.admin", admin.as_str())],
    )
}

fn default_ways() -> Ways {
    gurka::ways! {
        "AB" => {"highway" => "primary", "name" => "Dammenweg", "ref" => "N57", "oneway" => "yes"},
        "BC" => {"highway" => "primary", "name" => "Dammenweg", "ref" => "N57", "oneway" => "yes"},
        "BD" => {"highway" => "primary", "name" => "", "ref" => "N57"},
        "BE" => {"highway" => "secondary", "name" => "Stoofweg", "ref" => "N651"},
    }
}

fn route(map: &Map, waypoints: &[&str]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn turn_left_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
                E
                |
                |
                |
                |
                B----A
                |\----C
                |
                |
                |
                D
    ";
        build(
            ascii_map,
            &default_ways(),
            "test/data/gurka_instructions_same_name_turn_left",
        )
    })
}

#[test]
fn instructions_same_name_turn_left_same_name_turn_left() {
    let result = route(turn_left_map(), &["A", "D"]);

    // turn_degree=270
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left to stay on N57.",
        "Turn left.",
        "Turn left to stay on N57.",
        "Turn left to stay on N57.",
        "Continue for 5 kilometers.",
    );
}

fn turn_left_302_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
                E
                |
                |
                |
                |
                B----A
               / \----C
              /
             /
            D
    ";
        build(
            ascii_map,
            &default_ways(),
            "test/data/gurka_instructions_same_name_turn_left_302",
        )
    })
}

#[test]
fn instructions_same_name_turn_left302_same_name_turn_left() {
    let result = route(turn_left_302_map(), &["A", "D"]);

    // turn_degree=302
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left to stay on N57.",
        "Turn left.",
        "Turn left to stay on N57.",
        "Turn left to stay on N57.",
        "Continue for 5 kilometers.",
    );
}

fn left_forward_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
                E
                |
                |
                |
                |
                B----A
             /   \----C
           /
        D

    ";
        build(
            ascii_map,
            &default_ways(),
            "test/data/gurka_instructions_same_name_left_forward",
        )
    })
}

#[test]
fn instructions_same_name_left_forward_same_name_no_left() {
    let result = route(left_forward_map(), &["A", "D"]);

    // turn_degree=329
    expect_maneuvers(
        &result,
        &[ManeuverType::KStart, ManeuverType::KDestination],
    );
}

fn turn_left_toward_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
                E
                |
                |
                |
                |
                B----A
                |\----C
                |
                |
                |
                D
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "name" => "Dammenweg", "ref" => "N57", "oneway" => "yes"},
            "BC" => {"highway" => "primary", "name" => "Dammenweg", "ref" => "N57", "oneway" => "yes"},
            "BD" => {
                "highway" => "primary",
                "name" => "",
                "ref" => "N57",
                "destination:forward" => "Serooskerke;Zierikzee;Burgh-Haamstede;Middelburg;Neeltje Jans",
            },
            "BE" => {"highway" => "secondary", "name" => "Stoofweg", "ref" => "N651"},
        };
        build(
            ascii_map,
            &ways,
            "test/data/gurka_instructions_same_name_turn_left_toward",
        )
    })
}

#[test]
fn instructions_same_name_turn_left_toward_same_name_turn_left_toward() {
    let result = route(turn_left_toward_map(), &["A", "D"]);

    // turn_degree=270
    expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KLeft,
            ManeuverType::KDestination,
        ],
    );
    let maneuver_index = 1;

    expect_instructions_at_maneuver_index(
        &result,
        maneuver_index,
        "Turn left toward Serooskerke/Zierikzee/Burgh-Haamstede/Middelburg.",
        "Turn left toward Serooskerke, Zierikzee.",
        "Turn left toward Serooskerke.",
        "Turn left toward Serooskerke, Zierikzee.",
        "Continue for 5 kilometers.",
    );
}
