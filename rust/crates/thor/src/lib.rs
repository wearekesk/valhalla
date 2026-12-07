//! Valhalla thor: path algorithms. Ported in Wave 3 (see rust/docs/PARITY.md).

// Integer/float conversions deliberately mirror the C++ implicit conversions, so the pedantic
// cast lints are off for the whole crate.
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
    clippy::unreadable_literal,
    clippy::struct_excessive_bools,
    clippy::fn_params_excessive_bools,
    clippy::items_after_statements,
    clippy::suboptimal_flops,
    clippy::many_single_char_names,
    clippy::comparison_chain,
    clippy::implicit_hasher,
    clippy::manual_midpoint,
    clippy::single_match_else
)]

// agent C2: matrices, isochrones, dijkstras, expansion, optimizer, centroid
pub mod centroid;
pub mod costmatrix;
pub mod dijkstras;
pub mod expansion_action;
pub mod isochrone;
pub mod matrix_action;
pub mod matrixalgorithm;
pub mod optimized_route_action;
pub mod optimizer;
pub mod search_support;
pub mod timedistancebssmatrix;
pub mod timedistancematrix;
