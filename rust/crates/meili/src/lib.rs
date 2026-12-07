// Valhalla meili — Map matching for the Valhalla routing engine.
//
/// Map matching via Hidden Markov Model (HMM) + Viterbi algorithm.
//
// This crate ports the C++ `meili` module to Rust. Given a trace of GPS measurements,
// it finds the most likely path on the road network by:
//
// 1. **Candidate Search**: For each GPS point, find nearby graph edges within the GPS accuracy radius
// 2. **Emission Costs**: Score how well each GPS point matches each candidate edge (based on distance)
// 3. **Transition Costs**: Score how likely it is to travel between candidate edges (based on route distance)
// 4. **Viterbi Algorithm**: Find the most likely sequence of candidate edges through the HMM
// 5. **Route Construction**: Convert the best path into matched points and route segments
//
// # Example
//
// ```no_run
// use meili::{MapMatcher, Config};
// use baldr::GraphReader;
// use std::sync::Arc;
//
// # fn main() -> Result<(), Box<dyn std::error::Error>> {
// let graph_reader = Arc::new(GraphReader::new("path/to/tiles".into()));
// let matcher = MapMatcher::new(
//     Config::default(),
//     graph_reader,
//     None, // costing
//     10,   // travel mode (auto)
// );
// # Ok(())
// # }
// ```

// --- Public modules ---
pub mod candidate_search;
pub mod config;
pub mod emission_cost_model;
pub mod geometry_helpers;
pub mod grid_range_query;
pub mod grid_traversal;
pub mod map_matcher;
pub mod match_result;
pub mod measurement;
pub mod priority_queue;
pub mod routing;
pub mod state;
pub mod stateid;
pub mod topk_search;
pub mod transition_cost_model;
pub mod viterbi_search;

// --- Re-export key types at crate root for convenience ---

// Core data structures
pub use config::Config;
pub use map_matcher::{MapMatchResult, MapMatcher};
pub use match_result::{EdgeSegment, MatchResult, MatchResults, MatchType};
pub use measurement::{Location_Type, Measurement};
pub use state::StateContainer;
pub use stateid::{StateId, StateIdPair};

// Cost models
pub use emission_cost_model::EmissionCostModel;
pub use transition_cost_model::TransitionCostModel;

// Search
pub use topk_search::TopKSearch;
pub use viterbi_search::{IViterbiSearch, StateLabel, ViterbiSearch};

// Candidate search
pub use candidate_search::{CandidateGridQuery, CandidateQuery};

// Geometry
pub use geometry_helpers::{project_onto_segment, project_onto_shape};

// Grid
pub use grid_range_query::GridRangeQuery;
pub use grid_traversal::{GridCoord, GridTraversal};

// Routing
pub use routing::{Label, LabelSet, RoutePathIterator};

// Priority queue
pub use priority_queue::{PQItem, SPQueue};
