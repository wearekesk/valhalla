//! `run_http` on the utrecht tiles with odin and tyr: routes over HTTP answer byte for byte what
//! the one-shot mode prints for the same config.

#[path = "../../valhalla/tests/common/mod.rs"]
mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{fixture_dir, make_config};
use valhalla::Actor;

const ROUTE: &str = r#"{"locations":[{"lat":52.114622,"lon":5.131816},{"lat":52.048267,"lon":5.074825}],"costing":"auto"}"#;

/// A free local port (bound and released, so another process could take it in between).
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn connect(port: u16) -> TcpStream {
    let start = Instant::now();
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => return s,
            Err(e) if start.elapsed() < Duration::from_secs(30) => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("the service did not start: {e}"),
        }
    }
}

/// One request on a keep-alive connection: status and body.
fn exchange(stream: &mut BufReader<TcpStream>, head: &str, body: &str) -> (u16, Vec<u8>) {
    let request = format!(
        "{head} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.get_mut().write_all(request.as_bytes()).unwrap();
    let mut line = String::new();
    stream.read_line(&mut line).unwrap();
    let status = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    let mut len = 0;
    loop {
        let mut header = String::new();
        stream.read_line(&mut header).unwrap();
        if header == "\r\n" {
            break;
        }
        if let Some(v) = header.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; len];
    stream.read_exact(&mut body).unwrap();
    (status, body)
}

fn http_route_matches_one_shot(per_actor: &str) {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let port = free_port();
    let listen = format!("tcp://127.0.0.1:{port}");
    let config = make_config(
        dir.to_str().unwrap(),
        &[
            ("httpd.service.listen", listen.as_str()),
            ("httpd.service.graph_reader_per_actor", per_actor),
        ],
    );

    let mut actor = Actor::new(&config, None).unwrap();
    let expected = service::one_shot(&mut actor, "route", ROUTE);
    assert_eq!(expected.exit_code, 0, "{}", expected.stderr);
    let doc: serde_json::Value = serde_json::from_slice(&expected.stdout).unwrap();
    assert!(doc["trip"]["summary"]["length"].as_f64().unwrap() > 10.0);

    let server_config = config.clone();
    std::thread::spawn(move || {
        service::run_http(&server_config, Some(2), |config, reader| {
            Actor::new(config, Some(Arc::clone(&reader)))
        })
    });
    let mut stream = BufReader::new(connect(port));
    let (status, body) = exchange(&mut stream, "POST /route", ROUTE);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(body, expected.stdout);

    let query: String = form_urlencoded::byte_serialize(ROUTE.as_bytes()).collect();
    let (status, body) = exchange(&mut stream, &format!("GET /route?json={query}"), "");
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    assert_eq!(body, expected.stdout);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_route_matches_one_shot_shared_reader() {
    http_route_matches_one_shot("false");
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_route_matches_one_shot_reader_per_actor() {
    http_route_matches_one_shot("true");
}
