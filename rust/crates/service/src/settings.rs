//! The `httpd.service` settings the server runs with.

use std::net::{SocketAddr, ToSocketAddrs};
use std::time::Duration;

use config::Config;

/// prime_server's `DEFAULT_MAX_REQUEST_SIZE`.
pub const DEFAULT_MAX_REQUEST_SIZE: usize = 10 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceConfig {
    /// `httpd.service.listen` (`tcp://ip:port`, `*` for any address).
    pub listen: SocketAddr,
    /// Requests handled at once: the concurrency argument, else `httpd.service.threads`,
    /// else the available parallelism.
    pub concurrency: usize,
    /// `httpd.service.timeout_seconds`; zero or negative for none.
    pub timeout: Option<Duration>,
    /// `httpd.service.max_request_size` in bytes.
    pub max_request_size: usize,
    /// `httpd.service.drain_seconds`: how long status reports draining (102) before the
    /// server stops accepting.
    pub drain: Duration,
    /// `httpd.service.shutdown_seconds`: how long in-flight requests may still run after that.
    pub shutdown: Duration,
    /// `httpd.service.graph_reader_per_actor`: forces a graph reader (and tile cache) for each
    /// actor, as each C++ worker has, or one shared by all. Unset, the service picks per actor
    /// for a memory-mapped `mjolnir.tile_extract` and shared for every other tile source (see
    /// `run::actor_readers`).
    pub graph_reader_per_actor: Option<bool>,
}

/// `tcp://host:port` as a socket address.
///
/// # Errors
/// `You must listen on tcp://ip:port` for anything else.
pub fn parse_listen(listen: &str) -> Result<SocketAddr, String> {
    let err = || "You must listen on tcp://ip:port".to_string();
    let rest = listen.strip_prefix("tcp://").ok_or_else(err)?;
    let (host, port) = rest.rsplit_once(':').ok_or_else(err)?;
    let port: u16 = port.parse().map_err(|_| err())?;
    let host = match host {
        "*" => "0.0.0.0",
        h => h.trim_start_matches('[').trim_end_matches(']'),
    };
    (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("{}: {e}", err()))?
        .next()
        .ok_or_else(err)
}

impl ServiceConfig {
    /// The settings of `config`, with the concurrency of the command line if given.
    ///
    /// # Errors
    /// A missing or unusable `httpd.service.listen`.
    pub fn from_config(config: &Config, concurrency: Option<usize>) -> Result<Self, String> {
        let listen = config
            .get::<String>("httpd.service.listen")
            .map_err(|e| e.to_string())?;
        let concurrency = concurrency
            .or_else(|| config.get_optional::<usize>("httpd.service.threads"))
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from))
            .max(1);
        let timeout = config
            .get_optional::<i64>("httpd.service.timeout_seconds")
            .filter(|t| *t > 0)
            .and_then(|t| u64::try_from(t).ok())
            .map(Duration::from_secs);
        Ok(Self {
            listen: parse_listen(&listen)?,
            concurrency,
            timeout,
            max_request_size: config
                .get_or::<usize>("httpd.service.max_request_size", DEFAULT_MAX_REQUEST_SIZE),
            drain: Duration::from_secs(config.get_or::<u64>("httpd.service.drain_seconds", 28)),
            shutdown: Duration::from_secs(
                config.get_or::<u64>("httpd.service.shutdown_seconds", 1),
            ),
            graph_reader_per_actor: config
                .get_optional::<bool>("httpd.service.graph_reader_per_actor"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listen_addresses() {
        assert_eq!(
            parse_listen("tcp://*:8002").unwrap(),
            "0.0.0.0:8002".parse().unwrap()
        );
        assert_eq!(
            parse_listen("tcp://127.0.0.1:1").unwrap(),
            "127.0.0.1:1".parse().unwrap()
        );
        assert!(parse_listen("ipc:///tmp/x").is_err());
        assert!(parse_listen("tcp://*").is_err());
    }

    #[test]
    fn from_config() {
        let c: Config = r#"{"httpd":{"service":{"listen":"tcp://127.0.0.1:8002","timeout_seconds":-1,"threads":3}}}"#
            .parse()
            .unwrap();
        let s = ServiceConfig::from_config(&c, None).unwrap();
        assert_eq!(s.concurrency, 3);
        assert_eq!(s.timeout, None);
        assert_eq!(s.drain, Duration::from_secs(28));
        assert_eq!(s.max_request_size, DEFAULT_MAX_REQUEST_SIZE);
        assert_eq!(s.graph_reader_per_actor, None);
        for (value, expected) in [("true", Some(true)), ("false", Some(false))] {
            let c: Config = format!(
                r#"{{"httpd":{{"service":{{"listen":"tcp://127.0.0.1:8002","graph_reader_per_actor":{value}}}}}}}"#
            )
            .parse()
            .unwrap();
            let s = ServiceConfig::from_config(&c, None).unwrap();
            assert_eq!(s.graph_reader_per_actor, expected);
        }
        assert_eq!(
            ServiceConfig::from_config(&c, Some(5)).unwrap().concurrency,
            5
        );
    }
}
