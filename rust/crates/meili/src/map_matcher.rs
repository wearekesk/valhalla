// Valhalla meili — Main MapMatcher class for HMM-based map matching.
//
// Ported from `valhalla/meili/map_matcher.h` and `map_matcher.cc`.
//
/// MapMatcher — The main orchestrator for HMM-based map matching.
///
/// Takes a trace of GPS measurements and finds the most likely path on the road network.
/// Uses a Hidden Markov Model where:
/// - States: candidate edges near each GPS point
/// - Emission probability: how well the GPS point matches the edge (based on distance)
/// - Transition probability: how likely it is to travel between edges (based on route distance)
///
/// The Viterbi algorithm finds the most likely sequence of states (edges).
///
/// The C++ implementation also supports Top-K alternative matches, but the primary
/// implementation here focuses on the best match.
use std::sync::Arc;

use baldr::GraphReader;
use midgard::PointLL;
use proto::Location;
use sif::CostPtr;
use tracing::{debug, trace, warn};

use crate::candidate_search::{CandidateGridQuery, CandidateQuery};
use crate::config::Config;
use crate::emission_cost_model::EmissionCostModel;
use crate::match_result::{EdgeSegment, MatchResult, MatchResults, MatchType};
use crate::measurement::{Location_Type, Measurement};
use crate::state::StateContainer;
use crate::stateid::StateId;
use crate::topk_search::TopKSearch;
use crate::transition_cost_model::TransitionCostModel;
use crate::viterbi_search::{IViterbiSearch, StateLabel, ViterbiSearch};

/// Maximum accumulated cost (for invalid/discontinuous paths).
const MAX_ACCUMULATED_COST: f32 = 99_999_999.0;

/// Map matching result with route geometry.
#[derive(Debug)]
pub struct MapMatchResult {
    /// The match results (points + segments + score).
    pub match_results: MatchResults,
    /// Route shape as a sequence of coordinates.
    pub shape: Vec<PointLL>,
}

/// Main map matching class.
///
/// This is the facade that connects all components: candidate search, Viterbi search,
/// emission/transition cost models, and state management.
pub struct MapMatcher {
    /// Configuration.
    config: Config,
    /// Graph reader for tile access.
    graph_reader: Arc<GraphReader>,
    /// Candidate query for finding edge candidates.
    candidate_query: Arc<CandidateGridQuery>,
    /// Costing model.
    costing: Option<CostPtr>,
    /// Travel mode.
    travel_mode: i32,
    /// Viterbi search engine.
    viterbi_search: Arc<ViterbiSearch>,
    /// Top-K search for alternative paths.
    topk_search: Option<Arc<TopKSearch>>,
    /// State container (all HMM states).
    state_container: Arc<StateContainer>,
    /// Emission cost model.
    emission_cost_model: Arc<EmissionCostModel>,
    /// Transition cost model.
    transition_cost_model: Arc<TransitionCostModel>,
}

impl MapMatcher {
    /// Create a new map matcher.
    pub fn new(
        config: Config,
        graph_reader: Arc<GraphReader>,
        costing: Option<CostPtr>,
        travel_mode: i32,
    ) -> Self {
        let candidate_query = Arc::new(CandidateGridQuery::new(
            Arc::clone(&graph_reader),
            &config.candidate_search,
        ));

        let state_container = Arc::new(StateContainer::new());
        let emission_cost_model = Arc::new(EmissionCostModel::from_config(
            Arc::clone(&state_container),
            &config.emission_cost,
        ));

        // Create stub cost models — the full implementation would integrate with GraphReader
        let viterbi_search = Arc::new(ViterbiSearch::new(
            Box::new(move |stateid| emission_cost_model.calculate_for_state(stateid) as f32),
            Box::new(move |_lhs, _rhs| 0.0),
        ));

        let transition_cost_model = Arc::new(TransitionCostModel::from_config(
            Arc::clone(&graph_reader),
            Arc::clone(&viterbi_search),
            Arc::clone(&state_container),
            travel_mode,
            &config.transition_cost,
        ));

        Self {
            config,
            graph_reader,
            candidate_query,
            costing,
            travel_mode,
            viterbi_search,
            topk_search: None,
            state_container,
            emission_cost_model,
            transition_cost_model,
        }
    }

