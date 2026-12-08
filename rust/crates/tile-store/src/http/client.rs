//! reqwest-based replacement for `curler_t` / `curl_tile_getter_t`: connect timeout 5 s, a total
//! per-request deadline across retries, exponential backoff with full jitter, `Retry-After` on
//! 429/503, basic auth, user agent, interrupts, TLS verification on.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use bytes::Bytes;
use reqwest::StatusCode;
use reqwest::header::{
    ACCEPT_ENCODING, AUTHORIZATION, CONTENT_ENCODING, CONTENT_RANGE, ETAG, HeaderMap, HeaderValue,
    IF_MATCH, RANGE, RETRY_AFTER, USER_AGENT,
};
use tokio::sync::Semaphore;

use crate::StoreError;
use crate::failures::is_retryable;

pub use crate::config::Interrupt;

#[derive(Debug, Clone)]
pub struct HttpConfig {
    pub user_agent: String,
    /// `user:password` for HTTP basic auth (curl `CURLOPT_USERPWD`)
    pub user_pw: String,
    pub connect_timeout: Duration,
    /// deadline for one logical request including every retry and backoff
    pub total_timeout: Duration,
    pub max_attempts: u32,
    pub backoff_base: Duration,
    pub backoff_cap: Duration,
    /// concurrent transfers (`max_concurrent_reader_users`)
    pub max_concurrent: usize,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            user_agent: String::new(),
            user_pw: String::new(),
            connect_timeout: Duration::from_secs(5),
            total_timeout: Duration::from_secs(30),
            max_attempts: 3,
            backoff_base: Duration::from_millis(100),
            backoff_cap: Duration::from_secs(2),
            max_concurrent: 64,
        }
    }
}

/// A completed response with a 2xx status.
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Bytes,
    pub etag: Option<String>,
    pub content_range: Option<String>,
    pub content_encoding: Option<String>,
}

/// What a request asks for.
#[derive(Debug, Clone, Default)]
pub struct HttpRequest<'a> {
    pub url: &'a str,
    /// `(offset, size)` → `Range: bytes=offset-(offset+size-1)`
    pub range: Option<(u64, u64)>,
    pub accept_gzip: bool,
    pub if_match: Option<&'a str>,
}

pub struct HttpClient {
    client: reqwest::Client,
    cfg: HttpConfig,
    auth: Option<HeaderValue>,
    permits: Semaphore,
}

impl std::fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpClient")
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

enum Attempt {
    Done(HttpResponse),
    /// final non-retryable status
    Status(u16),
    /// retryable failure: status (0 = transport) and server-requested delay
    Retry(u16, Option<Duration>),
}

/// reqwest's defaults already keep connections alive (90 s idle), set `TCP_NODELAY` and offer h2
/// through ALPN; tuning them further measured no gain.
fn build_client(cfg: &HttpConfig) -> Result<reqwest::Client, StoreError> {
    crate::tls::ensure_crypto_provider();
    let mut b = reqwest::Client::builder()
        .connect_timeout(cfg.connect_timeout)
        .redirect(reqwest::redirect::Policy::limited(10));
    if !cfg.user_agent.is_empty() {
        let ua = HeaderValue::from_str(&cfg.user_agent)
            .map_err(|e| StoreError::Config(format!("invalid user_agent: {e}")))?;
        let mut h = HeaderMap::new();
        h.insert(USER_AGENT, ua);
        b = b.default_headers(h);
    }
    b.build()
        .map_err(|e| StoreError::Config(format!("HTTP client: {e}")))
}

/// One `reqwest::Client` (and so one connection pool per endpoint) per process, tokio runtime
/// and client settings, shared by every `HttpClient`: reader rebuilds and new sources reuse the
/// warm keep-alive connections. Pooled connections are driven by the runtime that opened them,
/// hence the runtime in the key.
fn shared_client(cfg: &HttpConfig) -> Result<reqwest::Client, StoreError> {
    type Key = (Option<tokio::runtime::Id>, String, Duration);
    static CLIENTS: OnceLock<Mutex<HashMap<Key, reqwest::Client>>> = OnceLock::new();
    let key = (
        tokio::runtime::Handle::try_current().ok().map(|h| h.id()),
        cfg.user_agent.clone(),
        cfg.connect_timeout,
    );
    let mut clients = CLIENTS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(c) = clients.get(&key) {
        return Ok(c.clone());
    }
    let c = build_client(cfg)?;
    clients.insert(key, c.clone());
    Ok(c)
}

impl HttpClient {
    /// # Errors
    /// The TLS backend could not be initialised.
    pub fn new(cfg: HttpConfig) -> Result<Self, StoreError> {
        let client = shared_client(&cfg)?;
        let auth = if cfg.user_pw.is_empty() {
            None
        } else {
            let enc = base64::engine::general_purpose::STANDARD.encode(cfg.user_pw.as_bytes());
            Some(
                HeaderValue::from_str(&format!("Basic {enc}"))
                    .map_err(|e| StoreError::Config(format!("invalid tile_url_user_pw: {e}")))?,
            )
        };
        let permits = Semaphore::new(cfg.max_concurrent.max(1));
        Ok(Self {
            client,
            cfg,
            auth,
            permits,
        })
    }

    #[must_use]
    pub fn config(&self) -> &HttpConfig {
        &self.cfg
    }

    fn backoff(&self, attempt: u32) -> Duration {
        let exp = self
            .cfg
            .backoff_base
            .saturating_mul(1u32 << attempt.min(16));
        let cap = exp.min(self.cfg.backoff_cap);
        // full jitter
        cap.mul_f64(fastrand::f64())
    }

