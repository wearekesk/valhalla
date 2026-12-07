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

impl From<baldr::Error> for Error {
    fn from(e: baldr::Error) -> Self {
        match e {
            baldr::Error::Logic(m) => Self::Logic(m),
            baldr::Error::Runtime(m) => Self::Runtime(m),
        }
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
