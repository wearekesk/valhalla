//! Port of `test/mapmatch.cc`: map matching (`/trace_route`, `/trace_attributes`) on utrecht.
#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::needless_pass_by_value,
    clippy::format_push_string,
    clippy::single_match_else
)]

mod common;

use std::collections::HashSet;

use common::{fixture_dir, make_config};
use errors::ValhallaError;
use midgard::PointLL;
use midgard::random::{Mt19937, UniformRealDistributionF32};
use midgard::util::{GpsSegment, simulate_gps};
use proto::Api;
use serde_json::Value;
use valhalla::Actor;
use worker::Error;
use worker::pbf::LatLngExt;

const K_INVALID_EDGE_INDEX: u64 = u64::MAX;

fn conf() -> config::Config {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    make_config(
        dir.to_str().unwrap(),
        &[
            ("meili.default.max_search_radius", "200"),
            ("meili.default.search_radius", "15.0"),
            ("meili.default.turn_penalty_factor", "200"),
        ],
    )
}

fn actor() -> Actor {
    Actor::new(&conf(), None).unwrap()
}

fn json(bytes: Vec<u8>) -> Value {
    serde_json::from_slice(&bytes).expect("json response")
}

fn valhalla_error(result: Result<Vec<u8>, Error>) -> Option<ValhallaError> {
    match result {
        Ok(_) => None,
        Err(Error::Valhalla(e)) => Some(e),
        Err(Error::Std(e)) => panic!("unexpected non valhalla exception: {e}"),
    }
}

/// `std::to_string(double)`
fn to_string(v: f64) -> String {
    format!("{v:.6}")
}

fn round_up(val: f32, multiple: i32) -> f32 {
    (((val + multiple as f32 - 1.0) / multiple as f32) as i32 * multiple) as f32
}

