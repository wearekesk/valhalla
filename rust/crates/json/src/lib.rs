//! JSON output with byte-for-byte parity to Valhalla's C++ serializers:
//! - [`writer::Writer`] / [`writer::WriterWrapper`]: rapidjson's compact `Writer` and Valhalla's
//!   `writer_wrapper_t` (Grisu2 doubles, `SetMaxDecimalPlaces`).
//! - [`value`]: the `baldr/json.h` DOM (`Map`, `Array`, `Fixed`, `Float`, `RawJson`).
//! - [`fmt`]: printf-style `%f` / `%e` / `%g` used by the DOM and by ptree number coercion.

pub mod dtoa;
pub mod fmt;
pub mod value;
pub mod writer;

pub use dtoa::{DEFAULT_MAX_DECIMAL_PLACES, dtoa};
pub use value::{Array, Fixed, Float, Map, RawJson, Value, array, map};
pub use writer::{WRITE_NAN_AND_INF_FLAG, Writer, WriterValue, WriterWrapper};
