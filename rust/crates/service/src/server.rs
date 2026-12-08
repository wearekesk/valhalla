//! The axum server: every path goes to [`handle`] on a blocking thread with a pooled actor.
//! A dropped connection or an elapsed `timeout_seconds` interrupts the work; shutdown drains
//! (status answers 102) for `drain_seconds`, stops accepting, and gives in-flight requests
//! `shutdown_seconds` to finish, like prime_server's `quiesce`.

use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::Response;
use axum::routing::any;
use errors::ValhallaError;
use thor::pathalgorithm::InterruptFn;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tracing::{Instrument as _, Span};
use valhalla::Actor;
use worker::service::{CORS, JSON_MIME};

use crate::handler::{HttpResponse, Request, Stats, handle};
use crate::settings::ServiceConfig;

/// The service: a pool of actors, the statsd reporting and the drain state.
pub struct Service {
    config: ServiceConfig,
    actors: Mutex<Vec<Actor>>,
    permits: Arc<Semaphore>,
    stats: Stats,
    draining: AtomicBool,
    next_id: AtomicU64,
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// Sets the request's interrupt flag unless the response was produced: hyper drops the
/// handler future when the client goes away.
struct CancelOnDrop {
    cancelled: Arc<AtomicBool>,
    armed: bool,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if self.armed {
            self.cancelled.store(true, Ordering::Release);
        }
    }
}

impl Service {
    /// A service over `actors`, one per request handled at once.
    ///
    /// # Panics
    /// Without actors.
    #[must_use]
    pub fn new(config: ServiceConfig, actors: Vec<Actor>, stats: Stats) -> Arc<Self> {
        assert!(!actors.is_empty(), "the service needs at least one actor");
        let permits = Arc::new(Semaphore::new(actors.len()));
        Arc::new(Self {
            config,
            actors: Mutex::new(actors),
            permits,
            stats,
            draining: AtomicBool::new(false),
            next_id: AtomicU64::new(0),
        })
    }

    #[must_use]
    pub fn config(&self) -> &ServiceConfig {
        &self.config
    }

    /// Starts draining: `/status` answers 102 from now on.
    pub fn drain(&self) {
        self.draining.store(true, Ordering::Release);
    }

    #[must_use]
    pub fn is_draining(&self) -> bool {
        self.draining.load(Ordering::Acquire)
    }

