//! Wave 1 (agent A2) baldr ports that do not touch the on-disk structs, the graph reader or the
//! tile caches. Each module names the upstream file it ports.

// Exact C++ ports rely on C++ conversion semantics (`static_cast` truncation, sign changes,
// integer to float), spelled as `as` casts in Rust.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::module_name_repetitions,
    clippy::similar_names
)]

pub mod admininfo;
mod attribute_keys;
pub mod attributes_controller;
pub mod compression_utils;
pub mod datetime;
pub mod double_bucket_queue;
pub mod edgetracker;
pub mod landmark;
pub mod merge;
pub mod openlr;
pub mod predictedspeeds;
pub mod signinfo;
pub mod streetname;
pub mod tilehierarchy;
pub mod time_info;
pub mod timedomain;
pub mod turn;
mod tzdata;
pub mod verbal_text_formatter;
