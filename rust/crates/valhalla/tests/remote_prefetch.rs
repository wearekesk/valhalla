//! Neighbour prefetch (`mjolnir.tile_store.prefetch_neighbors`) end to end: routes over a remote
//! tar are byte-identical with prefetch on and off, plus a cold-route benchmark against a local
//! tile server with injected latency.

mod common;
#[path = "../../tile-store/tests/common/mod.rs"]
#[allow(unused_imports)]
mod server;

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::HeaderMap;
use common::{fixture_dir, make_config_removing};
use valhalla::Actor;

fn conf(tile_url: &str, prefetch: u32) -> config::Config {
    let mut conf = make_config_removing("", &[], &["mjolnir.tile_dir", "mjolnir.tile_extract"]);
    conf.put("mjolnir.tile_url", tile_url).unwrap();
    conf.put("mjolnir.tile_store.prefetch_neighbors", &prefetch)
        .unwrap();
    conf.put("loki.use_connectivity", &false).unwrap();
    conf
}

fn route(tile_url: &str, prefetch: u32, request: &str) -> Vec<u8> {
    let mut actor = Actor::new(&conf(tile_url, prefetch), None).unwrap();
    let r = actor.route(request, None, None).unwrap();
    actor.cleanup();
    r
}

const UTRECHT_ROUTES: [&str; 3] = [
    r#"{"locations":[{"lat":52.09620,"lon":5.11909},{"lat":52.09585,"lon":5.11934}],"costing":"auto"}"#,
    r#"{"locations":[{"lat":52.0826,"lon":5.0991},{"lat":52.1104,"lon":5.1340}],"costing":"auto"}"#,
    r#"{"locations":[{"lat":52.0938,"lon":5.1100},{"lat":52.0981,"lon":5.1290},{"lat":52.0860,"lon":5.1210}],"costing":"pedestrian"}"#,
];

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn routes_are_identical_with_and_without_prefetch() {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let base = server::serve(&dir, &dir.join("tiles.tar"), None);
    let url = server::tar_url(&base);
    for req in UTRECHT_ROUTES {
        let off = route(&url, 0, req);
        let on = route(&url, 1, req);
        assert!(String::from_utf8_lossy(&off).contains("\"trip\""), "{req}");
        assert_eq!(off, on, "{req}");
    }
}

/// West- and eastmost nodes of a tileset.
fn extremes(tile_dir: &Path) -> (midgard::PointLL, midgard::PointLL) {
    let reader = graph_reader::GraphReader::from_json(
        &serde_json::json!({"tile_dir": tile_dir.to_str().unwrap()}),
    )
    .unwrap();
    let mut pts = Vec::new();
    for id in reader.get_tile_set() {
        let t = reader.get_graph_tile(id).unwrap();
        for n in t.nodes() {
            pts.push(n.latlng(t.base_ll()));
        }
    }
    pts.sort_by(|a, b| a.lng().total_cmp(&b.lng()));
    (pts[0], pts[pts.len() - 1])
}

/// Cold route latency and tile GETs with prefetch 0 vs 1 over a remote tar whose every request
/// takes `VALHALLA_BENCH_LATENCY_MS` (default 30) ms.
#[test]
#[ignore = "benchmark; needs the alternates_long fixture"]
fn bench_cold_route_prefetch() {
    let latency = Duration::from_millis(
        std::env::var("VALHALLA_BENCH_LATENCY_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(30),
    );
    let fixture =
        std::env::var("VALHALLA_BENCH_FIXTURE").unwrap_or_else(|_| "alternates_long".into());
    let src = fixture_dir(&fixture).expect("fixture");
    let tmp = tempfile::tempdir().unwrap();
    let tar = tmp.path().join("tiles.tar");
    tile_store::tar::build_extract(&src, &tar, None).unwrap();
    let opts = server::ServeOptions {
        hook: Some(Arc::new(move |_: &HeaderMap| server::Fault {
            delay: latency,
            status: None,
        })),
        ..server::ServeOptions::default()
    };
    let base = server::serve_with(&src, &tar, None, opts.clone());
    let url = server::tar_url(&base);
    let (a, b) = extremes(&src);
    let req = format!(
        r#"{{"locations":[{{"lat":{},"lon":{}}},{{"lat":{},"lon":{}}}],"costing":"auto"}}"#,
        a.lat(),
        a.lng(),
        b.lat(),
        b.lng()
    );
    // load the index and warm the connection pool once
    let reference = route(&url, 0, &req);
    let rounds = 9;
    for prefetch in [0, 1, 0, 1] {
        let mut walls = Vec::new();
        let mut gets = 0;
        for _ in 0..rounds {
            let mut actor = Actor::new(&conf(&url, prefetch), None).unwrap();
            opts.log.lock().unwrap().clear();
            let t = Instant::now();
            let r = actor.route(&req, None, None).unwrap();
            walls.push(t.elapsed());
            // let background prefetches land before counting
            std::thread::sleep(latency * 4);
            gets += opts.log.lock().unwrap().len();
            assert_eq!(r, reference);
        }
        walls.sort();
        println!(
            "{fixture} prefetch={prefetch} latency={latency:?}: median {:?} min {:?} max {:?}, {} GETs/route",
            walls[rounds / 2],
            walls[0],
            walls[rounds - 1],
            gets / rounds
        );
    }
}
