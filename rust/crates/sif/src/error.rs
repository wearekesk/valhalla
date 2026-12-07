//! Errors raised by sif: request errors with Valhalla codes and the C++ `std::` exceptions.

use errors::ValhallaError;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// `valhalla_exception_t`.
    #[error("{0}")]
    Valhalla(ValhallaError),
    /// `std::runtime_error`.
    #[error("{0}")]
    Runtime(String),
    /// `std::logic_error`.
    #[error("{0}")]
    Logic(String),
}

impl Error {
    pub(crate) fn runtime(msg: impl Into<String>) -> Self {
        Self::Runtime(msg.into())
    }
    pub(crate) fn logic(msg: impl Into<String>) -> Self {
        Self::Logic(msg.into())
    }
}

impl From<ValhallaError> for Error {
    fn from(e: ValhallaError) -> Self {
        Self::Valhalla(e)
    }
}

/// A sif error reaching a worker: `valhalla_exception_t` as is, the C++ `std::` exceptions as
/// the 499 the workers turn them into.
impl From<Error> for ValhallaError {
    fn from(e: Error) -> Self {
        match e {
            Error::Valhalla(v) => v,
            Error::Runtime(m) | Error::Logic(m) => Self::new(499, &m),
        }
    }
}

impl From<baldr::Error> for Error {
    fn from(e: baldr::Error) -> Self {
        match e {
            baldr::Error::Logic(m) => Self::Logic(m),
            baldr::Error::Runtime(m) => Self::Runtime(m),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
