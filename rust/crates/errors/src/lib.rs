//! Project-specific error and warning codes, mirroring `valhalla/exceptions.h` and
//! `src/exceptions.cc`. Codes by range: 1xx loki/worker, 2xx odin, 3xx skadi, 4xx thor, 5xx tyr.

use std::fmt;

#[rustfmt::skip]
#[allow(clippy::needless_raw_string_hashes)]
mod tables;

use tables::{ERROR_CODES, WARNING_CODES};

struct ErrorDef {
    code: u32,
    message: &'static str,
    http_code: u32,
    http_message: &'static str,
    osrm_error: &'static str,
    statsd_key: &'static str,
}

/// `valhalla_exception_t`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ValhallaError {
    pub code: u32,
    pub message: String,
    pub http_code: u32,
    pub http_message: String,
    pub osrm_error: String,
    pub statsd_key: String,
}

impl ValhallaError {
    /// Looks up a predefined error by code. An unknown code yields code 0 and empty fields
    /// (C++ leaves them unset); `extra`, if non-empty, is appended as `": " + extra`.
    #[must_use]
    pub fn new(code: u32, extra: &str) -> Self {
        let mut e = ERROR_CODES
            .iter()
            .find(|d| d.code == code)
            .map_or_else(Self::default, |d| Self {
                code: d.code,
                message: d.message.to_owned(),
                http_code: d.http_code,
                http_message: d.http_message.to_owned(),
                osrm_error: d.osrm_error.to_owned(),
                statsd_key: d.statsd_key.to_owned(),
            });
        if !extra.is_empty() {
            e.message.push_str(": ");
            e.message.push_str(extra);
        }
        e
    }

    /// Shorthand for `new(code, "")`.
    #[must_use]
    pub fn from_code(code: u32) -> Self {
        Self::new(code, "")
    }

    /// The fully specified constructor.
    #[must_use]
    pub fn with_fields(
        code: u32,
        message: impl Into<String>,
        http_code: u32,
        http_message: impl Into<String>,
        osrm_error: impl Into<String>,
        statsd_key: impl Into<String>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            http_code,
            http_message: http_message.into(),
            osrm_error: osrm_error.into(),
            statsd_key: statsd_key.into(),
        }
    }

    /// `what()`.
    #[must_use]
    pub fn what(&self) -> &str {
        &self.message
    }

    /// True if `code` is one of the predefined error codes.
    #[must_use]
    pub fn is_known_code(code: u32) -> bool {
        ERROR_CODES.iter().any(|d| d.code == code)
    }

    /// All predefined error codes in table order.
    pub fn known_codes() -> impl Iterator<Item = u32> {
        ERROR_CODES.iter().map(|d| d.code)
    }
}

impl fmt::Display for ValhallaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ValhallaError {}

/// A request warning (`valhalla::Api.info.warnings[]`): `code` and `description`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub code: u32,
    pub description: String,
}

/// The warning `add_warning(api, code, extra)` would append: the hard-coded text followed
/// directly by `extra` (no separator). Unknown codes produce no warning.
#[must_use]
pub fn warning(code: u32, extra: &str) -> Option<Warning> {
    WARNING_CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(c, text)| Warning {
            code: *c,
            description: format!("{text}{extra}"),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_code() {
        let e = ValhallaError::from_code(171);
        assert_eq!(e.code, 171);
        assert_eq!(e.message, "No suitable edges near location");
        assert_eq!(e.http_code, 400);
        assert_eq!(e.http_message, "Bad Request");
        assert_eq!(
            e.osrm_error,
            r#"{"code":"NoSegment","message":"One of the supplied input coordinates could not snap to street segment."}"#
        );
        assert_eq!(e.statsd_key, "no_edges_near");
        assert_eq!(e.to_string(), e.message);
    }

    #[test]
    fn extra_appended() {
        let e = ValhallaError::new(106, "'route', 'locate'");
        assert_eq!(e.message, "Try any of: 'route', 'locate'");
        assert_eq!(e.http_code, 404);
        let e = ValhallaError::new(446, "");
        assert_eq!(
            e.message,
            "Remote tar file has changed, service is unavailable"
        );
        assert_eq!(e.http_code, 500);
        assert_eq!(e.statsd_key, "remote_tar_changed");
    }

    #[test]
    fn unknown_code() {
        let e = ValhallaError::new(9999, "x");
        assert_eq!(e.code, 0);
        assert_eq!(e.http_code, 0);
        assert_eq!(e.message, ": x");
        assert!(!ValhallaError::is_known_code(9999));
    }

    #[test]
    fn table_complete_and_unique() {
        let codes: Vec<u32> = ValhallaError::known_codes().collect();
        assert_eq!(codes.len(), 100);
        let mut sorted = codes.clone();
        sorted.dedup();
        assert_eq!(sorted.len(), codes.len());
        for c in codes {
            let e = ValhallaError::from_code(c);
            assert_eq!(e.code, c);
            assert!(matches!(e.http_code, 400 | 404 | 405 | 500 | 501 | 503));
        }
        assert_eq!(
            ValhallaError::from_code(102).http_message,
            "Service Unavailable"
        );
        assert_eq!(ValhallaError::from_code(141).http_code, 501);
    }

    #[test]
    fn warnings() {
        let w = warning(212, "foo").unwrap();
        assert_eq!(w.code, 212);
        assert_eq!(
            w.description,
            "Invalid layer name in exclude_layers array: foo"
        );
        let w = warning(101, "").unwrap();
        assert_eq!(
            w.description,
            r#"hov costing is deprecated, use "include_hov2" costing option instead"#
        );
        assert!(warning(500, "").is_none());
        assert!(warning(999, "").is_none());
    }
}
