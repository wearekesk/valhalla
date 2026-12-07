//! Port of `test/thor_worker.cc`: the actor's json of `trace_attributes`, `trace_route` and `route`
//! on utrecht. It needs odin and tyr (the `full` feature) and the utrecht fixture; the parts
//! without serialization are in `thor/tests/thor_worker.rs`.
#![cfg(feature = "full")]

mod common;

use common::{fixture_dir, make_config};
use serde_json::Value;
use valhalla::Actor;

fn actor() -> Actor {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let conf = make_config(dir.to_str().unwrap(), &[]);
    Actor::new(&conf, None).unwrap()
}

fn json(bytes: Vec<u8>) -> Value {
    serde_json::from_slice(&bytes).unwrap()
}

const SHAPE: &str = r#"[{"lat":52.09110,"lon":5.09806},{"lat":52.09098,"lon":5.09679}]"#;

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn test_parse_filter_attributes_defaults() {
    let mut actor = actor();
    let result = json(
        actor
            .trace_attributes(
                &format!(r#"{{"costing":"auto","shape_match":"map_snap","shape":{SHAPE}}}"#),
                None,
                None,
            )
            .unwrap(),
    );
    assert!(result.get("shape_attributes").is_none());
    assert!(result.get("edges").is_some());
    assert!(result.get("shape").is_some());
    assert!(result.get("edge.show_incidents").is_none());
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn test_parse_filter_attributes_excludes() {
    let mut actor = actor();
    let result = json(
        actor
            .trace_attributes(
                &format!(
                    r#"{{"costing":"auto","shape_match":"map_snap","shape":{SHAPE},"filters":{{"attributes":["shape"], "action":"exclude"}}}}"#
                ),
                None,
                None,
            )
            .unwrap(),
    );
    assert!(result.get("shape").is_none());
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn test_parse_filter_attributes_includes() {
    let mut actor = actor();
    let filters = r#""filters":{"attributes":["shape"], "action":"include"}"#;
    let attributes = json(
        actor
            .trace_attributes(
                &format!(
                    r#"{{"costing":"auto","shape_match":"map_snap","shape":{SHAPE},{filters}}}"#
                ),
                None,
                None,
            )
            .unwrap(),
    );
    assert!(attributes.get("shape").is_some());
    for result in [
        actor
            .trace_route(
                &format!(
                    r#"{{"costing":"auto","shape_match":"map_snap","shape":{SHAPE},{filters}}}"#
                ),
                None,
                None,
            )
            .unwrap(),
        actor
            .route(
                &format!(r#"{{"costing":"auto","locations":{SHAPE},{filters}}}"#),
                None,
                None,
            )
            .unwrap(),
    ] {
        let result = json(result);
        assert!(result["trip"]["legs"][0].get("shape").is_some());
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn test_linear_references() {
    let mut actor = actor();
    let result = json(
        actor
            .route(
                &format!(r#"{{"costing":"auto","linear_references":true,"locations":{SHAPE}}}"#),
                None,
                None,
            )
            .unwrap(),
    );
    let references: Vec<&str> = result["trip"]["linear_references"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap())
        .collect();
    assert_eq!(
        references,
        [
            "CwOgEyUK5SKXAP/H//wiBw==",
            "CwOf+CUK4iKXAP/k//8iBw==",
            "CwOf6yUK4SKXAP/Y//0iBw==",
        ]
    );
}
