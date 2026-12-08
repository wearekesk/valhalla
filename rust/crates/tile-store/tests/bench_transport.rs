//! Tile fetch throughput and latency through `config::resolve` (the path `GraphReader` uses) with
//! 1/8/64 concurrent fetchers, against the local HTTP tile server (remote tar) and `MinIO`
//! (`VALHALLA_MINIO_ENDPOINT`, minioadmin credentials, bucket `tiles`). "rebuild" resolves a new
//! store for every round of 64 concurrent fetches, as a reader rebuild does.
//!
//! `cargo test --release -p valhalla-tile-store --test bench_transport -- --ignored --nocapture`
#![allow(clippy::cast_precision_loss)] // throughput figures

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tile_store::blocking::IoRuntime;
use tile_store::config::{MjolnirStorageConfig, resolve};
use tile_store::{GraphId, TileKey, TileSource};

const TILES: u32 = 128;
const TILE_BYTES: usize = 150_000;
const FETCHES: usize = 2048;

/// Tiles three columns apart, so none is another's neighbour.
fn ids() -> Vec<GraphId> {
    (0..TILES)
        .map(|k| GraphId::new(500_000 + 3 * k, 2, 0))
        .collect()
}

fn tileset(dir: &std::path::Path) -> std::path::PathBuf {
    let tiles: BTreeMap<GraphId, Vec<u8>> = ids()
        .into_iter()
        .map(|id| (id, common::make_tile(id, common::BUILD_ID, TILE_BYTES)))
        .collect();
    let tile_dir = dir.join("tiles");
    common::write_tiles(&tile_dir, &tiles);
    let tar = dir.join("tiles.tar");
    tile_store::tar::build_extract(&tile_dir, &tar, None).unwrap();
    tar
}

fn open(mjolnir: &Value) -> Arc<dyn TileSource> {
    let cfg = MjolnirStorageConfig::from_json(mjolnir).unwrap();
    resolve(&cfg, &IoRuntime::shared()).unwrap().source
}

fn pct(sorted: &[Duration], p: usize) -> Duration {
    let i = (sorted.len() - 1) * p / 100;
    sorted[i]
}

fn steady(name: &str, src: &Arc<dyn TileSource>) {
    let ids = ids();
    for conc in [1usize, 8, 64] {
        let per = FETCHES / conc;
        let t = Instant::now();
        let mut lat: Vec<Duration> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..conc)
                .map(|w| {
                    let ids = &ids;
                    s.spawn(move || {
                        (0..per)
                            .map(|i| {
                                let id = ids[(w * per + i) % ids.len()];
                                let t = Instant::now();
                                let b = src.get(TileKey::Graph(id)).unwrap().unwrap();
                                assert!(b.len() > TILE_BYTES);
                                t.elapsed()
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let wall = t.elapsed();
        lat.sort();
        let n = lat.len();
        println!(
            "{name} steady c={conc:>2}: {:>7.0} tiles/s {:>6.1} MB/s p50 {:>8.2?} p99 {:>8.2?}",
            n as f64 / wall.as_secs_f64(),
            (n * TILE_BYTES) as f64 / wall.as_secs_f64() / 1e6,
            pct(&lat, 50),
            pct(&lat, 99)
        );
    }
}

fn rebuild(name: &str, mjolnir: &Value) {
    let ids = ids();
    let rounds: usize = std::env::var("BENCH_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let mut walls = Vec::new();
    for r in 0..rounds {
        let src = open(mjolnir);
        let t = Instant::now();
        std::thread::scope(|s| {
            for w in 0..64 {
                let src = &src;
                let id = ids[(r * 64 + w) % ids.len()];
                s.spawn(move || src.get(TileKey::Graph(id)).unwrap().unwrap());
            }
        });
        walls.push(t.elapsed());
    }
    walls.sort();
    println!(
        "{name} rebuild (new store + 64 concurrent fetches): p50 {:?} p99 {:?}",
        pct(&walls, 50),
        pct(&walls, 99)
    );
}

#[test]
#[ignore = "benchmark"]
fn bench_http_remote_tar() {
    let tmp = tempfile::tempdir().unwrap();
    let tar = tileset(tmp.path());
    let base = common::serve(&tmp.path().join("tiles"), &tar, None);
    let mjolnir = json!({"tile_url": common::tar_url(&base)});
    let src = open(&mjolnir);
    steady("http", &src);
    rebuild("http", &mjolnir);
}

#[test]
#[ignore = "benchmark; needs VALHALLA_MINIO_ENDPOINT"]
fn bench_minio() {
    use object_store::{ObjectStoreExt, PutPayload};
    let endpoint = std::env::var("VALHALLA_MINIO_ENDPOINT").expect("VALHALLA_MINIO_ENDPOINT");
    let tmp = tempfile::tempdir().unwrap();
    let tar = tileset(tmp.path());
    let key = format!("bench/{}/tiles.tar", std::process::id());
    let store_cfg = tile_store::object::ObjectStoreConfig {
        store_type: Some(tile_store::object::StoreType::S3),
        bucket: "tiles".into(),
        endpoint: Some(endpoint.clone()),
        region: Some("us-east-1".into()),
        credentials: tile_store::object::Credentials::Explicit {
            access_key_id: "minioadmin".into(),
            secret_access_key: "minioadmin".into(),
            session_token: None,
        },
        allow_http: true,
        ..Default::default()
    };
    let store = tile_store::object::build_store(&store_cfg).unwrap();
    let data = std::fs::read(&tar).unwrap();
    let k = object_store::path::Path::from(key.as_str());
    IoRuntime::shared()
        .run(async move { store.put(&k, PutPayload::from(data)).await.map(|_| ()) })
        .unwrap();
    let mjolnir = json!({"tile_store": {
        "type": "s3", "bucket": "tiles", "key": key, "endpoint": endpoint, "region": "us-east-1",
        "allow_http": true, "memory_cache_max_bytes": 0, "prefetch_neighbors": 0,
        "credentials": {"access_key_id": "minioadmin", "secret_access_key": "minioadmin"}}});
    let src = open(&mjolnir);
    steady("minio", &src);
    rebuild("minio", &mjolnir);

    // the same rebuild, alternating a fresh store (own pool) with the shared one
    let rt = IoRuntime::shared();
    let ids = ids();
    let (mut fresh, mut shared) = (Vec::new(), Vec::new());
    for r in 0..40 {
        let store = if r % 2 == 0 {
            tile_store::object::build_store(&store_cfg).unwrap()
        } else {
            tile_store::object::shared_store(&store_cfg, &rt).unwrap()
        };
        let opts = tile_store::object::ObjectTarOptions {
            key: key.clone(),
            index_cache_dir: None,
            verify_build_id: true,
        };
        let src = rt
            .run(tile_store::object::ObjectTarSource::connect(store, opts))
            .unwrap();
        let src = tile_store::blocking::BlockingAdapter::new(Arc::new(src), rt.clone());
        let t = Instant::now();
        std::thread::scope(|s| {
            for w in 0..64 {
                let src = &src;
                let id = ids[(r * 64 + w) % ids.len()];
                s.spawn(move || src.get(TileKey::Graph(id)).unwrap().unwrap());
            }
        });
        if r % 2 == 0 { &mut fresh } else { &mut shared }.push(t.elapsed());
    }
    fresh.sort();
    shared.sort();
    println!(
        "minio rebuild A/B: fresh store p50 {:?} p90 {:?}, shared store p50 {:?} p90 {:?}",
        pct(&fresh, 50),
        pct(&fresh, 90),
        pct(&shared, 50),
        pct(&shared, 90)
    );
}
