//! Shared fixtures: a synthetic tile set (valid header `end_offset` / build id, deterministic
//! bodies) written as a tile dir and a `valhalla_build_extract` tar, plus a local static HTTP
//! server mimicking `test/tile_server.cc`.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use baldr::GraphTile;
use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use tile_store::GraphId;
use tile_store::header::synth_tile;
use tile_store::tar::build_extract;
use tower_http::services::ServeFile;

pub const BUILD_ID: u16 = 4242;

/// Tile ids of the synthetic set (the same ids `test/http_tiles.cc` downloads, plus more).
pub fn tile_ids() -> Vec<GraphId> {
    vec![
        GraphId::new(3196, 0, 0),
        GraphId::new(51305, 1, 0),
        GraphId::new(818_660, 2, 0),
        GraphId::new(818_661, 2, 0),
        GraphId::new(756_425, 2, 0),
        GraphId::new(818_660, 3, 0),
    ]
}

/// The tile `test/http_tiles.cc` uses to exercise 404s.
pub fn missing_id() -> GraphId {
    GraphId::new(200_305, 2, 0)
}

/// Body sizes chosen to hit the 512-byte boundary (272 + 240 = 512) and odd sizes.
fn body_len(i: usize) -> usize {
    [240, 1, 4096 - 272, 777, 2 * 512 + 3, 0][i % 6]
}

pub fn make_tile(id: GraphId, build_id: u16, body: usize) -> Vec<u8> {
    synth_tile(id, 10 + u32::try_from(body % 50).unwrap(), build_id, body)
}

pub struct Fixture {
    pub tmp: tempfile::TempDir,
    pub tile_dir: PathBuf,
    pub tar: PathBuf,
    pub tiles: BTreeMap<GraphId, Vec<u8>>,
}

impl Fixture {
    pub fn path(&self, rel: &str) -> PathBuf {
        self.tmp.path().join(rel)
    }
}

pub fn write_tiles(dir: &Path, tiles: &BTreeMap<GraphId, Vec<u8>>) {
    for (id, data) in tiles {
        let p = dir.join(GraphTile::file_suffix(*id, SUFFIX_NON_COMPRESSED, None).unwrap());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
}

pub fn fixture_with(build_id: u16) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let tile_dir = tmp.path().join("tiles");
    let tiles: BTreeMap<GraphId, Vec<u8>> = tile_ids()
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, make_tile(id, build_id, body_len(i))))
        .collect();
    write_tiles(&tile_dir, &tiles);
    let tar = tmp.path().join("tiles.tar");
    build_extract(&tile_dir, &tar, None).unwrap();
    Fixture {
        tmp,
        tile_dir,
        tar,
        tiles,
    }
}

pub fn fixture() -> Fixture {
    fixture_with(BUILD_ID)
}

pub fn gzip(data: &[u8]) -> Vec<u8> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

/// What the server does with a request before serving it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fault {
    pub delay: std::time::Duration,
    /// answer with this status instead of the content
    pub status: Option<u16>,
}

pub type Hook = Arc<dyn Fn(&HeaderMap) -> Fault + Send + Sync>;

/// Test hooks for [`serve_with`]: every request's headers are logged, then `hook` may delay or
/// fail it.
#[derive(Clone, Default)]
pub struct ServeOptions {
    pub hook: Option<Hook>,
    pub log: Arc<Mutex<Vec<HeaderMap>>>,
}

impl ServeOptions {
    /// `Range` headers of the requests so far.
    pub fn ranges(&self) -> Vec<String> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter_map(|h| h.get(header::RANGE)?.to_str().ok().map(str::to_string))
            .collect()
    }
}

#[derive(Clone)]
struct ServerState {
    tile_dir: PathBuf,
    tar: PathBuf,
    user_pw: Option<String>,
    opts: ServeOptions,
}

async fn apply_hook(state: &ServerState, headers: &HeaderMap) -> Option<Response> {
    state.opts.log.lock().unwrap().push(headers.clone());
    let fault = state
        .opts
        .hook
        .as_ref()
        .map_or_else(Fault::default, |h| h(headers));
    if !fault.delay.is_zero() {
        tokio::time::sleep(fault.delay).await;
    }
    fault
        .status
        .map(|c| StatusCode::from_u16(c).unwrap().into_response())
}

fn auth_ok(state: &ServerState, headers: &HeaderMap) -> bool {
    use base64::Engine;
    // like tile_server.cc: only a present Authorization header is checked
    let Some(h) = headers.get(header::AUTHORIZATION) else {
        return true;
    };
    let Some(b64) = h.to_str().ok().and_then(|s| s.strip_prefix("Basic ")) else {
        return false;
    };
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .unwrap_or_default();
    state
        .user_pw
        .as_deref()
        .is_some_and(|pw| pw.as_bytes() == decoded.as_slice())
}

async fn tile_handler(State(state): State<ServerState>, req: Request) -> Response {
    if let Some(r) = apply_hook(&state, req.headers()).await {
        return r;
    }
    if !auth_ok(&state, req.headers()) {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }
    // /route-tile/v1/<FileSuffix>
    let rel = req
        .uri()
        .path()
        .splitn(4, '/')
        .nth(3)
        .unwrap_or_default()
        .to_string();
    let gz = req
        .headers()
        .get(header::ACCEPT_ENCODING)
        .is_some_and(|v| v == "gzip");
    match std::fs::read(state.tile_dir.join(&rel)) {
        Ok(data) if gz => ([(header::CONTENT_ENCODING, "gzip")], gzip(&data)).into_response(),
        Ok(data) => data.into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Not Found").into_response(),
    }
}

async fn tar_handler(State(state): State<ServerState>, req: Request) -> Response {
    use tower::ServiceExt;
    if let Some(r) = apply_hook(&state, req.headers()).await {
        return r;
    }
    if !auth_ok(&state, req.headers()) {
        return (StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    }
    match ServeFile::new(&state.tar).oneshot(req).await {
        Ok(r) => r.map(Body::new),
        Err(never) => match never {},
    }
}

/// Serves `/route-tile/v1/{tilePath}` from `tile_dir` and `/route-tar/v1` (with Range support)
/// from `tar` on a background thread. Returns `http://addr`.
pub fn serve(tile_dir: &Path, tar: &Path, user_pw: Option<&str>) -> String {
    serve_with(tile_dir, tar, user_pw, ServeOptions::default())
}

/// [`serve`] with request logging and fault injection.
pub fn serve_with(
    tile_dir: &Path,
    tar: &Path,
    user_pw: Option<&str>,
    opts: ServeOptions,
) -> String {
    let state = ServerState {
        tile_dir: tile_dir.to_path_buf(),
        tar: tar.to_path_buf(),
        user_pw: user_pw.map(str::to_string),
        opts,
    };
    let (tx, rx) = std::sync::mpsc::channel::<SocketAddr>();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let app = axum::Router::new()
                .route("/route-tile/{*rest}", axum::routing::get(tile_handler))
                .route("/route-tar/v1", axum::routing::get(tar_handler))
                .with_state(state);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(listener.local_addr().unwrap()).unwrap();
            axum::serve(listener, app).await.unwrap();
        });
    });
    format!("http://{}", rx.recv().unwrap())
}

pub fn plain_url(base: &str) -> String {
    format!("{base}/route-tile/v1/{{tilePath}}?version=%version&access_token=%token")
}

pub fn tar_url(base: &str) -> String {
    format!("{base}/route-tar/v1")
}
