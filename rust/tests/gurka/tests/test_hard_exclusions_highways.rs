//! Port of `test/gurka/test_hard_exclusions_highways.cc`.

use std::sync::{Mutex, MutexGuard, OnceLock};

use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, buildtiles, buildtiles_with};

const COSTING_MODELS_EXCLUDE_HIGHWAYS: [&str; 5] = ["auto", "taxi", "bus", "truck", "motorcycle"];

const COSTING_MODELS_NO_HARD_EXCLUDE_SET_A: [&str; 5] =
    ["auto", "taxi", "bus", "truck", "motorcycle"];

const EXCLUSION_PARAMETERS: [&str; 1] = ["exclude_highways"];

const GRID_SIZE_METERS: f64 = 100.;

const ASCII_MAP: &str = r"
  E====F----G----H----I----A----J====K----L====O====P----Q----R
                                |    |         |    |
                                |    |         |    |
                                |    |         |    |
                                |    |         |    |
                                M----N         T----U
  ";

fn ways() -> Ways {
    gurka::ways! {
        "EF" => {"highway" => "motorway"}, "FG" => {"highway" => "residential"},
        "GH" => {"highway" => "residential"}, "HI" => {"highway" => "residential"},
        "IA" => {"highway" => "residential"}, "AJ" => {"highway" => "residential"},
        "JK" => {"highway" => "motorway"}, "KL" => {"highway" => "residential"},
        "JM" => {"highway" => "residential"}, "MN" => {"highway" => "residential"},
        "NK" => {"highway" => "residential"}, "LO" => {"highway" => "motorway"},
        "OP" => {"highway" => "motorway"}, "PQ" => {"highway" => "residential"},
        "QR" => {"highway" => "residential"}, "OT" => {"highway" => "residential"},
        "TU" => {"highway" => "residential"}, "UP" => {"highway" => "residential"},
    }
}

fn layout() -> NodeLayout {
    map_to_coordinates_default(ASCII_MAP, GRID_SIZE_METERS)
}

/// `gurka::do_action` returning the error it throws.
fn try_route(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: &[(String, String)],
) -> Result<proto::Api, errors::ValhallaError> {
    let request = build_valhalla_request(
        &["locations"],
        &[to_lls(&map.nodes, waypoints)],
        costing,
        options.iter().map(|(k, v)| (k.as_str(), v.as_str())),
        "break",
    );
    eprintln!("[          ] Valhalla request is: {request}");
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    match actor.route(&request, None, Some(&mut api)) {
        Ok(_) => Ok(api),
        Err(worker::Error::Valhalla(e)) => Err(e),
        Err(worker::Error::Std(e)) => panic!("Expected valhalla_exception_t, got {e}"),
    }
}

fn check_result_try(
    exclude_parameter_value: &str,
    waypoints: &[&str],
    expected_names: &[&str],
    map: &Map,
    props: &[&str],
) -> Result<(), errors::ValhallaError> {
    let costing = props[0];
    let exclude_parameter = props[1];
    let time_type = props[2];
    let options = [
        (
            format!("/costing_options/{costing}/{exclude_parameter}"),
            exclude_parameter_value.to_owned(),
        ),
        ("/date_time/type".to_owned(), time_type.to_owned()),
        ("/date_time/value".to_owned(), "2025-07-21T12:00".to_owned()),
    ];
    let result = try_route(map, waypoints, costing, &options)?;
    let algorithms = &result.trip.as_ref().unwrap().routes[0].legs[0].algorithms;
    assert_eq!(algorithms.len(), 1);
    let algorithm = &algorithms[0];
    match time_type {
        "0" | "1" => assert_eq!(algorithm, "time_dependent_forward_a*"),
        "2" => assert_eq!(algorithm, "time_dependent_reverse_a*"),
        "3" => assert_eq!(algorithm, "bidirectional_a*"),
        _ => panic!("Invalid algorithm: {algorithm}"),
    }
    gurka::assert::raw::expect_path(&result, expected_names, &format!("props {props:?}"));
    Ok(())
}

