//! Port of `test/graphreader.cc`.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines
)]

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::{GraphId, GraphTile, GraphTileHeader, TileHierarchy};
use graph_reader::{ConnectivityMap, GraphReader};
use midgard::PointLL;
use serde_json::json;
use tile_store::blocking::IoRuntime;
use tile_store::cache::{CacheConfig, CacheKind, LruControl, TileCache};
use tile_store::config::ResolvedStore;
use tile_store::http::{HttpConfig, HttpSource, HttpSourceOptions};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

fn header_only_tile() -> Vec<u8> {
    let mut h = GraphTileHeader::default();
    h.set_end_offset(272);
    bytemuck::bytes_of(&h).to_vec()
}

/// Returns the given HTTP codes in order, then repeats the last one.
struct Scripted {
    codes: Vec<u16>,
    requests: Arc<AtomicUsize>,
}

impl Respond for Scripted {
    fn respond(&self, _: &Request) -> ResponseTemplate {
        let n = self.requests.fetch_add(1, Ordering::SeqCst);
        let code = self.codes[n.min(self.codes.len() - 1)];
        if code == 200 {
            ResponseTemplate::new(200).set_body_bytes(header_only_tile())
        } else {
            ResponseTemplate::new(code)
        }
    }
}

/// A reader over `tile_url` served by a mock that answers with `codes`; one attempt per request,
/// like curl without `--retry`.
fn scripted_reader(
    codes: Vec<u16>,
) -> (
    tokio::runtime::Runtime,
    MockServer,
    GraphReader,
    Arc<AtomicUsize>,
) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let server = rt.block_on(MockServer::start());
    let requests = Arc::new(AtomicUsize::new(0));
    rt.block_on(
        Mock::given(wiremock::matchers::method("GET"))
            .respond_with(Scripted {
                codes,
                requests: requests.clone(),
            })
            .mount(&server),
    );
    let url = format!("{}/{{tilePath}}", server.uri());
    let http = rt
        .block_on(HttpSource::connect(HttpSourceOptions {
            tile_url: url.clone(),
            http: HttpConfig {
                max_attempts: 1,
                ..HttpConfig::default()
            },
            verify_build_id: true,
            ..HttpSourceOptions::default()
        }))
        .unwrap();
    let store = ResolvedStore::from_http(
        Arc::new(http),
        &IoRuntime::shared(),
        None,
        CacheConfig::default(),
    );
    let reader =
        GraphReader::with_store(&common::config(json!({ "tile_url": url })), store).unwrap();
    (rt, server, reader, requests)
}

#[test]
fn tile_url_failure_is_not_requested_again() {
    for code in [400u16, 401, 403, 404, 410] {
        let (_rt, _server, reader, requests) = scripted_reader(vec![code, 200]);
        let tile_id = GraphId::new(746, 2, 0);
        assert!(reader.get_graph_tile(tile_id).is_none(), "{code}");
        reader.clear_retryable_failures();
        assert!(reader.get_graph_tile(tile_id).is_none(), "{code}");
        assert_eq!(requests.load(Ordering::SeqCst), 1, "{code}");
    }
}

#[test]
fn tile_url_retryable_failure_is_requested_again_after_clear() {
    // 0 (no response) is retryable too; a mock server always responds
    for code in [408u16, 429, 500, 502, 503, 504] {
        let (_rt, _server, reader, requests) = scripted_reader(vec![code, 200]);
        let tile_id = GraphId::new(746, 2, 0);
        assert!(reader.get_graph_tile(tile_id).is_none(), "{code}");
        assert!(reader.get_graph_tile(tile_id).is_none(), "{code}");
        assert_eq!(requests.load(Ordering::SeqCst), 1, "{code}");

        reader.clear_retryable_failures();
        assert!(reader.get_graph_tile(tile_id).is_some(), "{code}");
        assert_eq!(requests.load(Ordering::SeqCst), 2, "{code}");
    }
}

