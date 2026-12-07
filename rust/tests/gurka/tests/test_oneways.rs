//! Port of `test/gurka/test_oneways.cc`.

use std::collections::HashMap;
use std::sync::OnceLock;

use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{Map, NodeLayout, Nodes, Relations, Tags, Ways, buildtiles, buildtiles_with};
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

const GRIDSIZE_METRES: f64 = 100.0;

fn build_config() -> [(String, String); 1] {
    [(
        "mjolnir.admin".to_owned(),
        format!(
            "{}test/data/netherlands_admin.sqlite",
            test_utils::source_dir()
        ),
    )]
}

const LOOP_PATH: [&str; 9] = ["IJ", "HI", "GH", "FG", "EF", "DE", "CD", "BC", "AB"];
const SHORT_PATH: [&str; 7] = ["IJ", "HI", "GH", "DG", "CD", "BC", "AB"];

/// `OnewayTest::SetUpTestSuite`: the ways and layout every parameter shares.
fn oneway_suite() -> (Ways, NodeLayout) {
    let ascii_map = r"
        A---B---C---D---E
                    |   |
        J---I---H---G---F
                                     ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "unclassified"}, "BC" => {"highway" => "unclassified"},
        "CD" => {"highway" => "unclassified"}, "DE" => {"highway" => "unclassified"},
        "EF" => {"highway" => "unclassified"}, "FG" => {"highway" => "unclassified"},
        "GH" => {"highway" => "unclassified"}, "HI" => {"highway" => "unclassified"},
        "IJ" => {"highway" => "unclassified"},
    };
    let layout = map_to_coordinates(
        ascii_map,
        GRIDSIZE_METRES,
        PointLL::new(5.107_937_4, 52.088_717_4),
    );
    (ways, layout)
}

/// `INSTANTIATE_TEST_SUITE_P(OnewayProfilesTest, OnewayTest, ...)`.
fn oneway_params() -> Vec<(&'static str, Tags)> {
    let p = |cost: &'static str, key: &str| {
        (
            cost,
            gurka::tags! {"highway" => "unclassified", "oneway" => "yes", key => "yes"},
        )
    };
    vec![
        p("taxi", "oneway:psv"),
        p("taxi", "oneway:taxi"),
        p("bus", "oneway:psv"),
        p("bus", "oneway:bus"),
        p("bicycle", "oneway:bicycle"),
        p("motor_scooter", "oneway:mofa"),
        p("motor_scooter", "oneway:moped"),
        p("motorcycle", "oneway:motorcycle"),
        p("pedestrian", "oneway:foot"),
    ]
}

fn route(map: &Map, from: &str, to: &str, costing: &str) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        costing,
        HashMap::<String, String>::new(),
        None,
        None,
        "break",
        None,
    )
}

fn expect_path(result: &proto::Api, path: &[&str]) {
    gurka::assert::raw::expect_path(result, path, "");
}

/// Runs `body` for every `OnewayProfilesTest` parameter with the DG tags it derives.
fn for_each_param(
    workdir: &str,
    dg_tags: impl Fn(&Tags) -> (Tags, bool),
    check: impl Fn(&Map, &str, bool),
) {
    let (ways, layout) = oneway_suite();
    for (param_cost, way_attributes) in oneway_params() {
        eprintln!("[ PARAM    ] {param_cost} {way_attributes:?}");
        let mut test_ways = ways.clone();
        let (dg, is_psv) = dg_tags(&way_attributes);
        test_ways.entry("DG".to_owned()).or_insert(dg);
        let map = buildtiles_with(
            &layout,
            &test_ways,
            &Nodes::new(),
            &Relations::new(),
            workdir,
            build_config(),
        );
        check(&map, param_cost, is_psv);
    }
}

/// Keeps `highway`/`oneway` (or applies `keep`) and replaces every other value by `value`.
fn rewrite(way_attributes: &Tags, value: Option<&str>, keep: &[&str]) -> (Tags, bool) {
    let mut updated = Tags::new();
    let mut is_psv = false;
    for (k, v) in way_attributes {
        if keep.contains(&k.as_str()) {
            updated.entry(k.clone()).or_insert_with(|| v.clone());
        } else {
            updated
                .entry(k.clone())
                .or_insert_with(|| value.map_or_else(|| v.clone(), str::to_owned));
            // taxi and bus onewayness will be updated.
            if k == "oneway:psv" {
                is_psv = true;
            }
        }
    }
    (updated, is_psv)
}

#[test]
fn oneway_test_test_oneways() {
    for_each_param(
        "test/data/gurka_oneway",
        |w| (w.clone(), false),
        |map, param_cost, _| {
            let result = route(map, "A", "J", param_cost);
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if c == "pedestrian" && c != param_cost {
                    expect_path(&result, &SHORT_PATH);
                } else {
                    expect_path(&result, &LOOP_PATH);
                }
            }
        },
    );
}

