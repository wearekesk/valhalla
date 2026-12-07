//! HTTP fault injection (PLAN §4.4) with wiremock: timeouts, 5xx, 429 + Retry-After, truncated
//! bodies, wrong Content-Range, 416, `ETag` change mid-session, build id mismatch, failed downloads.

mod common;

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::{BUILD_ID, fixture, make_tile};
use tile_store_backends::http::{HttpConfig, HttpSource, HttpSourceOptions};
use tile_store_backends::provisional::{AsyncTileSource, GraphId, StoreError, TileKey};
use tile_store_backends::tar::reader::BLOCK;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const TILE_PATH: &str = "/2/000/818/660.gph";

fn tile_id() -> GraphId {
    GraphId::new(818_660, 2, 0)
}

fn fast_http() -> HttpConfig {
    HttpConfig {
        total_timeout: Duration::from_secs(5),
        backoff_base: Duration::from_millis(5),
        backoff_cap: Duration::from_millis(20),
        ..HttpConfig::default()
    }
}

async fn plain(
    server: &MockServer,
    http: HttpConfig,
    tile_dir: Option<std::path::PathBuf>,
) -> HttpSource {
    HttpSource::connect(HttpSourceOptions {
        tile_url: format!("{}{{tilePath}}", server.uri() + "/"),
        http,
        tile_dir,
        verify_build_id: true,
        ..HttpSourceOptions::default()
    })
    .await
    .unwrap()
}

fn good_tile() -> Vec<u8> {
    make_tile(tile_id(), BUILD_ID, 333)
}

#[tokio::test]
async fn total_timeout_is_enforced() {
    let server = MockServer::start().await;
    Mock::given(path(TILE_PATH))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(good_tile())
                .set_delay(Duration::from_secs(3)),
        )
        .mount(&server)
        .await;
    let src = plain(
        &server,
        HttpConfig {
            total_timeout: Duration::from_millis(300),
            ..fast_http()
        },
        None,
    )
    .await;
    let t0 = Instant::now();
    let e = src.get(TileKey::Graph(tile_id())).await.unwrap_err();
    assert!(matches!(e, StoreError::Http { code: 0, .. }), "{e}");
    assert!(t0.elapsed() < Duration::from_secs(2));
    // a transport failure is retryable and forgotten between requests
    assert_eq!(src.failed_downloads().get(tile_id()), Some(0));
    src.clear_retryable_failures();
    assert_eq!(src.failed_downloads().get(tile_id()), None);
}

#[tokio::test]
async fn server_errors_are_retried_then_succeed() {
    let server = MockServer::start().await;
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(2)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(good_tile()))
        .with_priority(2)
        .mount(&server)
        .await;
    let src = plain(&server, fast_http(), None).await;
    let got = src.get(TileKey::Graph(tile_id())).await.unwrap().unwrap();
    assert_eq!(&got[..], &good_tile()[..]);
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn persistent_5xx_surfaces_as_error_and_is_retryable() {
    let server = MockServer::start().await;
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let src = plain(&server, fast_http(), None).await;
    let e = src.get(TileKey::Graph(tile_id())).await.unwrap_err();
    assert!(matches!(e, StoreError::Http { code: 500, .. }));
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
    // within the same request the failure is not re-fetched
    assert!(matches!(
        src.get(TileKey::Graph(tile_id())).await,
        Err(StoreError::Http { code: 500, .. })
    ));
    assert_eq!(server.received_requests().await.unwrap().len(), 3);
    src.clear_retryable_failures();
    assert!(src.failed_downloads().get(tile_id()).is_none());
}

#[tokio::test]
async fn too_many_requests_honors_retry_after() {
    let server = MockServer::start().await;
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(good_tile()))
        .with_priority(2)
        .mount(&server)
        .await;
    let src = plain(&server, fast_http(), None).await;
    let t0 = Instant::now();
    assert!(src.get(TileKey::Graph(tile_id())).await.unwrap().is_some());
    assert!(t0.elapsed() >= Duration::from_millis(950));

    // a Retry-After beyond the deadline fails fast instead of sleeping past it
    let server = MockServer::start().await;
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "60"))
        .mount(&server)
        .await;
    let src = plain(
        &server,
        HttpConfig {
            total_timeout: Duration::from_secs(2),
            ..fast_http()
        },
        None,
    )
    .await;
    let t0 = Instant::now();
    assert!(matches!(
        src.get(TileKey::Graph(tile_id())).await,
        Err(StoreError::Http { code: 429, .. })
    ));
    assert!(t0.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn invalid_200_bodies_are_not_cached() {
    let server = MockServer::start().await;
    let mut short = good_tile();
    short.truncate(300);
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(short))
        .mount(&server)
        .await;
    Mock::given(path("/2/000/818/661.gph"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>oops</html>"))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let src = plain(&server, fast_http(), Some(tmp.path().to_path_buf())).await;
    assert!(matches!(
        src.get(TileKey::Graph(tile_id())).await,
        Err(StoreError::Integrity(_))
    ));
    // evicted and fetched once more before failing
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
    assert!(matches!(
        src.get(TileKey::Graph(GraphId::new(818_661, 2, 0))).await,
        Err(StoreError::Integrity(_))
    ));
    assert!(!tmp.path().join("2").exists());
    // like C++, the 200 is remembered and not retryable
    src.clear_retryable_failures();
    assert_eq!(src.failed_downloads().get(tile_id()), Some(200));
}

/// A server that promises `Content-Length: 1000` and closes after 100 bytes.
fn truncating_server() -> (String, Arc<AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            h.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let _ = s
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\nConnection: close\r\n\r\n");
            let _ = s.write_all(&[7u8; 100]);
        }
    });
    (format!("http://{addr}/{{tilePath}}"), hits)
}

