//! Port of `test/gurka/test_use_options.cc`.

use std::sync::OnceLock;

use gurka::assert::raw::expect_path;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, Ways, buildtiles, do_action_waypoints};
use proto::options::Action;

const COSTING: [&str; 7] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "motor_scooter",
    "motorcycle",
    "pedestrian",
];

fn validate_path(result: &proto::Api, expected_names: &[&str]) {
    assert_eq!(result.trip.as_ref().unwrap().routes[0].legs.len(), 1);
    expect_path(result, expected_names, "");
}

fn route(
    map: &Map,
    from: &str,
    to: &str,
    costing: &str,
    options: &[(String, String)],
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        &[from, to],
        costing,
        options.iter().cloned(),
        None,
        None,
        "break",
        None,
    )
}

fn opt(key: &str, value: &str) -> Vec<(String, String)> {
    vec![(key.to_owned(), value.to_owned())]
}

fn build(ascii_map: &str, gridsize: f64, ways: &Ways, workdir: &str) -> Map {
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    buildtiles(&layout, ways, &Nodes::new(), &Relations::new(), workdir)
}

fn use_tracks_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
    A-1----B--------E-----2-F
           |        |       |
           |        |       |
           |        |       |
           |        |       |
           C--------D       G-----H
                     \
                      I
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"}, "BE" => {"highway" => "track", "surface" => "paved"},
            "EF" => {"highway" => "residential"}, "FG" => {"highway" => "track"},
            "BC" => {"highway" => "residential"}, "CD" => {"highway" => "residential"},
            "DE" => {"highway" => "residential"}, "DI" => {"highway" => "secondary"},
            "GH" => {"highway" => "residential"},
        };

        let map = build(ascii_map, 100.0, &ways, "test/data/gurka_use_tracks");

        // set the same historical speeds for all roads
        test_utils::customize_historical_traffic(&map.config, |e| {
            e.set_free_flow_speed(40);
            e.set_constrained_flow_speed(40);
            None
        });
        map
    })
}

#[test]
fn use_tracks_test_test_default_value() {
    let map = use_tracks_map();
    for c in COSTING {
        if matches!(c, "auto" | "taxi" | "bus" | "truck") {
            // avoid tracks by default; use tracks only if the route starts or ends at 'track' edge
            validate_path(
                &route(map, "1", "2", c, &[]),
                &["AB", "BC", "CD", "DE", "EF"],
            );
        } else {
            // track tag shouldn't affect other costings too much
            validate_path(&route(map, "1", "2", c, &[]), &["AB", "BE", "EF"]);
        }
    }
}

#[test]
fn use_tracks_test_test_use_tracks() {
    let map = use_tracks_map();
    // use routes with tracks
    for c in COSTING {
        validate_path(
            &route(
                map,
                "1",
                "2",
                c,
                &opt(&format!("/costing_options/{c}/use_tracks"), "1"),
            ),
            &["AB", "BE", "EF"],
        );
    }
}

#[test]
fn use_tracks_test_test_avoid_tracks() {
    let map = use_tracks_map();
    // avoid tracks
    for c in COSTING {
        validate_path(
            &route(
                map,
                "1",
                "2",
                c,
                &opt(&format!("/costing_options/{c}/use_tracks"), "0"),
            ),
            &["AB", "BC", "CD", "DE", "EF"],
        );
    }
}

#[test]
fn use_tracks_test_test_use_tracks_if_no_other_roads() {
    let map = use_tracks_map();
    // use track if it's needed to complete the route
    for c in COSTING {
        validate_path(
            &route(
                map,
                "2",
                "H",
                c,
                &opt(&format!("/costing_options/{c}/use_tracks"), "0"),
            ),
            &["EF", "FG", "GH"],
        );
    }
}

fn use_lit_speed_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 10.0;

        let ascii_map = r"
      A------B
      |      |
      |      |
      |      |
      |      |
      |      C
      |      |
      E------D
    ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "AE" => {"highway" => "residential", "lit" => "yes"},
            "BC" => {"highway" => "residential"},
            "CD" => {"highway" => "residential"},
            "ED" => {"highway" => "residential"},
        };

        build(ascii_map, gridsize, &ways, "test/data/uselit")
    })
}

