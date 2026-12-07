//! Port of `test/gurka/test_exclude_cash_only_tolls.cc`.

use std::sync::OnceLock;

use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{Map, Relations, assert, buildtiles, do_action_waypoints};
use proto::options::Action;

const SUPPORTED_COSTING_MODELS: [&str; 4] = ["auto", "taxi", "bus", "truck"];

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let grid_size_meters = 10.0;

        let ascii_map = r"
        A-----------B-------------C-------------D-------------E
                    |                           |
                    |                           |
                    |                           |
                    F---------------------------G
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"}, "BC" => {"highway" => "primary"},
            "CD" => {"highway" => "primary"}, "DE" => {"highway" => "primary"},
            "BF" => {"highway" => "primary"},
            "FG" => {"highway" => "residential", "surface" => "gravel"},
            "GD" => {"highway" => "primary"},
        };

        let nodes = gurka::nodes! {
            "C" => {"barrier" => "toll_booth", "payment:coins" => "true"},
        };

        let layout = map_to_coordinates_default(ascii_map, grid_size_meters);
        buildtiles(
            &layout,
            &ways,
            &nodes,
            &Relations::new(),
            "test/data/exclude_cash_only_toll_node",
        )
    })
}

fn route(costing: &str, options: &[(String, String)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map(),
        &["A", "E"],
        costing,
        options.iter().cloned(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn exclude_cash_only_toll_node_test_basic() {
    let map = map();

    // Without exclude_cash_only_tolls option
    for costing in SUPPORTED_COSTING_MODELS {
        let result = route(costing, &[]);
        assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE"], "");
    }

    // exclude_cash_only_tolls=0
    for costing in SUPPORTED_COSTING_MODELS {
        let result = route(
            costing,
            &[(
                format!("/costing_options/{costing}/exclude_cash_only_tolls"),
                "0".into(),
            )],
        );
        assert::raw::expect_path(&result, &["AB", "BC", "CD", "DE"], "");
    }

    // exclude_cash_only_tolls=1
    for costing in SUPPORTED_COSTING_MODELS {
        let result = route(
            costing,
            &[(
                format!("/costing_options/{costing}/exclude_cash_only_tolls"),
                "1".into(),
            )],
        );
        assert::raw::expect_path(&result, &["AB", "BF", "FG", "GD", "DE"], "");
    }

    // Force "no route": exclude_cash_only_tolls=1 && exclude_unpaved=1
    for costing in SUPPORTED_COSTING_MODELS {
        let request = build_valhalla_request(
            &["locations"],
            &[to_lls(&map.nodes, &["A", "E"])],
            costing,
            [
                (
                    format!("/costing_options/{costing}/exclude_cash_only_tolls"),
                    "1".to_owned(),
                ),
                (
                    format!("/costing_options/{costing}/exclude_unpaved"),
                    "1".to_owned(),
                ),
            ],
            "break",
        );
        let mut actor = valhalla::Actor::new(&map.config, None).unwrap();
        if let Err(e) = actor.route(&request, None, None) {
            assert_eq!(e.to_string(), "No path could be found for input");
        }
    }
}
