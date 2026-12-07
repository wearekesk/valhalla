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

pub mod autocost;
pub mod bicyclecost;
pub mod cost_constants;
pub mod costing;
pub mod dynamic_cost;
pub mod edge_label;
pub mod error;
pub mod hierarchy_limits;
pub mod json;
pub mod motorcyclecost;
pub mod motorscootercost;
pub mod nocost;
pub mod options_ext;
pub mod osrm_car_duration;
pub mod parse;
pub mod pedestriancost;
pub mod recost;
pub mod speed;
pub mod transitcost;
pub mod truckcost;

pub use cost_constants::{
    AvoidEdge, BicycleType, Cost, InternalTurn, PedestrianType, TravelMode, VehicleType,
};
pub use costing::{CostFactory, Costing};
pub use dynamic_cost::{CostPtr, DynamicCost, DynamicCostBase, ModeCosting, TransitionPredecessor};
pub use edge_label::{BDEdgeLabel, EdgeLabel, MMEdgeLabel, PathEdgeLabel};
pub use error::{Error, Result};
pub use options_ext::{CostingExt, OptionsExt};
pub use parse::{
    BaseCostingOptionsConfig, Warnings, costing_enum_name, costing_enum_parse,
    costing_type_mapping, parse_base_cost_options, parse_costing, parse_costing_options,
};