/// The loki and thor workers call `ClearRetryableFailures` in their `cleanup`; the workers are
/// not ported yet, so the cleanups are the reader calls they make.
#[test]
fn tile_url_workers_clear_retryable_failures_after_each_request() {
    let (_rt, _server, reader, requests) = scripted_reader(vec![503, 503, 200]);
    let reader = Arc::new(reader);
    let tile_id = GraphId::new(746, 2, 0);
    assert!(reader.get_graph_tile(tile_id).is_none());
    reader.clear_retryable_failures(); // loki_worker.cleanup()
    assert!(reader.get_graph_tile(tile_id).is_none());
    reader.clear_retryable_failures(); // thor_worker.cleanup()
    assert!(reader.get_graph_tile(tile_id).is_some());
    assert_eq!(requests.load(Ordering::SeqCst), 3);
}

#[test]
fn simple_cache_query_by_point_out_of_range_ll() {
    let tmp = tempfile::tempdir().unwrap();
    let reader = GraphReader::new(&common::dir_config(&tmp.path().join("gphrdr_test"))).unwrap();
    // latitude out of range
    assert!(
        reader
            .get_graph_tile_at_local(&PointLL::new(60.0, 100.0))
            .is_none()
    );
    // longitude out of range
    assert!(
        reader
            .get_graph_tile_at_local(&PointLL::new(460.0, 60.0))
            .is_none()
    );
}

type TestTile = Arc<GraphTileHeader>;

fn simple(max: usize) -> TileCache<TestTile> {
    TileCache::new(CacheConfig {
        kind: CacheKind::Simple,
        max_cache_size: max,
        global_synchronized: false,
    })
}

fn lru(max: usize, control: LruControl) -> TileCache<TestTile> {
    TileCache::new(CacheConfig {
        kind: CacheKind::Lru(control),
        max_cache_size: max,
        global_synchronized: false,
    })
}

/// `TestGraphTile`: only the header matters to the caches, carrying `id` and an `end_offset`
/// of `size` (sizes below a whole header are not representable as a `GraphTile` view).
fn test_tile(id: GraphId, size: usize) -> TestTile {
    let mut h = GraphTileHeader::default();
    h.set_graphid(id);
    h.set_end_offset(size as u32);
    Arc::new(h)
}

fn check_graph_tile(tile: Option<TestTile>, expected_id: GraphId, expected_size: usize) {
    let tile = tile.expect("tile");
    assert_eq!(tile.graphid().value, expected_id.value);
    assert_eq!(tile.end_offset() as usize, expected_size);
}

fn put(cache: &TileCache<TestTile>, id: GraphId, size: usize) -> TestTile {
    cache.put(id, test_tile(id, size), size).unwrap()
}

fn same(a: Option<&TestTile>, b: &TestTile) -> bool {
    a.is_some_and(|a| Arc::ptr_eq(a, b))
}

#[test]
fn simple_cache_cache_limits_zero_size_overcommited() {
    assert!(!simple(0).over_committed());
}

#[test]
fn simple_cache_cache_limits_min_size_overcommited() {
    assert!(!simple(1).over_committed());
}

#[test]
fn simple_cache_cache_limits_overcommit_basic() {
    // C++ pokes cache_size_ directly; the same sizes are reached through Put here
    let cache = simple(10);
    put(&cache, GraphId::new(1, 2, 0), 20);
    assert!(cache.over_committed());

    let cache = simple(0);
    put(&cache, GraphId::new(1, 2, 0), 1);
    assert!(cache.over_committed());
}

#[test]
fn simple_cache_cache_limits_no_overcommit_after_clear() {
    let cache = simple(10);
    put(&cache, GraphId::new(1, 2, 0), 11);
    assert!(cache.over_committed());
    cache.clear();
    assert!(!cache.over_committed());
}

fn touch_tile(tile_id: u32, tile_dir: &std::path::Path, level: u8) {
    let suffix = GraphTile::file_suffix(
        GraphId::new(tile_id, u32::from(level), 0),
        SUFFIX_NON_COMPRESSED,
        None,
    )
    .unwrap();
    let full = tile_dir.join(suffix);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(full)
        .unwrap();
}

