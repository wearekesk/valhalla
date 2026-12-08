//! Port of the http cases of `test/loki_service.cc`: the failure requests (valhalla and osrm
//! formats) and the actions whitelist, through the service's request handling on a tileless
//! config. The json bodies of tyr's `serialize_error` are compared field by field (the stand-in
//! backend writes the fields, not tyr's layout); the osrm bodies exactly. `test_hierarchy_warning`
//! is in `loki/tests/loki_service.rs`.

#![allow(
    clippy::too_many_lines,
    clippy::needless_raw_string_hashes,
    clippy::single_match_else
)]

#[path = "../../valhalla/tests/common/mod.rs"]
mod common;

use bytes::Bytes;
use common::{ProtoBackend, make_config_removing};
use proto::Api;
use proto::options::Action;
use serde_json::Value;
use service::{Actor, HttpResponse, Request, Stats, handle};
use worker::conversions::options_action_enum_name;

fn make_config(whitelist: &[&str]) -> config::Config {
    let run_dir = std::env::temp_dir().join("loki_service_tmp");
    std::fs::create_dir_all(&run_dir).unwrap();
    let mut config = make_config_removing(
        run_dir.to_str().unwrap(),
        &[
            ("service_limits.skadi.max_shape", "100"),
            ("service_limits.max_exclude_locations", "0"),
            ("httpd.service.listen", "tcp://127.0.0.1:8003"),
        ],
        &["loki.actions", "mjolnir.tile_extract", "mjolnir.tile_dir"],
    );
    let mut value = config.as_value().clone();
    value["loki"]["actions"] = Value::Array(
        whitelist
            .iter()
            .map(|a| Value::String((*a).to_string()))
            .collect(),
    );
    config = config::Config::from_value(value).unwrap();
    config
}

const ALL_ACTIONS: [&str; 13] = [
    "locate",
    "route",
    "height",
    "sources_to_targets",
    "optimized_route",
    "isochrone",
    "trace_route",
    "trace_attributes",
    "transit_available",
    "expansion",
    "centroid",
    "status",
    "tile",
];

/// `http_request_t(method, path_and_query, body)`
fn request(method: &str, target: &str, body: &str) -> Request {
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    Request::new(method, path, query, None, Bytes::from(body.to_string()))
}

