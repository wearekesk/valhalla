pub mod constants;
pub mod directed_edge;
pub mod double_bucket_queue;
pub mod edge_info;
pub mod graph_id;
pub mod graph_tile;
pub mod node_info;
pub mod time_info;

// --- Re-export commonly-used types at crate root for convenience. ---
pub use constants::{K_INVALID_LABEL as kInvalidLabel, K_INVALID_RESTRICTION as kInvalidRestriction, RoadClass, Use};
pub use directed_edge::DirectedEdge;
pub use double_bucket_queue::DoubleBucketQueue;
pub use graph_id::GraphId;
pub use graph_tile::GraphTilePtr;
pub use time_info::{datetime::SysInfoCache, TimeInfo};

mod reader;
pub use reader::GraphReader;
mod tile_header;
pub mod wave1;
