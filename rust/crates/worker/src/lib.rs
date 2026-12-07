//! Port of `valhalla/worker.h`, `src/worker.cc` and `src/proto_conversions.cc`: request parsing
//! (`ParseApi`) with every option, default, warning and error code, the enum string tables,
//! and the service helpers (content types, error statistics, statsd).
//!
//! `check_hierarchy_limits`/`parse_hierarchy_limits_from_config` live in `thor::worker`, the
//! json body of `serialize_error` in tyr.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::doc_markdown,
    clippy::missing_errors_doc,
    clippy::module_name_repetitions
)]

pub mod conversions;
pub mod locales;
pub mod parse;
pub mod pbf;
pub mod service;
pub mod statsd;

use errors::ValhallaError;
use proto::CodedDescription;

pub use parse::{
    HttpRequest, PBF_CONTENT_TYPE, from_json, parse_api, parse_api_action, parse_http_api,
};

/// An error of request handling: a `valhalla_exception_t`, or a C++ standard exception that
/// the caller turns into its own generic code (199 in loki, 599 in the one-shot CLI).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Valhalla(ValhallaError),
    Std(String),
}

impl Error {
    /// The `valhalla_exception_t` the caller reports: as is, or `{std_code, what()}`.
    #[must_use]
    pub fn into_valhalla(self, std_code: u32) -> ValhallaError {
        match self {
            Self::Valhalla(e) => e,
            Self::Std(what) => ValhallaError::new(std_code, &what),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Valhalla(e) => f.write_str(&e.message),
            Self::Std(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for Error {}

impl From<ValhallaError> for Error {
    fn from(e: ValhallaError) -> Self {
        Self::Valhalla(e)
    }
}

impl From<sif::Error> for Error {
    fn from(e: sif::Error) -> Self {
        match e {
            sif::Error::Valhalla(v) => Self::Valhalla(v),
            sif::Error::Runtime(m) | sif::Error::Logic(m) => Self::Std(m),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// `add_warning(api, code, extra)` on the request's warnings.
pub fn add_warning(warnings: &mut Vec<CodedDescription>, code: u32, extra: &str) {
    if let Some(w) = errors::warning(code, extra) {
        warnings.push(CodedDescription {
            description: w.description,
            code: u64::from(w.code),
        });
    }
}
