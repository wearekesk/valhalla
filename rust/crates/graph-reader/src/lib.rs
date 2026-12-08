//! `baldr::GraphReader` for the Rust port (`rust/docs/PLAN.md` §2.4): one thread-safe reader per
//! process, shared as `Arc<GraphReader>`, serving `Arc<GraphTile>`s from any `tile_store`
//! backend through the C++ tile caches, with live traffic attached to tiles from every source.
//! Also the reader-dependent parts of baldr: shortcut recovery, incidents, the connectivity map,
//! `edge_tracker::create` and `merge`.
//!
//! This is its own crate because `tile-store` depends on `baldr`, so `baldr` cannot hold the
//! reader.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::doc_markdown,
    clippy::module_name_repetitions,
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::float_cmp,
    clippy::similar_names,
    // ports keep the shape of long C++ functions
    clippy::too_many_lines
)]

pub mod connectivity_map;
pub mod cursor;
pub mod error;
pub mod incidents;
pub mod memory;
pub mod merge;
pub mod reader;
pub mod shortcut_recovery;

pub use baldr::graph_reader::{GraphTilePtr, LimitedGraphReader, TileEdge};
pub use connectivity_map::ConnectivityMap;
pub use cursor::TileCursor;
pub use error::{ReaderError, take_last_error};
pub use incidents::{IncidentWatcher, IncidentsTile};
pub use memory::MemorySource;
pub use reader::{AVERAGE_MM_TILE_SIZE, GraphReader, IncidentResult};
pub use shortcut_recovery::{ShortcutRecovery, recover_shortcut};
pub use tile_store::config::Interrupt;
