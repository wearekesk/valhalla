//! Port of `test/gurka/test_closure_annotations.cc`.

// casts mirror the C++ conversions of the original test
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use baldr::traffic_tile::{TrafficSpeed, TrafficTileHeader, UNKNOWN_TRAFFIC_SPEED_RAW};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates;
use gurka::{Map, Relations, buildtiles, convert_to_json, do_action, find_edge};
use midgard::pointll::PointLL;
use proto::options::{Action, Format};
use serde_json::Value;

const DEFAULT_SPEED: u32 = 36;
const TILE_DIR: &str = "test/data/closure_annotations";

fn set_live_speed_from(live_speed: &mut TrafficSpeed, speed: u32, breakpoint1: u32) {
    live_speed.set_breakpoint1(breakpoint1);
    live_speed.set_breakpoint2(255);
    live_speed.set_encoded_speed2(speed >> 1);
    live_speed.set_encoded_speed3(UNKNOWN_TRAFFIC_SPEED_RAW);
}

fn set_live_speed_upto(live_speed: &mut TrafficSpeed, speed: u32, breakpoint1: u32) {
    live_speed.set_breakpoint1(breakpoint1);
    live_speed.set_encoded_speed1(speed >> 1);
}

fn set_live_speed(live_speed: &mut TrafficSpeed, speed: u32) {
    live_speed.set_breakpoint1(255);
    live_speed.set_overall_encoded_speed(speed >> 1);
    live_speed.set_encoded_speed1(speed >> 1);
}

fn is_edge(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    edge_name: &str,
    end_node: &str,
    map: &Map,
) -> bool {
    let tile_id = baldr::GraphId::from_value(header.tile_id);
    let edge = find_edge(reader, &map.nodes, edge_name, end_node).0;
    edge.tile_base() == tile_id && edge.id() == index
}

#[allow(clippy::too_many_arguments)]
fn close_partial_dir_edge_from(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    percent_along: f64,
    current: &mut TrafficSpeed,
    edge_name: &str,
    end_node: &str,
    map: &Map,
) {
    if is_edge(reader, header, index, edge_name, end_node, map) {
        let breakpoint1 = (255.0 * percent_along) as u8;
        set_live_speed_from(current, 0, u32::from(breakpoint1));
    }
}

#[allow(clippy::too_many_arguments)]
fn close_partial_dir_edge_upto(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    percent_along: f64,
    current: &mut TrafficSpeed,
    edge_name: &str,
    end_node: &str,
    map: &Map,
) {
    if is_edge(reader, header, index, edge_name, end_node, map) {
        let breakpoint1 = (255.0 * percent_along) as u8;
        set_live_speed_upto(current, 0, u32::from(breakpoint1));
    }
}

fn close_dir_edge(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    current: &mut TrafficSpeed,
    edge_name: &str,
    end_node: &str,
    map: &Map,
) {
    if is_edge(reader, header, index, edge_name, end_node, map) {
        set_live_speed(current, 0);
    }
}

fn close_bidir_edge(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    current: &mut TrafficSpeed,
    edge_name: &str,
    map: &Map,
) {
    let start_node = &edge_name[..1];
    let end_node = &edge_name[edge_name.len() - 1..];
    close_dir_edge(reader, header, index, current, edge_name, start_node, map);
    close_dir_edge(reader, header, index, current, edge_name, end_node, map);
}

struct ClosureAnnotations {
    closure_map: Map,
    reader: Arc<GraphReader>,
}