    /// Create from proto options.
    pub fn from_options(
        graph_reader: Arc<GraphReader>,
        options: &proto::Options,
    ) -> Result<Self, String> {
        let config = Config::default();

        // Extract costing from options
        let costing = if let Some(costing_msg) = options.costing.as_ref() {
            Some(CostPtr::from_proto_costing(costing_msg))
        } else if let Some(costing_type) = options.costing_type {
            Some(CostPtr::from_proto_type(costing_type))
        } else {
            Some(CostPtr::auto())
        };

        let travel_mode = options
            .costing_type
            .unwrap_or(proto::Options::Type::Auto as i32);

        Ok(Self::new(config, graph_reader, costing, travel_mode))
    }

    /// Clear all state.
    pub fn clear(&mut self) {
        self.state_container.clear();
        self.viterbi_search.clear();
    }

    /// Run map matching on a sequence of GPS measurements.
    ///
    /// This is the main entry point. It:
    /// 1. Appends measurements and finds candidates
    /// 2. Runs the Viterbi algorithm to find the best path
    /// 3. Constructs match results with route geometry
    ///
    /// # Arguments
    /// * `measurements` — Sequence of GPS points to match.
    ///
    /// # Returns
    /// MatchResults containing matched points, route segments, and score.
    ///
    /// # Panics
    /// If no candidates are found or the measurement sequence is invalid.
    pub fn offline_match(
        &mut self,
        measurements: Vec<Measurement>,
    ) -> Result<MatchResults, String> {
        if measurements.is_empty() {
            return Ok(MatchResults::new(Vec::new(), Vec::new(), 0.0));
        }

        // Clear previous state
        self.clear();

        // Append measurements and find candidates
        let _interpolated = self.append_measurements(&measurements);

        // Check minimum candidates
        if !self.state_container.has_minimum_candidates() {
            return Err("NoSegment: No edge candidates found for any GPS point".to_string());
        }

        debug!(
            measurements = measurements.len(),
            states = self.state_container.size(),
            "Map matching started"
        );

        // Run Viterbi search to find best path
        self.run_viterbi();

        // Find match results
        let results = self.find_match_results(&measurements);

        // Construct route segments
        let segments = self.construct_route(&results);

        // Calculate accumulated cost
        let score = self.calculate_score();

        debug!(
            matched_points = results.len(),
            segments = segments.len(),
            score = score,
            "Map matching completed"
        );

        Ok(MatchResults::new(results, segments, score))
    }

    /// Append measurements and find candidates for each.
    fn append_measurements(
        &mut self,
        measurements: &[Measurement],
    ) -> std::collections::HashMap<u32, Vec<Measurement>> {
        let sq_max_search_radius = self.config.candidate_search.max_search_radius_meters
            * self.config.candidate_search.max_search_radius_meters;
        let sq_interpolation_distance = self.config.routing.interpolation_distance_meters
            * self.config.routing.interpolation_distance_meters;

        let mut interpolated = std::collections::HashMap::new();
        let mut last_idx = 0;

        // Always match the first measurement
        self.append_measurement(&measurements[0], sq_max_search_radius);

        for m in 1..measurements.len() {
            let sq_distance = measurements[last_idx].distance_squared(&measurements[m]);

            // Always match the last measurement and if it's far enough away
            if sq_interpolation_distance < sq_distance || m == measurements.len() - 1 {
                // This one isn't interpolated
                self.append_measurement(&measurements[m], sq_max_search_radius);
                last_idx = m;
            } else {
                // This one is so close it will be interpolated
                interpolated
                    .entry(self.state_container.size() - 1)
                    .or_insert_with(Vec::new)
                    .push(measurements[m].clone());
            }
        }

        interpolated
    }

    /// Append a single measurement and find candidates.
    fn append_measurement(&mut self, measurement: &Measurement, sq_max_search_radius: f32) {
        // Determine search radius
        let sq_radius = sq_max_search_radius.min(
            measurement
                .sq_search_radius()
                .max(measurement.sq_gps_accuracy()),
        );

        // Find candidates
        let candidates = self.candidate_query.query(
            measurement.lnglat(),
            measurement.stop_type(),
            sq_radius,
            self.costing.as_ref(),
        );

        // Append measurement to container
        let time = self.state_container.append_measurement(measurement.clone());

        // Add candidates as states
        for candidate in candidates {
            let stateid = self.state_container.append_candidate(candidate);
            self.viterbi_search.add_state_id(stateid);
        }

        trace!(time, candidates = candidates.len(), "Appended measurement");
    }

