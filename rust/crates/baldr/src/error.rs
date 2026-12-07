/// Errors raised by baldr. Messages match the C++ exception texts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// A C++ `std::logic_error` (programming error or invalid argument).
    #[error("{0}")]
    Logic(String),
    /// A C++ `std::runtime_error`, including `std::out_of_range`.
    #[error("{0}")]
    Runtime(String),
}

impl Error {
    pub(crate) fn logic(msg: impl Into<String>) -> Self {
        Self::Logic(msg.into())
    }
    pub(crate) fn runtime(msg: impl Into<String>) -> Self {
        Self::Runtime(msg.into())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
