//! Port of `test/gurka/test_sump_buster.cc`.

use gurka::detail::map_to_coordinates_default;
use gurka::{Nodes, Relations, Ways, buildtiles, do_action_waypoints};
use proto::options::Action;

const COSTING: [&str; 8] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "bicycle",
    "motor_scooter",
    "motorcycle",
    "pedestrian",
];

const ASCII_MAP: &str = r"
      A----B----C----D------------E
           |         |            |
           F         G            H
           |         |            |
           I----J----K------------L
  ";

fn validate_path(result: &proto::Api, expected_names: &[&str]) {
    assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
    gurka::assert::raw::expect_path(result, expected_names, "");
}

fn ways() -> Ways {
    gurka::ways! {
        "AB" => {"highway" => "residential"}, "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"}, "DE" => {"highway" => "residential"},
        "BF" => {"highway" => "residential"}, "DG" => {"highway" => "residential"},
        "EH" => {"highway" => "residential"}, "FI" => {"highway" => "residential"},
        "GK" => {"highway" => "residential"}, "HL" => {"highway" => "residential"},
        "IJ" => {"highway" => "residential"}, "JK" => {"highway" => "residential"},
        "KL" => {"highway" => "residential"},
    }
}

fn route(map: &gurka::Map, costing: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &["A", "I"],
        costing,
        std::iter::empty::<(&str, &str)>(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn standalone_sump_buster_defaults() {
    let nodes: Nodes = gurka::nodes! {
        "F" => {"barrier" => "sump_buster"},
        "G" => {"barrier" => "sump_buster"},
    };

    let layout = map_to_coordinates_default(ASCII_MAP, 100.0);
    let map = buildtiles(
        &layout,
        &ways(),
        &nodes,
        &Relations::new(),
        "test/data/gurka_sump_busterdefaults",
    );

    for c in COSTING {
        if c == "auto" || c == "taxi" {
            validate_path(
                &route(&map, c),
                &["AB", "BC", "CD", "DE", "EH", "HL", "KL", "JK", "IJ"],
            );
        } else {
            validate_path(&route(&map, c), &["AB", "BF", "FI"]);
        }
    }
}

#[test]
fn standalone_sump_buster_override() {
    let nodes: Nodes = gurka::nodes! {
        "F" => {
            "barrier" => "sump_buster",
            "bus" => "no",
            "hgv" => "no",
            "motorcycle" => "no",
            "moped" => "no",
            "foot" => "no",
            "bicycle" => "no",
        },
        "G" => {"barrier" => "sump_buster", "motorcar" => "yes"},
    };

    let layout = map_to_coordinates_default(ASCII_MAP, 100.0);
    let map = buildtiles(
        &layout,
        &ways(),
        &nodes,
        &Relations::new(),
        "test/data/gurka_sump_busteroverride",
    );

    for c in COSTING {
        validate_path(
            &route(&map, c),
            &["AB", "BC", "CD", "DG", "GK", "JK", "IJ"],
        );
    }
}