#[test]
fn oneway_test_test_reverse_oneways() {
    for_each_param(
        "test/data/gurka_reverse_oneway",
        |w| rewrite(w, Some("-1"), &["highway", "oneway"]),
        |map, param_cost, is_psv| {
            let result = route(map, "A", "J", param_cost);
            expect_path(
                &result,
                &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI", "IJ"],
            );

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if c == param_cost || c == "pedestrian" || (is_psv && (c == "bus" || c == "taxi")) {
                    expect_path(&result, &SHORT_PATH);
                } else {
                    // still has to go around the block...oneway:<mode>=-1 should have no impact on
                    // this costing.
                    expect_path(&result, &LOOP_PATH);
                }
            }
        },
    );
}

#[test]
fn oneway_test_test_oneways_with_yes() {
    for_each_param(
        "test/data/gurka_oneway_with_yes",
        |w| {
            // toss oneway=yes
            let mut tossed = w.clone();
            tossed.remove("oneway");
            rewrite(&tossed, None, &[])
        },
        |map, param_cost, is_psv| {
            let result = route(map, "A", "J", param_cost);
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if c == param_cost || (is_psv && (c == "bus" || c == "taxi")) {
                    expect_path(&result, &LOOP_PATH);
                } else {
                    expect_path(&result, &SHORT_PATH);
                }
            }
        },
    );
}

#[test]
fn oneway_test_test_oneways_with_oneway_no() {
    for_each_param(
        "test/data/gurka_oneway_no",
        |w| {
            let (mut updated, is_psv) = rewrite(w, None, &[]);
            if updated.contains_key("oneway") {
                updated.insert("oneway".to_owned(), "no".to_owned());
            }
            (updated, is_psv)
        },
        |map, param_cost, is_psv| {
            let result = route(map, "A", "J", param_cost);
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if c == param_cost || (is_psv && (c == "bus" || c == "taxi")) {
                    expect_path(&result, &LOOP_PATH);
                } else {
                    expect_path(&result, &SHORT_PATH);
                }
            }
        },
    );
}

#[test]
fn oneway_test_test_oneways_with_no() {
    for_each_param(
        "test/data/gurka_oneway_with_no",
        |w| rewrite(w, Some("no"), &["highway", "oneway"]),
        |map, param_cost, is_psv| {
            let result = route(map, "A", "J", param_cost);
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if c == param_cost || c == "pedestrian" || (is_psv && (c == "bus" || c == "taxi")) {
                    expect_path(&result, &SHORT_PATH);
                } else {
                    expect_path(&result, &LOOP_PATH);
                }
            }
        },
    );
}

#[test]
fn oneway_test_test_shared_lane() {
    for_each_param(
        "test/data/gurka_oneway_shared",
        |w| {
            let mut w = w.clone();
            w.entry("cycleway".to_owned())
                .or_insert_with(|| "shared_lane".to_owned());
            (w, false)
        },
        |map, param_cost, _| {
            let result = route(map, "A", "J", param_cost);
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if c == "pedestrian" && c != param_cost {
                    expect_path(&result, &SHORT_PATH);
                } else {
                    expect_path(&result, &LOOP_PATH);
                }
            }
        },
    );
}

#[test]
fn oneway_test_test_opposite() {
    for_each_param(
        "test/data/gurka_oneway_opposite",
        |w| {
            let mut w = w.clone();
            w.entry("cycleway".to_owned())
                .or_insert_with(|| "opposite".to_owned());
            (w, false)
        },
        |map, param_cost, _| {
            let result = route(map, "A", "J", param_cost);
            if param_cost == "bicycle" {
                // opposite flips the onewayness
                expect_path(
                    &result,
                    &["AB", "BC", "CD", "DE", "EF", "FG", "GH", "HI", "IJ"],
                );
            } else {
                expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);
            }

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if (c == "pedestrian" && c != param_cost) || c == "bicycle" {
                    expect_path(&result, &SHORT_PATH);
                } else {
                    expect_path(&result, &LOOP_PATH);
                }
            }
        },
    );
}

#[test]
fn oneway_test_test_opposite_with_no() {
    for_each_param(
        "test/data/gurka_oneway_opposite_no",
        |w| {
            let (mut updated, is_psv) = rewrite(w, Some("no"), &["highway", "oneway"]);
            updated
                .entry("cycleway".to_owned())
                .or_insert_with(|| "opposite".to_owned());
            (updated, is_psv)
        },
        |map, param_cost, is_psv| {
            let result = route(map, "A", "J", param_cost);
            expect_path(&result, &["AB", "BC", "CD", "DG", "GH", "HI", "IJ"]);

            // loop over the other modes
            for c in COSTING {
                let result = route(map, "J", "A", c);
                if c == "pedestrian"
                    || c == "bicycle"
                    || c == param_cost
                    || (is_psv && (c == "bus" || c == "taxi"))
                {
                    expect_path(&result, &SHORT_PATH);
                } else {
                    expect_path(&result, &LOOP_PATH);
                }
            }
        },
    );
}

// ignore_oneways has to work the same in all searches, also in those that expand the graph in
// reverse (bidirectional A*, reverse A*, CostMatrix, reverse isochrones)

const IGNORE_ONEWAYS_PARAMS: [&str; 3] = ["auto", "truck", "bicycle"];

