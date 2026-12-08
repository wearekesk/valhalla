//! HTTP-level tests of the service on the pine grove tiles: status codes from error codes,
//! CORS, content types, GET/POST/protobuf requests, draining, body limits, timeouts and the
//! interrupt of a request whose client disconnects. odin and tyr are stood in for by the
//! protobuf-echoing backend of the valhalla tests.
#![allow(clippy::unreadable_literal)]

#[path = "../../valhalla/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request as HttpRequest, StatusCode};
use baldr::AttributesController;
use common::{ProtoBackend, pine_grove_config};
use errors::ValhallaError;
use graph_reader::GraphReader;
use http_body_util::BodyExt;
use midgard::GriddedData;
use midgard::gridded_data::ContourInterval;
use proto::Api;
use service::{Actor, Service, ServiceConfig, Stats};
use thor::pathalgorithm::InterruptFn;
use thor::trace_route_action::MapMatchResult;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;
use valhalla::Backend;
use worker::pbf::OptionsExt;

const ROUTE: &str = r#"{"locations":[{"lat":40.546115,"lon":-76.385076},{"lat":40.544232,"lon":-76.385752}],"costing":"auto"}"#;

/// [`ProtoBackend`], but a request with the id `slow` narrates until it is interrupted.
#[derive(Default)]
struct SlowBackend {
    interrupt: Option<InterruptFn>,
    interrupted: Arc<AtomicBool>,
}