#[test]
fn use_lit_test_lit_highway() {
    let speed_map = use_lit_speed_map();
    let options = opt("/costing_options/pedestrian/use_lit", "1");

    let default_route = route(speed_map, "A", "C", "pedestrian", &[]);

    let lit_route = route(speed_map, "A", "C", "pedestrian", &options);

    expect_path(&default_route, &["AB", "BC"], "");
    expect_path(&lit_route, &["AE", "ED", "CD"], "");
}

struct UseCurvature {
    /// neutral map
    map: Map,
    /// curvy road has higher maxspeed
    map_speed: Map,
    /// straight road has higher maxspeed
    map_straight_fast: Map,
}

fn use_curvature_test() -> &'static UseCurvature {
    static SUITE: OnceLock<UseCurvature> = OnceLock::new();
    SUITE.get_or_init(|| {
        let gridsize = 50.0;

        let ascii_map = r"
      A---------G
      |        /
      B     E-F
       \   /
        C-D
    ";

        let map = build(
            ascii_map,
            gridsize,
            &gurka::ways! {
                "AG" => {"highway" => "primary", "name" => "Straight Road"},
                "ABCDEFG" => {"highway" => "primary", "name" => "Twisty Road"},
            },
            "test/data/usecurvature",
        );

        let map_speed = build(
            ascii_map,
            gridsize,
            &gurka::ways! {
                "AG" => {"highway" => "primary", "name" => "Straight Road", "maxspeed" => "20"},
                "ABCDEFG" => {"highway" => "primary", "name" => "Curvy Road", "maxspeed" => "60"},
            },
            "test/data/usecurvature_speed",
        );

        let map_straight_fast = build(
            ascii_map,
            gridsize,
            &gurka::ways! {
                "AG" => {"highway" => "primary", "name" => "Straight Road", "maxspeed" => "60"},
                "ABCDEFG" => {"highway" => "primary", "name" => "Curvy Road", "maxspeed" => "50"},
            },
            "test/data/usecurvature_straight_fast",
        );

        UseCurvature {
            map,
            map_speed,
            map_straight_fast,
        }
    })
}

#[test]
fn use_curvature_test_use_curvature1() {
    let map = &use_curvature_test().map;
    let options = opt("/costing_options/motorcycle/use_curvature", "1");

    let default_route = route(map, "A", "G", "motorcycle", &[]);

    let curvy_route = route(map, "A", "G", "motorcycle", &options);

    expect_path(&default_route, &["Straight Road"], "");
    expect_path(&curvy_route, &["Twisty Road"], "");
}

#[test]
fn use_curvature_test_use_curvature2() {
    let map = &use_curvature_test().map;
    let options = opt("/costing_options/motorcycle/use_curvature", "0.75");

    let default_route = route(map, "A", "G", "motorcycle", &[]);

    let curvy_route = route(map, "A", "G", "motorcycle", &options);

    expect_path(&default_route, &["Straight Road"], "");
    expect_path(&curvy_route, &["Twisty Road"], "");
}

// prefer the faster curvy road at use_curvature=0.5
#[test]
fn use_curvature_test_neutral_default_prefers_fast_curvy_road() {
    let result = route(&use_curvature_test().map_speed, "A", "G", "motorcycle", &[]);
    expect_path(&result, &["Curvy Road"], "");
}

// prefer the faster straight road at use_curvature=0.5
#[test]
fn use_curvature_test_neutral_default_prefers_fast_straight_road() {
    let result = route(
        &use_curvature_test().map_straight_fast,
        "A",
        "G",
        "motorcycle",
        &[],
    );
    expect_path(&result, &["Straight Road"], "");
}

// prefer the slower curvy road at use_curvature=0.75
#[test]
fn use_curvature_test_prefer_curvy_above_threshold_overrides_speed_penalty() {
    let options = opt("/costing_options/motorcycle/use_curvature", "0.75");
    let result = route(
        &use_curvature_test().map_straight_fast,
        "A",
        "G",
        "motorcycle",
        &options,
    );
    expect_path(&result, &["Curvy Road"], "");
}
