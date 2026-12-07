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
    clippy::unreadable_literal,
    // the C++ arithmetic and constants are kept as they are
    clippy::many_single_char_names,
    clippy::manual_midpoint,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::unnecessary_min_or_max,
    clippy::struct_field_names,
    clippy::items_after_statements
)]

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

/// `TileHierarchy::levels().back()`: the level whose bins loki searches.
pub fn local_level() -> &'static baldr::TileLevel {
    baldr::TileHierarchy::levels()
        .last()
        .expect("the tile hierarchy has levels")
}
