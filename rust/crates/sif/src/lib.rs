//! Valhalla sif: the costing interface. The individual costing models build on
//! [`DynamicCostBase`] and implement [`DynamicCost`].

// Integer/float conversions deliberately mirror the C++ implicit conversions and bitfield
// truncation, so the pedantic cast lints are off for the whole crate.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::doc_markdown,
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
    clippy::return_self_not_must_use,
    clippy::similar_names,
    clippy::unreadable_literal
)]

pub mod cost_constants;
pub mod dynamic_cost;
pub mod edge_label;
pub mod hierarchy_limits;

pub use cost_constants::{AvoidEdge, BicycleType, Cost, InternalTurn, PedestrianType, TravelMode, VehicleType};
pub use dynamic_cost::{CostPtr, DynamicCost, DynamicCostBase, ModeCosting, TransitionPredecessor};
pub use edge_label::{BDEdgeLabel, EdgeLabel, MMEdgeLabel, PathEdgeLabel};
