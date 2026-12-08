//! Logging and tracing for `valhalla_service`: the stderr log of every tool, plus, with the
//! `otel` feature, an OpenTelemetry exporter of the request spans over OTLP http/protobuf.
//!
//! The exporter is off unless `httpd.service.otel.enabled` is true or an
//! `OTEL_EXPORTER_OTLP_ENDPOINT`/`OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` is set, and
//! `OTEL_SDK_DISABLED=true` or `OTEL_TRACES_EXPORTER=none` turn it off again. The standard
//! `OTEL_*` variables take precedence over the config block. See `docs/OBSERVABILITY.md`.

use config::Config;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{Layer as _, Registry};

/// The exported spans by default: the request span and its pipeline stages, which are at
/// debug level so that the plain log does not create them.
pub const DEFAULT_FILTER: &str = "info,service=debug,valhalla=debug";

/// The `httpd.service.otel` block.
#[derive(Debug, Clone, PartialEq)]
pub struct OtelSettings {
    /// `enabled`: export even without an `OTEL_EXPORTER_OTLP_*ENDPOINT` variable.
    pub enabled: bool,
    /// `endpoint`: the full OTLP/HTTP traces URL (`http://host:4318/v1/traces`), used when no
    /// endpoint variable is set.
    pub endpoint: Option<String>,
    /// `service_name`, used when `OTEL_SERVICE_NAME` is not set.
    pub service_name: String,
    /// `filter`: an `EnvFilter` directive for what is exported, independent of `RUST_LOG`. The
    /// default exports the request pipeline; add `graph_reader=debug,tile_store=debug` for tile
    /// cache misses and remote fetches.
    pub filter: String,
}

impl OtelSettings {
    /// The block of `config`, defaults for whatever is missing.
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        Self {
            enabled: config.get_or::<bool>("httpd.service.otel.enabled", false),
            endpoint: config
                .get_optional::<String>("httpd.service.otel.endpoint")
                .filter(|e| !e.is_empty()),
            service_name: config
                .get_or::<String>("httpd.service.otel.service_name", "valhalla".to_string()),
            filter: config
                .get_or::<String>("httpd.service.otel.filter", DEFAULT_FILTER.to_string()),
        }
    }

    /// Whether to export, with `env` standing in for the process environment.
    #[must_use]
    pub fn active(&self, env: impl Fn(&str) -> Option<String>) -> bool {
        let set = |k: &str| env(k).is_some_and(|v| !v.trim().is_empty());
        if env("OTEL_SDK_DISABLED").is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
            || env("OTEL_TRACES_EXPORTER").is_some_and(|v| v.trim().eq_ignore_ascii_case("none"))
        {
            return false;
        }
        self.enabled
            || set("OTEL_EXPORTER_OTLP_ENDPOINT")
            || set("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT")
    }
}

/// Keeps the exporter alive; dropping it flushes the spans not yet sent.
#[derive(Debug, Default)]
pub struct Telemetry {
    #[cfg(feature = "otel")]
    provider: Option<opentelemetry_sdk::trace::SdkTracerProvider>,
}

impl Drop for Telemetry {
    fn drop(&mut self) {
        #[cfg(feature = "otel")]
        if let Some(p) = self.provider.take()
            && let Err(e) = p.shutdown()
        {
            eprintln!("OpenTelemetry shutdown: {e}");
        }
    }
}

/// The stderr log, filtered by `RUST_LOG`, else `info`.
fn log_layer<S>() -> impl tracing_subscriber::Layer<S>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
}

/// Logs to stderr like every tool and, when `config` turns it on and the `otel` feature is
/// built, exports spans. Without the export the subscriber is the plain log.
#[must_use]
pub fn init(config: Option<&Config>) -> Telemetry {
    let settings = config
        .map(OtelSettings::from_config)
        .filter(|s| s.active(|k| std::env::var(k).ok()));
    if let Some(s) = settings {
        #[cfg(feature = "otel")]
        match otel::layer(&s) {
            Ok((layer, provider)) => {
                let _ = Registry::default().with(layer).with(log_layer()).try_init();
                tracing::info!("Exporting traces over OTLP/HTTP");
                return Telemetry {
                    provider: Some(provider),
                };
            }
            Err(e) => eprintln!("OpenTelemetry disabled: {e}"),
        }
        #[cfg(not(feature = "otel"))]
        {
            let _ = s;
            eprintln!("OpenTelemetry requested, but valhalla_service was built without `otel`");
        }
    }
    let _ = Registry::default().with(log_layer()).try_init();
    Telemetry::default()
}

