//! Port of `test/gurka/test_hard_exclusions_bridge_tunnel_tolls.cc`.
//!
//! Every `TEST_P` loops over the `ExcludePropsTest` instantiation's parameters.

use std::sync::{Mutex, MutexGuard};

use gurka::assert::raw;
use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, buildtiles, buildtiles_with};
use valhalla::worker::Error;

const SUPPORTED_COSTING_MODELS: [&str; 8] = [
    "auto",
    "taxi",
    "bus",
    "truck",
    "pedestrian",
    "bicycle",
    "motor_scooter",
    "motorcycle",
];

const EXCLUSION_PARAMETERS: [&str; 3] = ["exclude_bridges", "exclude_tunnels", "exclude_tolls"];

const GRID_SIZE_METERS: f64 = 100.;

const ASCII_MAP: &str = r"
  E====F====G----H====I----A----J====K----L
                                |    |
                                |    |
                                |    |
                                |    |
                                M----N
  ";

const WORKDIR: &str = "test/data/hard_exclude_bridge_tunnel_tolls";

fn ways() -> Ways {
    gurka::ways! {
        "EF" => {"highway" => "residential", "bridge" => "yes", "tunnel" => "yes", "toll" => "yes"},
        "FG" => {"highway" => "residential", "bridge" => "yes", "tunnel" => "yes", "toll" => "yes"},
        "GH" => {"highway" => "residential"},
        "HI" => {"highway" => "residential", "bridge" => "yes", "tunnel" => "yes", "toll" => "yes"},
        "IA" => {"highway" => "residential"},
        "AJ" => {"highway" => "residential"},
        "JK" => {"highway" => "residential", "bridge" => "yes", "tunnel" => "yes", "toll" => "yes"},
        "KL" => {"highway" => "residential"},
        "JM" => {"highway" => "residential"},
        "MN" => {"highway" => "residential"},
        "NK" => {"highway" => "residential"},
    }
}

fn layout() -> NodeLayout {
    map_to_coordinates_default(ASCII_MAP, GRID_SIZE_METERS)
}

/// `ExcludePropsTest` values: every costing, exclusion parameter and `date_time` type.
fn params() -> Vec<[String; 3]> {
    let mut values = Vec::new();
    for costing in SUPPORTED_COSTING_MODELS {
        for param in EXCLUSION_PARAMETERS {
            for time_type in 0..4u32 {
                values.push([costing.to_owned(), param.to_owned(), time_type.to_string()]);
            }
        }
    }
    values
}

/// The suite fixture: `map` and `mapNotAllowed` share one work dir, which `Shortcut` rebuilds
/// with its own graph, so the guard tracks whether the suite's tiles are in place.
struct Suite {
    map: Option<Map>,
    map_not_allowed: Option<Map>,
}

static SUITE: Mutex<Suite> = Mutex::new(Suite {
    map: None,
    map_not_allowed: None,
});

fn suite() -> MutexGuard<'static, Suite> {
    let mut suite = SUITE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if suite.map.is_none() {
        let (layout, ways) = (layout(), ways());
        suite.map = Some(buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            WORKDIR,
            [("service_limits.allow_hard_exclusions", "true")],
        ));
        suite.map_not_allowed = Some(buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            WORKDIR,
        ));
    }
    suite
}

fn try_check_result(
    exclude_parameter_value: &str,
    waypoints: &[&str],
    expected_names: &[&str],
    map: &Map,
    props: &[String; 3],
) -> Result<(), Error> {
    let [costing, exclude_parameter, time_type] = props;
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        costing,
        [
            (
                format!("/costing_options/{costing}/{exclude_parameter}"),
                exclude_parameter_value.to_owned(),
            ),
            ("/date_time/type".to_owned(), time_type.clone()),
            ("/date_time/value".to_owned(), "2025-07-21T12:00".to_owned()),
        ],
        "break",
    );
    eprintln!("[          ] Valhalla request is: {request}");
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut result = proto::Api::default();
    actor.route(&request, None, Some(&mut result))?;
    raw::expect_path(&result, expected_names, "");
    Ok(())
}

