//! Error type standing in for the `std::exception` subclasses midgard throws.

use std::fmt;

/// Mirrors the C++ exception class thrown at the equivalent point.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidgardError {
    /// `std::invalid_argument`
    InvalidArgument(String),
    /// `std::runtime_error`
    Runtime(String),
    /// `std::logic_error`
    Logic(String),
}

impl MidgardError {
    pub fn message(&self) -> &str {
        match self {
            MidgardError::InvalidArgument(m)
            | MidgardError::Runtime(m)
            | MidgardError::Logic(m) => m,
        }
    }
}

impl fmt::Display for MidgardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for MidgardError {}
