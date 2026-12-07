//! Port of `test/gurka/test_via_waypoints.cc`.

use std::sync::OnceLock;

use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, buildtiles_with};
use midgard::pointll::PointLL;
use proto::options::{Action, Format};
use serde_json::Value;

fn map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize_metres = 10.0;
        let ascii_map = r"A1234B5678C";
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary"},
            "BC" => {"highway" => "primary"},
        };

        let layout = map_to_coordinates(ascii_map, gridsize_metres, PointLL::new(0.00, 0.00));
        let admin = format!(
            "{}test/data/netherlands_admin.sqlite",
            test_utils::source_dir()
        );
        buildtiles_with(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/gurka_via_waypoints",
            [("mjolnir.admin", admin.as_str())],
        )
    })
}

fn distance(start_node: &str, end_node: &str) -> f64 {
    let nodes = &map().nodes;
    nodes[start_node].distance(&nodes[end_node])
}

/// `ViaWaypoints` instantiation: 1 is `depart_at` and 2 is `arrive_by` and 3 is invariant.
const PARAMS: [(&str, &str); 6] = [
    ("1", "through"),
    ("2", "through"),
    ("3", "through"),
    ("1", "via"),
    ("2", "via"),
    ("3", "via"),
];

/// Runs `test` for every parameter of the instantiation, reporting all failing ones.
fn for_each_param(test: impl Fn(&str, &str) + std::panic::RefUnwindSafe) {
    let failures: Vec<String> = PARAMS
        .iter()
        .filter(|(date_time_type, intermediate_type)| {
            std::panic::catch_unwind(|| test(date_time_type, intermediate_type)).is_err()
        })
        .map(|p| format!("{p:?}"))
        .collect();
    assert!(failures.is_empty(), "failing parameters: {failures:?}");
}

fn route(waypoints: &[&str], date_time_type: &str, types: &[&str]) -> (proto::Api, Value) {
    let mut options: Vec<(String, String)> = types
        .iter()
        .enumerate()
        .map(|(i, t)| (format!("/locations/{i}/type"), (*t).to_owned()))
        .collect();
    options.push(("/date_time/type".into(), date_time_type.into()));
    options.push(("/date_time/value".into(), "2111-11-11T11:11".into()));
    let mut result = gurka::do_action_waypoints(
        Action::Route,
        map(),
        waypoints,
        "auto",
        options,
        None,
        None,
        "break",
        None,
    );
    let d = gurka::convert_to_json(&mut result, Format::Osrm).unwrap();
    (result, d)
}

fn expect_near(actual: f64, expected: f64, margin: f64) {
    assert!(
        (actual - expected).abs() <= margin,
        "{actual} is not within {margin} of {expected}"
    );
}

#[test]
fn intermediate_locations_test_single() {
    for_each_param(|date_time_type, intermediate_type| {
        let (result, d) = route(
            &["A", "6", "B"],
            date_time_type,
            &["break", intermediate_type, "break"],
        );

        // if its a through then we have to keep going past 6 in the same direction so in that case
        // we get the edge name BC 3 times because we have it partially to reach 6, then partially to
        // reach C then we uturn and take the whole thing back to B
        if intermediate_type == "through" {
            gurka::assert::raw::expect_path(&result, &["AB", "BC", "BC", "BC"], "");
        } else if intermediate_type == "via" {
            gurka::assert::raw::expect_path(&result, &["AB", "BC", "BC"], "");
        }
        assert_eq!(d["routes"].as_array().unwrap().len(), 1);
        assert_eq!(d["routes"][0]["legs"].as_array().unwrap().len(), 1);
        let via = &d["routes"][0]["legs"][0]["via_waypoints"];
        assert_eq!(via.as_array().unwrap().len(), 1);
        assert_eq!(via[0]["waypoint_index"].as_i64().unwrap(), 1);
        if intermediate_type == "via" || date_time_type != "2" {
            assert_eq!(via[0]["geometry_index"].as_i64().unwrap(), 2);
            expect_near(
                via[0]["distance_from_start"].as_f64().unwrap(),
                distance("A", "6"),
                1.0,
            );
        }
        // arrive by does a reverse search so it prefers to start traveling left from 6 to B
        else {
            assert_eq!(via[0]["geometry_index"].as_i64().unwrap(), 3);
            expect_near(
                via[0]["distance_from_start"].as_f64().unwrap(),
                distance("A", "C") + distance("C", "6"),
                1.0,
            );
        }

        // a uturn right at 6
        if intermediate_type == "via" {
            expect_near(
                d["routes"][0]["distance"].as_f64().unwrap(),
                distance("A", "6") + distance("B", "6"),
                1.0,
            );
        }
        // have to continue past 6 and come back
        else {
            expect_near(
                d["routes"][0]["distance"].as_f64().unwrap(),
                distance("A", "C") + distance("B", "C"),
                1.0,
            );
        }
    });
}

