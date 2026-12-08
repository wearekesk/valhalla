//! Port of `test/shape_attributes.cc`: `/trace_attributes` on utrecht through the actor.
#![allow(clippy::cast_possible_truncation)]

mod common;

use common::{fixture_dir, make_config};
use midgard::pointll::PointLL;
use serde_json::Value;
use valhalla::Actor;

fn trace_attributes(request: &str) -> Value {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let conf = make_config(dir.to_str().unwrap(), &[]);
    let mut actor = Actor::new(&conf, None).unwrap();
    let json = actor.trace_attributes(request, None, None).unwrap();
    serde_json::from_slice(&json).expect("Could not parse json response")
}

const FILTERS: &str = r#""filters":{"attributes":["edge.length","edge.speed","edge.begin_shape_index",
      "edge.end_shape_index","shape","shape_attributes.length","shape_attributes.time","shape_attributes.speed"],
      "action":"include"}"#;

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn check_shape_attributes(doc: &Value, edges_to_check: usize) {
    let shape: Vec<PointLL> =
        midgard::encoded::decode_default(doc["shape"].as_str().unwrap()).unwrap();
    let time = doc["shape_attributes"]["time"].as_array().unwrap();
    let length = doc["shape_attributes"]["length"].as_array().unwrap();
    let speed = doc["shape_attributes"]["speed"].as_array().unwrap();
    let edges = doc["edges"].as_array().unwrap();

    assert_eq!(time.len(), shape.len() - 1);
    assert_eq!(length.len(), shape.len() - 1);
    assert_eq!(speed.len(), shape.len() - 1);

    // the length between shape points is about the shape attributes length
    for i in 1..shape.len() {
        let distance = shape[i].distance(&shape[i - 1]) * 0.001;
        assert!((distance - f64::from(f(&length[i - 1]) as f32)).abs() <= 0.01);
    }

    // the shape attributes (time, length, speed) match their edge's attributes
    for edge in edges.iter().take(edges_to_check) {
        let edge_length = f(&edge["length"]);
        let edge_speed = f(&edge["speed"]);
        let mut sum_times = 0.0;
        let mut sum_lengths = 0.0;
        let begin = edge["begin_shape_index"].as_u64().unwrap() as usize;
        let end = edge["end_shape_index"].as_u64().unwrap() as usize;
        for j in begin..end {
            sum_times += f(&time[j]);
            sum_lengths += f(&length[j]);
            assert!((edge_speed - f(&speed[j])).abs() <= 0.15);
        }
        // shape times do not include transition costs, elapsed_time does
        assert!((3600.0 * edge_length / edge_speed - sum_times).abs() <= 0.1);
        assert!((edge_length - sum_lengths).abs() <= 0.1);
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn shape_attributes_test_shape_attributes_included() {
    let doc = trace_attributes(&format!(
        r#"{{"shape":[
        {{"lat":52.09110,"lon":5.09806}},
        {{"lat":52.09050,"lon":5.09769}},
        {{"lat":52.09098,"lon":5.09679}}
      ],"costing":"auto","shape_match":"map_snap",{FILTERS}}}"#
    ));
    check_shape_attributes(&doc, usize::MAX);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn shape_attributes_test_shape_attributes_duplicated_point() {
    let doc = trace_attributes(&format!(
        r#"{{"shape":[
        {{"lat":52.09110,"lon":5.09806}},
        {{"lat":52.09110,"lon":5.09806}},
        {{"lat":52.09050,"lon":5.09769}},
        {{"lat":52.09098,"lon":5.09679}}
      ],"costing":"auto","shape_match":"map_snap",{FILTERS}}}"#
    ));
    check_shape_attributes(&doc, usize::MAX);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn shape_attributes_test_shape_attributes_no_turncosts() {
    let doc = trace_attributes(
        r#"{"shape":[
         {"lat":52.09110,"lon":5.09806},
         {"lat":52.091050,"lon":5.097556}
        ],"costing":"auto","shape_match":"map_snap",
        "filters":{"attributes":["edge.length","edge.speed","node.elapsed_time",
          "edge.begin_shape_index","edge.end_shape_index","shape",
          "shape_attributes.length","shape_attributes.time","shape_attributes.speed"],
        "action":"include"}}"#,
    );
    let shape: Vec<PointLL> =
        midgard::encoded::decode_default(doc["shape"].as_str().unwrap()).unwrap();
    let time = doc["shape_attributes"]["time"].as_array().unwrap();
    let length = doc["shape_attributes"]["length"].as_array().unwrap();
    let speed = doc["shape_attributes"]["speed"].as_array().unwrap();
    assert_eq!(time.len(), shape.len() - 1);
    assert_eq!(length.len(), shape.len() - 1);
    assert_eq!(speed.len(), shape.len() - 1);
    for i in 1..shape.len() {
        let distance = shape[i].distance(&shape[i - 1]) * 0.001;
        assert!((distance - f64::from(f(&length[i - 1]) as f32)).abs() <= 0.01);
    }

    let edge = &doc["edges"][0];
    let edge_length = f(&edge["length"]);
    let edge_speed = f(&edge["speed"]);
    let edge_elapsed_time = f(&edge["end_node"]["elapsed_time"]);
    assert!((edge_speed - f(&speed[0])).abs() <= 0.15);
    // a single edge has no transition cost, so its elapsed time is the shape time
    assert!((edge_elapsed_time - f(&time[0])).abs() <= 0.1);
    assert!((edge_length - f(&length[0])).abs() <= 0.1);
}
