//! The service side of `src/worker.cc`: response content types and headers (`fmt_to_mime`,
//! `to_response`), the request statistics an error leaves behind (the non-json half of
//! `serialize_error`), and `service_worker_t`'s statsd reporting.

use std::time::Instant;

use config::Config;
use errors::ValhallaError;
use proto::options::Format;
use proto::{Api, CodedDescription, Statistic, StatisticType};

use crate::conversions::options_action_enum_name;
use crate::statsd::StatsdClient;

pub const JSON_MIME: &str = "application/json;charset=utf-8";
pub const JS_MIME: &str = "application/javascript;charset=utf-8";
pub const PBF_MIME: &str = "application/x-protobuf";
pub const GPX_MIME: &str = "application/gpx+xml;charset=utf-8";
pub const TIFF_MIME: &str = "image/tiff";
pub const MVT_MIME: &str = "application/vnd.mapbox-vector-tile";

/// The `CORS` header every response carries.
pub const CORS: (&str, &str) = ("Access-Control-Allow-Origin", "*");
/// The `ATTACHMENT` header of gpx responses.
pub const ATTACHMENT: (&str, &str) = ("Content-Disposition", "attachment; filename=route.gpx");

/// `fmt_to_mime`
#[must_use]
pub fn fmt_to_mime(format: i32) -> &'static str {
    match Format::try_from(format) {
        Ok(Format::Gpx) => GPX_MIME,
        Ok(Format::Pbf) => PBF_MIME,
        Ok(Format::Geotiff) => TIFF_MIME,
        Ok(Format::Mvt) => MVT_MIME,
        _ => JSON_MIME,
    }
}

/// The headers of `to_response`: CORS, the content type of the request's format, the
/// additional ones and, for gpx, the attachment disposition.
#[must_use]
pub fn response_headers(api: &Api, additional: &[(String, String)]) -> Vec<(String, String)> {
    let format = api.options.as_ref().map_or(0, |o| o.format);
    let mut headers = vec![
        (CORS.0.to_string(), CORS.1.to_string()),
        ("Content-type".to_string(), fmt_to_mime(format).to_string()),
    ];
    for (k, v) in additional {
        // headers_t is a map, the first insert of a key wins
        if !headers.iter().any(|(hk, _)| hk == k) {
            headers.push((k.clone(), v.clone()));
        }
    }
    if format == Format::Gpx as i32 {
        headers.push((ATTACHMENT.0.to_string(), ATTACHMENT.1.to_string()));
    }
    headers
}

/// The headers of an error response: CORS and json.
#[must_use]
pub fn error_headers() -> Vec<(String, String)> {
    vec![
        (CORS.0.to_string(), CORS.1.to_string()),
        ("Content-type".to_string(), JSON_MIME.to_string()),
    ]
}

/// What `serialize_error` records in `api.info` besides the body: the error itself and a
/// `<action>.<warn|error>.<worker>.<statsd_key>` count.
pub fn record_error(exception: &ValhallaError, api: &mut Api) {
    let action = options_action_enum_name(api.options.as_ref().map_or(0, |o| o.action));
    let info = api.info.get_or_insert_with(Default::default);
    info.errors.push(CodedDescription {
        description: exception.message.clone(),
        code: u64::from(exception.code),
    });
    let code = exception.code;
    let worker = if code < 200 || (300..400).contains(&code) {
        ".loki."
    } else if (400..=500).contains(&code) {
        ".thor."
    } else {
        ".odin."
    };
    let level = if (500..600).contains(&exception.http_code) {
        ".error"
    } else {
        ".warn"
    };
    info.statistics.push(Statistic {
        key: format!("{action}{level}{worker}{}", exception.statsd_key),
        value: 1.0,
        frequency: 0.0,
        r#type: StatisticType::Count as i32,
    });
}

/// `service_worker_t`: statsd reporting of the statistics a request collected.
#[derive(Debug)]
pub struct ServiceWorker {
    name: String,
    statsd_client: Option<StatsdClient>,
}

impl ServiceWorker {
    /// A client is only made when the config has a `statsd` section.
    #[must_use]
    pub fn new(conf: &Config, service_name: &str) -> Self {
        Self {
            name: service_name.to_string(),
            statsd_client: conf.contains("statsd").then(|| StatsdClient::new(conf)),
        }
    }

    #[must_use]
    pub fn service_name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn statsd_client(&self) -> Option<&StatsdClient> {
        self.statsd_client.as_ref()
    }

    /// `cleanup`: sends the metrics to the statsd server.
    pub fn cleanup(&self) {
        if let Some(c) = &self.statsd_client {
            c.flush();
        }
    }

    /// `enqueue_statistics`: queues the request's statistics, and an `ok` count when it had no
    /// errors.
    pub fn enqueue_statistics(&self, api: &Api) {
        let Some(client) = &self.statsd_client else {
            return;
        };
        let Some(info) = api.info.as_ref() else {
            return;
        };
        if info.statistics.is_empty() {
            return;
        }
        for stat in &info.statistics {
            let frequency = if stat.frequency == 0.0 {
                1.0
            } else {
                stat.frequency
            };
            let rounded = stat.value + 0.5;
            match StatisticType::try_from(stat.r#type) {
                Ok(StatisticType::Count) => {
                    client.count(&stat.key, rounded as i32, frequency, &client.tags);
                }
                Ok(StatisticType::Gauge) => {
                    client.gauge(&stat.key, rounded as u32, frequency, &client.tags);
                }
                Ok(StatisticType::Timing) => {
                    client.timing(&stat.key, rounded as u32, frequency, &client.tags);
                }
                Ok(StatisticType::Set) => {
                    client.set(&stat.key, rounded as u32, frequency, &client.tags);
                }
                Err(_) => {}
            }
        }
        if info.errors.is_empty() {
            let action = options_action_enum_name(api.options.as_ref().map_or(0, |o| o.action));
            client.count(
                &format!("{action}.info.{}.ok", self.name),
                1,
                1.0,
                &client.tags,
            );
        }
    }

    /// The finishing half of `measure_scope_time`: records the latency since `start`.
    pub fn record_scope_time(&self, api: &mut Api, start: Instant) {
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        let action = options_action_enum_name(api.options.as_ref().map_or(0, |o| o.action));
        api.info
            .get_or_insert_with(Default::default)
            .statistics
            .push(Statistic {
                key: format!("{action}.info.{}.latency_ms", self.name),
                value: elapsed,
                frequency: 0.0,
                r#type: StatisticType::Timing as i32,
            });
    }

    /// `started`
    pub fn started(&self) {
        if let Some(c) = &self.statsd_client {
            c.count(
                &format!("none.info.{}.worker_started", self.name),
                1,
                1.0,
                &c.tags,
            );
        }
    }
}