impl Backend for SlowBackend {
    fn narrate(&self, api: &mut Api) -> Result<(), ValhallaError> {
        if api.options.as_ref().is_some_and(|o| o.id() == "slow") {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(20) {
                if let Some(Err(e)) = self.interrupt.as_ref().map(|f| f()) {
                    self.interrupted.store(true, Ordering::Release);
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }
    fn set_interrupt(&mut self, interrupt: Option<InterruptFn>) {
        self.interrupt = interrupt;
    }
    fn serialize_directions(&self, api: &mut Api) -> Vec<u8> {
        ProtoBackend.serialize_directions(api)
    }
    fn serialize_matrix(&self, api: &mut Api) -> Vec<u8> {
        ProtoBackend.serialize_matrix(api)
    }
    fn serialize_isochrones(
        &self,
        api: &mut Api,
        intervals: &mut [ContourInterval],
        grid: &GriddedData<2>,
    ) -> Result<Vec<u8>, ValhallaError> {
        ProtoBackend.serialize_isochrones(api, intervals, grid)
    }
    fn serialize_expansion(&self, api: &mut Api, algo: &str) -> Vec<u8> {
        ProtoBackend.serialize_expansion(api, algo)
    }
    fn serialize_status(&self, api: &mut Api) -> Vec<u8> {
        ProtoBackend.serialize_status(api)
    }
    fn serialize_trace_attributes(
        &self,
        api: &mut Api,
        controller: &AttributesController,
        results: &mut [MapMatchResult],
    ) -> Vec<u8> {
        ProtoBackend.serialize_trace_attributes(api, controller, results)
    }
    fn serialize_locate(&self, api: &Api, reader: &GraphReader) -> String {
        ProtoBackend.serialize_locate(api, reader)
    }
    fn serialize_height(&self, api: &Api, heights: &[f64], ranges: &[f64]) -> String {
        ProtoBackend.serialize_height(api, heights, ranges)
    }
    fn serialize_transit_available(&self, api: &Api) -> String {
        ProtoBackend.serialize_transit_available(api)
    }
    fn serialize_error(&self, error: &ValhallaError, api: &mut Api) -> Vec<u8> {
        ProtoBackend.serialize_error(error, api)
    }
}

fn settings(timeout: Option<Duration>, max_request_size: usize) -> ServiceConfig {
    ServiceConfig {
        listen: "127.0.0.1:0".parse().unwrap(),
        concurrency: 2,
        timeout,
        max_request_size,
        drain: Duration::ZERO,
        shutdown: Duration::ZERO,
        graph_reader_per_actor: false,
    }
}

fn service_with(settings: ServiceConfig) -> (Arc<Service>, Arc<AtomicBool>) {
    let config = pine_grove_config();
    let reader = Arc::new(valhalla::graph_reader_from_config(&config).unwrap());
    let interrupted = Arc::new(AtomicBool::new(false));
    let actors = (0..settings.concurrency)
        .map(|_| {
            let backend = SlowBackend {
                interrupt: None,
                interrupted: Arc::clone(&interrupted),
            };
            Actor::with_backend(&config, Some(Arc::clone(&reader)), Box::new(backend), false)
                .unwrap()
        })
        .collect();
    (
        Service::new(settings, actors, Stats::new(&config)),
        interrupted,
    )
}

fn service() -> Arc<Service> {
    service_with(settings(None, 1 << 20)).0
}

async fn send(
    service: &Arc<Service>,
    request: HttpRequest<Body>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let response = service.router().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, body)
}

fn get(uri: &str) -> HttpRequest<Body> {
    HttpRequest::get(uri).body(Body::empty()).unwrap()
}

fn post(uri: &str, body: &str) -> HttpRequest<Body> {
    HttpRequest::post(uri)
        .body(Body::from(body.to_string()))
        .unwrap()
}

fn header<'a>(headers: &'a axum::http::HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

fn decode(body: &[u8]) -> Api {
    prost::Message::decode(body).unwrap()
}

#[tokio::test]
async fn status_get() {
    let service = service();
    let (status, headers, body) = send(&service, get("/status")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "access-control-allow-origin"), "*");
    assert_eq!(
        header(&headers, "content-type"),
        "application/json;charset=utf-8"
    );
    let api = decode(&body);
    assert!(
        api.status
            .unwrap()
            .available_actions
            .contains(&"route".to_string())
    );
}

#[tokio::test]
async fn route_post_get_and_query() {
    let service = service();
    let (status, headers, body) = send(&service, post("/route", ROUTE)).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(header(&headers, "access-control-allow-origin"), "*");
    let api = decode(&body);
    assert_eq!(api.trip.unwrap().routes[0].legs.len(), 1);

    // GET with ?json= and extra query parameters
    let uri = format!("/route?json={}&format=gpx&id=a", form_encode(ROUTE));
    let (status, headers, body) = send(&service, get(&uri)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        header(&headers, "content-type"),
        "application/gpx+xml;charset=utf-8"
    );
    assert_eq!(
        header(&headers, "content-disposition"),
        "attachment; filename=route.gpx"
    );
    let api = decode(&body);
    assert_eq!(api.options.unwrap().id(), "a");
}

fn form_encode(s: &str) -> String {
    form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[tokio::test]
async fn protobuf_requests() {
    let service = service();
    let mut api = Api::default();
    worker::parse_api(ROUTE, proto::options::Action::Route, &mut api).unwrap();
    let options = api.options.as_mut().unwrap();
    options.format = proto::options::Format::Pbf as i32;
    // what a client sends: the request options only
    let request = Api {
        options: Some(proto::Options {
            format: options.format,
            costing_type: options.costing_type,
            locations: options
                .locations
                .iter()
                .map(|l| proto::Location {
                    ll: l.ll,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let body = prost::Message::encode_to_vec(&request);
    let request = HttpRequest::post("/route")
        .header("Content-Type", "application/x-protobuf")
        .body(Body::from(body))
        .unwrap();
    let (status, headers, body) = send(&service, request).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(header(&headers, "content-type"), "application/x-protobuf");
    assert!(decode(&body).trip.is_some());

    let request = HttpRequest::post("/route")
        .header("Content-Type", "application/x-protobuf")
        .body(Body::from(vec![0xffu8, 0xff]))
        .unwrap();
    let (status, _, body) = send(&service, request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains(r#""error_code":103"#));
}

#[tokio::test]
async fn error_status_codes() {
    let service = service();
    // unknown action
    let (status, headers, body) = send(&service, get("/nope")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(header(&headers, "access-control-allow-origin"), "*");
    assert_eq!(
        header(&headers, "content-type"),
        "application/json;charset=utf-8"
    );
    let body = String::from_utf8(body).unwrap();
    assert!(body.contains(r#""error_code":106"#), "{body}");
    assert!(body.contains("Try any of:"), "{body}");
    // /tile is not among the configured actions
    let (status, _, _) = send(&service, get("/tile/1/0/0")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // methods
    let request = HttpRequest::put("/route").body(Body::empty()).unwrap();
    let (status, _, body) = send(&service, request).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(String::from_utf8_lossy(&body).contains(r#""error_code":101"#));
    // bad json
    let (status, _, body) = send(&service, post("/route", "{")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains(r#""error_code":100"#));
    // request validation
    let (status, _, body) = send(&service, post("/route", r#"{"costing":"car"}"#)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains(r#""error_code":125"#));
    // loki errors
    let (status, _, body) = send(
        &service,
        post(
            "/route",
            r#"{"locations":[{"lat":0,"lon":0},{"lat":0.1,"lon":0}],"costing":"auto"}"#,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(String::from_utf8_lossy(&body).contains(r#""error_code":171"#));
}

#[tokio::test]
async fn draining_status() {
    let service = service();
    service.drain();
    let (status, _, body) = send(&service, get("/status")).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(String::from_utf8_lossy(&body).contains(r#""error_code":102"#));
    // other requests are still served
    let (status, _, _) = send(&service, post("/route", ROUTE)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn body_limit() {
    let service = service_with(settings(None, 64)).0;
    let (status, _, _) = send(&service, post("/route", ROUTE)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}

fn slow_route() -> String {
    ROUTE.replace(r#""costing":"auto""#, r#""costing":"auto","id":"slow""#)
}

async fn wait_for(flag: &AtomicBool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        if flag.load(Ordering::Acquire) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn timeout_interrupts() {
    let (service, interrupted) = service_with(settings(Some(Duration::from_millis(200)), 1 << 20));
    let (status, _, _) = send(&service, post("/route", &slow_route())).await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert!(
        wait_for(&interrupted).await,
        "the request was not interrupted"
    );
    // the actor is back in the pool
    let (status, _, _) = send(&service, post("/route", ROUTE)).await;
    assert_eq!(status, StatusCode::OK);
}

async fn start(
    service: Arc<Service>,
) -> (
    std::net::SocketAddr,
    tokio::sync::oneshot::Sender<()>,
    tokio::task::JoinHandle<std::io::Result<()>>,
) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(service.serve(listener, async move {
        let _ = rx.await;
    }));
    (addr, tx, handle)
}

fn raw_post(path: &str, body: &str) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disconnect_interrupts() {
    let (service, interrupted) = service_with(settings(None, 1 << 20));
    let (addr, stop, handle) = start(Arc::clone(&service)).await;

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(raw_post("/route", &slow_route()).as_bytes())
        .await
        .unwrap();
    // let the request start, then hang up
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!interrupted.load(Ordering::Acquire));
    drop(stream);
    assert!(
        wait_for(&interrupted).await,
        "the request was not interrupted"
    );

    // a regular request over the wire
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(raw_post("/status", "").as_bytes())
        .await
        .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    let response = String::from_utf8_lossy(&response);
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(
        response
            .to_ascii_lowercase()
            .contains("access-control-allow-origin: *")
    );

    // graceful shutdown
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(10), handle)
        .await
        .expect("the server did not shut down")
        .unwrap()
        .unwrap();
    assert!(service.is_draining());
    assert!(tokio::net::TcpStream::connect(addr).await.is_err());
}

#[test]
fn one_shot() {
    let config = pine_grove_config();
    let mut actor = Actor::with_backend(&config, None, Box::new(ProtoBackend), true).unwrap();
    let out = service::one_shot(&mut actor, "route", ROUTE);
    assert_eq!(out.exit_code, 0);
    assert!(decode(&out.stdout).trip.is_some());

    // the request from a file
    let dir = std::env::temp_dir().join(format!("service-one-shot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("request.json");
    std::fs::write(&file, r#"{"verbose":false}"#).unwrap();
    let out = service::one_shot(&mut actor, "status", file.to_str().unwrap());
    assert_eq!(out.exit_code, 0);
    assert!(decode(&out.stdout).status.is_some());
    std::fs::remove_dir_all(&dir).unwrap();

    let out = service::one_shot(&mut actor, "bogus", ROUTE);
    assert_eq!((out.exit_code, out.stderr.as_str()), (1, "Unknown action"));
    let out = service::one_shot(&mut actor, "centroid", ROUTE);
    assert_eq!(out.exit_code, 1);
    let out = service::one_shot(&mut actor, "route", r#"{"costing":"car"}"#);
    assert_eq!(out.exit_code, 1);
    assert!(String::from_utf8_lossy(&out.stdout).contains(r#""error_code":125"#));
}
