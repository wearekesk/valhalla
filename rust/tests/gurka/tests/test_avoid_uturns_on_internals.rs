//! Port of `test/gurka/test_avoid_uturns_on_internals.cc`.

#![allow(clippy::unreadable_literal, clippy::too_many_lines)]

use gurka::detail::map_to_coordinates;
use gurka::{Nodes, Relations, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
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

fn route(map: &gurka::Map, from: &str, to: &str, costing: &str) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        costing,
        Vec::<(String, String)>::new(),
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn standalone_avoid_uturns_on_internals() {
    let gridsize_metres = 5.0;

    let ascii_map = r"
             C D
             | |
             | |
             | |
             E-F-------G-------H
            1| |       |
             | |       |
             | |2      |3
             | |       I
             J-K--L
             | |  |
             | |  N
             | |
             O-P---Q-------R
             | |   |       |
             S-T---U-------V
             | |
             | |
             | |
             W X

    ";

    let ways = gurka::ways! {
        "CEJOSW" => {"highway" => "tertiary", "name" => "Rijkerstreek", "oneway" => "yes"},
        "XTPKFD" => {"highway" => "tertiary", "name" => "Rijkerstreek", "oneway" => "yes"},
        "JK" => {"highway" => "tertiary"},
        "OP" => {"highway" => "tertiary"},
        "ST" => {"highway" => "tertiary"},
        "FGH" => {"highway" => "unclassified", "name" => "Toekanweg"},
        "GI" => {"highway" => "unclassified", "name" => "Maraboeweg"},
        "KLN" => {"highway" => "unclassified"},
        "PQ" => {"highway" => "unclassified", "name" => "Valkweg"},
        "TU" => {"highway" => "unclassified", "name" => "Valkweg"},
        "QRVU" => {"highway" => "service"},
        "QU" => {"highway" => "unclassified"},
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
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_avoid_uturns_on_internals",
        [("mjolnir.admin", admin.as_str())],
    );

    for c in COSTING {
        let result = route(&map, "1", "3", c);
        if matches!(c, "bicycle" | "motor_scooter" | "motorcycle" | "pedestrian") {
            gurka::assert::raw::expect_path(
                &result,
                &[
                    "Rijkerstreek",
                    "JK",
                    "Rijkerstreek",
                    "Toekanweg",
                    "Maraboeweg",
                ],
                "",
            );
        } else {
            gurka::assert::raw::expect_path(
                &result,
                &[
                    "Rijkerstreek",
                    "Rijkerstreek",
                    "OP",
                    "Valkweg",
                    "QU",
                    "Valkweg",
                    "Rijkerstreek",
                    "Rijkerstreek",
                    "Rijkerstreek",
                    "Toekanweg",
                    "Maraboeweg",
                ],
                "",
            );
        }
    }

    for c in COSTING {
        let result = route(&map, "1", "2", c);
        if matches!(c, "bicycle" | "motor_scooter" | "motorcycle" | "pedestrian") {
            gurka::assert::raw::expect_path(&result, &["Rijkerstreek", "JK", "Rijkerstreek"], "");
        } else {
            gurka::assert::raw::expect_path(
                &result,
                &[
                    "Rijkerstreek",
                    "Rijkerstreek",
                    "OP",
                    "Valkweg",
                    "QU",
                    "Valkweg",
                    "Rijkerstreek",
                    "Rijkerstreek",
                    "Rijkerstreek",
                ],
                "",
            );
        }
    }
}