#[test]
fn intermediate_locations_test_single_at_node() {
    for_each_param(|date_time_type, intermediate_type| {
        let (result, d) = route(
            &["A", "C", "B"],
            date_time_type,
            &["break", intermediate_type, "break"],
        );

        // since its at the node we see the edge name only twice once to hit the node and again to
        // leave
        gurka::assert::raw::expect_path(&result, &["AB", "BC", "BC"], "");
        assert_eq!(d["routes"].as_array().unwrap().len(), 1);
        assert_eq!(d["routes"][0]["legs"].as_array().unwrap().len(), 1);
        let via = &d["routes"][0]["legs"][0]["via_waypoints"];
        assert_eq!(via.as_array().unwrap().len(), 1);
        assert_eq!(via[0]["waypoint_index"].as_i64().unwrap(), 1);
        assert_eq!(via[0]["geometry_index"].as_i64().unwrap(), 2);
        expect_near(
            via[0]["distance_from_start"].as_f64().unwrap(),
            distance("A", "C"),
            1.0,
        );
        expect_near(
            d["routes"][0]["distance"].as_f64().unwrap(),
            distance("A", "C") + distance("A", "B"),
            1.0,
        );
    });
}

#[test]
fn intermediate_locations_test_multiple() {
    for_each_param(|date_time_type, intermediate_type| {
        let (result, d) = route(
            &["A", "3", "5", "C"],
            date_time_type,
            &["break", intermediate_type, intermediate_type, "break"],
        );

        gurka::assert::raw::expect_path(&result, &["AB", "AB", "BC", "BC"], "");
        assert_eq!(d["routes"].as_array().unwrap().len(), 1);
        assert_eq!(d["routes"][0]["legs"].as_array().unwrap().len(), 1);
        let via = &d["routes"][0]["legs"][0]["via_waypoints"];
        assert_eq!(via.as_array().unwrap().len(), 2);
        assert_eq!(via[0]["waypoint_index"].as_i64().unwrap(), 1);
        assert_eq!(via[0]["geometry_index"].as_i64().unwrap(), 1);
        expect_near(
            via[0]["distance_from_start"].as_f64().unwrap(),
            distance("A", "3"),
            1.0,
        );
        assert_eq!(via[1]["waypoint_index"].as_i64().unwrap(), 2);
        assert_eq!(via[1]["geometry_index"].as_i64().unwrap(), 3);
        expect_near(
            via[1]["distance_from_start"].as_f64().unwrap(),
            distance("A", "5"),
            1.0,
        );
        expect_near(
            d["routes"][0]["distance"].as_f64().unwrap(),
            distance("A", "C"),
            1.0,
        );
    });
}

#[test]
fn intermediate_locations_test_multiple_single_edge() {
    for_each_param(|date_time_type, intermediate_type| {
        let mut types = vec!["break"];
        types.extend([intermediate_type; 8]);
        types.push("break");
        let (result, d) = route(
            &["A", "1", "2", "3", "4", "5", "6", "7", "8", "C"],
            date_time_type,
            &types,
        );

        gurka::assert::raw::expect_path(
            &result,
            &["AB", "AB", "AB", "AB", "AB", "BC", "BC", "BC", "BC", "BC"],
            "",
        );

        assert_eq!(d["routes"].as_array().unwrap().len(), 1);
        assert_eq!(d["routes"][0]["legs"].as_array().unwrap().len(), 1);
        let via = &d["routes"][0]["legs"][0]["via_waypoints"];
        assert_eq!(via.as_array().unwrap().len(), 8);
        for (i, v) in (0..8i64).zip(via.as_array().unwrap()) {
            assert_eq!(v["waypoint_index"].as_i64().unwrap(), i + 1);
            assert_eq!(
                v["geometry_index"].as_i64().unwrap(),
                i + if i > 3 { 2 } else { 1 }
            );
            expect_near(
                v["distance_from_start"].as_f64().unwrap(),
                distance("A", &(i + 1).to_string()),
                1.0,
            );
        }
        expect_near(
            d["routes"][0]["distance"].as_f64().unwrap(),
            distance("A", "C"),
            1.0,
        );
    });
}

#[test]
fn intermediate_locations_test_back_to_back_via_uturns() {
    for_each_param(|date_time_type, intermediate_type| {
        // we already tested this earlier
        if intermediate_type == "through" {
            return;
        }

        let (result, d) = route(
            &["1", "3", "2", "3", "2", "3"],
            date_time_type,
            &[
                "break",
                intermediate_type,
                intermediate_type,
                intermediate_type,
                intermediate_type,
                "break",
            ],
        );

        // since its at the node we see the edge name only twice once to hit the node and again to
        // leave
        gurka::assert::raw::expect_path(&result, &["AB", "AB", "AB", "AB", "AB"], "");
        assert_eq!(d["routes"].as_array().unwrap().len(), 1);
        assert_eq!(d["routes"][0]["legs"].as_array().unwrap().len(), 1);
        let via = &d["routes"][0]["legs"][0]["via_waypoints"];
        assert_eq!(via.as_array().unwrap().len(), 4);

        let mut total_dist = distance("1", "3");
        for (i, v) in (1..5i64).zip(via.as_array().unwrap()) {
            assert_eq!(v["waypoint_index"].as_i64().unwrap(), i);
            assert_eq!(v["geometry_index"].as_i64().unwrap(), i);
            expect_near(v["distance_from_start"].as_f64().unwrap(), total_dist, 1.0);
            total_dist += distance("2", "3");
        }
        expect_near(
            d["routes"][0]["distance"].as_f64().unwrap(),
            total_dist,
            1.0,
        );
    });
}