    /// The routes: every path and method reaches the request handling, which answers unknown
    /// actions (106) and methods (101) itself.
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new()
            .fallback(any(serve_request))
            .layer(DefaultBodyLimit::max(self.config.max_request_size))
            .with_state(Arc::clone(self))
    }

    /// Handles `request` on a blocking thread, interrupting it when the returned future is
    /// dropped or the timeout elapses.
    ///
    /// # Panics
    /// Never: a permit guarantees a pooled actor.
    pub async fn dispatch(self: &Arc<Self>, request: Request) -> HttpResponse {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let span = request_span(id, &request);
        self.dispatch_in(id, request, span).await
    }

    /// [`Service::dispatch`] under the request's `span`, which gets the response status.
    async fn dispatch_in(self: &Arc<Self>, id: u64, request: Request, span: Span) -> HttpResponse {
        let response = self
            .handle_request(id, request, span.clone())
            .instrument(span.clone())
            .await;
        span.record("status", response.status);
        response
    }

    async fn handle_request(
        self: &Arc<Self>,
        id: u64,
        request: Request,
        span: Span,
    ) -> HttpResponse {
        tracing::info!("Got Request {id}");
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut guard = CancelOnDrop {
            cancelled: Arc::clone(&cancelled),
            armed: true,
        };
        let Ok(permit) = Arc::clone(&self.permits)
            .acquire_owned()
            .instrument(tracing::debug_span!("permit_wait"))
            .await
        else {
            guard.armed = false;
            return unavailable();
        };
        let service = Arc::clone(self);
        let flag = Arc::clone(&cancelled);
        // open from the hand-off until a blocking thread picks the request up
        let queued = tracing::debug_span!("spawn_blocking");
        let work = tokio::task::spawn_blocking(move || {
            drop(queued);
            let _span = span.entered();
            let _permit = permit;
            let interrupt: InterruptFn = Arc::new(move || {
                if flag.load(Ordering::Acquire) {
                    Err(thor::pathalgorithm::std_exception(
                        "Request was interrupted",
                    ))
                } else {
                    Ok(())
                }
            });
            let mut actor = service
                .actors
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop()
                .expect("a permit guarantees an actor");
            let draining = service.is_draining();
            let response = std::panic::catch_unwind(AssertUnwindSafe(|| {
                handle(
                    &mut actor,
                    &service.stats,
                    &request,
                    Some(interrupt),
                    draining,
                )
            }))
            .unwrap_or_else(|panic| {
                let what = panic
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "Unknown exception thrown".to_string());
                tracing::error!("500::{what} request_id={id}");
                actor.cleanup();
                actor.set_interrupts(None);
                let e = ValhallaError::new(199, &what);
                let mut api = proto::Api::default();
                HttpResponse {
                    status: 500,
                    headers: worker::service::error_headers(),
                    body: actor.backend().serialize_error(&e, &mut api),
                }
            });
            service
                .actors
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(actor);
            response
        });

        let joined = match self.config.timeout {
            Some(timeout) => {
                let Ok(joined) = tokio::time::timeout(timeout, work).await else {
                    tracing::warn!("504::Request timed out request_id={id}");
                    // the guard interrupts the work as it goes
                    return timed_out();
                };
                joined
            }
            None => work.await,
        };
        guard.armed = false;
        joined.unwrap_or_else(|_| unavailable())
    }

    /// Serves on `listener` until `shutdown` resolves, then drains and stops.
    ///
    /// # Errors
    /// Those of the listener.
    pub async fn serve(
        self: Arc<Self>,
        listener: TcpListener,
        shutdown: impl Future<Output = ()> + Send + 'static,
    ) -> std::io::Result<()> {
        let (stopped_tx, stopped_rx) = tokio::sync::oneshot::channel::<()>();
        let service = Arc::clone(&self);
        let drain = self.config.drain;
        let graceful = async move {
            shutdown.await;
            tracing::info!("draining for {}s", drain.as_secs());
            service.drain();
            tokio::time::sleep(drain).await;
            let _ = stopped_tx.send(());
        };
        let server = axum::serve(listener, self.router()).with_graceful_shutdown(graceful);
        let grace = self.config.shutdown;
        tokio::select! {
            r = server => r,
            () = async move {
                let _ = stopped_rx.await;
                tokio::time::sleep(grace).await;
            } => Ok(()),
        }
    }
}

async fn serve_request(
    State(service): State<Arc<Service>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    let request = Request::new(method.as_str(), uri.path(), uri.query(), content_type, body);
    let id = service.next_id.fetch_add(1, Ordering::Relaxed);
    let span = request_span(id, &request);
    #[cfg(feature = "otel")]
    crate::telemetry::set_remote_parent(&span, &headers);
    let response = service.dispatch_in(id, request, span.clone()).await;
    span.in_scope(|| tracing::debug_span!("response").in_scope(|| into_response(response)))
}

/// The span of one request; the handler records `action` and `format` once parsed, `status`
/// once answered.
fn request_span(id: u64, request: &Request) -> Span {
    tracing::info_span!(
        "request",
        request_id = id,
        method = %request.method,
        path = %request.path,
        action = tracing::field::Empty,
        format = tracing::field::Empty,
        status = tracing::field::Empty,
    )
}

fn into_response(r: HttpResponse) -> Response {
    let mut builder = Response::builder()
        .status(StatusCode::from_u16(r.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR));
    for (k, v) in &r.headers {
        if let (Ok(k), Ok(v)) = (
            HeaderName::try_from(k.as_str()),
            HeaderValue::try_from(v.as_str()),
        ) {
            builder = builder.header(k, v);
        }
    }
    builder
        .body(Body::from(r.body))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn plain(status: u16, reason: &str) -> HttpResponse {
    HttpResponse {
        status,
        headers: vec![
            (CORS.0.to_string(), CORS.1.to_string()),
            ("Content-type".to_string(), JSON_MIME.to_string()),
        ],
        body: reason.as_bytes().to_vec(),
    }
}

fn timed_out() -> HttpResponse {
    plain(504, "Gateway Time-out")
}

fn unavailable() -> HttpResponse {
    plain(503, "Service Unavailable")
}
