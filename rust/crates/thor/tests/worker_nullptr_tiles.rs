//! Port of test/worker_nullptr_tiles.cc: the workers must not crash when tiles randomly go
//! missing. The C++ `RandomGraphReader` overrides `GetGraphTile`; here a tile source drops
//! tiles at random and the reader cache is cleared after every attempt so each attempt sees a
//! different set of missing tiles. The whitelion tests need the fixture; the same checks run on
//! a synthetic graph.
#![allow(
    clippy::doc_markdown,
    clippy::unreadable_literal,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::map_unwrap_or,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::too_many_lines
)]

mod common;
mod route_support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use baldr::GraphId;
use graph_reader::GraphReader;
use graph_reader::memory::MemorySource;
use proto::Api;
use proto::costing::Type;
use route_support::{fixture_dir, make_config, route_request};
use tile_store::{SourceInfo, StoreError, TileBytes, TileKey, TileSource};

const ATTEMPTS_COUNT: usize = 1000;

/// Returns no tile with probability `proba`, the wrapped tile otherwise.
struct RandomSource {
    wrapped: MemorySource,
    /// splitmix64 state (the C++ uses a time seeded mt19937_64)
    rand: Mutex<u64>,
    proba: f64,
    dropped: AtomicU64,
}

impl TileSource for RandomSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        let rnd = {
            let mut state = self.rand.lock().unwrap();
            *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = *state;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^= z >> 31;
            (z >> 11) as f64 / (1u64 << 53) as f64
        };
        if rnd < self.proba {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return Ok(None);
        }
        self.wrapped.get(key)
    }

    // DoesTileExist is always true
    fn contains(&self, _key: TileKey) -> Option<bool> {
        Some(true)
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        self.wrapped.list(level)
    }

    fn tileset_id(&self) -> Option<u16> {
        None
    }

    fn describe(&self) -> SourceInfo {
        self.wrapped.describe()
    }
}

fn seed() -> u64 {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    println!("Random engine={s}");
    s
}

fn random_reader(tiles: &BTreeMap<GraphId, Vec<u8>>, config: &config::Config) -> Arc<GraphReader> {
    let source = RandomSource {
        wrapped: MemorySource::new(
            tiles
                .iter()
                .map(|(id, b)| (*id, bytes::Bytes::from(b.clone()))),
        ),
        rand: Mutex::new(seed()),
        proba: 0.5,
        dropped: AtomicU64::new(0),
    };
    Arc::new(
        GraphReader::with_source(&config.get_child("mjolnir").unwrap(), Arc::new(source)).unwrap(),
    )
}

/// Every tile file below a dir.
fn read_tiles(dir: &std::path::Path) -> BTreeMap<GraphId, Vec<u8>> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "gph") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    files
        .into_iter()
        .filter_map(|p| {
            let rel = p.strip_prefix(dir).ok()?.to_string_lossy().to_string();
            let id = GraphId::from_tile_path(&rel).ok()?;
            Some((id, std::fs::read(&p).ok()?))
        })
        .collect()
}

fn loki_worker(config: &config::Config, reader: &Arc<GraphReader>) -> loki::worker::LokiWorker {
    let deps = loki::worker::LokiDeps::from_config(
        config,
        reader,
        Some(Arc::new(thor::route_matcher::ThorRouteMatcher)),
    );
    loki::worker::LokiWorker::new(config, Arc::clone(reader), deps).unwrap()
}

fn loki_null_test(tiles: &BTreeMap<GraphId, Vec<u8>>, config: &config::Config, request: &Api) {
    let random_reader = random_reader(tiles, config);
    let mut loki = loki_worker(config, &random_reader);
    for _ in 0..ATTEMPTS_COUNT {
        let mut r = request.clone();
        // errors are fine, panics are not
        let _ = loki.route(&mut r);
        loki.cleanup();
        random_reader.clear();
    }
}