#[tokio::test]
async fn truncated_200_is_a_transport_error() {
    let (url, hits) = truncating_server();
    let src = HttpSource::connect(HttpSourceOptions {
        tile_url: url,
        http: fast_http(),
        verify_build_id: true,
        ..HttpSourceOptions::default()
    })
    .await
    .unwrap();
    let e = src.get(TileKey::Graph(tile_id())).await.unwrap_err();
    assert!(matches!(e, StoreError::Http { code: 0, .. }), "{e}");
    assert_eq!(hits.load(Ordering::SeqCst), 3);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    WrongContentRange,
    RangeNotSatisfiable,
    ShortBody,
    EtagChange,
}

/// Serves a tar with Range support and injects `fault` into tile (not index) range requests.
struct TarResponder {
    tar: Vec<u8>,
    fault: Fault,
    first_tile_offset: u64,
    changed: AtomicBool,
}

impl Respond for TarResponder {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let range = req
            .headers
            .get("range")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let (a, b) = range.trim_start_matches("bytes=").split_once('-').unwrap();
        let (a, b): (u64, u64) = (a.parse().unwrap(), b.parse().unwrap());
        let is_tile = a >= self.first_tile_offset;
        let etag = if self.fault == Fault::EtagChange && self.changed.load(Ordering::SeqCst) {
            "\"v2\""
        } else {
            "\"v1\""
        };
        if let Some(want) = req.headers.get("if-match").and_then(|v| v.to_str().ok())
            && want != etag
        {
            return ResponseTemplate::new(412);
        }
        if is_tile {
            match self.fault {
                Fault::RangeNotSatisfiable => return ResponseTemplate::new(416),
                Fault::EtagChange => self.changed.store(true, Ordering::SeqCst),
                _ => {}
            }
        }
        let total = self.tar.len() as u64;
        let mut body = self.tar[usize::try_from(a).unwrap()..=usize::try_from(b).unwrap()].to_vec();
        let mut cr = format!("bytes {a}-{b}/{total}");
        if is_tile && self.fault == Fault::WrongContentRange {
            cr = format!("bytes {}-{}/{total}", a + 1, b + 1);
        }
        if is_tile && self.fault == Fault::ShortBody {
            body.truncate(body.len() / 2);
            cr = format!("bytes {a}-{}/{total}", a + body.len() as u64 - 1);
        }
        ResponseTemplate::new(206)
            .insert_header("Content-Range", cr.as_str())
            .insert_header("ETag", etag)
            .set_body_bytes(body)
    }
}

async fn tar_server(fault: Fault) -> (MockServer, common::Fixture) {
    let f = fixture();
    let tar = std::fs::read(&f.tar).unwrap();
    let index_size = 16 * f.tiles.len() as u64;
    let first_tile_offset =
        (BLOCK as u64 + index_size.div_ceil(BLOCK as u64) * BLOCK as u64) + BLOCK as u64;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/tiles.tar"))
        .respond_with(TarResponder {
            tar,
            fault,
            first_tile_offset,
            changed: AtomicBool::new(false),
        })
        .mount(&server)
        .await;
    (server, f)
}

async fn tar_source(server: &MockServer, probe: bool) -> Result<HttpSource, StoreError> {
    HttpSource::connect(HttpSourceOptions {
        tile_url: format!("{}/tiles.tar", server.uri()),
        http: fast_http(),
        verify_build_id: probe,
        ..HttpSourceOptions::default()
    })
    .await
}

#[tokio::test]
async fn tar_happy_path_uses_etag() {
    let (server, f) = tar_server(Fault::None).await;
    let src = tar_source(&server, true).await.unwrap();
    assert_eq!(src.index().unwrap().etag.as_deref(), Some("\"v1\""));
    assert_eq!(src.tileset_id(), Some(BUILD_ID));
    for (id, t) in &f.tiles {
        assert_eq!(
            &src.get(TileKey::Graph(*id)).await.unwrap().unwrap()[..],
            &t[..]
        );
    }
}

