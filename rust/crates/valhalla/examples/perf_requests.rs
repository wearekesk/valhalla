//! Latency of a request set through `valhalla::Actor`, edges touched per route (deduplicated
//! `/expansion` edges), and an HTTP keep-alive load test against a running `valhalla_service`.
//!
//! ```text
//! perf_requests actor CONFIG REQUESTS.jsonl [ITERATIONS]
//! perf_requests http HOST:PORT REQUESTS.jsonl THREADS SECONDS
//! perf_requests httplat HOST:PORT REQUESTS.jsonl ITERATIONS [OUTDIR]
//! perf_requests threads CONFIG REQUESTS.jsonl THREADS SECONDS [shared|own]
//! ```
//! Each line of `REQUESTS.jsonl` is `{"name": .., "action": "route"|"sources_to_targets"|
//! "isochrone"|.., "request": {..}}`.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::many_single_char_names
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;
use valhalla::Actor;

struct Req {
    name: String,
    action: String,
    body: String,
}

fn load(path: &str) -> Vec<Req> {
    std::fs::read_to_string(path)
        .expect("requests file")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let v: Value = serde_json::from_str(l).expect("request line");
            Req {
                name: v["name"].as_str().unwrap().to_string(),
                action: v["action"].as_str().unwrap().to_string(),
                body: v["request"].to_string(),
            }
        })
        .collect()
}

fn pct(sorted: &[f64], p: f64) -> f64 {
    let i = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[i]
}

fn call(actor: &mut Actor, action: &str, body: &str) -> Result<Vec<u8>, String> {
    let r = match action {
        "route" => actor.route(body, None, None),
        "sources_to_targets" => actor.matrix(body, None, None),
        "isochrone" => actor.isochrone(body, None, None),
        "expansion" => actor.expansion(body, None, None),
        "trace_route" => actor.trace_route(body, None, None),
        "optimized_route" => actor.optimized_route(body, None, None),
        other => panic!("unsupported action {other}"),
    };
    r.map_err(|e| format!("{e:?}"))
}

fn edges_touched(actor: &mut Actor, body: &str) -> Option<usize> {
    let mut v: Value = serde_json::from_str(body).ok()?;
    let o = v.as_object_mut()?;
    o.insert("action".into(), "route".into());
    o.insert("dedupe".into(), true.into());
    o.insert(
        "expansion_properties".into(),
        serde_json::json!(["edge_id"]),
    );
    let out = call(actor, "expansion", &v.to_string()).ok()?;
    let doc: Value = serde_json::from_slice(&out).ok()?;
    Some(doc["features"].as_array()?.len())
}

fn run_actor(config: &str, reqs: &[Req], iterations: usize) {
    let conf = config::Config::from_path(config).expect("config");
    let t = Instant::now();
    let mut actor = Actor::new(&conf, None).expect("actor");
    println!("actor init: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    println!(
        "{:<34} {:>9} {:>9} {:>9} {:>9} {:>9} {:>10}",
        "request", "cold ms", "mean ms", "p50 ms", "p95 ms", "bytes", "edges"
    );
    for r in reqs {
        let t = Instant::now();
        let first = call(&mut actor, &r.action, &r.body);
        let cold = t.elapsed().as_secs_f64() * 1e3;
        let bytes = match &first {
            Ok(b) => b.len(),
            Err(e) => {
                println!("{:<34} error {e}", r.name);
                continue;
            }
        };
        let mut times = Vec::with_capacity(iterations);
        for _ in 0..iterations {
            let t = Instant::now();
            call(&mut actor, &r.action, &r.body).unwrap();
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        let edges = if r.action == "route" {
            edges_touched(&mut actor, &r.body).map_or_else(|| "-".into(), |n| n.to_string())
        } else {
            "-".into()
        };
        println!(
            "{:<34} {:>9.2} {:>9.2} {:>9.2} {:>9.2} {:>9} {:>10}",
            r.name,
            cold,
            mean,
            pct(&times, 0.5),
            pct(&times, 0.95),
            bytes,
            edges
        );
    }
}

/// One keep-alive request; returns the status code and the body.
fn http_request(
    stream: &mut BufReader<TcpStream>,
    host: &str,
    path: &str,
    body: &str,
) -> (u16, Vec<u8>) {
    let req = format!(
        "POST /{path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.get_mut().write_all(req.as_bytes()).unwrap();
    let mut len = None;
    let mut status = String::new();
    stream.read_line(&mut status).unwrap();
    let code = status
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or_else(|| panic!("bad status line {status:?}"));
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(v) = lower.strip_prefix("content-length:") {
            len = Some(v.trim().parse::<usize>().unwrap());
        }
    }
    let len = len.expect("content-length response");
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).unwrap();
    (code, buf)
}