#[test]
fn connectivity_map_basic() {
    let tmp = tempfile::tempdir().unwrap();
    let tile_dir = tmp.path().join("gphrdr_test");
    let levels = [
        TileHierarchy::levels()[2].clone(),
        TileHierarchy::get_transit_level().clone(),
    ];
    for level in levels {
        let _ = std::fs::remove_dir_all(&tile_dir);
        let t = &level.tiles;
        let l = level.level;
        // XX means no tile there:
        //     XX d1 XX XX
        //     XX d0 XX XX
        //     a2 XX c0 XX
        //     a0 a1 XX b0
        let a0 = 0;
        touch_tile(a0 as u32, &tile_dir, l);
        let a1 = t.right_neighbor(a0);
        touch_tile(a1 as u32, &tile_dir, l);
        let a2 = t.top_neighbor(a0);
        touch_tile(a2 as u32, &tile_dir, l);
        let b0 = t.right_neighbor(t.right_neighbor(a1));
        touch_tile(b0 as u32, &tile_dir, l);
        let c0 = t.top_neighbor(t.right_neighbor(a1));
        touch_tile(c0 as u32, &tile_dir, l);
        let d0 = t.top_neighbor(t.right_neighbor(a2));
        touch_tile(d0 as u32, &tile_dir, l);
        let d1 = t.top_neighbor(d0);
        touch_tile(d1 as u32, &tile_dir, l);

        let conn = ConnectivityMap::from_config(&common::dir_config(&tile_dir)).unwrap();
        let c = |id: i32| conn.get_color(GraphId::new(id as u32, u32::from(l), 0));
        assert_eq!(c(a0), c(a1), "a's should be connected");
        assert_eq!(c(a0), c(a2), "a's should be connected");
        assert_eq!(c(a1), c(a2), "a's should be connected");
        assert_eq!(c(d0), c(d1), "d's should be connected");
        assert_ne!(c(c0), c(a1), "c is disjoint");
        assert_ne!(c(b0), c(a0), "b is disjoint");
        assert_ne!(c(a2), c(d0), "a is disjoint from d");

        // every region is drawn and the image covers the level
        let geojson = conn.to_geojson(u32::from(l)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&geojson).unwrap();
        assert_eq!(v["features"].as_array().unwrap().len(), 4);
        assert_eq!(v["features"][0]["geometry"]["type"], "Polygon");
        let image = conn.to_image(u32::from(l)).unwrap();
        assert_eq!(image.len(), (t.nrows() * t.ncolumns()) as usize);
        assert_eq!(image[a0 as usize], c(a0));
        assert!(conn.to_geojson(9).is_err());
        assert!(conn.has_data(u32::from(l)) && conn.level_color_exists(u32::from(l)));
        assert!(!conn.has_data(1));
        std::fs::remove_dir_all(&tile_dir).unwrap();
    }
}

fn three_tiles(cache: &TileCache<TestTile>) -> [(GraphId, TestTile); 3] {
    let id1 = GraphId::new(100, 2, 0);
    let tile1 = put(cache, id1, 123);
    assert!(same(cache.get(id1).as_ref(), &tile1));
    check_graph_tile(Some(tile1.clone()), id1, 123);
    assert!(!cache.over_committed());

    let id2 = GraphId::new(300, 1, 0);
    let tile2 = put(cache, id2, 200);
    assert!(same(cache.get(id2).as_ref(), &tile2));
    check_graph_tile(Some(tile2.clone()), id2, 200);
    assert!(!cache.over_committed());

    let id3 = GraphId::new(1000, 0, 0);
    let tile3 = put(cache, id3, 500);
    assert!(same(cache.get(id3).as_ref(), &tile3));
    check_graph_tile(Some(tile3.clone()), id3, 500);
    assert!(cache.over_committed());

    check_graph_tile(cache.get(GraphId::new(300, 1, 0)), id2, 200);
    check_graph_tile(cache.get(GraphId::new(100, 2, 0)), id1, 123);
    check_graph_tile(cache.get(GraphId::new(1000, 0, 0)), id3, 500);
    assert!(cache.contains(id1) && cache.contains(id2) && cache.contains(id3));
    [(id1, tile1), (id2, tile2), (id3, tile3)]
}

