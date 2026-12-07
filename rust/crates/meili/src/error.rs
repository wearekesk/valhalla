//! The exceptions meili throws: `std::invalid_argument`, `std::runtime_error`,
//! `std::logic_error` and `valhalla_exception_t`.

/// A meili failure, by the C++ exception type it replaces.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// `std::invalid_argument`
    #[error("{0}")]
    InvalidArgument(String),
    /// `std::runtime_error`
    #[error("{0}")]
    Runtime(String),
    /// `std::logic_error`: a broken invariant of the search.
    #[error("{0}")]
    Logic(String),
    /// The interrupt callback asked to stop (C++: the callback throws).
    #[error("interrupted")]
    Interrupted,
    /// `valhalla_exception_t` (e.g. 443 when no measurement has candidates).
    #[error(transparent)]
    Valhalla(#[from] errors::ValhallaError),
}

pub type Result<T> = std::result::Result<T, Error>;

/// A meili error reaching a worker: `valhalla_exception_t` as is, the C++ `std::` exceptions as
/// the 499 the workers turn them into.
impl From<Error> for errors::ValhallaError {
    fn from(e: Error) -> Self {
        match e {
            Error::Valhalla(v) => v,
            other => Self::new(499, &other.to_string()),
        }
    }
}
