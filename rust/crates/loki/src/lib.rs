//! Valhalla loki: location correlation.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::doc_markdown,
    clippy::must_use_candidate,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::similar_names,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::module_name_repetitions,
    clippy::unreadable_literal
)]

pub mod geo;
pub mod graph;
pub mod linear_cost_factors;
pub mod mvt;
pub mod node_search;
pub mod pbf;
pub mod polygon_search;
pub mod reach;
pub mod search;
pub mod street_name;
pub mod tile;
pub mod worker;