#[test]
fn simple_cache_clear() {
    let cache = simple(400);
    let tiles = three_tiles(&cache);
    cache.clear();
    assert!(!cache.over_committed());
    for (id, _) in tiles {
        assert!(!cache.contains(id));
        assert!(cache.get(id).is_none());
    }
}

#[test]
fn simple_cache_trim() {
    let cache = simple(400);
    let tiles = three_tiles(&cache);
    cache.trim();
    assert!(!cache.over_committed());
    for (id, _) in tiles {
        assert!(!cache.contains(id));
        assert!(cache.get(id).is_none());
    }
}

#[test]
fn cache_lru_hard_creation() {
    let _ = lru(0, LruControl::Hard);
    let _ = lru(1023, LruControl::Hard);
    let _ = lru(1_073_741_824, LruControl::Hard);
}

#[test]
fn cache_lru_hard_insert_single_item_bigger_than_cache_size() {
    let cache = lru(1023, LruControl::Hard);
    let id1 = GraphId::new(100, 2, 0);
    assert!(cache.put(id1, test_tile(id1, 2000), 2000).is_err());
    assert!(cache.get(id1).is_none());
    assert!(!cache.contains(id1));
}

#[test]
fn cache_lru_hard_insert_cache_full_oneshot() {
    let tile1_size = 1234;
    let cache = lru(tile1_size, LruControl::Hard);
    let tile1_id = GraphId::new(1000, 1, 0);
    let tile1 = put(&cache, tile1_id, tile1_size);
    assert!(same(cache.get(tile1_id).as_ref(), &tile1));
    assert!(!cache.over_committed());
    check_graph_tile(Some(tile1), tile1_id, tile1_size);
    assert!(cache.contains(tile1_id));
}

#[test]
fn cache_lru_hard_insert_cache_full() {
    let cache = lru(10000, LruControl::Hard);
    let tile1_id = GraphId::new(1000, 1, 0);
    let tile1 = put(&cache, tile1_id, 4000);
    assert!(same(cache.get(tile1_id).as_ref(), &tile1));
    check_graph_tile(Some(tile1), tile1_id, 4000);
    let tile2_id = GraphId::new(33, 2, 0);
    let tile2 = put(&cache, tile2_id, 6000);
    assert!(same(cache.get(tile2_id).as_ref(), &tile2));
    check_graph_tile(Some(tile2), tile2_id, 6000);
    assert!(!cache.over_committed());
    assert!(cache.contains(tile1_id));
    assert!(cache.contains(tile2_id));
}

#[test]
fn cache_lru_hard_insert_no_eviction() {
    let cache = lru(1023, LruControl::Hard);
    let id1 = GraphId::new(100, 2, 0);
    let tile1 = put(&cache, id1, 123);
    assert!(same(cache.get(id1).as_ref(), &tile1));
    check_graph_tile(Some(tile1), id1, 123);
    let id2 = GraphId::new(300, 1, 0);
    let tile2 = put(&cache, id2, 200);
    assert!(same(cache.get(id2).as_ref(), &tile2));
    let id3 = GraphId::new(1000, 0, 0);
    let tile3 = put(&cache, id3, 500);
    assert!(same(cache.get(id3).as_ref(), &tile3));

    check_graph_tile(cache.get(GraphId::new(300, 1, 0)), id2, 200);
    check_graph_tile(cache.get(GraphId::new(100, 2, 0)), id1, 123);
    check_graph_tile(cache.get(GraphId::new(1000, 0, 0)), id3, 500);

    // tiles never cached are not found
    assert!(cache.get(GraphId::new(1345, 1, 0)).is_none());
    assert!(cache.get(GraphId::new(100, 1, 0)).is_none());
    assert!(cache.get(GraphId::new(0, 0, 0)).is_none());
}