#[tokio::test]
async fn wrong_content_range_is_rejected() {
    let (server, f) = tar_server(Fault::WrongContentRange).await;
    let src = tar_source(&server, false).await.unwrap();
    let id = *f.tiles.keys().next().unwrap();
    let e = src.get(TileKey::Graph(id)).await.unwrap_err();
    assert!(
        matches!(e, StoreError::Integrity(ref m) if m.contains("Content-Range")),
        "{e}"
    );
}

#[tokio::test]
async fn short_range_body_is_rejected() {
    let (server, f) = tar_server(Fault::ShortBody).await;
    let src = tar_source(&server, false).await.unwrap();
    let id = *f.tiles.keys().next().unwrap();
    assert!(matches!(
        src.get(TileKey::Graph(id)).await,
        Err(StoreError::Integrity(_))
    ));
}

#[tokio::test]
async fn range_not_satisfiable() {
    let (server, f) = tar_server(Fault::RangeNotSatisfiable).await;
    let src = tar_source(&server, false).await.unwrap();
    let id = *f.tiles.keys().next().unwrap();
    assert!(matches!(
        src.get(TileKey::Graph(id)).await,
        Err(StoreError::Http { code: 416, .. })
    ));
    // 416 is not retried
    let tile_requests = server.received_requests().await.unwrap().len();
    assert_eq!(tile_requests, 3);
}

#[tokio::test]
async fn etag_change_mid_session_is_a_hard_error() {
    let (server, f) = tar_server(Fault::EtagChange).await;
    let src = tar_source(&server, false).await.unwrap();
    let mut ids = f.tiles.keys();
    // the first tile request flips the object's ETag (served with the old one)
    let first = *ids.next().unwrap();
    assert!(src.get(TileKey::Graph(first)).await.unwrap().is_some());
    let second = *ids.next().unwrap();
    let e = src.get(TileKey::Graph(second)).await.unwrap_err();
    assert!(matches!(e, StoreError::TilesetChanged));
    assert_eq!(e.valhalla_code(), Some(446));
}

#[tokio::test]
async fn first_entry_must_be_index_bin() {
    let tile = make_tile(GraphId::new(1, 2, 0), 1, 10);
    let mut builder = tar::Builder::new(Vec::new());
    let mut hdr = tar::Header::new_ustar();
    hdr.set_size(tile.len() as u64);
    hdr.set_entry_type(tar::EntryType::Regular);
    builder
        .append_data(&mut hdr, "2/000/000/001.gph", tile.as_slice())
        .unwrap();
    let tar = builder.into_inner().unwrap();
    let server = MockServer::start().await;
    Mock::given(path("/tiles.tar"))
        .respond_with(TarResponder {
            tar,
            fault: Fault::None,
            first_tile_offset: u64::MAX,
            changed: AtomicBool::new(false),
        })
        .mount(&server)
        .await;
    let e = tar_source(&server, false).await.unwrap_err();
    assert!(e.to_string().contains("needs to be 'index.bin'"), "{e}");
}

#[tokio::test]
async fn build_id_mismatch_is_446_and_not_cached() {
    let server = MockServer::start().await;
    let other = GraphId::new(818_661, 2, 0);
    Mock::given(path(TILE_PATH))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(good_tile()))
        .mount(&server)
        .await;
    Mock::given(path("/2/000/818/661.gph"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(make_tile(other, BUILD_ID + 1, 50)))
        .mount(&server)
        .await;
    let tmp = tempfile::tempdir().unwrap();
    let src = plain(&server, fast_http(), Some(tmp.path().to_path_buf())).await;
    assert!(src.get(TileKey::Graph(tile_id())).await.unwrap().is_some());
    let e = src.get(TileKey::Graph(other)).await.unwrap_err();
    assert!(matches!(e, StoreError::TilesetChanged));
    assert!(tmp.path().join("2/000/818/660.gph").exists());
    assert!(!tmp.path().join("2/000/818/661.gph").exists());
    assert!(src.failed_downloads().get(other).is_none());
}

#[tokio::test]
async fn user_agent_and_basic_auth_are_sent() {
    let server = MockServer::start().await;
    Mock::given(path(TILE_PATH))
        .and(wiremock::matchers::header("user-agent", "valhalla-test"))
        .and(wiremock::matchers::header(
            "authorization",
            "Basic YWJjZDoxMjM0",
        ))
        .and(wiremock::matchers::header("accept-encoding", "gzip"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(good_tile()))
        .mount(&server)
        .await;
    let http = HttpConfig {
        user_agent: "valhalla-test".into(),
        user_pw: "abcd:1234".into(),
        ..fast_http()
    };
    let src = plain(&server, http, None).await;
    assert!(src.get(TileKey::Graph(tile_id())).await.unwrap().is_some());
}
