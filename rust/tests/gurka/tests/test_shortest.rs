//! Port of `test/gurka/test_shortest.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, assert, buildtiles, do_action_waypoints};
use proto::costing::options::{HasUseFerry, HasUseTolls};
use proto::costing::{HasOptions, Type as CostingType};
use proto::options::Action;

fn shortest_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 10.0;

        let ascii_map = r"
          H-------------I
          |             |
          |             |
          |             |
       A--B-------------D--E
          |             |
          |             |
          |             |
          F-------------G
    ";

        let ways = gurka::ways! {
            // segments expected for shortest routes for all costings
            "ABDE" => {
                "highway" => "residential",
                "maxspeed" => "20",   // slows down car/truck/motorbike/scooter
                "surface" => "dirt",  // slows down bike/scooter
            },
            // segments expected for fastest routes for motor_vehicles
            "BFGD" => {"highway" => "tertiary", "maxspeed" => "100"},
            // segments expected for fastest routes for ped/bikes
            "BHID" => {"highway" => "path", "foot" => "yes", "sidewalk" => "right", "surface" => "paved"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/shortest",
        )
    })
}

fn get_length(route: &proto::Api) -> f32 {
    route.directions.as_ref().unwrap().routes[0].legs[0]
        .summary
        .as_ref()
        .unwrap()
        .length
}

fn route(costing: &str, options: &[(String, String)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        shortest_map(),
        &["A", "E"],
        costing,
        options.iter().cloned(),
        None,
        None,
        "break",
        None,
    )
}

fn opts(costing: &str, kvs: &[(&str, &str)]) -> Vec<(String, String)> {
    kvs.iter()
        .map(|(k, v)| (format!("/costing_options/{costing}/{k}"), (*v).to_owned()))
        .collect()
}

fn do_tests(
    costing: &str,
    fastest_path: &[&str],
    shortest_options: &[(String, String)],
    fastest_options: &[(String, String)],
) {
    let fastest = route(costing, fastest_options);
    let fastest_l = get_length(&fastest);

    let shortest = route(costing, shortest_options);
    let shortest_l = get_length(&shortest);

    assert::raw::expect_path(&fastest, fastest_path, "");
    assert::raw::expect_path(&shortest, &["ABDE", "ABDE", "ABDE"], "");
    assert!(fastest_l > shortest_l, "{fastest_l} > {shortest_l}");
}

#[test]
fn shortest_test_auto_shortest() {
    let costing = "auto";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("shortest", "1")]),
        &[],
    );
}

#[test]
fn shortest_test_truck_shortest() {
    let costing = "truck";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("shortest", "1")]),
        &[],
    );
}

#[test]
fn shortest_test_motorbike_shortest() {
    let costing = "motorcycle";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("shortest", "1")]),
        &[],
    );
}

#[test]
fn shortest_test_bike_shortest() {
    let costing = "bicycle";
    do_tests(
        costing,
        &["ABDE", "BHID", "ABDE"],
        &opts(costing, &[("shortest", "1")]),
        &[],
    );
}

#[test]
fn shortest_test_pedestrian_shortest() {
    let costing = "pedestrian";
    do_tests(
        costing,
        &["ABDE", "BHID", "ABDE"],
        &opts(costing, &[("shortest", "1")]),
        // speed up "fastest edges"
        &opts(costing, &[("sidewalk_factor", "0.1")]),
    );
}

#[test]
fn shortest_test_scooter_shortest() {
    let costing = "motor_scooter";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("shortest", "1")]),
        &[],
    );
}

#[test]
fn auto_shorter_deprecation() {
    // if both auto & auto_shorter costing options were provided, auto costing should be overridden
    let mut request = proto::Api::default();
    let request_str = concat!(
        r#"{"locations":[{"lat":52.114622,"lon":5.131816},{"lat":52.048267,"lon":5.074825}],"costing":"auto_shorter","#,
        r#""costing_options":{"auto":{"use_ferry":0.8}, "auto_shorter":{"use_ferry":0.1, "use_tolls": 0.77}}}"#
    );
    valhalla::worker::parse_api(request_str, Action::Route, &mut request).unwrap();

    let options = request.options.as_ref().unwrap();
    assert_eq!(options.costing_type, CostingType::Auto as i32);
    let Some(HasOptions::Options(options)) =
        &options.costings[&(CostingType::Auto as i32)].has_options
    else {
        panic!("auto costing has no options");
    };
    assert!(options.shortest);
    assert_eq!(options.has_use_ferry, Some(HasUseFerry::UseFerry(0.1)));
    assert_eq!(options.has_use_tolls, Some(HasUseTolls::UseTolls(0.77)));
}

#[test]
fn shortest_test_auto_use_distance() {
    let costing = "auto";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("use_distance", "1")]),
        &[],
    );
}

#[test]
fn shortest_test_truck_use_distance() {
    let costing = "truck";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(
            costing,
            &[
                ("use_distance", "1"),
                ("low_class_factor", "1"),
                ("low_class_penalty", "0"),
            ],
        ),
        &[],
    );
}

#[test]
fn shortest_test_bus_use_distance() {
    let costing = "bus";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("use_distance", "1")]),
        &[],
    );
}

#[test]
fn shortest_test_taxi_use_distance() {
    let costing = "taxi";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("use_distance", "1")]),
        &[],
    );
}

#[test]
fn shortest_test_motorcycle_use_distance() {
    let costing = "motorcycle";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("use_distance", "1"), ("use_trails", "0.5")]),
        &[],
    );
}

#[test]
fn shortest_test_motor_scooter_use_distance() {
    let costing = "motor_scooter";
    do_tests(
        costing,
        &["ABDE", "BFGD", "ABDE"],
        &opts(costing, &[("use_distance", "1")]),
        &[],
    );
}