fn ignore_oneways_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        // CB is a oneway from C to B, so A -> D has to take the detour BE, EF, FD
        let ascii_map = r"
        A----------B--C--D
                   |     |
                   E-----F
    ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "CB" => {"highway" => "residential", "oneway" => "yes"},
            "CD" => {"highway" => "residential"},
            "BE" => {"highway" => "residential"},
            "EF" => {"highway" => "residential"},
            "FD" => {"highway" => "residential"},
        };
        let layout = map_to_coordinates_default(ascii_map, GRIDSIZE_METRES);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/ignore_oneways_search",
        )
    })
}

fn ignore_options(param: &str, more: &[(&str, &str)]) -> HashMap<String, String> {
    let mut result = HashMap::from([(
        format!("/costing_options/{param}/ignore_oneways"),
        "1".to_owned(),
    )]);
    for (k, v) in more {
        result
            .entry((*k).to_owned())
            .or_insert_with(|| (*v).to_owned());
    }
    result
}

fn isochrone_edges(param: &str, reverse: bool, ignore_oneways: bool) -> usize {
    let mut opts: HashMap<String, String> = [
        ("/action", "isochrone"),
        ("/contours/0/time", "10"),
        ("/reverse", if reverse { "1" } else { "0" }),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    if ignore_oneways {
        let more: Vec<(&str, &str)> = opts.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        opts = ignore_options(param, &more);
    }
    let mut response = String::new();
    gurka::do_action_waypoints(
        Action::Expansion,
        ignore_oneways_map(),
        &[if reverse { "D" } else { "A" }],
        param,
        &opts,
        None,
        Some(&mut response),
        "break",
        None,
    );
    let doc: serde_json::Value = serde_json::from_str(&response).expect("json response");
    doc["features"].as_array().expect("features").len()
}

const WRONG_WAY_PATH: [&str; 3] = ["AB", "CB", "CD"];
const DETOUR_PATH: [&str; 4] = ["AB", "BE", "EF", "FD"];
// AB 1100 m, CB 300 m, CD 300 m
const WRONG_WAY_LENGTH: f64 = 1700.0;

fn route_with(param: &str, options: &HashMap<String, String>) -> proto::Api {
    gurka::do_action_waypoints(
        Action::Route,
        ignore_oneways_map(),
        &["A", "D"],
        param,
        options,
        None,
        None,
        "break",
        None,
    )
}

#[test]
fn ignore_oneways_search_test_obeyed_by_default() {
    for param in IGNORE_ONEWAYS_PARAMS {
        let result = route_with(param, &HashMap::new());
        expect_path(&result, &DETOUR_PATH);
    }
}

#[test]
fn ignore_oneways_search_test_bidirectional_a_star() {
    for param in IGNORE_ONEWAYS_PARAMS {
        let result = route_with(param, &ignore_options(param, &[]));
        expect_path(&result, &WRONG_WAY_PATH);
    }
}

#[test]
fn ignore_oneways_search_test_forward_a_star() {
    for param in IGNORE_ONEWAYS_PARAMS {
        let result = route_with(
            param,
            &ignore_options(
                param,
                &[
                    ("/date_time/type", "1"),
                    ("/date_time/value", "2026-11-10T08:00"),
                ],
            ),
        );
        expect_path(&result, &WRONG_WAY_PATH);
    }
}

#[test]
fn ignore_oneways_search_test_reverse_a_star() {
    for param in IGNORE_ONEWAYS_PARAMS {
        let result = route_with(
            param,
            &ignore_options(
                param,
                &[
                    ("/date_time/type", "2"),
                    ("/date_time/value", "2026-11-10T08:00"),
                ],
            ),
        );
        expect_path(&result, &WRONG_WAY_PATH);
    }
}

#[test]
fn ignore_oneways_search_test_matrix() {
    for param in IGNORE_ONEWAYS_PARAMS {
        // depending on costing and date_time this is CostMatrix or TimeDistanceMatrix
        let date_times: [&[(&str, &str)]; 2] = [
            &[],
            &[
                ("/date_time/type", "1"),
                ("/date_time/value", "2026-11-10T08:00"),
            ],
        ];
        for date_time in date_times {
            let result = gurka::do_action_matrix(
                Action::SourcesToTargets,
                ignore_oneways_map(),
                &["A"],
                &["D"],
                param,
                &ignore_options(param, date_time),
                None,
                None,
                None,
            );
            let matrix = result.matrix.as_ref().expect("matrix");
            let distance = f64::from(matrix.distances[0]);
            assert!(
                (distance - WRONG_WAY_LENGTH).abs() <= 10.0,
                "{param}: {distance} not within 10 of {WRONG_WAY_LENGTH} ({:?})",
                matrix.algorithm()
            );
        }
    }
}

#[test]
fn ignore_oneways_search_test_isochrone() {
    for param in IGNORE_ONEWAYS_PARAMS {
        // with ignore_oneways the isochrone also expands the oneway against its direction
        assert!(isochrone_edges(param, false, true) > isochrone_edges(param, false, false));
        assert!(isochrone_edges(param, true, true) > isochrone_edges(param, true, false));
    }
}