    /// Run the Viterbi algorithm.
    fn run_viterbi(&mut self) {
        let num_times = self.state_container.size();
        if num_times < 2 {
            return;
        }

        // Add all states to Viterbi search
        for time in 0..num_times {
            let column = self.state_container.column(time);
            let states: Vec<StateId> = column.iter().map(|s| s.stateid()).collect();
            self.viterbi_search.add_column(states);
        }

        // Run Viterbi up to the last time
        self.viterbi_search.run(num_times - 1);
    }

    /// Find match results for each measurement.
    fn find_match_results(&self, measurements: &[Measurement]) -> Vec<MatchResult> {
        let num_times = self.state_container.size();
        let mut results = Vec::with_capacity(num_times as usize);

        // Get the best path from Viterbi search
        let path = self.viterbi_search.search_path(num_times - 1, false);

        for time in 0..num_times {
            if time >= path.len() as u32 {
                // No path for this time
                let measurement = self.state_container.measurement(time);
                results.push(MatchResult::unmatched(
                    *measurement.lnglat(),
                    measurement.epoch_time(),
                    measurement.is_break_point(),
                ));
                continue;
            }

            let stateid = path[time as usize];
            if !stateid.is_valid() {
                let measurement = self.state_container.measurement(time);
                results.push(MatchResult::unmatched(
                    *measurement.lnglat(),
                    measurement.epoch_time(),
                    measurement.is_break_point(),
                ));
                continue;
            }

            let state = self.state_container.state(stateid);
            let measurement = self.state_container.measurement(time);

            // Get the candidate edge info
            let candidate = state.candidate();
            if let Some(edge) = candidate.edges.first() {
                results.push(MatchResult {
                    lnglat: *measurement.lnglat(),
                    distance_from: edge.distance as f64,
                    edgeid: baldr::GraphId::from_u64(edge.graph_id),
                    distance_along: edge.percent_along,
                    epoch_time: measurement.epoch_time(),
                    stateid,
                    is_break_point: measurement.is_break_point(),
                    begins_discontinuity: false,
                    ends_discontinuity: false,
                    edge_index: time as usize,
                });
            } else {
                results.push(MatchResult::unmatched(
                    *measurement.lnglat(),
                    measurement.epoch_time(),
                    measurement.is_break_point(),
                ));
            }
        }

        results
    }

    /// Construct route segments from match results.
    fn construct_route(&self, results: &[MatchResult]) -> Vec<EdgeSegment> {
        let mut segments = Vec::new();

        for (i, result) in results.iter().enumerate() {
            if !result.edgeid.is_valid() {
                continue;
            }

            segments.push(EdgeSegment::new(
                result.edgeid,
                result.distance_along,
                result.distance_along,
                i as i32,
                i as i32,
                false,
            ));
        }

        // Deduplicate consecutive edges with the same ID
        segments.dedup_by_key(|s| s.edgeid);

        segments
    }

    /// Calculate the accumulated cost score.
    fn calculate_score(&self) -> f32 {
        // Get the best path and sum up costs
        let num_times = self.state_container.size();
        let path = self.viterbi_search.search_path(num_times - 1, false);

        let mut total_cost = 0.0;
        for stateid in path {
            if stateid.is_valid() {
                total_cost += self.viterbi_search.accumulated_cost(stateid);
            }
        }

        total_cost.min(MAX_ACCUMULATED_COST) as f32
    }

    /// Get the state container for inspection.
    pub fn state_container(&self) -> &StateContainer {
        &self.state_container
    }

    /// Get the configuration.
    pub fn config(&self) -> &Config {
        &self.config
    }
}

impl std::fmt::Debug for MapMatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapMatcher")
            .field("config", &self.config)
            .field("travel_mode", &self.travel_mode)
            .field("state_count", &self.state_container.size())
            .finish()
    }
}
