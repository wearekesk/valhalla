//! Port of `test/gurka/test_fixed_speed.cc`.
#![allow(clippy::cast_possible_truncation)]

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, assert, buildtiles, do_action_waypoints};
use proto::options::Action;
use sif::CostingExt;

fn speed_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 10.0;
        let ascii_map = r"
      B------C
      |      |
      |      |
      A      D
      |      |
      E------F
    ";
        let ways = gurka::ways! {
            "ABCD" => {"highway" => "residential", "maxspeed" => "45"},
            "AEFD" => {"highway" => "residential", "maxspeed" => "20"},
        };
        let layout = map_to_coordinates_default(ascii_map, gridsize);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/fixedspeed",
        )
    })
}

fn get_duration(route: &proto::Api) -> f32 {
    route.directions.as_ref().unwrap().routes[0].legs[0]
        .summary
        .as_ref()
        .unwrap()
        .time as f32
}

fn route(costing: &str, options: &[(&str, &str)]) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        speed_map(),
        &["A", "D"],
        costing,
        options.iter().copied(),
        None,
        None,
        "",
        None,
    )
}

fn do_tests(costing: &str, options: &[(&str, &str)]) {
    let default_route = route(costing, &[]);
    let default_time = get_duration(&default_route);

    let capped_route = route(costing, options);
    let capped_time = get_duration(&capped_route);

    assert::raw::expect_path(&default_route, &["ABCD"], "");
    assert::raw::expect_path(&capped_route, &["AEFD"], "");
    assert::raw::expect_eta(&capped_route, 7.92, 0.001);
    assert!(capped_time < default_time);
}

#[test]
fn fixed_speed_test_auto_fixed_speed() {
    do_tests("auto", &[("/costing_options/auto/fixed_speed", "50")]);
}

#[test]
fn fixed_speed_test_truck_fixed_speed() {
    do_tests("truck", &[("/costing_options/truck/fixed_speed", "50")]);
}

#[test]
fn fixed_speed_test_motorcycle_fixed_speed() {
    do_tests(
        "motorcycle",
        &[("/costing_options/motorcycle/fixed_speed", "50")],
    );
}

#[test]
fn fixed_speed_test_motorscooter_fixed_speed() {
    do_tests(
        "motor_scooter",
        &[("/costing_options/motor_scooter/fixed_speed", "50")],
    );
}

#[test]
fn fixed_speed_test_clamp_max_speed() {
    let dom = serde_json::json!({"fixed_speed": 500});
    let mut co = proto::Costing::default();
    co.set_costing_type(proto::costing::Type::Auto);
    let mut warnings = sif::Warnings::new();
    sif::parse_base_cost_options(
        &dom,
        &mut co,
        &sif::BaseCostingOptionsConfig::default(),
        &mut warnings,
    );

    assert_eq!(co.options().fixed_speed, baldr::K_DISABLE_FIXED_SPEED);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].code, 500);
    assert!(warnings[0].description.contains("fixed_speed"));
}

#[test]
fn fixed_speed_test_top_and_fixed_speed() {
    do_tests(
        "auto",
        &[
            ("/costing_options/auto/fixed_speed", "50"),
            ("/costing_options/auto/top_speed", "80"),
        ],
    );
    do_tests(
        "auto",
        &[
            ("/costing_options/auto/fixed_speed", "50"),
            ("/costing_options/auto/top_speed", "50"),
        ],
    );
    do_tests(
        "auto",
        &[
            ("/costing_options/auto/fixed_speed", "50"),
            ("/costing_options/auto/top_speed", "10"),
        ],
    );
}