    /// GET with retries. Returns a 2xx response, or `Http { code }` for anything else
    /// (0 = transport error / timeout after retries).
    ///
    /// # Errors
    /// Non-2xx status, transport failure, deadline exceeded or interrupt.
    pub async fn get(&self, req: &HttpRequest<'_>) -> Result<HttpResponse, StoreError> {
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| StoreError::Config("HTTP client closed".into()))?;
        let deadline = Instant::now() + self.cfg.total_timeout;
        let fail = |code: u16| StoreError::Http {
            code,
            url: req.url.to_string(),
        };
        let mut attempt = 0u32;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(fail(0));
            }
            let fut = tokio::time::timeout(remaining, self.attempt(req));
            let outcome = match crate::interrupt::task_current() {
                None => fut.await,
                Some(int) => {
                    tokio::select! {
                        r = fut => r,
                        () = wait_interrupt(int) => {
                            return Err(StoreError::Io {
                                path: req.url.to_string(),
                                source: std::io::Error::new(std::io::ErrorKind::Interrupted, "Interrupt"),
                            });
                        }
                    }
                }
            };
            let (code, retry_after) = match outcome {
                Err(_elapsed) => return Err(fail(0)),
                Ok(Attempt::Done(r)) => return Ok(r),
                Ok(Attempt::Status(code)) => return Err(fail(code)),
                Ok(Attempt::Retry(code, after)) => (code, after),
            };
            attempt += 1;
            if attempt >= self.cfg.max_attempts {
                return Err(fail(code));
            }
            let wait = retry_after.unwrap_or_else(|| self.backoff(attempt));
            if Instant::now() + wait >= deadline {
                return Err(fail(code));
            }
            tracing::debug!("retrying {} after HTTP {code} in {wait:?}", req.url);
            tokio::time::sleep(wait).await;
        }
    }

    async fn attempt(&self, req: &HttpRequest<'_>) -> Attempt {
        let mut rb = self.client.get(req.url);
        if let Some((off, size)) = req.range {
            rb = rb.header(RANGE, format!("bytes={}-{}", off, off + size.max(1) - 1));
            rb = rb.header(ACCEPT_ENCODING, "identity");
        } else if req.accept_gzip {
            rb = rb.header(ACCEPT_ENCODING, "gzip");
        }
        if let Some(a) = &self.auth {
            rb = rb.header(AUTHORIZATION, a.clone());
        }
        if let Some(tag) = req.if_match {
            rb = rb.header(IF_MATCH, tag);
        }
        let resp = match rb.send().await {
            Ok(r) => r,
            Err(e) => {
                tracing::debug!("GET {} failed: {e}", req.url);
                return Attempt::Retry(0, None);
            }
        };
        let status = resp.status();
        let code = status.as_u16();
        if !status.is_success() {
            let after = if status == StatusCode::TOO_MANY_REQUESTS
                || status == StatusCode::SERVICE_UNAVAILABLE
            {
                resp.headers().get(RETRY_AFTER).and_then(parse_retry_after)
            } else {
                None
            };
            return if is_retryable(code) {
                Attempt::Retry(code, after)
            } else {
                Attempt::Status(code)
            };
        }
        let h = resp.headers();
        let text = |k| {
            h.get(k)
                .and_then(|v: &HeaderValue| v.to_str().ok())
                .map(str::to_string)
        };
        let etag = text(ETAG);
        let content_range = text(CONTENT_RANGE);
        let content_encoding = text(CONTENT_ENCODING);
        match resp.bytes().await {
            Ok(body) => Attempt::Done(HttpResponse {
                status: code,
                body,
                etag,
                content_range,
                content_encoding,
            }),
            // truncated body (connection closed before Content-Length) is a transport error
            Err(e) => {
                tracing::debug!("reading body of {} failed: {e}", req.url);
                Attempt::Retry(0, None)
            }
        }
    }
}

async fn wait_interrupt(int: Interrupt) {
    loop {
        if int() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// `Retry-After` as delta-seconds or an HTTP date.
fn parse_retry_after(v: &HeaderValue) -> Option<Duration> {
    let s = v.to_str().ok()?.trim();
    if let Ok(secs) = s.parse::<u64>() {
        return Some(Duration::from_secs(secs));
    }
    let when = httpdate::parse_http_date(s).ok()?;
    Some(
        when.duration_since(std::time::SystemTime::now())
            .unwrap_or(Duration::ZERO),
    )
}

/// Parses `bytes start-end/total` (`total` may be `*`).
#[must_use]
pub fn parse_content_range(v: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = v.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (a, b) = range.split_once('-')?;
    let total = if total.trim() == "*" {
        None
    } else {
        Some(total.trim().parse().ok()?)
    };
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parsing() {
        assert_eq!(
            parse_content_range("bytes 0-511/2048"),
            Some((0, 511, Some(2048)))
        );
        assert_eq!(parse_content_range("bytes 10-19/*"), Some((10, 19, None)));
        assert_eq!(parse_content_range("items 0-1/2"), None);
        assert_eq!(
            parse_retry_after(&HeaderValue::from_static("3")),
            Some(Duration::from_secs(3))
        );
        assert_eq!(
            parse_retry_after(&HeaderValue::from_static("Wed, 21 Oct 2015 07:28:00 GMT")),
            Some(Duration::ZERO)
        );
    }

    #[test]
    fn client_builds_with_ring_provider() {
        HttpClient::new(HttpConfig {
            user_agent: "x".into(),
            user_pw: "a:b".into(),
            ..HttpConfig::default()
        })
        .unwrap();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
