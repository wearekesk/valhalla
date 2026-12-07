//! Port of `test/gurka/test_turns.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles};
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn route(map: &Map, waypoints: &[&str]) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        NO_OPTIONS,
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn standalone_turn_straight() {
    let ascii_map = r"
    A----B----C
         |
         D";

    let ways = gurka::ways! {
        "ABC" => {"highway" => "primary"},
        "BD" => {"highway" => "primary"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_turns_3",
    );

    let mut result = route(&map, &["A", "C"]);

    gurka::assert::osrm::expect_steps(&mut result, &["ABC"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["ABC", "ABC"], "");
    gurka::assert::raw::expect_path_length(&result, 1.0, 0.001);
}

const ASCII_MAP_1: &str = r"
    A----B----C
         |
         D";

const ASCII_MAP_2: &str = r"
    E----B----C
    |    |
    F----D";

struct Turns {
    map_1: Map,
    map_2: Map,
}

fn fixture() -> &'static Turns {
    static SUITE: OnceLock<Turns> = OnceLock::new();
    SUITE.get_or_init(|| {
        let gridsize = 100.0;
        let map_1_ways = gurka::ways! {
            "ABC" => {"highway" => "primary"},
            "BD" => {"highway" => "primary"},
        };
        let map_2_ways = gurka::ways! {
            "FEBC" => {"highway" => "primary"},
            "FDB" => {"highway" => "primary"},
        };
        let layout1 = map_to_coordinates_default(ASCII_MAP_1, gridsize);
        let layout2 = map_to_coordinates_default(ASCII_MAP_2, gridsize);
        Turns {
            map_1: buildtiles(
                &layout1,
                &map_1_ways,
                &Nodes::new(),
                &Relations::new(),
                "test/data/gurka_turns_1",
            ),
            map_2: buildtiles(
                &layout2,
                &map_2_ways,
                &Nodes::new(),
                &Relations::new(),
                "test/data/gurka_turns_2",
            ),
        }
    })
}

#[test]
fn turns_turn_right() {
    let mut result = route(&fixture().map_1, &["A", "D"]);

    gurka::assert::osrm::expect_steps(&mut result, &["ABC", "BD"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["ABC", "BD"], "");

    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KRight,
            ManeuverType::KDestination,
        ],
    );
    gurka::assert::raw::expect_path_length(&result, 0.7, 0.001);
}

#[test]
fn turns_turn_left() {
    let mut result = route(&fixture().map_2, &["C", "D"]);

    gurka::assert::osrm::expect_steps(&mut result, &["FEBC", "FDB"], true, "routes");
    gurka::assert::raw::expect_path(&result, &["FEBC", "FDB"], "");

    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KLeft,
            ManeuverType::KDestination,
        ],
    );
    gurka::assert::raw::expect_path_length(&result, 0.7, 0.001);
}
