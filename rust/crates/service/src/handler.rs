//! One http request through an actor: what the loki, thor and odin `work` methods of the C++
//! service do between them, from `ParseApi(http_request)` to the response or the error.

use bytes::Bytes;
use config::Config;
use errors::ValhallaError;
use proto::Api;
use proto::options::Action;
use thor::pathalgorithm::InterruptFn;
use valhalla::Actor;
use worker::HttpRequest;
use worker::service::{ServiceWorker, error_headers, response_headers};

/// An http request as the service sees it.
#[derive(Debug, Clone, Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// The decoded query parameters in order.
    pub query: Vec<(String, String)>,
    pub content_type: Option<String>,
    pub body: Bytes,
}

impl Request {
    /// A request from its parts; `/tile/{z}/{x}/{y}` becomes `/tile` with the coordinates in
    /// the request's `tile` object (unless it already has one).
    #[must_use]
    pub fn new(
        method: &str,
        path: &str,
        raw_query: Option<&str>,
        content_type: Option<&str>,
        body: Bytes,
    ) -> Self {
        let query = raw_query.map_or_else(Vec::new, |q| {
            form_urlencoded::parse(q.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect()
        });
        let mut request = Self {
            method: method.to_string(),
            path: path.to_string(),
            query,
            content_type: content_type.map(str::to_string),
            body,
        };
        if let Some(xyz) = tile_path(path) {
            request.move_tile_into_json(xyz);
        }
        request
    }

    fn move_tile_into_json(&mut self, (z, x, y): (u32, u32, u32)) {
        self.path = "/tile".to_string();
        let json_param = self
            .query
            .iter()
            .position(|(k, v)| k == "json" && !v.is_empty());
        let text = match json_param {
            Some(i) => self.query[i].1.clone().into_bytes(),
            None => self.body.to_vec(),
        };
        let mut doc = if text.is_empty() {
            serde_json::Value::Object(serde_json::Map::new())
        } else {
            match serde_json::from_slice::<serde_json::Value>(&text) {
                Ok(doc) => doc,
                // left as is so parsing reports it
                Err(_) => return,
            }
        };
        if let Some(obj) = doc.as_object_mut() {
            obj.entry("tile")
                .or_insert_with(|| serde_json::json!({"z": z, "x": x, "y": y}));
        }
        let json = doc.to_string();
        match json_param {
            Some(i) => self.query[i].1 = json,
            None => self.body = Bytes::from(json.into_bytes()),
        }
    }

    fn http(&self) -> HttpRequest<'_> {
        HttpRequest {
            method: &self.method,
            path: &self.path,
            query: &self.query,
            content_type: self.content_type.as_deref(),
            body: &self.body,
        }
    }
}

/// `/tile/{z}/{x}/{y}`
fn tile_path(path: &str) -> Option<(u32, u32, u32)> {
    let mut parts = path.strip_prefix("/tile/")?.split('/');
    let z = parts.next()?.parse().ok()?;
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.trim_end_matches(".mvt").parse().ok()?;
    parts.next().is_none().then_some((z, x, y))
}

/// A response: status, headers and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// The statsd reporting of the three C++ workers: the last one a request reaches reports its
/// statistics and its `ok`.
#[derive(Debug)]
pub struct Stats {
    loki: ServiceWorker,
    thor: ServiceWorker,
    odin: ServiceWorker,
}

impl Stats {
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let stats = Self {
            loki: ServiceWorker::new(config, "loki"),
            thor: ServiceWorker::new(config, "thor"),
            odin: ServiceWorker::new(config, "odin"),
        };
        stats.loki.started();
        stats.thor.started();
        stats.odin.started();
        stats
    }

    /// The worker that answers `api`: the one whose code range an error is in, otherwise the
    /// last of the action's pipeline.
    fn last_worker(&self, api: &Api) -> &ServiceWorker {
        if let Some(e) = api.info.as_ref().and_then(|i| i.errors.last()) {
            let code = e.code;
            return if code < 200 || (300..400).contains(&code) {
                &self.loki
            } else if (400..=500).contains(&code) {
                &self.thor
            } else {
                &self.odin
            };
        }
        match Action::try_from(api.options.as_ref().map_or(0, |o| o.action)) {
            Ok(
                Action::Route
                | Action::OptimizedRoute
                | Action::TraceRoute
                | Action::Centroid
                | Action::Status,
            ) => &self.odin,
            Ok(
                Action::SourcesToTargets
                | Action::Isochrone
                | Action::TraceAttributes
                | Action::Expansion,
            ) => &self.thor,
            _ => &self.loki,
        }
    }

    /// `enqueue_statistics` and the flush of `cleanup`.
    pub fn report(&self, api: &Api) {
        let worker = self.last_worker(api);
        worker.enqueue_statistics(api);
        worker.cleanup();
    }
}

