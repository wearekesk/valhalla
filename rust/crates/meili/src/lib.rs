//! Valhalla meili: map matching (`valhalla/meili/*.h`, `src/meili/*.cc`).
//!
//! An HMM over candidate road positions per GPS measurement: candidates come from a per-bin
//! segment grid ([`candidate_search`]), emission costs from the squared projection distance,
//! transition costs from meili's own one-to-many Dijkstra ([`routing`]) between candidates, and
//! the most likely sequence from a lazy Viterbi search ([`viterbi_search`]) with top-k
//! alternatives ([`topk_search`]). [`map_matcher::MapMatcher::offline_match`] glues it
//! together and [`match_route`] turns the winning states into edge segments for thor.
//!
//! The C++ object graph (the matcher's cost models hold references to its search, top-k search
//! and state container) is mirrored with [`shared::Shared`] handles owned by the matcher; the
//! cost models get the running search's predecessors at call time instead of a back reference.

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
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::suboptimal_flops,
    clippy::struct_field_names,
    clippy::copy_iterator,
    clippy::items_after_statements,
    clippy::single_match_else
)]

pub mod candidate_search;
pub mod config;
pub mod emission_cost_model;
pub mod error;
pub mod geometry_helpers;
pub mod grid_range_query;
pub mod grid_traversal;
pub mod map_matcher;
pub mod map_matcher_factory;
pub mod match_result;
pub mod match_route;
pub mod measurement;
pub mod pbf;
pub mod priority_queue;
pub mod routing;
pub mod shared;
pub mod state;
pub mod stateid;
pub mod topk_search;
pub mod transition_cost_model;
pub mod viterbi_search;

pub use candidate_search::{CandidateGridQuery, CandidateQuery};
pub use config::Config;
pub use emission_cost_model::EmissionCostModel;
pub use error::{Error, Result};
pub use map_matcher::MapMatcher;
pub use map_matcher_factory::MapMatcherFactory;
pub use match_result::{
    EdgeSegment, K_INVALID_EDGE_INDEX, MatchResult, MatchResultType, MatchResults,
};
pub use match_route::{construct_route, merge_route};
pub use measurement::Measurement;
pub use routing::{Label, LabelSet, RoutePathIterator, find_shortest_path};
pub use state::{State, StateContainer};
pub use stateid::{K_INVALID_TIME, StateId};
pub use topk_search::TopKSearch;
pub use transition_cost_model::TransitionCostModel;
pub use viterbi_search::{IViterbiSearch, NaiveViterbiSearch, StateLabel, ViterbiSearch};