/// Warm single-client latency of each request over one keep-alive connection: one untimed call,
/// then `iterations` timed ones. With `out_dir`, the first response body is written to
/// `out_dir/<index>.json` for comparing engines.
fn run_http_latency(host: &str, reqs: &[Req], iterations: usize, out_dir: Option<&str>) {
    let mut s = BufReader::new(TcpStream::connect(host).unwrap());
    s.get_ref().set_nodelay(true).unwrap();
    println!(
        "{:<40} {:>6} {:>9} {:>9} {:>9} {:>9} {:>9}",
        "request", "status", "min ms", "p50 ms", "p99 ms", "max ms", "bytes"
    );
    for (i, r) in reqs.iter().enumerate() {
        let (code, first) = http_request(&mut s, host, &r.action, &r.body);
        if let Some(dir) = out_dir {
            std::fs::write(format!("{dir}/{i:02}.json"), &first).unwrap();
        }
        let mut times = Vec::with_capacity(iterations);
        for _ in 0..iterations {
            let t = Instant::now();
            http_request(&mut s, host, &r.action, &r.body);
            times.push(t.elapsed().as_secs_f64() * 1e3);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{:<40} {:>6} {:>9.2} {:>9.2} {:>9.2} {:>9.2} {:>9}",
            r.name,
            code,
            times[0],
            pct(&times, 0.5),
            pct(&times, 0.99),
            times[times.len() - 1],
            first.len()
        );
    }
}

fn run_http(host: &str, reqs: Vec<Req>, threads: usize, secs: u64) {
    let reqs = Arc::new(reqs);
    let stop = Arc::new(AtomicBool::new(false));
    let start = Instant::now();
    let handles: Vec<_> = (0..threads)
        .map(|i| {
            let (reqs, stop, host) = (Arc::clone(&reqs), Arc::clone(&stop), host.to_string());
            std::thread::spawn(move || {
                let mut s = BufReader::new(TcpStream::connect(&host).unwrap());
                s.get_ref().set_nodelay(true).unwrap();
                let mut lat = Vec::new();
                let mut k = i;
                while !stop.load(Ordering::Relaxed) {
                    let r = &reqs[k % reqs.len()];
                    k += 1;
                    let t = Instant::now();
                    let (code, _) = http_request(&mut s, &host, &r.action, &r.body);
                    assert_eq!(code, 200, "{}", r.name);
                    lat.push(t.elapsed().as_secs_f64() * 1e3);
                }
                lat
            })
        })
        .collect();
    std::thread::sleep(Duration::from_secs(secs));
    stop.store(true, Ordering::Relaxed);
    let mut all: Vec<f64> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    let wall = start.elapsed().as_secs_f64();
    all.sort_by(f64::total_cmp);
    println!(
        "threads {threads}: {} requests in {wall:.1} s = {:.0} req/s, p50 {:.2} ms, p95 {:.2} ms, p99 {:.2} ms",
        all.len(),
        all.len() as f64 / wall,
        pct(&all, 0.5),
        pct(&all, 0.95),
        pct(&all, 0.99)
    );
}

/// `threads` actors answering the set in a loop for `secs`, over one shared graph reader or a
/// reader each: the service's sharing without its HTTP layer.
fn run_threads(config: &str, reqs: Vec<Req>, threads: usize, secs: u64, shared: bool) {
    let conf = Arc::new(config::Config::from_path(config).expect("config"));
    let reader = Arc::new(valhalla::graph_reader_from_config(&conf).expect("reader"));
    let reqs = Arc::new(reqs);
    let stop = Arc::new(AtomicBool::new(false));
    let start = Instant::now();
    let handles: Vec<_> = (0..threads)
        .map(|i| {
            let (reqs, stop, conf) = (Arc::clone(&reqs), Arc::clone(&stop), Arc::clone(&conf));
            let reader = shared.then(|| Arc::clone(&reader));
            std::thread::spawn(move || {
                let mut actor = Actor::new(&conf, reader).expect("actor");
                let mut lat = Vec::new();
                let mut k = i;
                while !stop.load(Ordering::Relaxed) {
                    let r = &reqs[k % reqs.len()];
                    k += 1;
                    let t = Instant::now();
                    call(&mut actor, &r.action, &r.body).unwrap();
                    lat.push(t.elapsed().as_secs_f64() * 1e3);
                }
                lat
            })
        })
        .collect();
    std::thread::sleep(Duration::from_secs(secs));
    stop.store(true, Ordering::Relaxed);
    let mut all: Vec<f64> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    let wall = start.elapsed().as_secs_f64();
    all.sort_by(f64::total_cmp);
    println!(
        "threads {threads} {} reader: {} requests in {wall:.1} s = {:.0} req/s, p50 {:.2} ms, p99 {:.2} ms",
        if shared { "shared" } else { "own" },
        all.len(),
        all.len() as f64 / wall,
        pct(&all, 0.5),
        pct(&all, 0.99)
    );
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("threads") => run_threads(
            &a[2],
            load(&a[3]),
            a[4].parse().unwrap(),
            a[5].parse().unwrap(),
            a.get(6).is_none_or(|s| s == "shared"),
        ),
        Some("actor") => run_actor(
            &a[2],
            &load(&a[3]),
            a.get(4).map_or(20, |s| s.parse().unwrap()),
        ),
        Some("httplat") => run_http_latency(
            &a[2],
            &load(&a[3]),
            a[4].parse().unwrap(),
            a.get(5).map(String::as_str),
        ),
        Some("http") => run_http(
            &a[2],
            load(&a[3]),
            a[4].parse().unwrap(),
            a[5].parse().unwrap(),
        ),
        _ => eprintln!(
            "usage: perf_requests actor CONFIG REQUESTS.jsonl [N] | http HOST:PORT REQUESTS.jsonl THREADS SECONDS | httplat HOST:PORT REQUESTS.jsonl N [OUTDIR] | threads CONFIG REQUESTS.jsonl THREADS SECONDS [shared|own]"
        ),
    }
}