/// Handles one request with `actor`. `draining` makes `/status` fail with 102 as the C++
/// workers do while prime_server drains.
pub fn handle(
    actor: &mut Actor,
    stats: &Stats,
    request: &Request,
    interrupt: Option<InterruptFn>,
    draining: bool,
) -> HttpResponse {
    let mut api = Api::default();
    actor.set_interrupts(interrupt);
    let result = run(actor, request, &mut api, draining);
    actor.cleanup();
    actor.set_interrupts(None);

    let response = match result {
        Ok(body) => {
            let tile = api.options.as_ref().map_or(0, |o| o.action) == Action::Tile as i32;
            let extra: &[(String, String)] = if tile { actor.mvt_headers() } else { &[] };
            HttpResponse {
                status: 200,
                headers: response_headers(&api, extra),
                body,
            }
        }
        Err(e) => {
            if e.http_code >= 500 {
                tracing::error!("{}::{}", e.http_code, e.message);
            } else {
                tracing::warn!("{}::{}", e.http_code, e.message);
            }
            let body = actor.backend().serialize_error(&e, &mut api);
            HttpResponse {
                status: if e.http_code == 0 {
                    500
                } else {
                    u16::try_from(e.http_code).unwrap_or(500)
                },
                headers: error_headers(),
                body,
            }
        }
    };
    stats.report(&api);
    response
}

/// The parsed action and format on the current (request) span.
fn record_request(api: &Api) {
    let span = tracing::Span::current();
    if span.is_disabled() {
        return;
    }
    if let Some(o) = &api.options {
        if let Ok(a) = Action::try_from(o.action) {
            span.record("action", a.as_str_name());
        }
        if let Ok(f) = proto::options::Format::try_from(o.format) {
            span.record("format", f.as_str_name());
        }
    }
}

fn run(
    actor: &mut Actor,
    request: &Request,
    api: &mut Api,
    draining: bool,
) -> Result<Vec<u8>, ValhallaError> {
    tracing::debug_span!("parse_http_api")
        .in_scope(|| worker::parse_http_api(&request.http(), api))
        .map_err(|e| e.into_valhalla(199))?;
    let action = api.options.as_ref().map_or(0, |o| o.action);
    record_request(api);
    // check there is a valid action
    if !actor.action_allowed(action) {
        return Err(actor.action_error());
    }
    // a draining service tells its load balancer through the status
    if draining && action == Action::Status as i32 {
        return Err(ValhallaError::from_code(102));
    }
    actor.run(api)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_paths() {
        assert_eq!(tile_path("/tile/14/8425/5405"), Some((14, 8425, 5405)));
        assert_eq!(tile_path("/tile/14/8425/5405.mvt"), Some((14, 8425, 5405)));
        assert_eq!(tile_path("/tile/14/8425"), None);
        assert_eq!(tile_path("/tile"), None);
        let r = Request::new(
            "GET",
            "/tile/1/0/1",
            Some("json=%7B%22tile_options%22%3A%7B%7D%7D"),
            None,
            Bytes::new(),
        );
        assert_eq!(r.path, "/tile");
        let doc: serde_json::Value = serde_json::from_str(&r.query[0].1).unwrap();
        assert_eq!(doc["tile"], serde_json::json!({"z": 1, "x": 0, "y": 1}));
        let r = Request::new(
            "POST",
            "/tile/1/0/1",
            None,
            None,
            Bytes::from_static(br#"{"tile":{"z":2,"x":0,"y":0}}"#),
        );
        let doc: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(doc["tile"]["z"], 2);
    }
}