fn locations(n: usize) -> String {
    vec![r#"{"lon":0,"lat":90}"#; n].join(",")
}

const POLYLINE: &str = r#"mx{ilAdxcupCdJm@v|@rG|n@dEz_AlUng@fMnDlAt}@zTdmAtZvx@`Rr_@~IlUnI`HtDjVnSdOhW|On^|JvXl^dmApGzUjGfYzAtOT~SUdYsFtmAmK~zBkAh`ArAdd@vDng@dEb\\nHvb@bQpp@~IjVbj@ngAjV`q@bL~g@nDjVpVbnBdAfCpeA`yL~CpRnCn]`C~g@l@zUGfx@m@x_AgCxiBe@xl@e@re@yBviCeAvkAe@vaBzArd@jFhb@|ZzgBjEjVzFtZxC`RlEdYz@~I~DxWtTxtA`Gn]fEjV~BzV^dDpBfY\\dZ?fNgDx~BrA~q@xB|^fIp{@lK~|@|T`oBbF|h@re@d_E|EtYvMrdAvCzUxMhaAnStwAnNls@xLjj@tlBr{HxQlt@lEr[jB`\\Gvl@oNjrCaCvm@|@vb@rAl_@~B|]pHvx@j`@lzC|Ez_@~Htn@|DrFzPlhAzFn^zApp@xGziA"#;

fn valhalla_requests() -> Vec<Request> {
    let many = locations(21);
    vec![
        request("GET", "/status", ""),
        request("GET", r#"/status?json={"verbose": true}"#, ""),
        request("OPTIONS", "/route", ""),
        request("HEAD", "/route", ""),
        request("PUT", "/route", ""),
        request("DELETE", "/route", ""),
        request("TRACE", "/route", ""),
        request("CONNECT", "/route", ""),
        request("GET", "", ""),
        request("POST", "", ""),
        request("GET", "/route?json={", ""),
        request("POST", "/route", "{"),
        request("GET", "/route", ""),
        request("POST", "/route", ""),
        request("GET", "/optimized_route", ""),
        request("POST", "/optimized_route", ""),
        request("GET", r#"/locate?json={"locations":[{"lon":0}]}"#, ""),
        request("POST", "/locate", r#"{"locations":[{"lon":0}]}"#),
        request(
            "GET",
            &format!(r#"/route?json={{"locations":[{}]}}"#, locations(1)),
            "",
        ),
        request(
            "POST",
            "/route",
            &format!(r#"{{"locations":[{}]}}"#, locations(1)),
        ),
        request(
            "GET",
            &format!(r#"/route?json={{"locations":[{}]}}"#, locations(2)),
            "",
        ),
        request(
            "POST",
            "/route",
            &format!(r#"{{"locations":[{}]}}"#, locations(2)),
        ),
        request(
            "GET",
            &format!(r#"/route?json={{"locations":[{}]}}"#, locations(3)),
            "",
        ),
        request(
            "POST",
            "/route",
            &format!(r#"{{"locations":[{}]}}"#, locations(3)),
        ),
        request(
            "GET",
            r#"/route?json={"locations":[{"lon":0,"lat":90},{"lon":0,"lat":-90}], "costing": "pedestrian"}"#,
            "",
        ),
        request(
            "POST",
            "/route",
            r#"{"locations":[{"lon":0,"lat":90},{"lon":0,"lat":-90}], "costing": "pedestrian"}"#,
        ),
        request(
            "GET",
            r#"/locate?json={"locations":[{"lon":0,"lat":90}], "costing": "yak"}"#,
            "",
        ),
        request(
            "POST",
            "/locate",
            r#"{"locations":[{"lon":0,"lat":90}], "costing": "yak"}"#,
        ),
        request(
            "GET",
            &format!(r#"/route?json={{"locations":[{many}], "costing": "auto"}}"#),
            "",
        ),
        request(
            "POST",
            "/route",
            &format!(r#"{{"locations":[{many}], "costing": "auto"}}"#),
        ),
        request(
            "GET",
            r#"/optimized_route?json={"locations":[{"lon":0,"lat":90}]}"#,
            "",
        ),
        request(
            "GET",
            r#"/sources_to_targets?json={"targets":[{"lon":0,"lat":90}]}"#,
            "",
        ),
        request(
            "GET",
            r#"/optimized_route?json={"locations":[{"lon":0,"lat":90}]}"#,
            "",
        ),
        request(
            "GET",
            r#"/optimized_route?json={"locations":[{"lon":"NONE","lat":90}, {"lon":"NONE","lat":90}]}"#,
            "",
        ),
        request(
            "GET",
            r#"/optimized_route?json={"locations":[{"lon":0,"lat":-270}, {"lon":0,"lat":90}]}"#,
            "",
        ),
        request(
            "GET",
            r#"/optimized_route?json={"locations":[{"lon":0,"lat":90}, {"lon":0,"lat":90}], "coosting": "NONE"}"#,
            "",
        ),
        request(
            "GET",
            r#"/sources_to_targets?json={"sources":[{"lon":0}]}"#,
            "",
        ),
        request(
            "GET",
            r#"/sources_to_targets?json={"sources":[{"lon":0,"lat":90}],"targets":[{"lon":0}]}"#,
            "",
        ),
        request(
            "GET",
            r#"/route?json={"locations":[{"lon":0,"lat":0},{"lon":0,"lat":0}],"costing":"pedestrian","exclude_locations":[{"lon":0,"lat":0}]}"#,
            "",
        ),
        request(
            "POST",
            "/trace_attributes",
            &format!(
                r#"{{"encoded_polyline":"{POLYLINE}","shape_match":"map_snap","best_paths":3,"costing":"auto","directions_options":{{"units":"miles"}}}}"#
            ),
        ),
        request("GET", r#"/tile?json={"tile": {"x": 5248, "y": 2345}}"#, ""),
        request(
            "GET",
            r#"/tile?json={"tile": {"x": 5248, "y": 2345, "z": 0}}"#,
            "",
        ),
    ]
}

const TRY_ANY: &str = "Try any of: '/locate' '/route' '/height' '/sources_to_targets' '/optimized_route' '/isochrone' '/trace_route' '/trace_attributes' '/transit_available' '/expansion' '/centroid' '/status' '/tile' ";

/// The expected `(status, error_code, error)`; `None` for the 200 status responses.
fn valhalla_responses() -> Vec<(u16, Option<(u32, &'static str)>)> {
    let e = |status, code, msg| (status, Some((code, msg)));
    let mut r = vec![(200, None), (200, None)];
    r.extend((0..6).map(|_| e(405, 101, "Try a POST or GET request instead")));
    r.extend((0..2).map(|_| e(404, 106, TRY_ANY)));
    r.extend((0..2).map(|_| e(400, 100, "Failed to parse json request")));
    r.extend((0..2).map(|_| {
        e(
            400,
            110,
            "Insufficiently specified required parameter 'locations'",
        )
    }));
    r.extend((0..2).map(|_| {
        e(
            400,
            112,
            "Insufficiently specified required parameter 'locations' or 'sources & targets'",
        )
    }));
    r.extend((0..2).map(|_| e(400, 130, "Failed to parse location")));
    r.extend((0..2).map(|_| e(400, 120, "Insufficient number of locations provided")));
    r.extend((0..4).map(|_| e(400, 124, "No edge/node costing provided")));
    r.extend((0..2).map(|_| {
        e(
            400,
            154,
            "Path distance exceeds the max distance limit: 250000 meters",
        )
    }));
    r.extend((0..2).map(|_| e(400, 125, "No costing method found: 'yak'")));
    r.extend((0..2).map(|_| e(400, 150, "Exceeded max locations: 20")));
    r.push(e(400, 120, "Insufficient number of locations provided"));
    r.push(e(
        400,
        112,
        "Insufficiently specified required parameter 'locations' or 'sources & targets'",
    ));
    r.push(e(400, 120, "Insufficient number of locations provided"));
    r.extend((0..2).map(|_| e(400, 130, "Failed to parse location")));
    r.push(e(400, 124, "No edge/node costing provided"));
    r.push(e(400, 131, "Failed to parse source"));
    r.push(e(400, 132, "Failed to parse target"));
    r.push(e(400, 157, "Exceeded max avoid locations: 0"));
    r.push(e(
        400,
        153,
        "Too many shape points: (102). The best paths shape limit is 100",
    ));
    r.extend((0..2).map(|_| e(400, 174, "Invalid tile coordinates")));
    r
}

fn actor(config: &config::Config) -> Actor {
    Actor::with_backend(config, None, Box::new(ProtoBackend), false).unwrap()
}

fn run(actor: &mut Actor, stats: &Stats, request: &Request) -> HttpResponse {
    handle(actor, stats, request, None, false)
}

#[test]
fn test_failure_requests() {
    let config = make_config(&ALL_ACTIONS);
    let mut actor = actor(&config);
    let stats = Stats::new(&config);
    let requests = valhalla_requests();
    let responses = valhalla_responses();
    assert_eq!(requests.len(), responses.len());
    for (i, (req, (status, expected))) in requests.iter().zip(responses).enumerate() {
        let response = run(&mut actor, &stats, req);
        assert_eq!(response.status, status, "request {i}: {req:?}");
        assert_eq!(response.header("Access-Control-Allow-Origin"), Some("*"));
        match expected {
            Some((code, message)) => {
                let body: Value = serde_json::from_slice(&response.body).unwrap();
                assert_eq!(body["error_code"], code, "request {i}: {body}");
                assert_eq!(body["error"], message, "request {i}");
                assert_eq!(body["status_code"], status);
            }
            None => {
                let api: Api = prost::Message::decode(response.body.as_slice()).unwrap();
                let s = api.status.unwrap();
                assert_eq!(s.version, baldr::graph_tile_header::VALHALLA_VERSION);
                assert_eq!(s.tileset_last_modified, 0);
                assert_eq!(s.available_actions.len(), 13);
                if i == 1 {
                    use proto::status::{HasBbox, HasHasTiles, HasHasTransitTiles};
                    assert_eq!(s.has_has_tiles, Some(HasHasTiles::HasTiles(false)));
                    assert_eq!(
                        s.has_has_transit_tiles,
                        Some(HasHasTransitTiles::HasTransitTiles(false))
                    );
                    match s.has_bbox {
                        Some(HasBbox::Bbox(b)) => {
                            let b: Value = serde_json::from_str(&b).unwrap();
                            assert_eq!(
                                b,
                                serde_json::json!({"features":[],"type":"FeatureCollection"})
                            );
                        }
                        None => panic!("no bbox"),
                    }
                }
            }
        }
    }
}

fn osrm(target_and_body: (&str, &str, &str)) -> Request {
    request(target_and_body.0, target_and_body.1, target_and_body.2)
}

#[test]
fn loki_service_test_osrm_failure_requests() {
    const OPTIONS: &str = r#"{"code":"InvalidOptions","message":"Options are invalid."}"#;
    const VALUE: &str = r#"{"code":"InvalidValue","message":"The successfully parsed query parameters are invalid."}"#;
    const DISTANCE: &str =
        r#"{"code":"DistanceExceeded","message":"Path distance exceeds the max distance limit."}"#;
    let f = r#""directions_options":{"format":"osrm"}"#;
    let many = locations(21);
    let cases: Vec<(Request, u16, &str)> = vec![
        (
            osrm(("GET", r#"/status?json={"format":"osrm"}"#, "")),
            200,
            "",
        ),
        (
            request("GET", &format!("/route?json={{{f}}}"), ""),
            400,
            OPTIONS,
        ),
        (request("POST", "/route", &format!("{{{f}}}")), 400, OPTIONS),
        (
            request("GET", &format!("/optimized_route?json={{{f}}}"), ""),
            400,
            OPTIONS,
        ),
        (
            request("POST", "/optimized_route", &format!("{{{f}}}")),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/locate?json={{"locations":[{{"lon":0}}],{f}}}"#),
                "",
            ),
            400,
            VALUE,
        ),
        (
            request(
                "POST",
                "/locate",
                &format!(r#"{{"locations":[{{"lon":0}}],{f}}}"#),
            ),
            400,
            VALUE,
        ),
        (
            request(
                "GET",
                &format!(r#"/route?json={{"locations":[{}],{f}}}"#, locations(1)),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "POST",
                "/route",
                &format!(r#"{{"locations":[{}],{f}}}"#, locations(1)),
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/route?json={{"locations":[{}],{f}}}"#, locations(2)),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "POST",
                "/route",
                &format!(r#"{{"locations":[{}],{f}}}"#, locations(2)),
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/route?json={{"locations":[{}],{f}}}"#, locations(3)),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "POST",
                "/route",
                &format!(r#"{{"locations":[{}],{f}}}"#, locations(3)),
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(
                    r#"/route?json={{"locations":[{{"lon":0,"lat":90}},{{"lon":0,"lat":-90}}], "costing": "pedestrian",{f}}}"#
                ),
                "",
            ),
            400,
            DISTANCE,
        ),
        (
            request(
                "POST",
                "/route",
                &format!(
                    r#"{{"locations":[{{"lon":0,"lat":90}},{{"lon":0,"lat":-90}}], "costing": "pedestrian",{f}}}"#
                ),
            ),
            400,
            DISTANCE,
        ),
        (
            request(
                "GET",
                &format!(
                    r#"/locate?json={{"locations":[{{"lon":0,"lat":90}}], "costing": "yak",{f}}}"#
                ),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "POST",
                "/locate",
                &format!(r#"{{"locations":[{{"lon":0,"lat":90}}], "costing": "yak",{f}}}"#),
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/route?json={{"locations":[{many}], "costing": "auto",{f}}}"#),
                "",
            ),
            400,
            VALUE,
        ),
        (
            request(
                "POST",
                "/route",
                &format!(r#"{{"locations":[{many}], "costing": "auto",{f}}}"#),
            ),
            400,
            VALUE,
        ),
        (
            request(
                "GET",
                &format!(r#"/optimized_route?json={{"sources":[{{"lon":0,"lat":90}}],{f}}}"#),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/optimized_route?json={{"targets":[{{"lon":0,"lat":90}}],{f}}}"#),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/optimized_route?json={{"locations":[{{"lon":0,"lat":90}}],{f}}}"#),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/sources_to_targets?json={{"targets":[{{"lon":0,"lat":90}}],{f}}}"#),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/sources_to_targets?json={{"locations":[{{"lon":0,"lat":90}}],{f}}}"#),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(
                    r#"/optimized_route?json={{"locations":[{{"lon":"NONE","lat":90}}, {{"lon":"NONE","lat":90}}],{f}}}"#
                ),
                "",
            ),
            400,
            VALUE,
        ),
        (
            request(
                "GET",
                &format!(
                    r#"/optimized_route?json={{"locations":[{{"lon":0,"lat":-270}}, {{"lon":0,"lat":90}}],{f}}}"#
                ),
                "",
            ),
            400,
            VALUE,
        ),
        (
            request(
                "GET",
                &format!(
                    r#"/optimized_route?json={{"locations":[{{"lon":0,"lat":90}}, {{"lon":0,"lat":90}}], "costing": "NONE",{f}}}"#
                ),
                "",
            ),
            400,
            OPTIONS,
        ),
        (
            request(
                "GET",
                &format!(r#"/sources_to_targets?json={{"sources":[{{"lon":0}}],{f}}}"#),
                "",
            ),
            400,
            VALUE,
        ),
        (
            request(
                "GET",
                &format!(
                    r#"/sources_to_targets?json={{"sources":[{{"lon":0,"lat":90}}],"targets":[{{"lon":0}}],{f}}}"#
                ),
                "",
            ),
            400,
            VALUE,
        ),
        (
            request(
                "GET",
                &format!(
                    r#"/route?json={{"locations":[{{"lon":0,"lat":0}},{{"lon":0,"lat":0}}],"costing":"pedestrian","exclude_locations":[{{"lon":0,"lat":0}}],{f}}}"#
                ),
                "",
            ),
            400,
            VALUE,
        ),
        (
            request(
                "POST",
                "/trace_attributes",
                &format!(
                    r#"{{"encoded_polyline":"{POLYLINE}","shape_match":"map_snap","best_paths":3,"costing":"auto","directions_options":{{"units":"miles","format":"osrm"}}}}"#
                ),
            ),
            400,
            VALUE,
        ),
    ];
    let config = make_config(&ALL_ACTIONS);
    let mut actor = actor(&config);
    let stats = Stats::new(&config);
    for (i, (req, status, body)) in cases.iter().enumerate() {
        let response = run(&mut actor, &stats, req);
        assert_eq!(response.status, *status, "request {i}: {req:?}");
        if *status != 200 {
            assert_eq!(
                String::from_utf8_lossy(&response.body),
                *body,
                "request {i}"
            );
        }
    }
}

#[test]
fn test_actions_whitelist() {
    // expansion and tile need a body or parsing fails
    let endpoint = |action: i32| {
        let mut e = format!("/{}", options_action_enum_name(action));
        if action == Action::Expansion as i32 {
            e.push_str(r#"?json={"action": "isochrone"}"#);
        } else if action == Action::Tile as i32 {
            e.push_str(r#"?json={"tile": {"z": 14,"x": 8425,"y": 5405}}"#);
        }
        e
    };
    for action in 0..=Action::Tile as i32 {
        let wrong_action = if action == Action::Tile as i32 {
            action - 1
        } else {
            action + 1
        };
        let config = make_config(&[options_action_enum_name(wrong_action)]);
        let mut actor = actor(&config);
        let stats = Stats::new(&config);

        // not in the whitelist
        let response = run(&mut actor, &stats, &request("GET", &endpoint(action), ""));
        assert!(
            String::from_utf8_lossy(&response.body).contains("Try any"),
            "{action}"
        );
        // in it, failing for other reasons
        let response = run(
            &mut actor,
            &stats,
            &request("GET", &endpoint(wrong_action), ""),
        );
        assert!(
            !String::from_utf8_lossy(&response.body).contains("Try any"),
            "{wrong_action}"
        );
    }
}
