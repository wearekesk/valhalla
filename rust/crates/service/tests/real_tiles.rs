//! `run_http` on the utrecht tiles with odin and tyr: routes over HTTP answer byte for byte what
//! the one-shot mode prints for the same config, from the tile directory and from the tar extract
//! with a shared reader and with a reader per actor; and which of the two the service picks.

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

/// The utrecht config, over `tiles.tar` when `extract`, with `graph_reader_per_actor` set when
/// given.
fn utrecht_config(extract: bool, per_actor: Option<&str>, listen: &str) -> config::Config {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let tar = dir.join("tiles.tar");
    let mut overrides = vec![("httpd.service.listen", listen)];
    if extract {
        overrides.push(("mjolnir.tile_extract", tar.to_str().unwrap()));
    }
    if let Some(p) = per_actor {
        overrides.push(("httpd.service.graph_reader_per_actor", p));
    }
    make_config(dir.to_str().unwrap(), &overrides)
}

fn http_route_matches_one_shot(extract: bool, per_actor: Option<&str>) {
    let port = free_port();
    let listen = format!("tcp://127.0.0.1:{port}");
    let config = utrecht_config(extract, per_actor, &listen);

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
    http_route_matches_one_shot(false, Some("false"));
    http_route_matches_one_shot(true, Some("false"));
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_route_matches_one_shot_reader_per_actor() {
    http_route_matches_one_shot(false, Some("true"));
    http_route_matches_one_shot(true, Some("true"));
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn http_route_matches_one_shot_auto_reader() {
    http_route_matches_one_shot(false, None);
    http_route_matches_one_shot(true, None);
}

/// Whether every actor got its own reader, after checking the readers are either all one or all
/// distinct.
fn readers_per_actor(config: &config::Config) -> bool {
    let settings = service::ServiceConfig::from_config(config, Some(3)).unwrap();
    let readers = service::run::actor_readers(config, &settings).unwrap();
    assert_eq!(readers.len(), 3);
    let shared = Arc::ptr_eq(&readers[0], &readers[1]);
    assert_eq!(shared, Arc::ptr_eq(&readers[1], &readers[2]));
    assert_eq!(shared, Arc::ptr_eq(&readers[0], &readers[2]));
    !shared
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn reader_per_actor_for_tile_extract_only() {
    let listen = "tcp://127.0.0.1:0";
    // unset: per actor over the mmap'd extract, shared over the tile directory
    assert!(readers_per_actor(&utrecht_config(true, None, listen)));
    assert!(!readers_per_actor(&utrecht_config(false, None, listen)));
    // an extract that does not load falls back to the directory, which is shared
    let mut missing = utrecht_config(false, None, listen);
    missing
        .put("mjolnir.tile_extract", "/nonexistent/tiles.tar")
        .unwrap();
    assert!(!readers_per_actor(&missing));
    // the setting forces either choice
    assert!(readers_per_actor(&utrecht_config(
        false,
        Some("true"),
        listen
    )));
    assert!(!readers_per_actor(&utrecht_config(
        true,
        Some("false"),
        listen
    )));

    // readers of the extract read the same tiles, each through a cache of its own
    let settings =
        service::ServiceConfig::from_config(&utrecht_config(true, None, listen), Some(2)).unwrap();
    let readers =
        service::run::actor_readers(&utrecht_config(true, None, listen), &settings).unwrap();
    assert_ne!(readers[0].tile_extract(), "");
    assert_eq!(readers[0].tile_extract(), readers[1].tile_extract());
    let tiles = readers[0].get_tile_set();
    assert_ne!(tiles.len(), 0);
    assert_eq!(tiles, readers[1].get_tile_set());
    let a = readers[0].get_graph_tile(tiles[0]).unwrap();
    assert!(readers[0].cache().contains(tiles[0]));
    assert!(!readers[1].cache().contains(tiles[0]));
    let b = readers[1].get_graph_tile(tiles[0]).unwrap();
    assert_eq!(a.header().graphid(), b.header().graphid());
}