#[cfg(feature = "otel")]
mod otel {
    use opentelemetry::trace::TracerProvider as _;
    use opentelemetry_otlp::{Protocol, WithExportConfig as _};
    use opentelemetry_sdk::Resource;
    use opentelemetry_sdk::propagation::TraceContextPropagator;
    use opentelemetry_sdk::trace::SdkTracerProvider;
    use tracing_subscriber::{EnvFilter, Layer, Registry};

    use super::OtelSettings;

    fn env_set(k: &str) -> bool {
        std::env::var(k).is_ok_and(|v| !v.trim().is_empty())
    }

    pub(super) fn layer(
        s: &OtelSettings,
    ) -> Result<(Box<dyn Layer<Registry> + Send + Sync>, SdkTracerProvider), String> {
        // https endpoints go through the same rustls + ring stack as remote tiles
        tile_store::tls::ensure_crypto_provider();
        let mut exporter = opentelemetry_otlp::SpanExporter::builder()
            .with_http()
            .with_protocol(Protocol::HttpBinary);
        if let Some(endpoint) = &s.endpoint
            && !env_set("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT")
            && !env_set("OTEL_EXPORTER_OTLP_ENDPOINT")
        {
            exporter = exporter.with_endpoint(endpoint.clone());
        }
        let exporter = exporter.build().map_err(|e| e.to_string())?;
        let mut resource = Resource::builder();
        if !env_set("OTEL_SERVICE_NAME") {
            resource = resource.with_service_name(s.service_name.clone());
        }
        let provider = SdkTracerProvider::builder()
            .with_batch_exporter(exporter)
            .with_resource(resource.build())
            .build();
        opentelemetry::global::set_text_map_propagator(TraceContextPropagator::new());
        let filter = EnvFilter::try_new(&s.filter).map_err(|e| format!("filter: {e}"))?;
        let layer = tracing_opentelemetry::layer()
            .with_tracer(provider.tracer("valhalla"))
            .with_filter(filter)
            .boxed();
        Ok((layer, provider))
    }
}

/// Makes the request span a child of the W3C `traceparent` of `headers` when spans are
/// exported.
#[cfg(feature = "otel")]
pub fn set_remote_parent(span: &tracing::Span, headers: &axum::http::HeaderMap) {
    use tracing_opentelemetry::OpenTelemetrySpanExt as _;
    struct Headers<'a>(&'a axum::http::HeaderMap);
    impl opentelemetry::propagation::Extractor for Headers<'_> {
        fn get(&self, key: &str) -> Option<&str> {
            self.0.get(key).and_then(|v| v.to_str().ok())
        }
        fn keys(&self) -> Vec<&str> {
            self.0.keys().map(axum::http::HeaderName::as_str).collect()
        }
    }
    if !headers.contains_key("traceparent") {
        return;
    }
    let cx = opentelemetry::global::get_text_map_propagator(|p| p.extract(&Headers(headers)));
    let _ = span.set_parent(cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otel_settings() {
        let c: Config = r#"{"httpd":{"service":{"otel":{"enabled":true,"endpoint":"http://c:4318/v1/traces"}}}}"#
            .parse()
            .unwrap();
        let s = OtelSettings::from_config(&c);
        assert!(s.enabled);
        assert_eq!(s.endpoint.as_deref(), Some("http://c:4318/v1/traces"));
        assert_eq!(s.service_name, "valhalla");
        assert_eq!(s.filter, DEFAULT_FILTER);
        assert!(s.active(|_| None));
        assert!(!s.active(|k| (k == "OTEL_SDK_DISABLED").then(|| "true".into())));
        assert!(!s.active(|k| (k == "OTEL_TRACES_EXPORTER").then(|| "none".into())));

        let off = OtelSettings::from_config(&"{}".parse().unwrap());
        assert!(!off.enabled);
        assert!(!off.active(|_| None));
        assert!(
            off.active(|k| (k == "OTEL_EXPORTER_OTLP_ENDPOINT").then(|| "http://c:4318".into()))
        );
        assert!(!off.active(|k| (k == "OTEL_EXPORTER_OTLP_ENDPOINT").then(String::new)));
    }
}
