//! Error type for the tile builder.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum MjolnirError {
    /// Mirrors a C++ `std::runtime_error` with its message.
    #[error("{0}")]
    Runtime(String),
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error(transparent)]
    Config(#[from] config::ConfigError),
}

impl From<midgard::MidgardError> for MjolnirError {
    fn from(e: midgard::MidgardError) -> Self {
        MjolnirError::Runtime(e.message().to_string())
    }
}

impl From<baldr::Error> for MjolnirError {
    fn from(e: baldr::Error) -> Self {
        MjolnirError::Runtime(e.to_string())
    }
}

impl MjolnirError {
    pub fn io(context: impl Into<String>, source: std::io::Error) -> Self {
        MjolnirError::Io {
            context: context.into(),
            source,
        }
    }
}

pub type Result<T> = std::result::Result<T, MjolnirError>;
