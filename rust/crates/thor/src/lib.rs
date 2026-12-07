//! Valhalla thor: path algorithms (see rust/docs/PARITY.md).

// Integer/float conversions mirror the C++ implicit conversions, and ports keep the shape of
// the long C++ functions.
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
    clippy::module_name_repetitions,
    clippy::similar_names,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    clippy::struct_excessive_bools,
    clippy::unreadable_literal,
    clippy::items_after_statements,
    // branches keep the C++ order
    clippy::if_not_else,
    clippy::implicit_hasher
)]

pub mod alternates;
pub mod astarheuristic;
pub mod bidirectional_astar;
pub mod edgestatus;
pub mod map_matcher;
pub mod multimodal;
pub mod multimodal_astar;
pub mod pathalgorithm;
pub mod route_action;
pub mod route_matcher;
mod stdsort;
pub mod timedep_forward;
pub mod timedep_reverse;
pub mod trace_route_action;
pub mod triplegbuilder;
pub mod triplegbuilder_utils;
pub mod unidirectional_astar;
pub mod worker;