fn thor_null_test(
    original: &Arc<GraphReader>,
    tiles: &BTreeMap<GraphId, Vec<u8>>,
    config: &config::Config,
    request: &Api,
) {
    let random_reader = random_reader(tiles, config);
    let mut loki = loki_worker(config, original);
    let mut thor = thor::worker::ThorWorker::new(config, Some(Arc::clone(&random_reader))).unwrap();
    for _ in 0..ATTEMPTS_COUNT {
        let mut r = request.clone();
        loki.route(&mut r).unwrap();
        // errors are fine, panics are not
        let _ = thor.route(&mut r);
        loki.cleanup();
        thor.cleanup();
        random_reader.clear();
    }
}

fn whitelion() -> (config::Config, Api) {
    let dir = fixture_dir("whitelion_tiles");
    assert!(dir.exists(), "fixture {} is missing", dir.display());
    let request = route_request(
        &[
            (51.455768530466514, -2.5954368710517883),
            (51.456082740244824, -2.595050632953644),
        ],
        Type::Auto,
        None,
    );
    (make_config(&dir), request)
}

#[test]
#[ignore = "needs whitelion_tiles fixture (xtask fixtures)"]
fn worker_nullptr_tiles_loki_worker_null_test() {
    let (config, request) = whitelion();
    let tiles = read_tiles(&fixture_dir("whitelion_tiles"));
    loki_null_test(&tiles, &config, &request);
}

#[test]
#[ignore = "needs whitelion_tiles fixture (xtask fixtures)"]
fn worker_nullptr_tiles_thor_worker_null_test() {
    let (config, request) = whitelion();
    let tiles = read_tiles(&fixture_dir("whitelion_tiles"));
    let original = Arc::new(GraphReader::new(&config.get_child("mjolnir").unwrap()).unwrap());
    thor_null_test(&original, &tiles, &config, &request);
}

/// Two tiles (`common::two_tiles`) with admins; a route from a0-a1 to b0-b1 crosses both. The
/// synthetic tiles have no edge bins for loki, so the thor request is correlated by hand.
fn synthetic() -> (
    route_support::Built,
    BTreeMap<GraphId, Vec<u8>>,
    config::Config,
    Api,
    Api,
) {
    let t = common::two_tiles();
    let built = route_support::build(&t.spec);
    let mut tiles = t.spec.build();
    for buf in tiles.values_mut() {
        route_support::add_admins(buf, &[("Netherlands", "Utrecht", "NL", "UT")]);
    }
    let config = make_config(&built.tmp.path().join("tiles"));
    let a = t.spec.nodes[t.a0].ll;
    let b = t.spec.nodes[t.b1].ll;
    let loki_request = route_request(
        &[(a.lat(), a.lng() + 0.005), (b.lat(), b.lng() - 0.005)],
        Type::Auto,
        None,
    );
    let mut thor_request = loki_request.clone();
    thor_request.options.as_mut().unwrap().locations = vec![
        route_support::location(
            vec![common::spec_path_edge(&t.spec, t.a0a1, true, 0.5)],
            proto::location::Type::KBreak,
            0,
        ),
        route_support::location(
            vec![common::spec_path_edge(&t.spec, t.b0b1, true, 0.5)],
            proto::location::Type::KBreak,
            1,
        ),
    ];
    (built, tiles, config, loki_request, thor_request)
}

#[test]
fn worker_nullptr_tiles_synthetic_loki_worker_null_test() {
    let (_built, tiles, config, request, _) = synthetic();
    loki_null_test(&tiles, &config, &request);
}

#[test]
fn worker_nullptr_tiles_synthetic_thor_worker_null_test() {
    let (built, tiles, config, _, request) = synthetic();
    // the request routes with all tiles present
    let mut thor = thor::worker::ThorWorker::new(&config, Some(Arc::clone(&built.reader))).unwrap();
    let mut r = request.clone();
    thor.route(&mut r).unwrap();
    assert_eq!(r.trip.as_ref().unwrap().routes[0].legs.len(), 1);

    let random_reader = random_reader(&tiles, &config);
    let mut thor =
        thor::worker::ThorWorker::new(&config, Some(Arc::clone(&random_reader))).unwrap();
    for _ in 0..ATTEMPTS_COUNT {
        let mut r = request.clone();
        // errors are fine, panics are not
        let _ = thor.route(&mut r);
        thor.cleanup();
        random_reader.clear();
    }
}