/// Puts tiles 1..3 of the overwrite tests: (1000,1) 200, (300,2) 250, (1,1) `tile3_size`.
fn lru_base(cache: &TileCache<TestTile>, tile3_size: usize) -> (GraphId, GraphId, GraphId) {
    let tile1_id = GraphId::new(1000, 1, 0);
    put(cache, tile1_id, 200);
    let tile2_id = GraphId::new(300, 2, 0);
    put(cache, tile2_id, 250);
    let tile3_id = GraphId::new(1, 1, 0);
    put(cache, tile3_id, tile3_size);
    (tile1_id, tile2_id, tile3_id)
}

#[test]
fn cache_lru_hard_insert_with_eviction_basic() {
    let cache = lru(500, LruControl::Hard);
    let (tile1_id, tile2_id, tile3_id) = lru_base(&cache, 45);
    assert!(cache.contains(tile3_id) && cache.contains(tile1_id) && cache.contains(tile2_id));

    // needs an eviction: the first inserted (tile1) goes
    let tile4_id = GraphId::new(400, 2, 0);
    put(&cache, tile4_id, 20);
    assert!(!cache.contains(tile1_id));
    assert!(cache.contains(tile2_id));
    assert!(cache.contains(tile3_id));
    assert!(cache.contains(tile4_id));

    // touching tile2 changes the eviction order
    check_graph_tile(cache.get(tile2_id), tile2_id, 250);

    let tile5_id = GraphId::new(999, 1, 0);
    put(&cache, tile5_id, 200);
    assert!(!cache.contains(tile1_id));
    assert!(cache.contains(tile2_id));
    assert!(!cache.contains(tile3_id));
    assert!(cache.contains(tile4_id));
    assert!(cache.contains(tile5_id));

    assert!(cache.get(tile1_id).is_none());
    assert!(cache.get(tile3_id).is_none());
    check_graph_tile(cache.get(tile2_id), tile2_id, 250);
    check_graph_tile(cache.get(tile4_id), tile4_id, 20);
    check_graph_tile(cache.get(tile5_id), tile5_id, 200);
}

#[test]
fn cache_lru_hard_overwrite_same_size() {
    let cache = lru(500, LruControl::Hard);
    let (tile1_id, tile2_id, tile3_id) = lru_base(&cache, 45);
    put(&cache, tile2_id, 250);
    check_graph_tile(cache.get(tile1_id), tile1_id, 200);
    check_graph_tile(cache.get(tile2_id), tile2_id, 250);
    check_graph_tile(cache.get(tile3_id), tile3_id, 45);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id) && cache.contains(tile3_id));
}

#[test]
fn cache_lru_hard_overwrite_smaller_size() {
    let cache = lru(500, LruControl::Hard);
    let (tile1_id, tile2_id, tile3_id) = lru_base(&cache, 45);
    put(&cache, tile3_id, 8);
    check_graph_tile(cache.get(tile1_id), tile1_id, 200);
    check_graph_tile(cache.get(tile2_id), tile2_id, 250);
    check_graph_tile(cache.get(tile3_id), tile3_id, 8);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id) && cache.contains(tile3_id));
}

#[test]
fn cache_lru_hard_overwrite_bigger_size_no_eviction() {
    let cache = lru(500, LruControl::Hard);
    let (tile1_id, tile2_id, tile3_id) = lru_base(&cache, 20);
    put(&cache, tile3_id, 45);
    check_graph_tile(cache.get(tile1_id), tile1_id, 200);
    check_graph_tile(cache.get(tile2_id), tile2_id, 250);
    check_graph_tile(cache.get(tile3_id), tile3_id, 45);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id) && cache.contains(tile3_id));
}

