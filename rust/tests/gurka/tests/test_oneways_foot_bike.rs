//! Port of `test/gurka/test_oneways_foot_bike.cc`.

use gurka::detail::map_to_coordinates;
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, buildtiles_with};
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

const ASCII_MAP: &str = r"

        A---B---C---D---E
                    |   |
        J---I---H---G---F
    ";

fn build(layout: &NodeLayout, ways: &Ways, workdir: &str) -> Map {
    let admin = format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    );
    buildtiles_with(
        layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        [("mjolnir.admin", admin)],
    )
}

fn layout(gridsize_metres: f64) -> NodeLayout {
    map_to_coordinates(
        ASCII_MAP,
        gridsize_metres,
        PointLL::new(5.107_937_4, 52.088_717_4),
    )
}

fn route(map: &Map, from: &str, to: &str, costing: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        costing,
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn expect_path(result: &proto::Api, expected: &[&str]) {
    gurka::assert::raw::expect_path(result, expected, "");
}

#[test]
fn standalone_oneway() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "unclassified"},
        "BC" => {"highway" => "unclassified"},
        "CD" => {"highway" => "unclassified"},
        "DE" => {"highway" => "unclassified"},
        "EF" => {"highway" => "unclassified"},
        "FG" => {"highway" => "unclassified"},
        "DG" => {
            "highway" => "unclassified",
            "oneway" => "yes",
            "oneway:bicycle" => "yes",
            "oneway:foot" => "yes",
        },
        "GH" => {"highway" => "unclassified"},
        "HI" => {"highway" => "unclassified"},
        "IJ" => {"highway" => "unclassified"},
    };

    let map = build(&layout(100.0), &ways, "test/data/gurka_oneway_unclassified");
    for c in COSTING {
        let result = route(&map, "A", "J", c);
        expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);
    }

    for c in COSTING {
        let result = route(&map, "J", "A", c);
        expect_path(
            &result,
            &["IJ", "HI", "GH", "FG", "EF", "DE", "CD", "BC", "AB"],
        );
    }
}

#[test]
fn standalone_oneway_footway() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "unclassified"},
        "BC" => {"highway" => "unclassified"},
        "CD" => {"highway" => "unclassified"},
        "DE" => {"highway" => "unclassified"},
        "EF" => {"highway" => "unclassified"},
        "FG" => {"highway" => "unclassified"},
        "DG" => {
            "highway" => "footway",
            "bicycle" => "yes",
            "oneway:bicycle" => "yes",
            "oneway:foot" => "yes",
        },
        "GH" => {"highway" => "unclassified"},
        "HI" => {"highway" => "unclassified"},
        "IJ" => {"highway" => "unclassified"},
    };

    let map = build(&layout(10.0), &ways, "test/data/gurka_oneway_footway");
    for c in COSTING {
        let result = route(&map, "A", "J", c);
        if c == "pedestrian" || c == "bicycle" {
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);
        } else {
            expect_path(
                &result,
                &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI", "IJ"],
            );
        }
    }

    for c in COSTING {
        let result = route(&map, "J", "A", c);
        expect_path(
            &result,
            &["IJ", "HI", "GH", "FG", "EF", "DE", "CD", "BC", "AB"],
        );
    }
}

#[test]
fn standalone_oneway_footway_allow_bike() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "unclassified"},
        "BC" => {"highway" => "unclassified"},
        "CD" => {"highway" => "unclassified"},
        "DE" => {"highway" => "unclassified"},
        // tend not to favor footways, so make the costing use it
        "EF" => {"highway" => "unclassified", "oneway" => "yes", "bicycle" => "no"},
        "FG" => {"highway" => "unclassified"},
        "DG" => {"highway" => "footway", "bicycle" => "yes", "oneway" => "yes"},
        "GH" => {"highway" => "unclassified"},
        "HI" => {"highway" => "unclassified"},
        "IJ" => {"highway" => "unclassified"},
    };

    let map = build(&layout(10.0), &ways, "test/data/gurka_oneway_footway_bike");
    for c in COSTING {
        let result = route(&map, "A", "J", c);

        if c == "pedestrian" || c == "bicycle" {
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);
        } else {
            expect_path(
                &result,
                &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI", "IJ"],
            );
        }
    }
}

#[test]
fn standalone_oneway_flipped() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "unclassified"},
        "BC" => {"highway" => "unclassified"},
        "CD" => {"highway" => "unclassified"},
        "DE" => {"highway" => "unclassified"},
        "EF" => {"highway" => "unclassified"},
        "FG" => {"highway" => "unclassified"},
        "DG" => {
            "highway" => "footway",
            "bicycle" => "yes",
            "oneway:bicycle" => "-1",
            "oneway:foot" => "-1",
        },
        "GH" => {"highway" => "unclassified"},
        "HI" => {"highway" => "unclassified"},
        "IJ" => {"highway" => "unclassified"},
    };

    let map = build(&layout(10.0), &ways, "test/data/gurka_oneway_flipped");
    for c in COSTING {
        let result = route(&map, "A", "J", c);

        expect_path(
            &result,
            &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI", "IJ"],
        );
    }
}