fn check_result(
    exclude_parameter_value: &str,
    waypoints: &[&str],
    expected_names: &[&str],
    map: &Map,
    props: &[&str],
) {
    check_result_try(
        exclude_parameter_value,
        waypoints,
        expected_names,
        map,
        props,
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
}

/// The parameter sets of an instantiation: every costing, exclusion parameter and time type
/// 1..4.
fn params(costings: &[&'static str]) -> Vec<[String; 3]> {
    let mut values = Vec::new();
    for costing in costings {
        for param in EXCLUSION_PARAMETERS {
            for time_type in 1..4u32 {
                values.push([
                    (*costing).to_owned(),
                    param.to_owned(),
                    time_type.to_string(),
                ]);
            }
        }
    }
    values
}

// both suites build into the same work dir
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

struct Suite {
    map: Map,
    map_not_allowed: Map,
}

/// `ExclusionTestExcludeHighways::SetUpTestSuite`, rebuilt whenever the other suite last owned
/// the work dir.
fn exclusion_test_exclude_highways() -> (MutexGuard<'static, ()>, &'static Suite) {
    static SUITE: OnceLock<Suite> = OnceLock::new();
    let guard = SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let suite = SUITE.get_or_init(|| {
        let layout = layout();
        let ways = ways();
        let map = buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/hard_exclude_highways",
            [("service_limits.allow_hard_exclusions", "true")],
        );
        let map_not_allowed = buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/hard_exclude_highways",
        );
        Suite {
            map,
            map_not_allowed,
        }
    });
    (guard, suite)
}

fn run_exclude_highways(test: impl Fn(&Suite, &[&str])) {
    let (_guard, suite) = exclusion_test_exclude_highways();
    // the tiles on disk are those of the last build; the allow flag lives in each map's config
    for props in params(&COSTING_MODELS_EXCLUDE_HIGHWAYS) {
        let props: Vec<&str> = props.iter().map(String::as_str).collect();
        test(suite, &props);
    }
}

#[test]
fn exclusion_test_exclude_highways_exclude_highways() {
    run_exclude_highways(|s, props| {
        check_result(
            "1",
            &["I", "L"],
            &["IA", "AJ", "JM", "MN", "NK", "KL"],
            &s.map,
            props,
        );
    });
}

#[test]
fn exclusion_test_exclude_highways_in_the_beginning_with_no_exit() {
    run_exclude_highways(|s, props| {
        check_result("0", &["E", "H"], &["EF", "FG", "GH"], &s.map, props);
        check_result("1", &["E", "H"], &["EF", "FG", "GH"], &s.map, props);
    });
}

// It does not exit to the residential OT but keeps driving on the motorway OP
#[test]
fn exclusion_test_exclude_highways_in_the_beginning_with_possible_exit() {
    run_exclude_highways(|s, props| {
        check_result("0", &["L", "U"], &["LO", "OP", "UP"], &s.map, props);
        check_result("1", &["L", "U"], &["LO", "OP", "UP"], &s.map, props);
    });
}

#[test]
fn exclusion_test_exclude_highways_in_the_beginning_not_allowed() {
    run_exclude_highways(|s, props| {
        check_result(
            "0",
            &["E", "H"],
            &["EF", "FG", "GH"],
            &s.map_not_allowed,
            props,
        );
        check_result(
            "1",
            &["E", "H"],
            &["EF", "FG", "GH"],
            &s.map_not_allowed,
            props,
        );
    });
}

#[test]
fn exclusion_test_exclude_highways_in_the_end_not_allowed() {
    run_exclude_highways(|s, props| {
        check_result(
            "0",
            &["H", "E"],
            &["GH", "FG", "EF"],
            &s.map_not_allowed,
            props,
        );
        match check_result_try(
            "1",
            &["H", "E"],
            &["EF", "FG", "GH"],
            &s.map_not_allowed,
            props,
        ) {
            Ok(()) => panic!("Missing exception."),
            Err(err) => assert_eq!(err.code, 442),
        }
    });
}

#[test]
fn exclusion_test_no_hard_exclude_highways_no_hard_exclude_highways() {
    static MAP: OnceLock<Map> = OnceLock::new();
    let _guard = SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let map = MAP.get_or_init(|| {
        buildtiles_with(
            &layout(),
            &ways(),
            &Nodes::new(),
            &Relations::new(),
            "test/data/hard_exclude_highways",
            [("service_limits.allow_hard_exclusions", "true")],
        )
    });
    for props in params(&COSTING_MODELS_NO_HARD_EXCLUDE_SET_A) {
        let props: Vec<&str> = props.iter().map(String::as_str).collect();
        check_result("0", &["I", "L"], &["IA", "AJ", "JK", "KL"], map, &props);
    }
}
