//! Port of Valhalla's `midgard` module: geometry primitives, tiling, polyline encodings,
//! file backed sequences and logging.
//!
//! Floating point code mirrors the C++ precision of every intermediate (see
//! [`precision::Precision`]) so results match bit for bit where the C++ is deterministic.

#![allow(
    clippy::approx_constant,
    clippy::excessive_precision,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::module_name_repetitions,
    clippy::must_use_candidate,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::return_self_not_must_use,
    clippy::needless_range_loop,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::nonminimal_bool,
    clippy::upper_case_acronyms,
    clippy::doc_markdown,
    clippy::type_complexity,
    clippy::if_not_else,
    clippy::items_after_statements,
    clippy::implicit_hasher,
    // (a + b) / 2 rounds differently from f32::midpoint; the C++ arithmetic is kept
    clippy::manual_midpoint,
    clippy::naive_bytecount
)]

pub mod aabb2;
pub mod bg;
pub mod constants;
pub mod coord;
pub mod distanceapproximator;
pub mod elevation_encoding;
pub mod ellipse;
pub mod encoded;
pub mod error;
pub mod fast_hash;
pub mod filesystem_utils;
pub mod gridded_data;
pub mod linesegment2;
pub mod logging;
pub mod obb2;
pub mod point2;
pub mod point_tile_index;
pub mod pointll;
pub mod polyline2;
pub mod precision;
pub mod random;
pub mod sequence;
pub mod tiles;
pub mod util;
pub mod util_core;
pub mod vector2;

pub use aabb2::AABB2;
pub use coord::Coord;
pub use distanceapproximator::DistanceApproximator;
pub use ellipse::{Ellipse, IntersectCase};
pub use error::MidgardError;
pub use gridded_data::GriddedData;
pub use linesegment2::LineSegment2;
pub use obb2::OBB2;
pub use point_tile_index::PointTileIndex;
pub use point2::{Point2, Point2d, PointXY};
pub use pointll::{GeoPoint, INVALID_LL, PointLL};
pub use polyline2::Polyline2;
pub use precision::Precision;
pub use sequence::{MemMap, Sequence};
pub use tiles::{Neighbor, Tiles};
pub use util_core::{equal, similar};
pub use vector2::{Vector2, Vector2d, VectorXY};
