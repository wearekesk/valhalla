//! Errors the reader raises where C++ `GraphReader` throws.

use std::cell::RefCell;

use errors::ValhallaError;
use tile_store::StoreError;

/// A failure C++ reports by throwing out of `GraphReader`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReaderError {
    /// `valhalla_exception_t`, e.g. 446 when the remote tileset changed.
    #[error("{0}")]
    Valhalla(ValhallaError),
    /// `std::runtime_error`: a corrupt local tile, a bad configuration, a missing edge.
    #[error("{0}")]
    Runtime(String),
}

impl ReaderError {
    pub(crate) fn runtime(msg: impl Into<String>) -> Self {
        Self::Runtime(msg.into())
    }

    /// The Valhalla error code, when there is one.
    #[must_use]
    pub fn code(&self) -> Option<u32> {
        match self {
            Self::Valhalla(e) => Some(e.code),
            Self::Runtime(_) => None,
        }
    }
}

impl From<ValhallaError> for ReaderError {
    fn from(e: ValhallaError) -> Self {
        Self::Valhalla(e)
    }
}

impl From<StoreError> for ReaderError {
    fn from(e: StoreError) -> Self {
        match e.valhalla_code() {
            Some(code) => Self::Valhalla(ValhallaError::from_code(u32::from(code))),
            None => Self::Runtime(e.to_string()),
        }
    }
}

impl From<config::ConfigError> for ReaderError {
    fn from(e: config::ConfigError) -> Self {
        Self::Runtime(e.to_string())
    }
}

thread_local! {
    static LAST_ERROR: RefCell<Option<ReaderError>> = const { RefCell::new(None) };
}

/// Remembers an error swallowed by an `Option`-returning accessor on this thread.
pub(crate) fn record(e: ReaderError) {
    LAST_ERROR.with(|l| *l.borrow_mut() = Some(e));
}

/// Takes the last error that `GraphReader::get_graph_tile` (or any helper built on it) turned
/// into "no tile" on this thread. C++ throws these out of the request instead; a worker calls
/// this after a request to fail it the same way.
#[must_use]
pub fn take_last_error() -> Option<ReaderError> {
    LAST_ERROR.with(|l| l.borrow_mut().take())
}
