//! Port of `test/gurka/test_use_feature.cc`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, buildtiles};
use proto::options::{Action, Format};

const SUPPORTED_COSTING_MODELS: [&str; 4] = ["auto", "bus", "truck", "motorcycle"];

const GRID_SIZE_METERS: f64 = 100.0;

const ASCII_MAP: &str = r"
                          B------C
                          |      |
                          |      |
  I---------J--------L----A      D
            |        |    |      |
             \      /     |      |
              M----N      E      F
                            \  /
                             G
  ";

const TRIP: [&str; 2] = ["I", "D"];

fn parameters() -> BTreeMap<&'static str, &'static str> {
    BTreeMap::from([
        ("tolls", "toll"),
        ("highways", "highway"),
        ("ferry", "ferry"),
    ])
}

fn waypoints_on(param: &str) -> Vec<&'static str> {
    match param {
        "tolls" | "highways" | "ferry" => vec!["IJ", "JL", "LA", "ABCD"],
        _ => unreachable!("unknown use parameter {param}"),
    }
}

fn waypoints_off(param: &str) -> Vec<&'static str> {
    match param {
        "tolls" | "highways" => vec!["IJ", "JM", "MN", "NL", "LA", "ABCD"],
        "ferry" => vec!["IJ", "JL", "LA", "AEGFD"],
        _ => unreachable!("unknown use parameter {param}"),
    }
}

fn use_test_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let ways = gurka::ways! {
            "IJ" => {"highway" => "trunk"},
            "JL" => {"highway" => "motorway", "toll" => "yes"},
            "LA" => {"highway" => "trunk"},
            "ABCD" => {"maxspeed" => "50", "route" => "ferry", "motor_vehicle" => "yes"},
            "AEGFD" => {"highway" => "trunk", "maxspeed" => "10"},
            "JM" => {"highway" => "trunk"},
            "MN" => {"highway" => "trunk"},
            "NL" => {"highway" => "trunk"},
        };
        let layout = map_to_coordinates_default(ASCII_MAP, GRID_SIZE_METERS);
        buildtiles(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/use_feature",
        )
    })
}

/// Whether a found path has the expected feature, with the expected value.
fn expect_feature(raw_result: &mut proto::Api, feature: &str, expected_value: bool) {
    let result = gurka::convert_to_json(raw_result, Format::Json)
        .expect("Error converting route response to JSON");
    assert!(result.get("trip").is_some());
    assert!(result["trip"].is_object());

    assert!(result["trip"].get("legs").is_some());
    assert!(result["trip"]["legs"].is_array());

    let leg = &result["trip"]["legs"][0];
    {
        assert!(leg.get("maneuvers").is_some());
        assert!(leg["maneuvers"].is_array());
        let actual_value = leg["maneuvers"].as_array().unwrap().iter().any(|maneuver| {
            maneuver.get(feature).and_then(serde_json::Value::as_bool) == Some(true)
        });
        assert_eq!(actual_value, expected_value);
    }
    let has_feature = format!("has_{feature}");
    for summary in [&leg["summary"], &result["trip"]["summary"]] {
        assert!(summary.is_object());
        assert!(summary.get(&has_feature).is_some());
        assert!(summary[&has_feature].is_boolean());
        assert_eq!(summary[&has_feature].as_bool().unwrap(), expected_value);
    }
}

fn check_result(
    use_parameter_value: &str,
    waypoints: &[&str],
    expected_names: &[&str],
    map: &Map,
    costing: &str,
    use_parameter: &str,
) {
    let mut result = gurka::do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        [(
            format!("/costing_options/{costing}/use_{use_parameter}"),
            use_parameter_value.to_owned(),
        )],
        None,
        None,
        "break",
        None,
    );
    gurka::assert::raw::expect_path(&result, expected_names, "");
    expect_feature(
        &mut result,
        parameters()[use_parameter],
        use_parameter_value == "1",
    );
}

/// `INSTANTIATE_TEST_SUITE_P(UsePropsTest, UseTest, Combine(costings, use parameters))`.
#[test]
fn use_test_autocost() {
    let map = use_test_map();
    let use_parameters: Vec<&str> = parameters().keys().copied().collect();
    for costing in SUPPORTED_COSTING_MODELS {
        for param in &use_parameters {
            eprintln!("UsePropsTest/UseTest.Autocost/({costing}, {param})");
            check_result("0", &TRIP, &waypoints_off(param), map, costing, param);
            check_result("1", &TRIP, &waypoints_on(param), map, costing, param);
        }
    }
}
