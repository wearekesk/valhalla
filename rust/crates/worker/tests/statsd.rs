//! Port of `test/statsd.cc`: every error with a statsd key reaches a (mock) statsd server over
//! udp. The mock listens on an ephemeral port instead of 8125.

use std::net::UdpSocket;
use std::time::Duration;

use errors::ValhallaError;
use proto::{Api, Statistic, StatisticType};
use worker::service::{ServiceWorker, record_error};

/// The `mock` server: collects `\n` separated messages until one contains `DONE`.
fn mock(server: &UdpSocket) -> Vec<String> {
    let mut messages = Vec::new();
    let mut buf = vec![0u8; 65536];
    loop {
        let n = server.recv(&mut buf).expect("mock statsd server timed out");
        for msg in String::from_utf8_lossy(&buf[..n]).split('\n') {
            if msg.contains("DONE") {
                return messages;
            }
            messages.push(msg.to_string());
        }
    }
}

struct TestWorker(ServiceWorker);

impl TestWorker {
    fn fail(&self, code: u32) -> ValhallaError {
        let e = ValhallaError::from_code(code);
        if !e.statsd_key.is_empty() {
            let mut request = Api::default();
            record_error(&e, &mut request);
            self.0.enqueue_statistics(&request);
            self.0.cleanup();
        }
        e
    }

    fn stop_server(&self) {
        let mut request = Api::default();
        request
            .info
            .get_or_insert_with(Default::default)
            .statistics
            .push(Statistic {
                key: "DONE".into(),
                value: 1.0,
                frequency: 0.0,
                r#type: StatisticType::Count as i32,
            });
        self.0.enqueue_statistics(&request);
        self.0.cleanup();
    }
}

#[test]
fn statsd_errors_and_warnings() {
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let port = server.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || mock(&server));

    let config: config::Config = format!(r#"{{"statsd":{{"host":"localhost","port":{port}}}}}"#)
        .parse()
        .unwrap();
    let worker = TestWorker(ServiceWorker::new(&config, "test"));
    assert!(worker.0.statsd_client().unwrap().error_message().is_none());

    let mut expected = Vec::new();
    for i in 100..600 {
        let e = worker.fail(i);
        if !e.statsd_key.is_empty() {
            expected.push(e.statsd_key);
        }
    }
    worker.stop_server();
    let messages = handle.join().unwrap();

    assert_eq!(
        messages.len(),
        expected.len(),
        "Wrong number of stats received"
    );
    for (m, e) in messages.iter().zip(&expected) {
        assert!(m.contains(e.as_str()), "Could not find key {e} in stat {m}");
    }
    // a counter of the error with the worker and level of its code
    assert_eq!(messages[0], ".warn.loki.json_parse_failed:1|c");
}

#[test]
fn prefix_tags_and_ok() {
    let server = UdpSocket::bind("127.0.0.1:0").unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let port = server.local_addr().unwrap().port();
    let config: config::Config = format!(
        r#"{{"statsd":{{"host":"127.0.0.1","port":{port},"prefix":"valhalla","tags":["a:b","c"]}}}}"#
    )
    .parse()
    .unwrap();
    let worker = ServiceWorker::new(&config, "loki");
    let mut api = Api {
        options: Some(proto::Options {
            action: proto::options::Action::Route as i32,
            ..Default::default()
        }),
        ..Default::default()
    };
    worker.record_scope_time(&mut api, std::time::Instant::now());
    worker.enqueue_statistics(&api);
    worker.cleanup();
    let mut buf = vec![0u8; 4096];
    let n = server.recv(&mut buf).unwrap();
    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    let lines: Vec<&str> = text.split('\n').collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with("valhalla.route.info.loki.latency_ms:"));
    assert!(lines[0].ends_with("|ms|#a:b,c"));
    assert_eq!(lines[1], "valhalla.route.info.loki.ok:1|c|#a:b,c");
}
