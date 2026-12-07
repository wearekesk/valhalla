// Valhalla midgard — Geometry primitives for the routing engine.
//
// This is the foundation crate: every other midgard module and most
// baldr/sif/thor modules depend on these types.
//
// Migrated from the C++ `valhalla/midgard/` module (~18 headers).

// --- Public modules ---
pub mod constants;
pub mod distance;
pub mod elevation_encoding;
pub mod encoding;
pub mod geometry;
pub mod gridded_data;
pub mod logging;
pub mod sequence;
pub mod tiling;
pub mod util;

// --- Re-export key types at crate root for convenience ---
//
// These mirror the C++ `using` aliases so consumers can write
// `valhalla_midgard::Point2` instead of `valhalla_midgard::geometry::point2::Point2`.

pub use geometry::aabb2::AABB2;
pub use geometry::point2::{Point2, Point2d, PointXY, Vector2};
pub use geometry::pointll::{GeoPoint, PointLL};
pub use geometry::{Ellipse, IntersectCase, LineSegment2, Polyline2, OBB2};
pub use sequence::Sequence;

// --- Re-export commonly used sub-modules ---
pub use distance::DistanceApproximator;
pub use encoding::{
    decode_shape5, decode_shape7, encode_shape5, encode_shape7, zigzag_decode_i32,
    zigzag_encode_i32, ShapeDecoder,
};
pub use tiling::{PointTileIndex, TileCoord, Tiles};

// --- Re-export sub-modules for direct path access (C++ style) ---
pub use encoding as encoded;
pub use geometry::aabb2;
pub use geometry::pointll;
pub use util::{clamp, equal, get_time, get_turn_degree, normalize_degrees, similar};

// --- Logging convenience ---
#[doc(hidden)]
pub use logging::{debug, error, info, trace, warn};