fn check_result(
    exclude_parameter_value: &str,
    waypoints: &[&str],
    expected_names: &[&str],
    map: &Map,
    props: &[String; 3],
) {
    try_check_result(
        exclude_parameter_value,
        waypoints,
        expected_names,
        map,
        props,
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

fn expect_no_route(map: &Map, props: &[String; 3]) {
    match try_check_result("1", &["H", "E"], &["GH", "FG", "EF"], map, props) {
        Ok(()) => panic!("Missing exception."),
        Err(Error::Valhalla(err)) => assert_eq!(err.code, 442),
        Err(other) => panic!("Expected valhalla_exception_t, got {other}"),
    }
}

#[test]
fn exclusion_test_in_the_middle() {
    let suite = suite();
    let map = suite.map.as_ref().unwrap();
    for p in params() {
        check_result("0", &["I", "L"], &["IA", "AJ", "JK", "KL"], map, &p);
        check_result(
            "1",
            &["I", "L"],
            &["IA", "AJ", "JM", "MN", "NK", "KL"],
            map,
            &p,
        );
    }
}

#[test]
fn exclusion_test_in_the_beginning() {
    let suite = suite();
    let map = suite.map.as_ref().unwrap();
    for p in params() {
        check_result("0", &["E", "H"], &["EF", "FG", "GH"], map, &p);
        check_result("1", &["E", "H"], &["EF", "FG", "GH"], map, &p);
    }
}

#[test]
fn exclusion_test_in_the_end() {
    let suite = suite();
    let map = suite.map.as_ref().unwrap();
    for p in params() {
        check_result("0", &["H", "E"], &["GH", "FG", "EF"], map, &p);
        expect_no_route(map, &p);
    }
}

#[test]
fn exclusion_test_in_the_middle_not_allowed() {
    let suite = suite();
    let map = suite.map_not_allowed.as_ref().unwrap();
    for p in params() {
        check_result("0", &["I", "L"], &["IA", "AJ", "JK", "KL"], map, &p);
        check_result(
            "1",
            &["I", "L"],
            &["IA", "AJ", "JM", "MN", "NK", "KL"],
            map,
            &p,
        );
    }
}

#[test]
fn exclusion_test_in_the_beginning_not_allowed() {
    let suite = suite();
    let map = suite.map_not_allowed.as_ref().unwrap();
    for p in params() {
        check_result("0", &["E", "H"], &["EF", "FG", "GH"], map, &p);
        check_result("1", &["E", "H"], &["EF", "FG", "GH"], map, &p);
    }
}

#[test]
fn exclusion_test_in_the_end_not_allowed() {
    let suite = suite();
    let map = suite.map_not_allowed.as_ref().unwrap();
    for p in params() {
        check_result("0", &["H", "E"], &["GH", "FG", "EF"], map, &p);
        expect_no_route(map, &p);
    }
}

#[test]
fn exclusion_test_shortcut() {
    let mut suite = suite();
    suite.map = None;
    suite.map_not_allowed = None;
    let ascii_map = r"
  A----B====C====D----E
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "secondary"},
        "CD" => {"highway" => "secondary"},
        "DE" => {"highway" => "residential"},
    };
    let layout = map_to_coordinates_default(ascii_map, GRID_SIZE_METERS);
    for p in params() {
        let mut map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            WORKDIR,
            [("service_limits.allow_hard_exclusions", "true")],
        );
        let hierarchy_limits = "thor.bidirectional_astar.hierarchy_limits";
        map.config
            .put(&format!("{hierarchy_limits}.max_up_transitions.2"), &0)
            .unwrap();
        map.config
            .put(
                &format!("{hierarchy_limits}.expand_within_distance.2"),
                &200,
            )
            .unwrap();
        check_result("0", &["A", "E"], &["AB", "BC", "CD", "DE"], &map, &p);
        check_result("1", &["A", "E"], &["AB", "BC", "CD", "DE"], &map, &p);
    }
}
