//! Port of `test/http_tiles.cc`: the utrecht tiles served over HTTP (plain tiles, gzipped, or a
//! ranged tar, with basic auth) by a local server like `test/tile_server.cc`, read through
//! `mjolnir.tile_url` by the actor and by the tile getter (`HttpSource`, the `curl_tile_getter_t`).
//! `crates/tile-store/tests/http_tiles.rs` checks the same transport byte for byte on synthetic
//! tiles.

mod common;
#[path = "../../tile-store/tests/common/mod.rs"]
#[allow(dead_code, unused_imports)]
mod server;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use baldr::GraphTile;
use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use common::{fixture_dir, make_config_removing};
use tile_store::blocking::{BlockingAdapter, IoRuntime};
use tile_store::http::{HttpConfig, HttpSource, HttpSourceOptions};
use tile_store::{GraphId, StoreError, TileKey, TileSource};
use valhalla::Actor;

const USER_PW: &str = "abcd:1234";

/// `HttpTilesEnv::SetUp`: one server for the utrecht tiles and their tar.
fn tile_remote_address() -> &'static str {
    static ADDR: OnceLock<String> = OnceLock::new();
    ADDR.get_or_init(|| {
        let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
        server::serve(&dir, &dir.join("tiles.tar"), Some(USER_PW))
    })
}

fn get_tile_url(is_tar: bool) -> String {
    if is_tar {
        format!("{}/route-tar/v1", tile_remote_address())
    } else {
        format!(
            "{}/route-tile/v1/{{tilePath}}?version=%version&access_token=%token",
            tile_remote_address()
        )
    }
}

fn make_conf(tile_dir: &str, tile_url_gz: bool, is_tar: bool, upw: &str) -> config::Config {
    let removes: &[&str] = if tile_dir.is_empty() {
        &["mjolnir.tile_dir"]
    } else {
        &[]
    };
    let mut conf = make_config_removing(
        tile_dir,
        &[("mjolnir.user_agent", "MapboxNavigationNative")],
        removes,
    );
    conf.put("mjolnir.tile_url", &get_tile_url(is_tar)).unwrap();
    if !upw.is_empty() {
        conf.put("mjolnir.tile_url_user_pw", upw).unwrap();
    }
    conf.put("mjolnir.tile_url_gz", &tile_url_gz).unwrap();
    conf.put("loki.use_connectivity", &false).unwrap();
    conf
}

/// The `valhalla_exception_t` or `std::runtime_error` of `test_route`.
#[derive(Debug)]
enum RouteError {
    Valhalla(u32, String),
    Runtime(String),
}

fn test_route(
    tile_dir: &str,
    tile_url_gz: bool,
    is_tar: bool,
    upw: &str,
) -> Result<(), RouteError> {
    let conf = make_conf(tile_dir, tile_url_gz, is_tar, upw);
    let mut actor = Actor::new(&conf, None).map_err(RouteError::Runtime)?;
    let route = actor.route(
        r#"{"locations":[{"lat":52.09620,"lon": 5.11909,"type":"break"},
          {"lat":52.09585,"lon":5.11934,"type":"break"}],"costing":"auto"}"#,
        None,
        None,
    );
    actor.cleanup();
    let route_json = match route {
        Ok(r) => String::from_utf8(r).unwrap(),
        Err(worker::Error::Valhalla(e)) => return Err(RouteError::Valhalla(e.code, e.message)),
        Err(worker::Error::Std(m)) => return Err(RouteError::Runtime(m)),
    };
    let _: serde_json::Value = serde_json::from_str(&route_json).unwrap();

    // didn't find the right street names in the route?
    assert!(route_json.contains("Wijckskade"), "{route_json}");
    assert!(route_json.contains("Lauwerstraat"), "{route_json}");
    Ok(())
}

/// The tests share the server and, like gtest, run one at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `HttpTilesWithCache`: a fresh `url_tile_cache` directory.
struct UrlTileCache {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
}