fn to_locations(shape: &[PointLL], accuracies: &[f32], frequency: i32) -> String {
    let mut start_time = 8 * 60 * 60;
    let mut locations = String::from("[");
    for (i, p) in shape.iter().enumerate() {
        // round accuracy up to nearest 5m
        let accuracy = round_up(accuracies[i] + 1.0, 5) as i32;
        let acc = format!(r#","accuracy":{accuracy}"#);
        locations += &format!(
            r#"{{"lat":{},"lon":{}{acc}"#,
            to_string(p.second),
            to_string(p.first)
        );
        start_time += frequency;
        if frequency > 0 {
            locations += &format!(r#","time":{start_time}"#);
        }
        locations += "},";
    }
    locations.pop();
    locations.push(']');
    locations
}

/// `json_escape`: the json string contents without the surrounding quotes.
fn json_escape(unescaped: &str) -> String {
    let quoted = serde_json::to_string(unescaped).unwrap();
    quoted[1..quoted.len() - 1].to_owned()
}

/// `api_tester`: the request protobuf after each worker ran.
struct ApiTester {
    actor: Actor,
}

impl ApiTester {
    fn new() -> Self {
        Self { actor: actor() }
    }
    fn match_(&mut self, request: &str) -> Api {
        let mut api = Api::default();
        self.actor
            .trace_route(request, None, Some(&mut api))
            .unwrap();
        api
    }
    fn route(&mut self, request: &str) -> Api {
        let mut api = Api::default();
        self.actor.route(request, None, Some(&mut api)).unwrap();
        api
    }
}

fn leg_seconds(leg: &proto::TripLeg) -> f64 {
    leg.node
        .last()
        .unwrap()
        .cost
        .as_ref()
        .and_then(|c| c.elapsed_cost.as_ref())
        .map_or(0.0, |c| c.seconds)
}

fn compare_results(expected: &Api, result: &Api) {
    let e_trip = expected.trip.as_ref().unwrap();
    let r_trip = result.trip.as_ref().unwrap();
    assert_eq!(
        r_trip.routes.len(),
        e_trip.routes.len(),
        "Expected {} routes but got {}",
        e_trip.routes.len(),
        e_trip.routes.len()
    );
    for (r, route) in e_trip.routes.iter().enumerate() {
        let route_answer = &r_trip.routes[r];
        assert_eq!(
            route.legs.len(),
            route_answer.legs.len(),
            "Expected {} legs but got {}",
            route.legs.len(),
            route_answer.legs.len()
        );
        for (l, leg) in route.legs.iter().enumerate() {
            let expected_seconds = leg_seconds(leg);
            let answer_seconds = leg_seconds(&route_answer.legs[l]);
            assert!(
                (expected_seconds - answer_seconds).abs() <= 1.0,
                "Expected leg with elapsed time {expected_seconds} but got {answer_seconds}"
            );
            let length = |api: &Api| {
                api.directions.as_ref().unwrap().routes[r].legs[l]
                    .summary
                    .as_ref()
                    .unwrap()
                    .length
            };
            let expected_distance = f64::from(length(expected));
            let answer_distance = f64::from(length(result));
            assert!(
                (expected_distance - answer_distance).abs() <= 0.1,
                "Expected leg with length {expected_distance} but got {answer_distance}"
            );
        }
    }
}

fn edge_names(edges: &Value) -> Vec<String> {
    edges
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|e| e["names"].as_array().unwrap().iter())
        .map(|n| n.as_str().unwrap().to_owned())
        .collect()
}

const SEED: u32 = 527;
const BOUND: usize = 81;

struct TestCaseMaker {
    generator: Mt19937,
    distribution: UniformRealDistributionF32,
}

impl TestCaseMaker {
    fn make(&mut self, start: &mut PointLL, end: &mut PointLL) -> String {
        loop {
            // get two points in and around utrecht
            let point = |g: &mut Mt19937| {
                let lng = 5.0819f32 + 0.053f32 * self.distribution.sample(g);
                let lat = 52.0698f32 + 0.0334f32 * self.distribution.sample(g);
                PointLL::new(f64::from(lng), f64::from(lat))
            };
            *start = point(&mut self.generator);
            *end = point(&mut self.generator);
            let distance = start.distance(end) as f32;
            // try again if they are too close or too far apart
            if !(distance < 1000.0 || distance > 2000.0) {
                break;
            }
        }
        format!(
            r#"{{"costing":"auto","locations":[{{"lat":{},"lon":{}}},{{"lat":{},"lon":{}}}]}}"#,
            to_string(start.second),
            to_string(start.first),
            to_string(end.second),
            to_string(end.first)
        )
    }
}

fn print(points: &[PointLL]) -> String {
    points
        .iter()
        .map(|p| format!("[{},{}]", to_string(p.first), to_string(p.second)))
        .collect::<Vec<_>>()
        .join(",")
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_matcher() {
    // generate a bunch of tests
    let mut actor = actor();
    let mut maker = TestCaseMaker {
        generator: Mt19937::new(SEED),
        distribution: UniformRealDistributionF32::new(0.0, 1.0),
    };
    let mut tested = 0;
    while tested < BOUND {
        // get a route shape
        let mut start = PointLL::default();
        let mut end = PointLL::default();
        let test_case = maker.make(&mut start, &mut end);
        let Ok(route_json) = actor.route(&test_case, None, None) else {
            println!("route failed");
            continue;
        };
        let route = json(route_json);
        let encoded_shape = route["trip"]["legs"][0]["shape"]
            .as_str()
            .unwrap()
            .to_owned();
        let shape: Vec<PointLL> = midgard::encoded::decode_default(&encoded_shape).unwrap();
        // skip any routes that have loops in them as edge walk fails in that case...
        let mut names = HashSet::new();
        let mut looped = false;
        for maneuver in route["trip"]["legs"][0]["maneuvers"].as_array().unwrap() {
            let Some(street_names) = maneuver.get("street_names") else {
                continue;
            };
            for name in street_names.as_array().unwrap() {
                looped = looped || !names.insert(name.as_str().unwrap().to_owned());
            }
        }
        // get the edges along that route shape
        let walk_request = format!(
            r#"{{"date_time":{{"type":1,"value":"2019-10-31T18:30"}},"costing":"auto","shape_match":"edge_walk","encoded_polyline":"{}"}}"#,
            json_escape(&encoded_shape)
        );
        let mut api = Api::default();
        let walked = match actor.trace_attributes(&walk_request, None, Some(&mut api)) {
            Ok(walked_json) => {
                let leg = &api.trip.as_ref().unwrap().routes[0].legs[0];
                assert_ne!(
                    leg.location[0]
                        .correlation
                        .as_ref()
                        .map_or(0, |c| c.edges.len()),
                    0
                );
                assert_ne!(
                    leg.location
                        .last()
                        .unwrap()
                        .correlation
                        .as_ref()
                        .map_or(0, |c| c.edges.len()),
                    0
                );
                json(walked_json)
            }
            Err(_) => {
                println!("{test_case}");
                println!("{walk_request}");
                panic!("Edge walk failed with exact shape");
            }
        };

        // check the shape makes sense
        let walked_shape: Vec<PointLL> =
            midgard::encoded::decode_default(walked["shape"].as_str().unwrap()).unwrap();

        // build up some gps segments for simulation from the real shape
        let mut walked_edges = Vec::new();
        let mut segments = Vec::new();
        for edge in walked["edges"].as_array().unwrap() {
            walked_edges.push(edge["id"].as_u64().unwrap());
            let b = edge["begin_shape_index"].as_u64().unwrap() as usize;
            let e = edge["end_shape_index"].as_u64().unwrap() as usize + 1;
            let speed = edge["speed"].as_f64().unwrap() as f32;
            segments.push(GpsSegment {
                shape: walked_shape[b..e].to_vec(),
                speed: (f64::from(speed) * 1e3) as f32 / 3600.0,
            });
        }

        // simulate gps from the route shape
        let mut accuracies = Vec::new();
        let simulation = simulate_gps(&segments, &mut accuracies, 50.0, 75.0, 1, 0);
        let locations = to_locations(&simulation, &accuracies, 1);
        // get a trace-attributes from the simulated gps
        let matched = json(
            actor
                .trace_attributes(
                    &format!(
                        r#"{{"costing":"auto","shape_match":"map_snap","shape":{locations}}}"#
                    ),
                    None,
                    None,
                )
                .unwrap(),
        );
        let matched_edges: Vec<u64> = matched["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["id"].as_u64().unwrap())
            .collect();

        // because of noise we can have off by 1 happen at the beginning or end so we trim to make
        // sure
        let needle = &matched_edges[1..matched_edges.len() - 1];
        let found = needle.is_empty() || walked_edges.windows(needle.len()).any(|w| w == needle);
        if !found {
            if looped {
                continue;
            }
            let decoded_match: Vec<PointLL> =
                midgard::encoded::decode_default(matched["shape"].as_str().unwrap()).unwrap();
            let geojson = format!(
                r##"{{"type":"FeatureCollection","features":[{{"geometry":{{"type":"LineString","coordinates":[{}]}},"type":"Feature","properties":{{"stroke":"#00ff00","stroke-width":2}}}},{{"geometry":{{"type":"LineString","coordinates":[{}]}},"type":"Feature","properties":{{"stroke":"#0000ff","stroke-width":2}}}},{{"geometry":{{"type":"LineString","coordinates":[{}]}},"type":"Feature","properties":{{"stroke":"#ff0000","stroke-width":2}}}},{{"geometry":{{"type":"MultiPoint","coordinates":[{}]}},"type":"Feature","properties":{{}}}}]}}"##,
                print(&shape),
                print(&simulation),
                print(&decoded_match),
                print(&[start, end])
            );
            println!("{geojson}");
            panic!("The match did not match the walk");
        }

        for point in matched["matched_points"].as_array().unwrap() {
            let edge_index = point["edge_index"].as_u64().unwrap();
            let match_type = point["type"].as_str().unwrap();
            assert!(
                !(match_type == "matched" && edge_index == K_INVALID_EDGE_INDEX),
                "Bad edge index for matched point."
            );
            assert!(
                !(match_type == "unmatched" && edge_index != K_INVALID_EDGE_INDEX),
                "Bad edge index for ummatched point."
            );
        }
        tested += 1;
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_distance_only() {
    let mut actor = actor();
    let matched = json(
        actor
            .trace_attributes(
                r#"{"trace_options":{"max_route_distance_factor":10,"max_route_time_factor":1,"turn_penalty_factor":0},
          "costing":"auto","shape_match":"map_snap","shape":[
          {"lat":52.09110,"lon":5.09806,"accuracy":10},
          {"lat":52.09050,"lon":5.09769,"accuracy":100},
          {"lat":52.09098,"lon":5.09679,"accuracy":10}]}"#,
                None,
                None,
            )
            .unwrap(),
    );
    let names: HashSet<String> = edge_names(&matched["edges"]).into_iter().collect();
    assert!(
        names.contains("Jan Pieterszoon Coenstraat"),
        "Using distance only it should have taken a small detour"
    );
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_matched_points() {
    let mut actor = actor();
    let matched = json(
        actor
            .trace_attributes(
                r#"{"trace_options":{"max_route_distance_factor":10,"max_route_time_factor":1,"turn_penalty_factor":0},
          "costing":"auto","shape_match":"map_snap","shape":[
          {"lat":52.09110,"lon":5.09806,"accuracy":10},
          {"lat":52.09050,"lon":5.09769,"accuracy":100},
          {"lat":52.09098,"lon":5.09679,"accuracy":10}]}"#,
                None,
                None,
            )
            .unwrap(),
    );
    let edges_number = matched["edges"].as_array().unwrap().len() as u64;
    let mut edge_indexes = Vec::new();
    for point in matched["matched_points"].as_array().unwrap() {
        let match_type = point["type"].as_str().unwrap();
        let edge_index = point["edge_index"].as_u64().unwrap();
        edge_indexes.push(edge_index);
        assert!(
            !(match_type == "matched" && edge_index == K_INVALID_EDGE_INDEX),
            "Bad edge index for matched point."
        );
        assert!(
            !(match_type == "unmatched" && edge_index != K_INVALID_EDGE_INDEX),
            "Bad edge index for ummatched point."
        );
    }
    assert_eq!(edge_indexes[0], 0);
    assert_eq!(*edge_indexes.last().unwrap(), edges_number - 1);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_trace_route_breaks() {
    let test_cases = [
        r#"{"costing":"auto","shape_match":"map_snap","shape":[
          {"lat":52.09110,"lon":5.09806,"type":"break"},
          {"lat":52.09050,"lon":5.09769,"type":"break"},
          {"lat":52.09098,"lon":5.09679,"type":"break"}]}"#,
        r#"{"costing":"auto","shape_match":"map_snap","shape":[
          {"lat":52.09110,"lon":5.09806,"type":"break"},
          {"lat":52.09050,"lon":5.09769,"type":"via"},
          {"lat":52.09098,"lon":5.09679,"type":"break"}]}"#,
        r#"{"costing":"auto","shape_match":"map_snap","shape":[
          {"lat":52.09110,"lon":5.09806},
          {"lat":52.09050,"lon":5.09769},
          {"lat":52.09098,"lon":5.09679}]}"#,
        r#"{"costing":"auto","shape_match":"map_snap","shape":[
          {"lat":52.091100,"lon":5.098060,"type":"break","radius":5},
          {"lat":52.091100,"lon":5.097290,"type":"break","radius":5},
          {"lat":52.090993,"lon":5.096991,"type":"break","radius":5},
          {"lat":52.090970,"lon":5.096771,"type":"break","radius":5}]}"#,
        r#"{"costing":"auto","shape_match":"map_snap","encoded_polyline":"quijbBqpnwHfJxc@bBdJrDfSdAzFX|AHd@bG~[|AnIdArGbAo@z@m@`EuClO}MjE}E~NkPaAuC"}"#,
    ];
    let test_answers = [2, 1, 1, 1, 1];

    let mut actor = actor();
    for (test_case, answer) in test_cases.iter().zip(test_answers) {
        let matched = json(actor.trace_route(test_case, None, None).unwrap());
        assert_eq!(matched["trip"]["legs"].as_array().unwrap().len(), answer);
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_edges_discontinuity_with_multi_routes() {
    // here everything is a leg and the discontinuities are the routes
    // we have to use osrm format because valhalla format doesnt support multi route
    let test_cases = [
        r#"{"date_time":{"type":1,"value":"2019-11-10T09:00"},
                 "costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                 {"lat":52.0609632,"lon":5.0917676,"type":"break"},
                 {"lat":52.0607180,"lon":5.0950566,"type":"break"},
                 {"lat":52.0797372,"lon":5.1293068,"type":"break"},
                 {"lat":52.0792731,"lon":5.1343818,"type":"break"},
                 {"lat":52.0763011,"lon":5.1574637,"type":"break"},
                 {"lat":52.0782167,"lon":5.1592370,"type":"break"}]}"#,
        r#"{"date_time":{"type":0},
                  "costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                  {"lat":52.0609632,"lon":5.0917676,"type":"break"},
                  {"lat":52.0607180,"lon":5.0950566,"type":"via"},
                  {"lat":52.0797372,"lon":5.1293068,"type":"via"},
                  {"lat":52.0792731,"lon":5.1343818,"type":"via"},
                  {"lat":52.0763011,"lon":5.1574637,"type":"via"},
                  {"lat":52.0782167,"lon":5.1592370,"type":"break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                  {"lat":52.0609632,"lon":5.0917676,"type":"break","time":7},
                  {"lat":52.0607185,"lon":5.0940566,"type":"break_through","time":11},
                  {"lat":52.0607180,"lon":5.0950566,"type":"break_through","time":15},
                  {"lat":52.0797372,"lon":5.1293068,"type":"break_through","time":19},
                  {"lat":52.0792731,"lon":5.1343818,"type":"break_through","time":23},
                  {"lat":52.0763011,"lon":5.1574637,"type":"break_through","time":27},
                  {"lat":52.0782167,"lon":5.1592370,"type":"break","time":13}]}"#,
        r#"{"date_time":{"type":2,"value":"2019-11-10T09:00"},
          "costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                  {"lat":52.0609632,"lon":5.0917676,"type":"break"},
                  {"lat":52.0607185,"lon":5.0940566,"type":"via"},
                  {"lat":52.0607180,"lon":5.0950566,"type":"via"},
                  {"lat":52.0797372,"lon":5.1293068,"type":"via"},
                  {"lat":52.0792731,"lon":5.1343818,"type":"via"},
                  {"lat":52.0763011,"lon":5.1574637,"type":"via"},
                  {"lat":52.0782167,"lon":5.1592370,"type":"break"}]}"#,
        r#"{"date_time":{"type":1,"value":"2019-11-10T09:00"},
          "costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                  {"lat": 52.068882, "lon": 5.120852, "type": "break"},
                  {"lat": 52.069671, "lon": 5.121185, "type": "break"},
                  {"lat": 52.070380, "lon": 5.121523, "type": "break"},
                  {"lat": 52.070947, "lon": 5.121828, "type": "break"},
                  {"lat": 52.071827, "lon": 5.122220, "type": "break"},
                  {"lat": 52.072526, "lon": 5.122553, "type": "break"},
                  {"lat": 52.073489, "lon": 5.122880, "type": "break"},
                  {"lat": 52.074554, "lon": 5.122955, "type": "break"},
                  {"lat": 52.075190, "lon": 5.123067, "type": "break"},
                  {"lat": 52.075718, "lon": 5.123121, "type": "break"}]}"#,
        r#"{"date_time":{"type":0},
        "costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                  {"lat": 52.068882, "lon": 5.120852, "type": "break"},
                  {"lat": 52.069671, "lon": 5.121185, "type": "through"},
                  {"lat": 52.070380, "lon": 5.121523, "type": "through"},
                  {"lat": 52.070947, "lon": 5.121828, "type": "through"},
                  {"lat": 52.071827, "lon": 5.122220, "type": "through"},
                  {"lat": 52.072526, "lon": 5.122553, "type": "through"},
                  {"lat": 52.073489, "lon": 5.122880, "type": "through"},
                  {"lat": 52.074554, "lon": 5.122955, "type": "through"},
                  {"lat": 52.075190, "lon": 5.123067, "type": "through"},
                  {"lat": 52.075718, "lon": 5.123121, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                  {"lat": 52.068882, "lon": 5.120852, "type": "break","time":7},
                  {"lat": 52.069671, "lon": 5.121185, "type": "break","time":9},
                  {"lat": 52.070380, "lon": 5.121523, "type": "break","time":11},
                  {"lat": 52.070947, "lon": 5.121828, "type": "break","time":13},
                  {"lat": 52.071827, "lon": 5.1227, "type": "break", "radius":1,"time":15},
                  {"lat": 52.072526, "lon": 5.122553, "type": "break","time":17},
                  {"lat": 52.073489, "lon": 5.122880, "type": "break","time":19},
                  {"lat": 52.074554, "lon": 5.122955, "type": "break","time":21},
                  {"lat": 52.075190, "lon": 5.123067, "type": "break","time":23},
                  {"lat": 52.075718, "lon": 5.123121, "type": "break","time":25}]}"#,
        r#"{"date_time":{"type":2,"value":"2019-11-10T09:00"},
        "costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
                  {"lat": 52.068882, "lon": 5.120852, "type": "break"},
                  {"lat": 52.069671, "lon": 5.121185, "type": "through"},
                  {"lat": 52.070380, "lon": 5.121523, "type": "through"},
                  {"lat": 52.070947, "lon": 5.121828, "type": "through"},
                  {"lat": 52.071827, "lon": 5.1227, "type": "through", "radius": 1},
                  {"lat": 52.072526, "lon": 5.122553, "type": "through"},
                  {"lat": 52.073489, "lon": 5.122880, "type": "through"},
                  {"lat": 52.074554, "lon": 5.122955, "type": "through"},
                  {"lat": 52.075190, "lon": 5.123067, "type": "through"},
                  {"lat": 52.075718, "lon": 5.123121, "type": "break"}]}"#,
    ];
    let test_answers: [(usize, usize, bool); 8] = [
        (3, 3, true),
        (3, 3, true),
        (2, 3, true),
        (3, 3, false),
        (1, 9, true),
        (1, 1, true),
        (2, 7, true),
        (2, 2, false),
    ];
    // for type 2, we currently do not support them, thus we are not expecting any time stamp
    for (test_case, answer) in test_cases.iter().zip(test_answers) {
        let mut tester = ApiTester::new();
        let response = tester.match_(test_case);
        let trip = response.trip.as_ref().unwrap();
        assert_eq!(trip.routes.len(), answer.0, "{test_case}");

        let mut leg_count = 0;
        for route in &trip.routes {
            leg_count += route.legs.len();
            for leg in &route.legs {
                if leg.location[0].date_time.is_empty() {
                    assert!(
                        !answer.2,
                        "Found a leg without a start time when it should have had one"
                    );
                } else {
                    assert!(
                        answer.2,
                        "Found a leg with a start time when it shouldnt have had one"
                    );
                }
            }
        }
        assert_eq!(leg_count, answer.1, "{test_case}");
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_disconnected_edges_expect_no_route() {
    let test_cases = [r#"{"costing":"auto","shape_match":"map_snap","shape":[
        {"lat":52.0630834,"lon":5.1037227,"type":"break"},
        {"lat":52.0633099,"lon":5.1047193,"type":"break"},
        {"lat":52.0640117,"lon":5.1040429,"type":"break"},
        {"lat":52.0644313,"lon":5.1041697,"type":"break"}]}"#];
    let mut illegal_path = 0;
    let mut actor = actor();
    for (i, test_case) in test_cases.iter().enumerate() {
        match actor.trace_route(test_case, None, None) {
            Ok(body) => {
                json(body);
            }
            Err(_) => {
                assert_eq!(illegal_path, i, "Expected no route but got one");
                illegal_path += 1;
            }
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_matching_indices_and_waypoint_indices() {
    let test_cases = [
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
        {"lat": 52.068882, "lon": 5.120852, "type": "break"},
        {"lat": 52.069671, "lon": 5.121185, "type": "via"},
        {"lat": 52.070380, "lon": 5.121523, "type": "via"},
        {"lat": 52.070947, "lon": 5.121828, "type": "via"},
        {"lat": 52.071827, "lon": 5.1227, "type": "via"},
        {"lat": 52.072526, "lon": 5.122553, "type": "via"},
        {"lat": 52.073489, "lon": 5.122880, "type": "via"},
        {"lat": 52.074554, "lon": 5.122955, "type": "via"},
        {"lat": 52.075190, "lon": 5.123067, "type": "via"},
        {"lat": 52.075718, "lon": 5.123121, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
        {"lat": 52.0609632, "lon": 5.0917676, "type": "break"},
        {"lat": 52.0607180, "lon": 5.0950566, "type": "break"},
        {"lat": 52.0797372, "lon": 5.1293068, "type": "break"},
        {"lat": 52.0792731, "lon": 5.1343818, "type": "break"},
        {"lat": 52.0763011, "lon": 5.1574637, "type": "break"},
        {"lat": 52.0782167, "lon": 5.1592370, "type": "via"},
        {"lat": 52.0801357, "lon": 5.1605372, "type": "break"}]}"#,
    ];
    let answers: [&[(&str, &str)]; 2] = [
        &[
            ("0", "0"),
            ("0", "null"),
            ("0", "null"),
            ("0", "1"),
            ("1", "0"),
            ("1", "null"),
            ("1", "null"),
            ("1", "null"),
            ("1", "1"),
        ],
        &[
            ("0", "0"),
            ("0", "1"),
            ("1", "0"),
            ("1", "1"),
            ("2", "0"),
            ("2", "null"),
            ("2", "1"),
        ],
    ];

    // ptree's get<std::string> of a json value
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut actor = actor();
    for (i, test_case) in test_cases.iter().enumerate() {
        let matched = json(actor.trace_route(test_case, None, None).unwrap());
        let mut j = 0;
        for tracepoint in matched["tracepoints"].as_array().unwrap() {
            // handle the tracepoint null case
            let (Some(m), Some(w)) = (
                tracepoint.get("matchings_index"),
                tracepoint.get("waypoint_index"),
            ) else {
                continue;
            };
            let result = (text(m), text(w));
            let expected = answers[i][j];
            assert_eq!(
                (result.0.as_str(), result.1.as_str()),
                expected,
                "expect matching_index and waypoint_index: ({},{}), but got: ({},{})",
                expected.0,
                expected.1,
                result.0,
                result.1
            );
            j += 1;
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_time_rejection() {
    let mut actor = actor();
    let matched = json(
        actor
            .trace_attributes(
                r#"{"trace_options":{"max_route_distance_factor":10,"max_route_time_factor":3,"turn_penalty_factor":0},
          "costing":"auto","shape_match":"map_snap","shape":[
          {"lat":52.09110,"lon":5.09806,"accuracy":10,"time":2},
          {"lat":52.09050,"lon":5.09769,"accuracy":100,"time":4},
          {"lat":52.09098,"lon":5.09679,"accuracy":10,"time":6}]}"#,
                None,
                None,
            )
            .unwrap(),
    );
    let names: HashSet<String> = edge_names(&matched["edges"]).into_iter().collect();
    assert!(
        !names.contains("Jan Pieterszoon Coenstraat"),
        "Using time it should not take a small detour"
    );
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test32bit() {
    let mut actor = actor();
    let test_case = r#"{"costing":"auto","locations":[{"lat":52.096672,"lon":5.110825},
          {"lat":52.081371,"lon":5.125671,"name":"foo","street":"bar","city":"baz",
          "state":"qux","postal_code":"corge","country":"quux","url":"zoinks",
          "date_time":"2001-06-07T15:17","heading_tolerance":90,"node_snap_tolerance":5,
          "way_id":1234,"minimum_reachability":50,"rank_candidates":false,
          "preferred_side":"neither","search_cutoff":100,"street_side_tolerance":5}],"date_time":{"type":0}}"#;
    actor.route(test_case, None, None).unwrap();
}

const ERROR_SHAPE_ACCURACY: &str = r#"[
         {"lat":52.088548,"lon":5.15357,"accuracy":30,"time":2},
         {"lat":52.088627,"lon":5.153269,"accuracy":30,"time":4},
         {"lat":52.08864,"lon":5.15298,"accuracy":30,"time":6},
         {"lat":52.08861,"lon":5.15272,"accuracy":30,"time":8},
         {"lat":52.08863,"lon":5.15253,"accuracy":30,"time":10},
         {"lat":52.08851,"lon":5.15249,"accuracy":30,"time":12}]"#;
const ERROR_SHAPE_RADIUS: &str = r#"[
         {"lat":52.088548,"lon":5.15357,"radius":5,"time":2},
         {"lat":52.088627,"lon":5.153269,"radius":5,"time":4},
         {"lat":52.08864,"lon":5.15298,"radius":5,"time":6},
         {"lat":52.08861,"lon":5.15272,"radius":5,"time":8},
         {"lat":52.08863,"lon":5.15253,"radius":5,"time":10},
         {"lat":52.08851,"lon":5.15249,"radius":5,"time":12}]"#;

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_trace_route_edge_walk_expected_error_code() {
    // tests expected error_code for trace_route edge_walk
    let mut actor = actor();
    let request =
        format!(r#"{{"costing":"auto","shape_match":"edge_walk","shape":{ERROR_SHAPE_ACCURACY}}}"#);
    let e = valhalla_error(actor.trace_route(&request, None, None))
        .expect("Expected trace_route edge_walk exception was not found");
    assert_eq!(e.code, 443);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_trace_route_map_snap_expected_error_code() {
    let mut actor = actor();
    let request =
        format!(r#"{{"costing":"auto","shape_match":"map_snap","shape":{ERROR_SHAPE_RADIUS}}}"#);
    let e = valhalla_error(actor.trace_route(&request, None, None))
        .expect("Expected trace_route map_snap exception was not found");
    assert_eq!(e.code, 442);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_trace_attributes_edge_walk_expected_error_code() {
    // tests expected error_code for trace_attributes edge_walk
    let mut actor = actor();
    let request =
        format!(r#"{{"costing":"auto","shape_match":"edge_walk","shape":{ERROR_SHAPE_ACCURACY}}}"#);
    let e = valhalla_error(actor.trace_attributes(&request, None, None))
        .expect("Expected trace_attributes edge_walk exception was not found");
    assert_eq!(e.code, 443);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_trace_attributes_map_snap_expected_error_code() {
    let mut actor = actor();
    let request =
        format!(r#"{{"costing":"auto","shape_match":"map_snap","shape":{ERROR_SHAPE_RADIUS}}}"#);
    let e = valhalla_error(actor.trace_attributes(&request, None, None))
        .expect("Expected trace_attributes map_snap exception was not found");
    assert_eq!(e.code, 444);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_topk_validate() {
    // tests a fork in the road
    let mut actor = actor();

    // tests a previous segfault due to using a claimed state
    json(
        actor
            .trace_attributes(
                &format!(
                    r#"{{"costing":"auto","best_paths":2,"shape_match":"map_snap","shape":{ERROR_SHAPE_ACCURACY}}}"#
                ),
                None,
                None,
            )
            .unwrap(),
    );

    // this tests a fix for an infinite loop because there is only 1 result and we ask for 4
    let matched = json(
        actor
            .trace_attributes(
                r#"{"costing":"auto","best_paths":4,"shape_match":"map_snap","shape":[
         {"lat":52.09579,"lon":5.13137,"accuracy":5,"time":2},
         {"lat":52.09652,"lon":5.13184,"accuracy":5,"time":4}]}"#,
                None,
                None,
            )
            .unwrap(),
    );

    let alternates = matched["alternate_paths"].as_array().unwrap().len();
    assert_eq!(alternates, 0, "There should be only one result");
}

fn f32_of(v: &Value) -> f32 {
    v.as_f64().unwrap() as f32
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_topk_fork_alternate() {
    // tests a fork in the road
    let mut actor = actor();
    let matched = json(
        actor
            .trace_attributes(
                r#"{"trace_options":{"search_radius":0},"costing":"auto","best_paths":2,"shape_match":"map_snap","shape":[
          {"lat":52.08511,"lon":5.15085,"accuracy":10,"time":2},
          {"lat":52.08533,"lon":5.15109,"accuracy":20,"time":4},
          {"lat":52.08539,"lon":5.15100,"accuracy":20,"time":6}]}"#,
                None,
                None,
            )
            .unwrap(),
    );

    let names = edge_names(&matched["edges"]);
    assert_eq!(
        names,
        ["Louis Saalbornlaan", "Cor Ruyslaan"],
        "The most obvious result is stay left but got: {}",
        names.join(", ")
    );
    assert_eq!(
        f32_of(&matched["confidence_score"]),
        1.0f32,
        "Confidence of the first result is always 1"
    );

    let alternate = &matched["alternate_paths"][0];
    let names = edge_names(&alternate["edges"]);
    assert_eq!(
        names,
        ["Louis Saalbornlaan", "Louis Saalbornlaan"],
        "The second most obvious result is stay right but got: {}",
        names.join(", ")
    );
    assert!(
        f32_of(&alternate["confidence_score"]) < 1.0f32,
        "Confidence of the second result is always less than 1"
    );
    assert!(
        f32_of(&matched["raw_score"]) < f32_of(&alternate["raw_score"]),
        "The raw score of the first result is always less than that of the second"
    );
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_topk_loop_alternate() {
    // tests a loop in the road
    let mut actor = actor();
    let matched = json(
        actor
            .trace_attributes(
                r#"{"costing":"auto","best_paths":2,"shape_match":"map_snap","shape":[
           {"lat":52.0886,"lon":5.1535,"accuracy":10},
           {"lat":52.088619,"lon":5.15315,"accuracy":20},
           {"lat":52.08855,"lon":5.152652,"accuracy":25},
           {"lat":52.0883,"lon":5.152183,"accuracy":20},
           {"lat":52.088062,"lon":5.151963,"accuracy":20}]}"#,
                None,
                None,
            )
            .unwrap(),
    );

    let names = edge_names(&matched["edges"]);
    assert_eq!(
        names,
        ["Louis Bouwmeesterlaan"; 6],
        "The most obvious result is stay left on the same road - but got: {}",
        names.join(", ")
    );
    assert_eq!(
        f32_of(&matched["confidence_score"]),
        1.0f32,
        "Confidence of the first result is always 1"
    );

    let alternate = &matched["alternate_paths"][0];
    let names = edge_names(&alternate["edges"]);
    assert_eq!(
        names,
        [
            "Louis Bouwmeesterlaan",
            "Louis Bouwmeesterlaan",
            "Eduard Verkadelaan",
            "Eduard Verkadelaan",
            "Eduard Verkadelaan",
            "Eduard Verkadelaan",
            "Louis Bouwmeesterlaan"
        ],
        "The second most obvious result is loop around to the right - but got: {}",
        names.join(", ")
    );
    assert!(
        f32_of(&alternate["confidence_score"]) < 1.0f32,
        "Confidence of the second result is always less than 1"
    );
    assert!(
        f32_of(&matched["raw_score"]) < f32_of(&alternate["raw_score"]),
        "The raw score of the first result is always less than that of the second"
    );
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_topk_frontage_alternate() {
    // tests a parallel frontage road
    let mut actor = actor();
    let matched = json(
        actor
            .trace_attributes(
                r#"{"costing":"auto","best_paths":2,"shape_match":"map_snap","shape":[
           {"lat":52.07956040090567,"lon":5.138160288333893,"accuracy":10,"time":2},
           {"lat":52.07957358807355,"lon":5.138508975505829,"accuracy":10,"time":4},
           {"lat":52.07959666560798,"lon":5.138905942440034,"accuracy":10,"time":6},
           {"lat":52.0796213915245,"lon":5.139262676239015,"accuracy":10,"time":8},
           {"lat":52.079637875461195,"lon":5.139581859111787,"accuracy":10,"time":10},
           {"lat":52.07964776582031,"lon":5.139828622341157,"accuracy":10,"time":12},
           {"lat":52.07985600778458,"lon":5.1404121782302865,"accuracy":10,"time":14}]}"#,
                None,
                None,
            )
            .unwrap(),
    );

    let names = edge_names(&matched["edges"]);
    assert_eq!(
        names,
        ["Rubenslaan", "Rubenslaan"],
        "The most obvious result is stay straight on the same road - but got: {}",
        names.join(", ")
    );
    assert_eq!(
        f32_of(&matched["confidence_score"]),
        1.0f32,
        "Confidence of the first result is always 1"
    );

    let alternate = &matched["alternate_paths"][0];
    let mut names = Vec::new();
    for edge in alternate["edges"].as_array().unwrap() {
        match edge.get("names") {
            Some(json_names) => {
                for name in json_names.as_array().unwrap() {
                    names.push(name.as_str().unwrap().to_owned());
                }
            }
            None => names.push("<empty>".to_owned()),
        }
    }
    assert_eq!(
        names,
        ["Rubenslaan", "Rubenslaan", "Rubenslaan"],
        "The second most obvious result is frontage road to the right - but got: {}",
        names.join(", ")
    );
    assert!(
        f32_of(&alternate["confidence_score"]) < 1.0f32,
        "Confidence of the second result is always less than 1"
    );
    assert!(
        f32_of(&matched["raw_score"]) < f32_of(&alternate["raw_score"]),
        "The raw score of the first result is always less than that of the second"
    );
}

fn first_and_last_correlated(api: &Api) {
    let leg = &api.trip.as_ref().unwrap().routes[0].legs[0];
    assert_ne!(
        leg.location[0]
            .correlation
            .as_ref()
            .map_or(0, |c| c.edges.len()),
        0
    );
    assert_ne!(
        leg.location
            .last()
            .unwrap()
            .correlation
            .as_ref()
            .map_or(0, |c| c.edges.len()),
        0
    );
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_now_matches() {
    let mut actor = actor();

    // once with map matching
    let test_case = r#"{"date_time":{"type":0},"shape_match":"map_snap","costing":"auto",
         "encoded_polyline":"oeyjbBqfjwHeO~M}x@`u@wDmh@oCcd@sAiVcAaKe@cBaNe[u^qg@qH`u@cL{Tmr@c{AtTu_@xVsd@"}"#;
    let route = json(actor.trace_route(test_case, None, None).unwrap());

    // again with walking
    let encoded_shape = route["trip"]["legs"][0]["shape"].as_str().unwrap();
    let test_case = format!(
        r#"{{"date_time":{{"type":0}},"shape_match":"edge_walk","costing":"auto","encoded_polyline":"{}"}}"#,
        json_escape(encoded_shape)
    );
    let mut api = Api::default();
    actor.trace_route(&test_case, None, Some(&mut api)).unwrap();
    first_and_last_correlated(&api);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_leg_duration_trimming() {
    let test_cases: Vec<Vec<&str>> = vec![
        // 2 routes, one leg per route
        vec![
            r#"[{"lat": 52.0865058, "lon": 5.1201, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0865512, "lon": 5.1201, "type": "via", "node_snap_tolerance":0},
          {"lat": 52.0867449, "lon": 5.12, "type": "break", "node_snap_tolerance":0}]"#,
            r#"[{"lat": 52.12705182, "lon": 5.0892165, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.1267117, "lon": 5.0898420, "type": "via", "node_snap_tolerance":0},
          {"lat": 52.1261379, "lon": 5.0907894, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        // 2 routes, multiple legs per route
        vec![
            r#"[{"lat": 52.0865058, "lon": 5.1201, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0865512, "lon": 5.1201, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0867449, "lon": 5.12, "type": "break", "node_snap_tolerance":0}]"#,
            r#"[{"lat": 52.12705182, "lon": 5.0892165, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.1267117, "lon": 5.0898420, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.1261379, "lon": 5.0907894, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        // 2 routes close together in space
        vec![
            r#"[{"lat": 52.0940283, "lon": 5.1133286, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0938604, "lon": 5.1133609, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0935827, "lon": 5.1133893, "type": "break", "node_snap_tolerance":0}]"#,
            r#"[{"lat": 52.0939489, "lon": 5.1136976, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0939837, "lon": 5.1139511, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        // 1 route with 1 leg across 2 edges and then another leg on the same second edge
        vec![
            r#"[{"lat": 52.0957652, "lon": 5.1101366, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0959457, "lon": 5.1106847, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0962535, "lon": 5.1116988, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        // 1 route with 1 leg across 2 edges
        vec![
            r#"[{"lat": 52.0957652, "lon": 5.1101366, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0959457, "lon": 5.1106847, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        // 1 route with 1 leg on 1 edge
        vec![
            r#"[{"lat": 52.0959457, "lon": 5.1106847, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0962535, "lon": 5.1116988, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        // 1 routes, lots of legs on same edge
        vec![
            r#"[{"lat": 52.108781, "lon": 5.1057369, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.108982, "lon": 5.1054472, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.109180, "lon": 5.1051449, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.109407, "lon": 5.1047962, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.109589, "lon": 5.1044422, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.109806, "lon": 5.1041525, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.110030, "lon": 5.1038306, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.110244, "lon": 5.1034766, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.110521, "lon": 5.1031029, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.110735, "lon": 5.1027846, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        vec![
            r#"[{"lat": 52.0826293, "lon": 5.1267623, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0835867, "lon": 5.1276355, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0837127, "lon": 5.1277763, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0839615, "lon": 5.1280204, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0841756, "lon": 5.1282906, "type": "break", "node_snap_tolerance":0}]"#,
        ],
        vec![
            r#"[{"lat": 52.0609108, "lon": 5.0924059, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0605926, "lon": 5.0962937, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0604866, "lon": 5.0975675, "type": "break", "node_snap_tolerance":0},
          {"lat": 52.0601766, "lon": 5.1005663, "type": "break", "node_snap_tolerance":0}]"#,
        ],
    ];

    let mut tester = ApiTester::new();
    for test_case in &test_cases {
        // for routing we need to do each route separately, and we manually mash them into one
        // object
        let mut route_routes = Vec::new();
        for locations in test_case {
            let route_test_case = format!(r#"{{"costing":"auto","locations":{locations}}}"#);
            let single_route_api = tester.route(&route_test_case);
            route_routes.extend(single_route_api.trip.unwrap().routes);
        }

        // for map matching we do it all in one shot by mashing all the locations together
        let mut match_test_case =
            String::from(r#"{"costing":"auto", "shape_match":"map_snap","shape":"#);
        for locations in test_case {
            if match_test_case.ends_with(']') {
                match_test_case.pop();
                match_test_case.push(',');
            }
            let skip = usize::from(match_test_case.ends_with(','));
            match_test_case += &locations[skip..];
        }
        match_test_case.push('}');
        let match_api = tester.match_(&match_test_case);
        println!("\n{match_test_case}");
        let match_routes = &match_api.trip.as_ref().unwrap().routes;

        // they should not disagree (unless the map match is very vague)
        assert_eq!(
            route_routes.len(),
            match_routes.len(),
            "Number of routes differs"
        );

        for (i, route) in route_routes.iter().enumerate() {
            let rlegs = &route.legs;
            let mlegs = &match_routes[i].legs;
            assert_eq!(rlegs.len(), mlegs.len(), "Number of legs differs");
            println!("Route {i}");
            for j in 0..rlegs.len() {
                let rtime = leg_seconds(&rlegs[j]);
                let mtime = leg_seconds(&mlegs[j]);
                println!("r: {rtime:.2} {}", rlegs[j].shape);
                println!("m: {mtime:.2} {}", mlegs[j].shape);
                assert!((rtime - mtime).abs() <= 0.1, "Leg time differs");
            }
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_discontinuity_on_same_edge() {
    let test_cases = [
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.0948884, "lon": 5.1112737, "type": "break"},
          {"lat": 52.0949312, "lon": 5.1118285, "type": "break"},
          {"lat": 52.1054861, "lon": 5.1289207, "type": "break"},
          {"lat": 52.0948920, "lon": 5.1113874, "type": "break"},
          {"lat": 52.0949182, "lon": 5.1116986, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.0962541, "lon": 5.1129487, "type": "break"},
          {"lat": 52.0959946, "lon": 5.1120336, "type": "break"},
          {"lat": 52.1054861, "lon": 5.1289207, "type": "break"},
          {"lat": 52.0961760, "lon": 5.1126547, "type": "break"},
          {"lat": 52.0960736, "lon": 5.1123291, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.0963956, "lon": 5.1133696, "type": "break"},
          {"lat": 52.0959223, "lon": 5.1118128, "type": "break"},
          {"lat": 52.1108625, "lon": 5.1325334, "type": "break"},
          {"lat": 52.0962053, "lon": 5.1128136, "type": "break"},
          {"lat": 52.0960736, "lon": 5.1123291, "type": "break"},
          {"lat": 52.0963029, "lon": 5.1131075, "type": "break"},
          {"lat": 52.0959906, "lon": 5.1120590, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.0956110, "lon": 5.0978352, "type": "break"},
          {"lat": 52.0956407, "lon": 5.0974388, "type": "break"},
          {"lat": 52.0956612, "lon": 5.0971513, "type": "break"},
          {"lat": 52.0956258, "lon": 5.0973227, "type": "break"},
          {"lat": 52.0956068, "lon": 5.0976801, "type": "break"},
          {"lat": 52.0956105, "lon": 5.0975165, "type": "break"},
          {"lat": 52.0956333, "lon": 5.0972287, "type": "break"}]}"#,
    ];

    let test_ans_num_routes = [2, 2, 3, 2];
    let test_ans_num_legs: [&[usize]; 4] = [&[1, 1], &[1, 1], &[1, 1, 1], &[2, 2]];

    let mut tester = ApiTester::new();
    for (i, test_case) in test_cases.iter().enumerate() {
        let result = tester.match_(test_case);
        let routes = &result.trip.as_ref().unwrap().routes;
        assert_eq!(routes.len(), test_ans_num_routes[i]);
        for (j, route) in routes.iter().enumerate() {
            assert_eq!(
                route.legs.len(),
                test_ans_num_legs[i][j],
                "Expected {} legs but got {}",
                test_ans_num_legs[i][j],
                route.legs.len()
            );

            for leg in &route.legs {
                let ll = |k: usize| leg.location[k].ll.unwrap_or_default();
                let route_test_case = format!(
                    r#"{{"costing":"auto","locations":[{{"lat":{},"lon":{},"node_snap_tolerance":0}},{{"lat":{},"lon":{},"node_snap_tolerance":0}}]}}"#,
                    to_string(ll(0).lat()),
                    to_string(ll(0).lng()),
                    to_string(ll(1).lat()),
                    to_string(ll(1).lng())
                );

                let single_route_api = tester.route(&route_test_case);
                let route_duration =
                    leg_seconds(&single_route_api.trip.as_ref().unwrap().routes[0].legs[0]);
                let duration = leg_seconds(leg);
                assert!(
                    (duration - route_duration).abs() <= 0.1,
                    "Expected legs with duration {} but got {}",
                    to_string(route_duration),
                    to_string(duration)
                );
            }
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_discontinuity_duration_trimming() {
    let test_cases = [
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.1055358, "lon": 5.1208866, "type": "break"},
          {"lat": 52.1044362, "lon": 5.1259572, "type": "break"},
          {"lat": 52.1130862, "lon": 5.1445529, "type": "break"},
          {"lat": 52.1130460, "lon": 5.1444851, "type": "break"},
          {"lat": 52.1130186, "lon": 5.1444687, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.1047614, "lon": 5.1245468, "type": "break"},
          {"lat": 52.1022218, "lon": 5.1299002, "type": "break"},
          {"lat": 52.1131029, "lon": 5.1440879, "type": "break"},
          {"lat": 52.1131350, "lon": 5.1440195, "type": "break"},
          {"lat": 52.1131857, "lon": 5.1439104, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.1089306, "lon": 5.1226142, "type": "break"},
          {"lat": 52.1060622, "lon": 5.1256574, "type": "break"},
          {"lat": 52.0873837, "lon": 5.1442371, "type": "break"},
          {"lat": 52.0872970, "lon": 5.1439155, "type": "break"},
          {"lat": 52.0872151, "lon": 5.1436803, "type": "break"}]}"#,
    ];

    let test_ans_num_routes = [2, 2, 2];
    let test_ans_num_legs: [[usize; 2]; 3] = [[1, 2], [1, 2], [1, 2]];
    let test_ans_leg_duration: [[f32; 3]; 3] = [
        [26.459, 0.97, 0.454],
        [48.159, 0.64, 0.961],
        [93.388, 2.431, 1.899],
    ];

    let mut actor = actor();
    for (i, test_case) in test_cases.iter().enumerate() {
        let matched = json(actor.trace_route(test_case, None, None).unwrap());
        let routes = matched["matchings"].as_array().unwrap();
        assert_eq!(routes.len(), test_ans_num_routes[i]);
        let mut k = 0;
        for (j, route) in routes.iter().enumerate() {
            let legs = route["legs"].as_array().unwrap();
            assert_eq!(
                legs.len(),
                test_ans_num_legs[i][j],
                "Expected {} legs but got {}",
                test_ans_num_legs[i][j],
                legs.len()
            );
            for leg in legs {
                let duration = f32_of(&leg["duration"]);
                let expected = test_ans_leg_duration[i][k];
                k += 1;
                assert!(
                    f64::from((duration - expected).abs()) <= 0.1,
                    "Expected legs with duration {expected} but got {duration}"
                );
            }
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_transition_matching() {
    let test_cases = [
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.1003455, "lon": 5.1194303, "type": "break"},
          {"lat": 52.1003954, "lon": 5.1190220, "type": "break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.1011859, "lon": 5.1209135, "type": "break"},
          {"lat": 52.1009284, "lon": 5.1204603, "type": "break"}]}"#,
    ];

    let test_ans_num_routes = [1, 1];
    let durations: [f32; 2] = [3.4, 5.0];
    let mut actor = actor();
    for (i, test_case) in test_cases.iter().enumerate() {
        let matched = json(actor.trace_route(test_case, None, None).unwrap());
        let routes = matched["matchings"].as_array().unwrap();
        assert_eq!(routes.len(), test_ans_num_routes[i]);
        for route in routes {
            for leg in route["legs"].as_array().unwrap() {
                let duration = f32_of(&leg["duration"]);
                assert!(
                    f64::from((duration - durations[i]).abs()) <= 0.1,
                    "Expected legs with duration {} but got {duration}",
                    durations[i]
                );
            }
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_loop_matching() {
    // NOTE THAT: test case 0 and 3 has discontinuity on loops
    let test_cases = [
        r#"{"shape":[
          {"lat": 52.0992698, "lon": 5.1071285, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.0990768, "lon": 5.1069392, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.0995259, "lon": 5.1073563, "type": "break_through", "node_snap_tolerance": 0}],
          "costing":"auto", "shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1183497, "lon": 5.1171364, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1181338, "lon": 5.1188697, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1182095, "lon": 5.1170544, "type": "break_through", "node_snap_tolerance": 0}],
          "costing":"auto", "shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1181394, "lon": 5.1168568, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1181338, "lon": 5.1188697, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1183749, "lon": 5.1173171, "type": "break_through", "node_snap_tolerance": 0}],
          "costing":"auto", "shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1185567, "lon": 5.1226105, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1189432, "lon": 5.1244406, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1183977, "lon": 5.1223398, "type": "break_through", "node_snap_tolerance": 0}],
          "costing":"auto","shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1201857, "lon": 5.1153547, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1191862, "lon": 5.1165680, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1206734, "lon": 5.1161527, "type": "break_through", "node_snap_tolerance": 0}],
          "costing":"auto","shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1191920, "lon":5.1026068, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1189946, "lon": 5.1029042, "type": "break_through", "node_snap_tolerance": 0},
          {"lat": 52.1192212, "lon": 5.1024556, "type": "break_through", "node_snap_tolerance": 0}],
          "costing":"auto","shape_match":"map_snap"}"#,
    ];

    let mut tester = ApiTester::new();
    for test_case in test_cases {
        let route_case = format!(r#"{{"locations{}"#, &test_case[7..]);
        let routed = tester.route(&route_case);
        let matched = tester.match_(test_case);
        compare_results(&routed, &matched);
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_loop_matching_walk_or_snap() {
    // The walk_or_snap case sometimes incorrectly identifies trivial cases where it can optimize
    // away. This tests loops which are not trivial.
    let test_cases = [
        // Simple loop around a block; incorrectly identified as trivial in such a way that
        // it caused an exception in TripLegBuilder (no maneuvers)
        r#"{"shape_match":"walk_or_snap", "shape":[
          {"lat": 52.11870746741026, "lon": 5.117783546447755, "type": "break", "node_snap_tolerance": 0},
          {"lat": 52.11905661947785, "lon": 5.118234157562257, "type": "via", "node_snap_tolerance": 0},
          {"lat": 52.11934977334695, "lon": 5.117751359939576, "type": "via", "node_snap_tolerance": 0},
          {"lat": 52.118852398789194, "lon": 5.116935968399049, "type": "via", "node_snap_tolerance": 0},
          {"lat": 52.11852959643748, "lon": 5.117445588111878, "type": "via", "node_snap_tolerance": 0},
          {"lat": 52.11870746741026, "lon": 5.117783546447755, "type": "break", "node_snap_tolerance": 0}],
          "costing":"auto"}"#,
    ];

    let mut tester = ApiTester::new();
    for test_case in test_cases {
        // Verify that the map_snap output matches the walk_or_snap output.
        let map_snap_case = format!(r#"{{"shape_match":"map_snap{}"#, &test_case[28..]);
        let map_snapped = tester.match_(&map_snap_case);
        let matched = tester.match_(test_case);
        compare_results(&map_snapped, &matched);
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_intersection_matching() {
    let test_cases = [
        r#"{"shape":[
          {"lat": 52.098127, "lon": 5.129618, "type": "break", "node_snap_tolerance": 0},
          {"lat": 52.098128, "lon": 5.129725, "type": "break", "node_snap_tolerance": 0}],
          "costing":"auto","shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.098134, "lon": 5.130043, "type": "break", "node_snap_tolerance": 5},
          {"lat": 52.098125, "lon": 5.130946, "type": "break", "node_snap_tolerance": 5},
          {"lat": 52.098064, "lon": 5.131499, "type": "break", "node_snap_tolerance": 5},
          {"lat": 52.098087, "lon": 5.131504, "type": "break", "node_snap_tolerance": 5}],
          "costing":"auto","shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.095164, "lon": 5.128560, "type": "break", "node_snap_tolerance": 5},
          {"lat": 52.095295, "lon": 5.130906, "type": "break", "node_snap_tolerance": 5},
          {"lat": 52.094478, "lon": 5.130406, "type": "break", "node_snap_tolerance": 5}],
          "costing":"auto","shape_match":"map_snap"}"#,
    ];

    let mut tester = ApiTester::new();
    for test_case in test_cases {
        let matched = tester.match_(test_case);
        let route_case = format!(r#"{{"locations{}"#, &test_case[7..]);
        let routed = tester.route(&route_case);
        compare_results(&routed, &matched);
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_degenerate_match() {
    let test_cases = [
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.0981280, "lon": 5.1297250, "type": "break", "time":10},
          {"lat": 52.0981280, "lon": 5.1297250, "type": "break", "time":169}],
          "trace_options": {"interpolation_distance": 0}}"#,
    ];
    let mut actor = actor();
    for test_case in test_cases {
        let matched = json(actor.trace_route(test_case, None, None).unwrap());
        for route in matched["matchings"].as_array().unwrap() {
            for leg in route["legs"].as_array().unwrap() {
                let duration = leg["duration"].as_f64().unwrap();
                assert!(duration >= 0.0);
            }
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_interpolation() {
    let test_cases = [
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.082829, "lon": 5.087129, "type": "break"},
          {"lat": 52.082870, "lon": 5.086956, "type": "break"},
          {"lat": 52.082870, "lon": 5.086960, "type": "break"},
          {"lat": 52.082855, "lon": 5.087024, "type": "break"}]}"#,
        r#"{"trace_options": {"interpolation_distance": 20},
          "costing":"auto","format":"osrm","shape_match":"map_snap","shape":[
          {"lat": 52.0749799, "lon": 5.1141067, "type": "break"},
          {"lat": 52.0750399, "lon": 5.1141172, "type": "break"},
          {"lat": 52.0750431, "lon": 5.1141172, "type": "break"},
          {"lat": 52.0750392, "lon": 5.1141197, "type": "break"}]}"#,
    ];
    let mut actor = actor();
    for test_case in test_cases {
        let matched = json(actor.trace_route(test_case, None, None).unwrap());
        let routes = matched["matchings"].as_array().unwrap();
        assert_eq!(1, routes.len());
        for route in routes {
            assert_eq!(3, route["legs"].as_array().unwrap().len());
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_duplicated_end_points() {
    let test_cases = [
        r#"{"shape":[
          {"lat": 52.09617, "lon": 5.121475, "type": "break", "radius": 10},
          {"lat": 52.09617, "lon": 5.121475, "type": "break", "radius": 10},
          {"lat": 52.09617, "lon": 5.121475, "type": "break", "radius": 10}],
          "costing":"auto","format":"osrm","shape_match":"map_snap",
          "trace_options": {"interpolation_distance": 30}}"#,
        r#"{"shape":[
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1217638, "lon": 5.1011698, "type": "break"}],
          "costing":"auto","format":"osrm","shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1217638, "lon": 5.1011698, "type": "break"}],
          "costing":"auto","format":"osrm","shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"}],
          "costing":"auto","format":"osrm","shape_match":"map_snap"}"#,
        r#"{"shape":[
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1214847, "lon": 5.1011657, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"},
          {"lat": 52.1215641, "lon": 5.1010741, "type": "break"}],
          "costing":"auto","format":"osrm","shape_match":"map_snap",
          "trace_options": {"interpolation_distance": 0}}"#,
        r#"{"shape":[
          {"lat": 52.09531,"lon": 5.11413, "type": "break"},
          {"lat": 52.09531,"lon": 5.11413, "type": "break"},
          {"lat": 52.09531,"lon": 5.11413, "type": "break"}],
          "costing":"auto","format":"osrm","shape_match":"map_snap",
          "trace_options": {"interpolation_distance": 0}}"#,
        r#"{"shape":[
          {"lat": 52.09531,"lon": 5.11413, "type": "break"},
          {"lat": 52.09531,"lon": 5.11413, "type": "break"},
          {"lat": 52.09531,"lon": 5.11413, "type": "break"}],
          "costing":"auto","format":"osrm","shape_match":"map_snap"}"#,
    ];

    let mut actor = actor();
    for test_case in test_cases {
        let mut req_rep = Api::default();
        actor
            .trace_route(test_case, None, Some(&mut req_rep))
            .unwrap();
        // all of them should be a single route
        let routes = &req_rep.trip.as_ref().unwrap().routes;
        assert_eq!(1, routes.len(), "{test_case}");
        // there should be locations - 1 legs in each route
        assert_eq!(
            req_rep.options.as_ref().unwrap().shape.len() - 1,
            routes[0].legs.len(),
            "{test_case}"
        );
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_no_edge_candidates() {
    let test_cases: [(u32, &str); 3] = [
        // First two cases are too far from the road to have candidates, so throw 443 NoSegment.
        (
            443,
            r#"{"shape":[
             {"lat":"52.0954408","lon":"5.1135341","type":"break","radius":15},
             {"lat":"52.0954819","lon":"5.1135190","type":"break","radius":15}],
              "costing":"auto","shape_match":"map_snap","format":"osrm",
              "trace_options":{"interpolation_distance":0}}"#,
        ),
        (
            443,
            r#"{"shape":[
             {"lat":"52.0954408","lon":"5.1135341","type":"break","radius":15},
             {"lat":"52.0954819","lon":"5.1135190","type":"break","radius":15},
             {"lat":"52.0954010","lon":"5.1135599","type":"break","radius":15}],
             "costing":"auto","shape_match":"map_snap","format":"osrm",
             "trace_options":{"interpolation_distance":0}}"#,
        ),
        // Only a single point is too far, so we should throw 442 NoRoute.
        (
            442,
            r#"{"shape":[
             {"lat":"52.0954342","lon":"5.1140063","type":"break","radius":15},
             {"lat":"52.0954819","lon":"5.1135190","type":"break","radius":15}],
             "costing":"auto","shape_match":"map_snap","format":"osrm",
             "trace_options":{"interpolation_distance":0}}"#,
        ),
    ];
    let mut actor = actor();
    for (code, test_case) in test_cases {
        let mut req_rep = Api::default();
        if let Some(e) = valhalla_error(actor.trace_route(test_case, None, Some(&mut req_rep))) {
            assert_eq!(e.code, code);
        }
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_test_breakage_distance_error_handling() {
    // tests expected error_code for trace_route edge_walk
    let mut actor = actor();
    let e = valhalla_error(actor.trace_route(
        r#"{"costing":"auto","shape_match":"edge_walk","shape":[
         {"lat":52.0764279,"lon":5.0323097,"type":"break","radius":15},
         {"lat":52.1022785,"lon":5.1391531,"type":"break","radius":15}]}"#,
        None,
        None,
    ))
    .expect("Expected trace_route breakage distance exceed exception was not found");
    assert_eq!(e.code, 172);
}

