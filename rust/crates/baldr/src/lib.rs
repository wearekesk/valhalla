//! Valhalla baldr: graph identifiers, the frozen binary tile format and the tile view.
//!
//! Every on-disk struct is `#[repr(C)]` + `bytemuck::Pod`, built from `u64`/`u32` words whose
//! bitfields are declared with [`bitfield!`] in C++ declaration order.

// Integer/float conversions deliberately mirror the C++ implicit conversions and bitfield
// truncation, so the pedantic cast lints are off for the whole crate.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::doc_markdown,
    clippy::float_cmp,
    clippy::module_name_repetitions,
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
    clippy::return_self_not_must_use,
    clippy::similar_names,
    clippy::unreadable_literal
)]

pub mod bitfield;

pub mod access_restriction;
pub mod admin;
pub mod admin_info;
mod attribute_keys;
pub mod attributes_controller;
pub mod bounding_circle;
pub mod complex_restriction;
pub mod compression_utils;
pub mod conditional_speed_limit;
pub mod datetime;
pub mod directed_edge;
pub mod double_bucket_queue;
pub mod edge_info;
pub mod edge_tracker;
pub mod error;
pub mod graph_id;
pub mod graph_reader;
pub mod graph_tile;
pub mod graph_tile_header;
pub mod graphconstants;
pub mod landmark;
pub mod lane_connectivity;
pub mod merge;
pub mod node_info;
pub mod node_transition;
pub mod openlr;
pub mod predicted_speeds;
pub mod sign;
pub mod sign_info;
pub mod street_name;
pub mod tile_hierarchy;
pub mod time_domain;
pub mod time_info;
pub mod traffic_tile;
pub mod transit;
pub mod turn;
pub mod turn_lanes;
mod tzdata;
pub mod verbal_text_formatter;

pub use access_restriction::AccessRestriction;
pub use admin::Admin;
pub use admin_info::AdminInfo;
pub use attributes_controller::AttributesController;
pub use bounding_circle::DiscretizedBoundingCircle;
pub use complex_restriction::{ComplexRestriction, ComplexRestrictionRef, ComplexRestrictionView};
pub use conditional_speed_limit::ConditionalSpeedLimit;
pub use directed_edge::{DirectedEdge, DirectedEdgeExt};
pub use double_bucket_queue::DoubleBucketQueue;
pub use edge_info::{EdgeInfo, EdgeInfoInner, NameInfo};
pub use error::{Error, Result};
pub use graph_id::GraphId;
pub use graph_reader::{GraphTilePtr, LimitedGraphReader, TileEdge};
pub use graph_tile::{GraphTile, OneStops};
pub use graph_tile_header::GraphTileHeader;
pub use graphconstants::*;
pub use landmark::{Landmark, LandmarkType};
pub use lane_connectivity::LaneConnectivity;
pub use node_info::NodeInfo;
pub use node_transition::NodeTransition;
pub use sign::Sign;
pub use sign_info::SignInfo;
pub use tile_hierarchy::{InvalidLevel, TileHierarchy, TileLevel};
pub use time_domain::{ConditionalEvaluator, ConditionalTime, TimeDomain, TzConditionalEvaluator};
pub use time_info::TimeInfo;
pub use traffic_tile::{TrafficSpeed, TrafficTile, TrafficTileHeader};
pub use transit::{TransitDeparture, TransitRoute, TransitSchedule, TransitStop, TransitTransfer};
pub use turn::TurnType;
pub use turn_lanes::TurnLanes;