#[test]
fn cache_lru_hard_overwrite_bigger_size_eviction_one() {
    let cache = lru(500, LruControl::Hard);
    let (tile1_id, tile2_id, tile3_id) = lru_base(&cache, 45);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id) && cache.contains(tile3_id));
    // updating tile2 needs room: tile1 is evicted
    put(&cache, tile2_id, 260);
    assert!(!cache.contains(tile1_id));
    assert!(cache.contains(tile2_id));
    assert!(cache.contains(tile3_id));
    assert!(cache.get(tile1_id).is_none());
    check_graph_tile(cache.get(tile2_id), tile2_id, 260);
    check_graph_tile(cache.get(tile3_id), tile3_id, 45);
}

#[test]
fn cache_lru_hard_overwrite_bigger_size_eviction_multiple() {
    let cache = lru(500, LruControl::Hard);
    let (tile1_id, tile2_id, tile3_id) = lru_base(&cache, 45);
    // tile2 grows so it is the only one that fits
    put(&cache, tile2_id, 480);
    assert!(!cache.contains(tile1_id));
    assert!(!cache.contains(tile3_id));
    assert!(cache.contains(tile2_id));
    assert!(cache.get(tile1_id).is_none());
    assert!(cache.get(tile3_id).is_none());
    check_graph_tile(cache.get(tile2_id), tile2_id, 480);
}

#[test]
fn cache_lru_hard_insert_with_eviction_entire_cache() {
    let cache = lru(1000, LruControl::Hard);
    let tile1_id = GraphId::new(1000, 1, 0);
    put(&cache, tile1_id, 200);
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 300);
    let tile3_id = GraphId::new(1, 1, 0);
    put(&cache, tile3_id, 900);
    assert!(cache.contains(tile3_id));
    assert!(!cache.contains(tile1_id));
    assert!(!cache.contains(tile2_id));
    check_graph_tile(cache.get(tile3_id), tile3_id, 900);
    assert!(cache.get(tile1_id).is_none());
    assert!(cache.get(tile2_id).is_none());
}

#[test]
fn cache_lru_hard_mixed_insert_overwrite() {
    let cache = lru(4000, LruControl::Hard);
    let tile1_id = GraphId::new(1000, 1, 0);
    put(&cache, tile1_id, 1000);
    check_graph_tile(cache.get(tile1_id), tile1_id, 1000);
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 300);
    check_graph_tile(cache.get(tile1_id), tile1_id, 1000);
    let tile3_id = GraphId::new(1, 1, 0);
    put(&cache, tile3_id, 900);
    check_graph_tile(cache.get(tile1_id), tile1_id, 1000);
    check_graph_tile(cache.get(tile3_id), tile3_id, 900);
    put(&cache, tile3_id, 123);
    let tile5_id = GraphId::new(1234, 1, 0);
    put(&cache, tile5_id, 200);
    check_graph_tile(cache.get(tile1_id), tile1_id, 1000);
    check_graph_tile(cache.get(tile2_id), tile2_id, 300);
    check_graph_tile(cache.get(tile3_id), tile3_id, 123);
    check_graph_tile(cache.get(tile5_id), tile5_id, 200);
}

#[test]
fn cache_lru_hard_mixed_insert_overwrite_evict() {
    let cache = lru(500, LruControl::Hard);
    let tile1_id = GraphId::new(1000, 1, 0);
    put(&cache, tile1_id, 200);
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 250);
    // bump tile1
    check_graph_tile(cache.get(tile1_id), tile1_id, 200);
    let tile3_id = GraphId::new(1, 1, 0);
    put(&cache, tile3_id, 45);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id) && cache.contains(tile3_id));
    // updating tile3 evicts tile2
    put(&cache, tile3_id, 255);
    assert!(cache.contains(tile1_id));
    assert!(!cache.contains(tile2_id));
    assert!(cache.contains(tile3_id));
    assert!(cache.get(tile2_id).is_none());
    check_graph_tile(cache.get(tile1_id), tile1_id, 200);
    check_graph_tile(cache.get(tile3_id), tile3_id, 255);
}