impl UrlTileCache {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("url_tile_cache");
        Self { _tmp: tmp, dir }
    }

    fn path(&self) -> &str {
        self.dir.to_str().unwrap()
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_no_cache_test_tar_tiles_no_cache() {
    let _g = serial();
    test_route("", false, true, "").unwrap();
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_no_cache_test_no_cache_no_gz() {
    let _g = serial();
    test_route("", false, false, "").unwrap();
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_no_cache_test_no_cache_gz() {
    let _g = serial();
    test_route("", true, false, "").unwrap();
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_with_cache_test_tar_cache() {
    let _g = serial();
    let cache = UrlTileCache::new();
    test_route(cache.path(), false, true, "").unwrap();
}

fn expect_446(result: Result<Vec<u8>, worker::Error>) {
    match result {
        Err(worker::Error::Valhalla(e)) => assert_eq!(e.code, 446),
        other => panic!("Expected valhalla_exception_t, got {other:?}"),
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_with_cache_test_tar_cache_outdated() {
    let _g = serial();
    let cache = UrlTileCache::new();
    // create a fake id.txt with a bogus checksum and let GetGraphTile fail
    std::fs::create_dir_all(&cache.dir).unwrap();
    std::fs::write(
        cache.dir.join("id.txt"),
        format!("{}\n{}\n", get_tile_url(true), 1234),
    )
    .unwrap();

    match test_route(cache.path(), false, true, "") {
        Err(RouteError::Valhalla(code, what)) => {
            assert!(
                what.contains("Remote tar file has changed, service is unavailable"),
                "{what}"
            );
            assert_eq!(code, 446);
        }
        other => panic!("should've raised a valhalla_exception_t, got {other:?}"),
    }

    let mut actor = Actor::new(&make_conf(cache.path(), false, true, ""), None).unwrap();
    let a = r#"{"lat":52.09620,"lon":5.11909}"#;
    let b = r#"{"lat":52.09585,"lon":5.11934}"#;
    expect_446(actor.matrix(
        &format!(r#"{{"sources":[{a}],"targets":[{b}],"costing":"auto"}}"#),
        None,
        None,
    ));
    expect_446(actor.isochrone(
        &format!(r#"{{"locations":[{a}],"costing":"auto","contours":[{{"time":1}}]}}"#),
        None,
        None,
    ));
    expect_446(actor.trace_route(
        &format!(r#"{{"shape":[{a},{b}],"costing":"auto","shape_match":"map_snap"}}"#),
        None,
        None,
    ));
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_with_cache_test_tar_user_pw() {
    let _g = serial();
    let cache = UrlTileCache::new();
    // happy path
    test_route(cache.path(), false, true, USER_PW).unwrap();

    // wrong user:password should return a 401
    tile_store::remote_tar::forget_index(&get_tile_url(true));
    match test_route(cache.path(), false, true, "obviously:wrong") {
        Err(RouteError::Runtime(what) | RouteError::Valhalla(_, what)) => {
            assert!(what.contains("HTTP status 401"), "{what}");
        }
        Ok(()) => panic!("Expected std::runtime_error"),
    }
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_with_cache_test_cache_no_gz() {
    let _g = serial();
    let cache = UrlTileCache::new();
    test_route(cache.path(), false, false, "").unwrap();
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_with_cache_test_cache_gz() {
    let _g = serial();
    let cache = UrlTileCache::new();
    test_route(cache.path(), true, false, "").unwrap();
}

/// `TestTileDownloadData`
struct TestTileDownloadData {
    tile_url_base: String,
    request_params: &'static str,
    full_tile_url_pattern: String,
    is_gzipped_tile: bool,
    test_tile_ids: Vec<GraphId>,
    test_tile_names: Vec<String>,
}

impl TestTileDownloadData {
    fn new() -> Self {
        let test_tile_ids = vec![
            GraphId::new(3196, 0, 0),
            GraphId::new(818_660, 2, 0),
            GraphId::new(51305, 1, 0),
            // non-existent tile to exercise 404 errors
            GraphId::new(200_305, 2, 0),
        ];
        let test_tile_names = test_tile_ids
            .iter()
            .map(|id| GraphTile::file_suffix(*id, SUFFIX_NON_COMPRESSED, None).unwrap())
            .collect();
        let tile_url_base = format!("{}/route-tile/v1/", tile_remote_address());
        let request_params = "?version=%version&access_token=%token";
        Self {
            full_tile_url_pattern: format!("{tile_url_base}{{tilePath}}{request_params}"),
            tile_url_base,
            request_params,
            is_gzipped_tile: false,
            test_tile_ids,
            test_tile_names,
        }
    }

    fn get_nonexistent_tile_id(&self) -> GraphId {
        *self.test_tile_ids.last().unwrap()
    }
}

/// `curl_tile_getter_t(curler_count, "", gzipped, "")` over the tile URL pattern.
fn tile_getter(params: &TestTileDownloadData, curler_count: usize) -> BlockingAdapter<HttpSource> {
    let rt = IoRuntime::shared();
    let opts = HttpSourceOptions {
        tile_url: params.full_tile_url_pattern.clone(),
        gzipped: params.is_gzipped_tile,
        http: HttpConfig {
            max_concurrent: curler_count,
            ..HttpConfig::default()
        },
        verify_build_id: false,
        ..HttpSourceOptions::default()
    };
    BlockingAdapter::new(Arc::new(rt.run(HttpSource::connect(opts)).unwrap()), rt)
}

/// The header's tile id (C++ `GraphTile::id()`) of downloaded tile bytes.
fn downloaded_tile_id(bytes: bytes::Bytes) -> GraphId {
    let tile = GraphTile::new(GraphId::default(), bytes).expect("tile");
    tile.header().graphid()
}

fn test_tile_download(tile_count: usize, curler_count: usize, thread_count: usize) {
    let params = TestTileDownloadData::new();
    let non_existent_tile_id = params.get_nonexistent_tile_id();
    let getter = tile_getter(&params, curler_count);
    assert_eq!(getter.inner().gzipped(), params.is_gzipped_tile);

    std::thread::scope(|s| {
        for thread_i in 0..thread_count {
            let (getter, params) = (&getter, &params);
            s.spawn(move || {
                for tile_i in 0..tile_count {
                    if tile_i % thread_count != thread_i {
                        continue;
                    }
                    let test_tile_index = tile_i % params.test_tile_names.len();
                    let expected_tile_id = params.test_tile_ids[test_tile_index];
                    match getter.get(TileKey::Graph(expected_tile_id)).unwrap() {
                        Some(bytes) => assert_eq!(downloaded_tile_id(bytes), expected_tile_id),
                        None => assert_eq!(expected_tile_id, non_existent_tile_id),
                    }
                }
            });
        }
    });
}

/// `GraphTile::CacheTileURL(pattern, id, getter, "")` from several threads.
fn test_graphreader_tile_download(tile_count: usize, curler_count: usize, thread_count: usize) {
    let params = TestTileDownloadData::new();
    let non_existent_tile_id = params.get_nonexistent_tile_id();
    let getter = tile_getter(&params, curler_count);
    assert_eq!(getter.inner().gzipped(), params.is_gzipped_tile);

    std::thread::scope(|s| {
        for thread_i in 0..thread_count {
            let (getter, params) = (&getter, &params);
            s.spawn(move || {
                for tile_i in 0..tile_count {
                    if tile_i % thread_count != thread_i {
                        continue;
                    }
                    let test_tile_index = tile_i % params.test_tile_names.len();
                    let expected_tile_id = params.test_tile_ids[test_tile_index];
                    let tile = getter
                        .get(TileKey::Graph(expected_tile_id))
                        .unwrap()
                        .map(downloaded_tile_id);
                    if expected_tile_id == non_existent_tile_id {
                        assert!(tile.is_none(), "Expected no tile");
                    } else {
                        assert_eq!(tile, Some(expected_tile_id));
                    }
                }
            });
        }
    });
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_test_curler_single_thread_download() {
    test_tile_download(5, 1, 1);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_test_curler_multiple_threads_without_contention() {
    test_tile_download(6, 3, 2);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_test_curler_multiple_threads_optimal() {
    test_tile_download(8, 4, 4);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_test_curler_multiple_threads_contention() {
    test_tile_download(6, 2, 5);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_test_graphreader_multiple_threads() {
    test_graphreader_tile_download(8, 2, 4);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_tiles_test_interrupt() {
    let params = TestTileDownloadData::new();
    let url_builder = |index: usize| {
        let test_tile_index = index % params.test_tile_names.len();
        format!(
            "{}{}{}",
            params.tile_url_base, params.test_tile_names[test_tile_index], params.request_params
        )
    };
    let non_existent_tile_id = params.get_nonexistent_tile_id();
    let canceled_uris: HashSet<String> = [url_builder(0), url_builder(2)].into();

    let getter = tile_getter(&params, 2);
    let tile_uri = Arc::new(Mutex::new(String::new()));
    let (uri, canceled) = (Arc::clone(&tile_uri), canceled_uris.clone());
    tile_store::interrupt::set_current(Some(Arc::new(move || {
        canceled.contains(&*uri.lock().unwrap())
    })));

    for tile_i in 0..params.test_tile_ids.len() {
        let test_tile_index = tile_i % params.test_tile_names.len();
        let expected_tile_id = params.test_tile_ids[test_tile_index];

        let uri = url_builder(tile_i);
        *tile_uri.lock().unwrap() = uri.clone();
        if canceled_uris.contains(&uri) {
            match getter.get(TileKey::Graph(expected_tile_id)) {
                Err(StoreError::Io { source, .. }) => {
                    assert_eq!(source.kind(), std::io::ErrorKind::Interrupted);
                }
                other => panic!("expected an interrupt, got {other:?}"),
            }
            continue;
        }

        match getter.get(TileKey::Graph(expected_tile_id)).unwrap() {
            Some(bytes) => assert_eq!(downloaded_tile_id(bytes), expected_tile_id),
            None => assert_eq!(expected_tile_id, non_existent_tile_id),
        }
    }
}
