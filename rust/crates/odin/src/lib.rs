//! Maneuver generation and narrative (port of `valhalla/odin`, `src/odin`).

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
    clippy::if_not_else,
    clippy::return_self_not_must_use,
    // conditions keep the C++ shape
    clippy::manual_range_contains,
    clippy::nonminimal_bool,
    clippy::collapsible_if,
    clippy::manual_abs_diff,
    clippy::explicit_counter_loop,
    clippy::map_unwrap_or,
    // field names follow the C++ members
    clippy::struct_field_names
)]

mod locales {
    include!(concat!(env!("OUT_DIR"), "/locales.rs"));
}

pub mod markup_formatter;
pub mod narrative_dictionary;
pub mod util;

pub use markup_formatter::MarkupFormatter;
pub use narrative_dictionary::NarrativeDictionary;
pub use util::get_locales;

pub mod enhanced_trip_path;
pub mod maneuver;
pub mod maneuvers_builder;
pub mod sign;
pub mod signs;
pub mod transit_route_info;

pub mod narrative_builder;
pub mod narrative_builder_factory;

pub use narrative_builder::NarrativeBuilder;
pub use narrative_builder_factory::{
    NarrativeBuilderFactory, form_verbal_alert_approach_instruction,
};

pub mod directions_builder;
pub mod worker;

pub use directions_builder::DirectionsBuilder;
pub use worker::OdinWorker;