#[test]
fn cache_lru_hard_clear_basic() {
    let cache = lru(2000, LruControl::Hard);
    let tile1_id = GraphId::new(10, 1, 0);
    put(&cache, tile1_id, 500);
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 123);
    check_graph_tile(cache.get(tile1_id), tile1_id, 500);
    check_graph_tile(cache.get(tile2_id), tile2_id, 123);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id));
    cache.clear();
    assert!(!cache.contains(tile1_id) && !cache.contains(tile2_id));
    assert!(cache.get(tile1_id).is_none());
    assert!(cache.get(tile2_id).is_none());
}

#[test]
fn cache_lru_hard_trim_basic() {
    // trim has no effect with the hard memory limit
    let cache = lru(2000, LruControl::Hard);
    let tile1_id = GraphId::new(10, 1, 0);
    put(&cache, tile1_id, 500);
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 123);
    check_graph_tile(cache.get(tile1_id), tile1_id, 500);
    check_graph_tile(cache.get(tile2_id), tile2_id, 123);
    cache.trim();
    check_graph_tile(cache.get(tile1_id), tile1_id, 500);
    check_graph_tile(cache.get(tile2_id), tile2_id, 123);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id));
}

/// (10,1) 1500, (300,2) 2000, (500,1) 100 into a soft cache of 2000.
fn soft_overcommitted(cache: &TileCache<TestTile>) -> [GraphId; 3] {
    let tile1_id = GraphId::new(10, 1, 0);
    put(cache, tile1_id, 1500);
    assert!(!cache.over_committed());
    let tile2_id = GraphId::new(300, 2, 0);
    put(cache, tile2_id, 2000);
    assert!(cache.over_committed());
    let tile3_id = GraphId::new(500, 1, 0);
    put(cache, tile3_id, 100);
    assert!(cache.over_committed());
    // no evictions with the soft limit
    check_graph_tile(cache.get(tile1_id), tile1_id, 1500);
    check_graph_tile(cache.get(tile2_id), tile2_id, 2000);
    check_graph_tile(cache.get(tile3_id), tile3_id, 100);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id) && cache.contains(tile3_id));
    [tile1_id, tile2_id, tile3_id]
}

#[test]
fn cache_lru_soft_insert_become_overcommitted_trim() {
    let cache = lru(2000, LruControl::Soft);
    let [tile1_id, tile2_id, tile3_id] = soft_overcommitted(&cache);
    cache.trim();
    assert!(cache.get(tile1_id).is_none());
    assert!(cache.get(tile2_id).is_none());
    check_graph_tile(cache.get(tile3_id), tile3_id, 100);
    assert!(!cache.contains(tile1_id));
    assert!(!cache.contains(tile2_id));
    assert!(cache.contains(tile3_id));
}

#[test]
fn cache_lru_soft_insert_become_overcommitted_clear() {
    let cache = lru(2000, LruControl::Soft);
    let ids = soft_overcommitted(&cache);
    cache.clear();
    assert!(!cache.over_committed());
    for id in ids {
        assert!(cache.get(id).is_none());
        assert!(!cache.contains(id));
    }
}

#[test]
fn cache_lru_soft_undercommitted_trim() {
    let cache = lru(5000, LruControl::Soft);
    let tile1_id = GraphId::new(10, 1, 0);
    put(&cache, tile1_id, 300);
    assert!(!cache.over_committed());
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 2000);
    assert!(!cache.over_committed());
    check_graph_tile(cache.get(tile1_id), tile1_id, 300);
    check_graph_tile(cache.get(tile2_id), tile2_id, 2000);
    cache.trim();
    assert!(!cache.over_committed());
    check_graph_tile(cache.get(tile1_id), tile1_id, 300);
    check_graph_tile(cache.get(tile2_id), tile2_id, 2000);
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id));
}

