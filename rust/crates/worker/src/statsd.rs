//! A statsd UDP client with the message format of cpp-statsd-client, which `service_worker_t`
//! wraps as `statsd_client_t`: `prefix.key:value|type[|@0.rate][|#tag,tag]`, several messages
//! per datagram separated by `\n` up to `batch_size` bytes, sent on [`StatsdClient::flush`].

use std::fmt::Write as _;
use std::net::{ToSocketAddrs, UdpSocket};
use std::sync::Mutex;

use config::Config;

/// `statsd_client_t`: configured from `statsd.{host,port,prefix,batch_size,tags}`.
#[derive(Debug)]
pub struct StatsdClient {
    socket: Option<UdpSocket>,
    prefix: String,
    batch_size: usize,
    pending: Mutex<Vec<String>>,
    pub tags: Vec<String>,
    error: Option<String>,
}

impl StatsdClient {
    #[must_use]
    pub fn new(conf: &Config) -> Self {
        let host = conf.get_or::<String>("statsd.host", String::new());
        let port = conf.get_or::<i64>("statsd.port", 8125);
        let mut prefix = conf.get_or::<String>("statsd.prefix", String::new());
        if !prefix.is_empty() && !prefix.ends_with('.') {
            prefix.push('.');
        }
        let batch_size =
            usize::try_from(conf.get_or::<u64>("statsd.batch_size", 500)).unwrap_or(500);
        let (socket, error) = match Self::connect(&host, port) {
            Ok(s) => (Some(s), None),
            Err(e) => (None, Some(e)),
        };
        if let Some(e) = &error
            && !host.is_empty()
        {
            tracing::error!("{e}");
        }
        let tags = conf
            .get_child_optional("statsd.tags")
            .map_or_else(Vec::new, |t| {
                t.children()
                    .into_iter()
                    .map(|(_, c)| c.data("").unwrap_or_default())
                    .collect()
            });
        Self {
            socket,
            prefix,
            batch_size,
            pending: Mutex::new(Vec::new()),
            tags,
            error,
        }
    }

    fn connect(host: &str, port: i64) -> Result<UdpSocket, String> {
        let port = u16::try_from(port).map_err(|_| format!("Invalid port {port}"))?;
        let addr = (host, port)
            .to_socket_addrs()
            .map_err(|e| format!("getaddrinfo failed: {e}"))?
            // cpp-statsd-client resolves with AF_INET
            .find(std::net::SocketAddr::is_ipv4)
            .ok_or_else(|| format!("getaddrinfo failed: no address for {host}"))?;
        let socket =
            UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("socket creation failed: {e}"))?;
        socket
            .connect(addr)
            .map_err(|e| format!("connect failed: {e}"))?;
        Ok(socket)
    }

    /// The setup error, if the socket could not be created.
    #[must_use]
    pub fn error_message(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn send(&self, key: &str, value: i64, kind: &str, frequency: f32, tags: &[String]) {
        if self.socket.is_none() {
            return;
        }
        // sampling as cpp-statsd-client does it
        if frequency < 1.0 && fastrand_f32() > frequency {
            return;
        }
        let mut msg = format!("{}{key}:{value}|{kind}", self.prefix);
        if frequency < 1.0 {
            let _ = write!(msg, "|@0.{:02}", (frequency * 100.0) as i32);
        }
        if !tags.is_empty() {
            msg.push_str("|#");
            msg.push_str(&tags.join(","));
        }
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(msg);
    }

    pub fn count(&self, key: &str, value: i32, frequency: f32, tags: &[String]) {
        self.send(key, i64::from(value), "c", frequency, tags);
    }

    pub fn gauge(&self, key: &str, value: u32, frequency: f32, tags: &[String]) {
        self.send(key, i64::from(value), "g", frequency, tags);
    }

    pub fn timing(&self, key: &str, value: u32, frequency: f32, tags: &[String]) {
        self.send(key, i64::from(value), "ms", frequency, tags);
    }

    pub fn set(&self, key: &str, value: u32, frequency: f32, tags: &[String]) {
        self.send(key, i64::from(value), "s", frequency, tags);
    }

    /// Sends the queued messages, `\n` separated, in datagrams of at most `batch_size` bytes.
    pub fn flush(&self) {
        let Some(socket) = &self.socket else {
            return;
        };
        let messages = std::mem::take(
            &mut *self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let mut batch = String::new();
        for msg in messages {
            if !batch.is_empty() && batch.len() + 1 + msg.len() > self.batch_size {
                let _ = socket.send(batch.as_bytes());
                batch.clear();
            }
            if !batch.is_empty() {
                batch.push('\n');
            }
            batch.push_str(&msg);
        }
        if !batch.is_empty() {
            let _ = socket.send(batch.as_bytes());
        }
    }
}

/// A uniform sample in [0, 1) for statsd sampling.
fn fastrand_f32() -> f32 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64),
    );
    (h.finish() >> 40) as f32 / (1u64 << 24) as f32
}
