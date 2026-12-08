//! Valhalla mjolnir: OSM parsing and tile building.
//!
//! This crate holds the parsing half of the C++ `src/mjolnir`: the Lua-free tag transform
//! ([`tags`]), the OSM intermediate structs with the exact `.bin` layouts, the three-pass
//! [`pbfgraphparser`], build stages and statistics, and the admin / timezone database readers.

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
    clippy::missing_panics_doc,
    clippy::return_self_not_must_use,
    clippy::similar_names,
    clippy::unreadable_literal,
    clippy::too_many_lines,
    clippy::module_name_repetitions,
    // the parser mirrors the C++ state machine: many flags, short loop names, exact float compares
    clippy::struct_excessive_bools,
    clippy::many_single_char_names,
    clippy::float_cmp,
    clippy::type_complexity,
    clippy::manual_midpoint
)]

pub mod add_predicted_speeds;
pub mod areabuilder;
pub mod assign_speeds;
pub mod bssbuilder;
pub mod complexrestrictionbuilder;
pub mod connectivity;
pub mod cxx;
pub mod dataquality;
pub mod directededgebuilder;
pub mod edgeinfobuilder;
pub mod elevationbuilder;
pub mod error;
pub mod ferry_connections;
pub mod graphbuilder;
pub mod graphenhancer;
pub mod graphfilter;
pub mod graphtilebuilder;
pub mod graphvalidator;
pub mod hierarchybuilder;
pub mod landmarks;
pub mod linkclassification;
pub mod node_expander;
pub mod restrictionbuilder;
pub mod seq;
pub mod shortcutbuilder;
pub mod speed_assigner;
pub mod statistics;
pub mod tileutil;
pub mod way_edges_processor;

pub mod tags;

pub mod build_tile_set;
pub mod countryaccess;
pub mod hilbert;
pub mod idtable;
pub mod ingest_transit;
pub mod osmaccess;
pub mod timeparsing;
pub mod util;

pub mod osmaccessrestriction;
pub mod osmdata;
pub mod osmlinguistic;
pub mod osmnode;
pub mod osmnodelinguistic;
pub mod osmrestriction;
pub mod osmway;
pub mod refs;
pub mod servicedays;
pub mod uniquenames;

pub mod admin;
pub mod adminbuilder;
pub mod adminconstants;
pub mod fgb;
pub mod pbfadminparser;
pub mod spatialite;
pub mod sqlite;
pub mod timezonebuilder;

pub mod pbfgraphparser;

pub mod convert_transit;
pub mod query_transit;
pub mod transitbuilder;
pub mod validatetransit;

pub use error::{MjolnirError, Result};