#[test]
fn cache_lru_soft_insert_with_eviction_basic() {
    let cache = lru(500, LruControl::Soft);
    let tile1_id = GraphId::new(1000, 1, 0);
    put(&cache, tile1_id, 200);
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 250);
    let tile3_id = GraphId::new(1, 1, 0);
    put(&cache, tile3_id, 50);
    let tile4_id = GraphId::new(400, 2, 0);
    put(&cache, tile4_id, 270);
    assert!(cache.over_committed());
    // touch tile1 so tiles 2 and 3 are the oldest
    check_graph_tile(cache.get(tile1_id), tile1_id, 200);
    cache.trim();
    assert!(!cache.over_committed());
    assert!(cache.contains(tile1_id));
    assert!(!cache.contains(tile2_id));
    assert!(!cache.contains(tile3_id));
    assert!(cache.contains(tile4_id));
    check_graph_tile(cache.get(tile1_id), tile1_id, 200);
    check_graph_tile(cache.get(tile4_id), tile4_id, 270);
    assert!(cache.get(tile2_id).is_none());
    assert!(cache.get(tile3_id).is_none());
}

#[test]
fn cache_lru_soft_trim_on_exactly_full_cache() {
    let cache = lru(100_000, LruControl::Soft);
    let tile1_id = GraphId::new(10, 1, 0);
    put(&cache, tile1_id, 60000);
    assert!(!cache.over_committed());
    let tile2_id = GraphId::new(300, 2, 0);
    put(&cache, tile2_id, 40000);
    assert!(!cache.over_committed());
    check_graph_tile(cache.get(tile1_id), tile1_id, 60000);
    check_graph_tile(cache.get(tile2_id), tile2_id, 40000);
    cache.trim();
    // nothing is evicted when the limit is not crossed
    assert!(!cache.over_committed());
    assert!(cache.contains(tile1_id) && cache.contains(tile2_id));
    check_graph_tile(cache.get(tile1_id), tile1_id, 60000);
    check_graph_tile(cache.get(tile2_id), tile2_id, 40000);
}

/// C++ bounds this at 10 s with one connect attempt; the Rust client retries up to 3 times with
/// a 5 s connect timeout each, all within its 30 s total budget.
#[test]
#[ignore = "slow: waits out the connect timeouts to an unroutable address (~15 s)"]
fn tile_url_connect_timeout() {
    let reader =
        GraphReader::from_json(&json!({ "tile_url": "http://192.0.2.1/{tilePath}" })).unwrap();
    let start = Instant::now();
    assert!(reader.get_graph_tile(GraphId::new(0, 2, 0)).is_none());
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[test]
fn tile_cache_reader_trims_between_requests() {
    // the reader's own cache follows mjolnir.use_lru_mem_cache / max_cache_size
    let g = common::two_tiles();
    let f = common::write_fixture(&g.spec);
    let sizes: BTreeMap<GraphId, usize> = f.tiles.iter().map(|(k, v)| (*k, v.len())).collect();
    let max = sizes[&g.tile_a];
    let reader = GraphReader::new(&common::config(json!({
        "tile_dir": f.tile_dir.to_str().unwrap(),
        "use_lru_mem_cache": true,
        "max_cache_size": max,
    })))
    .unwrap();
    assert!(reader.get_graph_tile(g.tile_a).is_some());
    assert!(reader.get_graph_tile(g.tile_b).is_some());
    assert!(reader.over_committed());
    reader.trim();
    assert!(!reader.over_committed());
    assert!(!reader.cache().contains(g.tile_a));
    assert!(reader.cache().contains(g.tile_b));

    // the default flat cache never evicts and trims by clearing
    let reader = GraphReader::new(&common::config(json!({
        "tile_dir": f.tile_dir.to_str().unwrap(),
        "max_cache_size": max,
    })))
    .unwrap();
    let a = reader.get_graph_tile(g.tile_a).unwrap();
    assert!(Arc::ptr_eq(&a, &reader.get_graph_tile(g.tile_a).unwrap()));
    reader.get_graph_tile(g.tile_b).unwrap();
    assert!(reader.over_committed());
    reader.trim();
    assert!(!reader.over_committed());
    assert!(!reader.cache().contains(g.tile_a) && !reader.cache().contains(g.tile_b));
    // a trimmed tile held by a caller stays valid
    assert_eq!(a.id(), g.tile_a);
}