struct FixtureGuard(MutexGuard<'static, ClosureAnnotations>);

impl Drop for FixtureGuard {
    fn drop(&mut self) {
        set_default_speed_on_all_edges(&self.0.closure_map);
    }
}

fn set_default_speed_on_all_edges(map: &Map) {
    test_utils::customize_live_traffic_data(&map.config, |_, _, _, current| {
        set_live_speed(current, DEFAULT_SPEED);
    });
}

/// `SetUpTestSuite` once; the guard serializes the tests sharing the traffic tar, runs `SetUp`
/// now and `TearDown` on drop.
fn fixture() -> FixtureGuard {
    static SUITE: OnceLock<Mutex<ClosureAnnotations>> = OnceLock::new();
    let suite = SUITE.get_or_init(|| {
        let ascii_map = r"

     A-1----2-B
              |
              3
              |
              C
              |
              4
              |
              D-5---E
    ";
        let speed = DEFAULT_SPEED.to_string();
        let ways = gurka::ways! {
            "AB" => {"highway" => "primary", "maxspeed" => speed},
            "BC" => {"highway" => "primary", "maxspeed" => speed},
            "CD" => {"highway" => "primary", "maxspeed" => speed},
            "DE" => {"highway" => "primary", "maxspeed" => speed},
        };
        let layout = map_to_coordinates(
            ascii_map,
            100.0,
            PointLL::new(f64::from(0.05f32), f64::from(0.2f32)),
        );
        let mut closure_map = buildtiles(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            TILE_DIR,
        );
        let tile_dir: String = closure_map.config.get("mjolnir.tile_dir").unwrap();
        closure_map
            .config
            .put(
                "mjolnir.traffic_extract",
                &format!("{tile_dir}/traffic.tar"),
            )
            .unwrap();
        test_utils::build_live_traffic_data_default(&closure_map.config);
        let reader =
            test_utils::make_clean_graphreader(&closure_map.config.get_child("mjolnir").unwrap());
        Mutex::new(ClosureAnnotations {
            closure_map,
            reader,
        })
    });
    let guard = suite
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let map = &guard.closure_map;
    set_default_speed_on_all_edges(map);

    // Partially close AB from 50%
    test_utils::customize_live_traffic_data(&map.config, |reader, header, index, current| {
        close_partial_dir_edge_from(reader, header, index, 0.5, current, "AB", "B", map);
    });
    // Fully close BC
    test_utils::customize_live_traffic_data(&map.config, |reader, header, index, current| {
        close_bidir_edge(reader, header, index, current, "BC", map);
    });
    // Partially close DE upto 50%
    test_utils::customize_live_traffic_data(&map.config, |reader, header, index, current| {
        close_partial_dir_edge_upto(reader, header, index, 0.5, current, "DE", "E", map);
    });
    FixtureGuard(guard)
}

fn req_with_closure_annotations(map: &Map, from: &str, to: &str) -> String {
    let a = map.nodes[from];
    let b = map.nodes[to];
    format!(
        r#"{{
  "locations": [
    {{"lat": {:.6}, "lon": {:.6}}},
    {{"lat": {:.6}, "lon": {:.6}}}
  ],
  "costing": "auto",
  "costing_options": {{
    "auto": {{
      "speed_types": [ "freeflow", "constrained", "predicted", "current"],
      "ignore_closures": true
    }}
  }},
  "date_time": {{ "type": 3, "value": "current" }},
  "format": "osrm",
  "shape_format": "geojson",
  "filters": {{
    "attributes": [
      "shape_attributes.closure"
    ],
    "action": "include"
  }}
}}
"#,
        a.lat(),
        a.lng(),
        b.lat(),
        b.lng()
    )
}

fn expect_closures(
    response: &Value,
    expected_closures: &[(i64, i64)],
    expected_coord_count: usize,
) {
    let route = &response["routes"][0];
    let leg = &route["legs"][0];
    let num_coordinates = route["geometry"]["coordinates"].as_array().unwrap().len();
    let closures = leg["closures"].as_array().unwrap();
    let num_closures = closures.len();

    assert_eq!(num_coordinates, expected_coord_count);
    assert_eq!(num_closures, expected_closures.len());
    for (idx, (start, end)) in expected_closures.iter().enumerate() {
        assert_eq!(
            closures[idx]["geometry_index_start"].as_i64().unwrap(),
            *start
        );
        assert_eq!(closures[idx]["geometry_index_end"].as_i64().unwrap(), *end);
    }
    let last_closure = &closures[num_closures - 1];
    assert!(last_closure["geometry_index_end"].as_i64().unwrap() <= num_coordinates as i64);
}

fn run(from: &str, to: &str, path: &[&str], expected_closures: &[(i64, i64)], coords: usize) {
    let f = fixture();
    let req = req_with_closure_annotations(&f.0.closure_map, from, to);
    let mut result = do_action(
        Action::Route,
        &f.0.closure_map,
        &req,
        Some(f.0.reader.clone()),
        None,
    );
    gurka::assert::raw::expect_path(&result, path, "");
    let response = convert_to_json(&mut result, Format::Osrm).unwrap();
    expect_closures(&response, expected_closures, coords);
}

#[test]
fn closure_annotations_end_on_closure() {
    run("1", "2", &["AB"], &[(1, 2)], 3);
}

#[test]
fn closure_annotations_end_with_consecutive_closures() {
    run("1", "3", &["AB", "BC"], &[(1, 3)], 4);
}

#[test]
fn closure_annotations_intermediate_closure() {
    run("1", "4", &["AB", "BC", "CD"], &[(1, 3)], 5);
}

#[test]
fn closure_annotations_begin_at_closure() {
    run("2", "4", &["AB", "BC", "CD"], &[(0, 2)], 4);
}

#[test]
fn closure_annotations_all_within_closure() {
    run("2", "3", &["AB", "BC"], &[(0, 2)], 3);
}

#[test]
fn closure_annotations_discontinuous_closures() {
    run("A", "E", &["AB", "BC", "CD", "DE"], &[(1, 3), (4, 5)], 7);
}
