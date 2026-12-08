//! Port of `test/urban.cc`. The C++ runs `ParseApi`, the loki, thor and odin workers and
//! `serializeDirections` by hand; the actor's route does the same.

mod common;

use common::{fixture_dir, make_config};
use serde_json::Value;
use valhalla::Actor;

fn test(request: &str) -> Value {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let conf = make_config(dir.to_str().unwrap(), &[]);
    let mut actor = Actor::new(&conf, None).unwrap();
    let json_str = actor.route(request, None, None).unwrap();
    serde_json::from_slice(&json_str).expect("osrm json")
}

fn intersections(json: &Value) -> impl Iterator<Item = &Value> {
    json["routes"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|route| route["legs"].as_array().unwrap())
        .flat_map(|leg| leg["steps"].as_array().unwrap())
        .flat_map(|step| step["intersections"].as_array().unwrap())
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn urban2_test_urban() {
    let json = test(
        r#"{"locations":[{"lat":52.10160225589803,"lon":5.116925239562988},{"lat":52.09403591712907,"lon":5.113234519958496}],"costing":"auto","units":"miles","format":"osrm","filters":{"action":"include","attributes":["edge.is_urban"]}}"#,
    );
    for intersection in intersections(&json) {
        if let Some(is_urban) = intersection.get("is_urban") {
            assert_eq!(is_urban.as_bool(), Some(true));
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn urban2_test_urban_excluded_by_default() {
    let json = test(
        r#"{"locations":[{"lat":52.10160225589803,"lon":5.116925239562988},{"lat":52.09403591712907,"lon":5.113234519958496}],"costing":"auto","units":"miles","format":"osrm"}"#,
    );
    for intersection in intersections(&json) {
        assert!(intersection.get("is_urban").is_none());
    }
}
