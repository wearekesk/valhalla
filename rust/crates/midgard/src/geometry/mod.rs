// Geometry module re-exports for midgard.

pub mod aabb2;
pub mod ellipse;
pub mod linesegment2;
pub mod obb2;
pub mod point2;
pub mod pointll;
pub mod polyline2;

// Re-export key types at module level for convenience
pub use aabb2::AABB2;
pub use ellipse::{Ellipse, IntersectCase};
pub use linesegment2::LineSegment2;
pub use obb2::OBB2;
pub use point2::{FloatCoord, Point2, PointXY, Point2d, Vector2, Vector2Like};
pub use pointll::{GeoPoint, PointLL};
pub use polyline2::Polyline2;
