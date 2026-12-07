//! Port of `test/gurka/test_permissible_dimensions.cc`.

use std::panic::{AssertUnwindSafe, catch_unwind};

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles, do_action_waypoints};
use proto::options::Action;

const SUPPORTED_COSTING_TYPES: [&str; 4] = ["auto", "truck", "bus", "taxi"];
const UNSUPPORTED_COSTING_TYPES: [&str; 4] =
    ["bicycle", "pedestrian", "motorcycle", "motor_scooter"];

const ASCII_MAP: &str = r"
      A----B----C----D----E
           |         |    |
           |         |    |
           I----H----G----F
  ";

fn route(map: &Map, costing: &str, options: &[(String, String)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &["A", "I"],
        costing,
        options.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        None,
        None,
        "break",
        None,
    )
}

fn check(map: &Map, option: &str) {
    for costing in SUPPORTED_COSTING_TYPES {
        let opts = [(
            format!("/costing_options/{costing}/{option}"),
            "2.0".to_owned(),
        )];
        let result = route(map, costing, &opts);
        assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
        gurka::assert::raw::expect_path(
            &result,
            &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI"],
            "",
        );
    }

    for value in ["1.8", "1.9"] {
        for costing in SUPPORTED_COSTING_TYPES {
            let opts = [(
                format!("/costing_options/{costing}/{option}"),
                value.to_owned(),
            )];
            let result = route(map, costing, &opts);
            assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
            gurka::assert::raw::expect_path(&result, &["AB", "BI"], "");
        }
    }

    for costing in SUPPORTED_COSTING_TYPES {
        let opts = [(
            format!("/costing_options/{costing}/{option}"),
            "2.1".to_owned(),
        )];
        let threw = catch_unwind(AssertUnwindSafe(|| route(map, costing, &opts))).is_err();
        assert!(threw, "{costing} {option}=2.1 should not find a route");
    }

    for costing in UNSUPPORTED_COSTING_TYPES {
        let result = route(map, costing, &[]);
        assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
        gurka::assert::raw::expect_path(&result, &["AB", "BI"], "");
    }
}

#[test]
fn standalone_maxwidth() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", "maxwidth" => "2.0"},
        "CD" => {"highway" => "residential", "maxwidth" => "2.0m"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential"},
        "DG" => {"highway" => "residential", "maxwidth" => "1.9"},
        "BI" => {"highway" => "residential", "maxwidth" => "1.9m"},
    };
    let layout = map_to_coordinates_default(ASCII_MAP, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_maxwidth",
    );
    check(&map, "width");
}

#[test]
fn standalone_maxheight() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", "maxheight" => "2.0"},
        "CD" => {"highway" => "residential", "maxheight" => "2.0m"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential"},
        "DG" => {"highway" => "residential", "maxheight" => "1.9"},
        "BI" => {"highway" => "residential", "maxheight" => "1.9m"},
    };
    let layout = map_to_coordinates_default(ASCII_MAP, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_maxheight",
    );
    check(&map, "height");
}

#[test]
fn standalone_maxlength() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", "maxlength" => "2.0"},
        "CD" => {"highway" => "residential", "maxlength" => "2.0m"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential"},
        "DG" => {"highway" => "residential", "maxlength" => "1.9"},
        "BI" => {"highway" => "residential", "maxlength" => "1.9m"},
    };
    let layout = map_to_coordinates_default(ASCII_MAP, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_maxlength",
    );
    check(&map, "length");
}

#[test]
fn standalone_maxweight() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential", "maxweight" => "2.0"},
        "CD" => {"highway" => "residential", "maxweight" => "2.0t"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential"},
        "DG" => {"highway" => "residential", "maxweight" => "1.9"},
        "BI" => {"highway" => "residential", "maxweight" => "1.9t"},
    };
    let layout = map_to_coordinates_default(ASCII_MAP, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_maxweight",
    );
    check(&map, "weight");
}