const OPENLR_EXPECTED: [&str; 4] = [
    "CwOduyULYiKJAAAV//0iGQ==",
    "CwOdxCULYCKKAAAN//8iGg==",
    "CwOdySULXyKLAAAf//EiGw==",
    "CwOd1yULWCKLAQBV/84iGw==",
];

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

// Spot check OpenLR linear references when asked for
#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_openlr_parameter_true_osrm_api() {
    let request = r#"{"costing":"auto","linear_references": true,"format":"osrm","shape_match":"map_snap","shape":[{"lon":5.08531221,"lat":52.0938563,"type":"break"},{"lon":5.0865867,"lat":52.0930211,"type":"break"}]}"#;
    let mut actor = actor();
    let response = json(actor.trace_route(request, None, None).unwrap());
    let matches = response["matchings"].as_array().unwrap();
    assert_eq!(matches.len(), 1);
    for m in matches {
        let references = strings(&m["linear_references"]);
        assert_eq!(references.len(), 4);
        assert_eq!(OPENLR_EXPECTED.to_vec(), references);
    }
}

// Replica of above test, but uses the Valhalla's native API
#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_openlr_parameter_true_native_api() {
    let request = r#"{"costing":"auto","linear_references": true,"shape_match":"map_snap","shape":[{"lon":5.08531221,"lat":52.0938563,"type":"break"},{"lon":5.0865867,"lat":52.0930211,"type":"break"}]}"#;
    let mut actor = actor();
    let response = json(actor.trace_route(request, None, None).unwrap());
    let references = strings(&response["trip"]["linear_references"]);
    assert_eq!(references.len(), 4);
    assert_eq!(OPENLR_EXPECTED.to_vec(), references);
}

// Verify that OpenLR references are not present in API response when not asked for
#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_openlr_parameter_falsy_api() {
    let requests = [
        r#"{"costing":"auto","linear_references":false,"format":"osrm","shape_match":"map_snap","shape":[{"lon":5.08531221,"lat":52.0938563,"type":"break"},{"lon":5.0865867,"lat":52.0930211,"type":"break"}]}"#,
        r#"{"costing":"auto","format":"osrm","shape_match":"map_snap","shape":[{"lon":5.08531221,"lat":52.0938563,"type":"break"},{"lon":5.0865867,"lat":52.0930211,"type":"break"}]}"#,
    ];
    let mut actor = actor();
    for request in requests {
        let response = json(actor.trace_route(request, None, None).unwrap());
        let matches = response["matchings"].as_array().unwrap();
        assert_eq!(matches.len(), 1);
        for m in matches {
            assert!(m.get("linear_references").is_none());
        }
    }
}

// Replica of above test, but uses the Valhalla's native API
#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn mapmatch_openlr_parameter_falsy_native_api() {
    let requests = [
        r#"{"costing":"auto","linear_references":false,"shape_match":"map_snap","shape":[{"lon":5.08531221,"lat":52.0938563,"type":"break"},{"lon":5.0865867,"lat":52.0930211,"type":"break"}]}"#,
        r#"{"costing":"auto","shape_match":"map_snap","shape":[{"lon":5.08531221,"lat":52.0938563,"type":"break"},{"lon":5.0865867,"lat":52.0930211,"type":"break"}]}"#,
    ];
    let mut actor = actor();
    for request in requests {
        let response = json(actor.trace_route(request, None, None).unwrap());
        assert!(response["trip"].get("linear_references").is_none());
    }
}
