//! `valhalla/meili/map_matcher.h`, `src/meili/map_matcher.cc`: offline (whole trace) matching.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLockReadGuard};

use baldr::GraphId;
use graph_reader::{GraphReader, GraphTilePtr, Interrupt};
use midgard::PointLL;
use midgard::util::Projector;
use proto::Location;
use sif::{CostPtr, ModeCosting, TravelMode};

use crate::candidate_search::CandidateQuery;
use crate::config::Config;
use crate::emission_cost_model::EmissionCostModel;
use crate::error::{Error, Result};
use crate::geometry_helpers;
use crate::match_result::{EdgeSegment, MatchResult, MatchResults, edges_range, search};
use crate::match_route::{construct_route_in, merge_route};
use crate::measurement::Measurement;
use crate::pbf::{edge_ll, edges};
use crate::shared::Shared;
use crate::state::StateContainer;
use crate::stateid::StateId;
use crate::topk_search::TopKSearch;
use crate::transition_cost_model::TransitionCostModel;
use crate::viterbi_search::{IViterbiSearch, ViterbiSearch, search_path_vs};

/// `MAX_ACCUMULATED_COST`: the cost of a discontinuity.
const MAX_ACCUMULATED_COST: f32 = 99_999_999.0;

/// `ClockDistance(left, right)`: seconds between two measurements, -1 without times.
fn clock_distance(left: &Measurement, right: &Measurement) -> f32 {
    if right.epoch_time() < 0.0 || left.epoch_time() < 0.0 {
        -1.0
    } else {
        (right.epoch_time() - left.epoch_time()) as f32
    }
}

/// `Interpolation`: where an interpolated measurement lies on the route.
#[derive(Debug, Clone)]
struct Interpolation {
    projected: PointLL,
    edgeid: GraphId,
    sq_distance: f64,
    route_distance: f64,
    route_time: f64,
    edge_distance: f64,
    segment: usize,
}

impl Interpolation {
    fn sortcost(
        &self,
        emission_model: &EmissionCostModel,
        transition_model: &TransitionCostModel,
        gc_dist: f32,
        clk_dist: f32,
    ) -> f32 {
        let transition_cost = transition_model.calculate_transition_cost(
            0.0,
            self.route_distance as f32,
            gc_dist,
            self.route_time as f32,
            clk_dist,
        );
        let emission_cost = emission_model.calculate_emission_cost(self.sq_distance as f32);
        transition_cost + emission_cost
    }
}

/// `CreateMatchResult(measurement, state_id)`: unmatched (or matched without an edge).
fn create_match_result(measurement: &Measurement, state_id: StateId) -> MatchResult {
    MatchResult::new(
        *measurement.lnglat(),
        0.0,
        GraphId::INVALID,
        f64::from(-1.0f32),
        measurement.epoch_time(),
        state_id,
        measurement.is_break_point(),
    )
}

/// `CreateMatchResult(measurement, interp)`
fn create_interpolated_result(measurement: &Measurement, interp: &Interpolation) -> MatchResult {
    MatchResult::new(
        interp.projected,
        interp.sq_distance.sqrt(),
        interp.edgeid,
        interp.edge_distance,
        measurement.epoch_time(),
        StateId::default(),
        measurement.is_break_point(),
    )
}

/// A matched result on a candidate edge.
fn candidate_result(
    edge: &proto::PathEdge,
    edgeid: GraphId,
    distance_along: f64,
    measurement: &Measurement,
    state_id: StateId,
    begins_discontinuity: bool,
    ends_discontinuity: bool,
) -> MatchResult {
    let mut r = MatchResult::new(
        edge_ll(edge),
        edge.distance.sqrt(),
        edgeid,
        distance_along,
        measurement.epoch_time(),
        state_id,
        measurement.is_break_point(),
    );
    r.begins_discontinuity = begins_discontinuity;
    r.ends_discontinuity = ends_discontinuity;
    r
}

/// `path_t`: the edges of a sub path, for redundancy checks.
struct PathT {
    edges: Vec<u64>,
    e1: usize,
    e2: usize,
}

impl PathT {
    fn new(segments: &[EdgeSegment]) -> Self {
        let (edges, e1, e2) = edges_range(segments);
        Self { edges, e1, e2 }
    }

    fn core(&self) -> &[u64] {
        if self.e1 >= self.e2 {
            &[]
        } else {
            &self.edges[self.e1..self.e2]
        }
    }

    /// The iterator `std::search(e1, e2, p.e1, p.e2)` returns, as an index into `edges`.
    fn search_iter(&self, p: &PathT) -> usize {
        let needle = p.core();
        let pos = search(self.core(), needle);
        if pos == self.core().len() && !needle.is_empty() {
            self.e2
        } else {
            self.e1 + pos
        }
    }

    /// `operator!=`: neither contains the other.
    fn differs(&self, p: &PathT) -> bool {
        self.search_iter(p) == self.e2 && p.search_iter(self) == p.e2
    }

    /// `crosses`: the path uses one of the candidate's edges.
    fn crosses(&self, candidate: &Location) -> bool {
        edges(candidate)
            .iter()
            .any(|edge| self.edges.contains(&edge.graph_id))
    }
}

/// `MapMatcher`: matches whole traces with one costing.
pub struct MapMatcher {
    config: Config,
    graphreader: Arc<GraphReader>,
    candidatequery: Arc<dyn CandidateQuery>,
    mode_costing: ModeCosting,
    travelmode: TravelMode,
    interrupt: Option<Interrupt>,
    vs: ViterbiSearch,
    ts: TopKSearch,
    container: Shared<StateContainer>,
    emission_cost_model: Arc<EmissionCostModel>,
    transition_cost_model: Arc<TransitionCostModel>,
}

impl std::fmt::Debug for MapMatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapMatcher")
            .field("config", &self.config)
            .field("travelmode", &self.travelmode)
            .finish_non_exhaustive()
    }
}

impl MapMatcher {
    /// `MapMatcher(config, graphreader, candidatequery, mode_costing, travelmode)`.
    ///
    /// # Errors
    /// No costing for `travelmode`, or invalid cost model parameters.
    pub fn new(
        config: Config,
        graphreader: Arc<GraphReader>,
        candidatequery: Arc<dyn CandidateQuery>,
        mode_costing: ModeCosting,
        travelmode: TravelMode,
    ) -> Result<Self> {
        if mode_costing
            .get(travelmode.0 as usize)
            .and_then(Option::as_ref)
            .is_none()
        {
            return Err(Error::InvalidArgument(
                "no costing for the travel mode".into(),
            ));
        }
        let container = Shared::new(StateContainer::new());
        let ts = TopKSearch::new();
        let emission_cost_model = Arc::new(EmissionCostModel::from_config(
            container.clone(),
            &config.emission_cost,
        )?);
        let transition_cost_model = Arc::new(TransitionCostModel::from_config(
            Arc::clone(&graphreader),
            ts.initial_origins(),
            container.clone(),
            mode_costing.clone(),
            travelmode,
            &config.transition_cost,
        )?);
        let vs = ViterbiSearch::new(emission_cost_model.as_fn(), transition_cost_model.as_fn());
        Ok(Self {
            config,
            graphreader,
            candidatequery,
            mode_costing,
            travelmode,
            interrupt: None,
            vs,
            ts,
            container,
            emission_cost_model,
            transition_cost_model,
        })
    }

    /// `Clear`: forget the trace and reset the cost models top-k replaced.
    pub fn clear(&mut self) {
        self.vs.clear();
        self.vs
            .set_emission_cost_model(self.emission_cost_model.as_fn());
        self.vs
            .set_transition_cost_model(self.transition_cost_model.as_fn());
        self.ts.clear();
        self.container.borrow_mut().clear();
    }

    pub fn graphreader(&self) -> &Arc<GraphReader> {
        &self.graphreader
    }

    pub fn candidatequery(&self) -> &Arc<dyn CandidateQuery> {
        &self.candidatequery
    }

    /// `state_container()`: a read guard; do not hold it across [`MapMatcher::offline_match`].
    pub fn state_container(&self) -> RwLockReadGuard<'_, StateContainer> {
        self.container.borrow()
    }

    pub fn emission_cost_model(&self) -> &EmissionCostModel {
        &self.emission_cost_model
    }

    pub fn transition_cost_model(&self) -> &TransitionCostModel {
        &self.transition_cost_model
    }

    pub fn travelmode(&self) -> TravelMode {
        self.travelmode
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// `costing()`: the costing of the travel mode (checked in [`MapMatcher::new`]).
    pub fn costing(&self) -> &CostPtr {
        self.mode_costing[self.travelmode.0 as usize]
            .as_ref()
            .expect("checked in MapMatcher::new")
    }

    /// `set_interrupt`: also handed to the graph reader.
    pub fn set_interrupt(&mut self, interrupt: Option<Interrupt>) {
        self.graphreader.set_interrupt(interrupt.clone());
        self.interrupt = interrupt;
    }

    fn check_interrupt(&self) -> Result<()> {
        match &self.interrupt {
            Some(f) if f() => Err(Error::Interrupted),
            _ => Ok(()),
        }
    }

    fn check_model_error(&self) -> Result<()> {
        match self.transition_cost_model.take_error() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// `OfflineMatch`: up to `k` distinct matched paths, best first.
    ///
    /// # Errors
    /// `k == 0`; 443 when no measurement has a candidate; routing failures; interruption.
    pub fn offline_match(
        &mut self,
        measurements: &[Measurement],
        k: u32,
    ) -> Result<Vec<MatchResults>> {
        if k == 0 {
            return Err(Error::InvalidArgument(format!(
                "expect k to be positive but got {k}"
            )));
        }

        self.clear();
        self.check_interrupt()?;

        let mut best_paths: Vec<MatchResults> = Vec::with_capacity(k as usize);
        if measurements.is_empty() {
            best_paths.push(MatchResults::new(Vec::new(), Vec::new(), 0.0));
            return Ok(best_paths);
        }

        let mut found_discontinuity = false;
        let interpolated = self.append_measurements(measurements)?;

        if !self.container.borrow().has_minimum_candidates() {
            return Err(errors::ValhallaError::from_code(443).into());
        }

        self.check_interrupt()?;

        let size = self.container.borrow().size() as usize;
        let mut state_ids: Vec<StateId> = Vec::with_capacity(size);
        while best_paths.len() < k as usize && !found_discontinuity {
            // the states of the best path, latest first
            state_ids.clear();
            let mut accumulated_cost: f64 = 0.0;
            while state_ids.len() < size {
                let time = (size - state_ids.len() - 1) as u32;
                state_ids.extend(search_path_vs(&mut self.vs, time, false));
                self.check_model_error()?;
                let winner = self.vs.search_winner(time);
                self.check_model_error()?;
                if winner.is_valid() {
                    accumulated_cost += self.vs.accumulated_cost(winner);
                } else {
                    accumulated_cost += f64::from(MAX_ACCUMULATED_COST);
                    found_discontinuity = true;
                }
                if state_ids.len() < size {
                    found_discontinuity = true;
                    accumulated_cost += f64::from(MAX_ACCUMULATED_COST);
                }
            }

            // no alternatives with discontinuities
            if !best_paths.is_empty() && found_discontinuity {
                break;
            }

            let original_state_ids: Vec<StateId> = state_ids
                .iter()
                .rev()
                .map(|&s| self.ts.get_origin(s, s))
                .collect();

            let results = self.find_match_results(&original_state_ids);

            let mut best_path: Vec<MatchResult> = Vec::with_capacity(measurements.len());
            for time in 0..original_state_ids.len() {
                best_path.push(results[time]);
                let Some(interp) = interpolated.get(&(time as u32)) else {
                    continue;
                };
                let this_stateid = original_state_ids[time];
                let next_stateid = original_state_ids
                    .get(time + 1)
                    .copied()
                    .unwrap_or_default();
                let interpolated_results = self.interpolate_measurements(
                    interp,
                    this_stateid,
                    next_stateid,
                    &results[time],
                    results.get(time + 1),
                )?;
                best_path.extend(interpolated_results);
            }

            let segments = {
                let container = self.container.borrow();
                construct_route_in(&container, &self.graphreader, &best_path)?
            };
            let match_results = MatchResults::new(best_path, segments, accumulated_cost as f32);

            if !best_paths.iter().rev().any(|p| *p == match_results) {
                tracing::trace!("{match_results}");
                tracing::trace!("Result {}", best_paths.len());
                if tracing::enabled!(tracing::Level::TRACE) {
                    let container = self.container.borrow();
                    let features: Vec<String> = original_state_ids
                        .iter()
                        .map(|s| container.geojson_id(*s))
                        .collect();
                    tracing::trace!(
                        r#"{{"type":"FeatureCollection","features":[{}]}}"#,
                        features.join(",")
                    );
                }
                best_paths.push(match_results);
            }

            // RemoveRedundancies does not handle broken paths and the last path needs none
            if !found_discontinuity && best_paths.len() < k as usize {
                self.remove_redundancies(&original_state_ids, &results)?;
                self.ts.remove_path(&mut self.vs, &state_ids)?;
                self.vs.clear_search();
            }
        }

        if best_paths.is_empty() || best_paths.len() > k as usize {
            return Err(Error::Logic(format!(
                "got {} paths but k = {k}",
                best_paths.len()
            )));
        }
        Ok(best_paths)
    }

    /// `AppendMeasurements`: add the measurements to match and return the ones to interpolate,
    /// keyed by the time of the matched measurement before them.
    ///
    /// # Errors
    /// Candidate search failures.
    pub fn append_measurements(
        &mut self,
        measurements: &[Measurement],
    ) -> Result<HashMap<u32, Vec<Measurement>>> {
        let max_radius = self.config.candidate_search.max_search_radius_meters;
        let sq_max_search_radius = max_radius * max_radius;
        let interp = self.config.routing.interpolation_distance_meters;
        let sq_interpolation_distance = interp * interp;

        let mut interpolated: HashMap<u32, Vec<Measurement>> = HashMap::new();
        let mut last = 0usize;
        let mut time = self.append_measurement(&measurements[0], sq_max_search_radius)?;
        let mut interpolated_epoch_time: f64 = -1.0;
        for m in 1..measurements.len() {
            let sq_distance = measurements[last].distance_squared(&measurements[m]);
            if sq_interpolation_distance < sq_distance || m + 1 == measurements.len() {
                if interpolated_epoch_time != -1.0 {
                    let last_ll = *measurements[last].lnglat();
                    let m_ll = *measurements[m].lnglat();
                    let p = interpolated
                        .entry(time)
                        .or_default()
                        .last()
                        .map_or_else(PointLL::default, |b| b.lnglat().project(&last_ll, &m_ll));
                    if p.distance(&last_ll) / last_ll.distance(&m_ll) < f64::from(0.2f32) {
                        self.container
                            .borrow_mut()
                            .set_measurement_leave_time(time, interpolated_epoch_time);
                    }
                }
                time = self.append_measurement(&measurements[m], sq_max_search_radius)?;
                last = m;
                interpolated_epoch_time = -1.0;
            } else {
                interpolated
                    .entry(time)
                    .or_default()
                    .push(measurements[m].clone());
                interpolated_epoch_time = measurements[m].epoch_time();
            }
        }
        Ok(interpolated)
    }

    /// `AppendMeasurement`: a column with the measurement's candidates.
    fn append_measurement(
        &mut self,
        measurement: &Measurement,
        sq_max_search_radius: f32,
    ) -> Result<u32> {
        let sq_radius = sq_max_search_radius.min(
            measurement
                .sq_search_radius()
                .max(measurement.sq_gps_accuracy()),
        );
        let candidates = self.candidatequery.query(
            measurement.lnglat(),
            measurement.stop_type(),
            sq_radius,
            Some(self.costing()),
        )?;
        let mut container = self.container.borrow_mut();
        let time = container.append_measurement(measurement.clone());
        for candidate in candidates {
            let stateid = container.append_candidate(candidate)?;
            self.vs.add_state_id(stateid);
        }
        Ok(time)
    }

    /// `RemoveRedundancies`: drop candidates whose paths duplicate the winners'.
    fn remove_redundancies(&mut self, result: &[StateId], results: &[MatchResult]) -> Result<()> {
        if result.is_empty() {
            return Ok(());
        }
        let container_handle = self.container.clone();
        let container = container_handle.borrow();
        for left in 0..result.len() - 1 {
            let time = result[left].time();
            let left_used_candidate = container.state(result[left]);

            let mut paths_from_winner: HashMap<StateId, PathT> = HashMap::new();
            for right_candidate in container.column(time + 1) {
                let mut segments = Vec::new();
                if !self.ts.is_removed(right_candidate.stateid())
                    && merge_route(
                        left_used_candidate,
                        right_candidate,
                        &mut segments,
                        &results[time as usize + 1],
                    )?
                {
                    paths_from_winner.insert(right_candidate.stateid(), PathT::new(&segments));
                }
            }

            let mut right_uniques: HashSet<StateId> = HashSet::new();
            let mut redundancies: Vec<StateId> = Vec::new();
            for left_unused_candidate in container.column(time) {
                if left_used_candidate.stateid() == left_unused_candidate.stateid()
                    || self.ts.is_removed(left_unused_candidate.stateid())
                {
                    continue;
                }
                if !left_unused_candidate.routed() {
                    let model = self.vs.transition_cost_model();
                    model(
                        &self.vs,
                        left_unused_candidate.stateid(),
                        StateId::new(time + 1, 0),
                    );
                    self.check_model_error()?;
                }

                let mut found_unique = false;
                for right_candidate in container.column(time + 1) {
                    let mut segments = Vec::new();
                    if self.ts.is_removed(right_candidate.stateid())
                        || !merge_route(
                            left_unused_candidate,
                            right_candidate,
                            &mut segments,
                            &results[time as usize + 1],
                        )?
                    {
                        continue;
                    }
                    let path_from_loser = PathT::new(&segments);
                    let unique = match paths_from_winner.get(&right_candidate.stateid()) {
                        None => true,
                        Some(winner_path) => {
                            (path_from_loser.edges.is_empty()
                                && !winner_path.crosses(right_candidate.candidate()))
                                || winner_path.differs(&path_from_loser)
                        }
                    };
                    if unique {
                        found_unique = true;
                        right_uniques.insert(right_candidate.stateid());
                        break;
                    }
                }
                if !found_unique && !redundancies.contains(&left_unused_candidate.stateid()) {
                    redundancies.push(left_unused_candidate.stateid());
                }
            }

            for r in &redundancies {
                self.ts.remove_state_id(*r);
                self.vs.remove_state_id(*r);
            }

            // after the last pair some right candidates can go too
            if left == result.len() - 2 {
                let right_state_id = result[left + 1];
                redundancies.clear();
                for right_candidate in container.column(time + 1) {
                    if right_candidate.stateid() != right_state_id
                        && !right_uniques.contains(&right_candidate.stateid())
                    {
                        redundancies.push(right_candidate.stateid());
                    }
                }
                for r in &redundancies {
                    self.ts.remove_state_id(*r);
                    self.vs.remove_state_id(*r);
                }
            }
        }
        Ok(())
    }

    /// `FindMatchResults`
    fn find_match_results(&self, stateids: &[StateId]) -> Vec<MatchResult> {
        let container = self.container.borrow();
        (0..stateids.len())
            .map(|time| self.find_match_result(&container, stateids, time))
            .collect()
    }

    /// `FindMatchResult`: the result of the state at `time` from the routes on either side.
    fn find_match_result(
        &self,
        container: &StateContainer,
        stateids: &[StateId],
        time: usize,
    ) -> MatchResult {
        let reader = &self.graphreader;
        let state_id = stateids[time];
        let measurement = container.measurement(time as u32);
        if !state_id.is_valid() {
            return create_match_result(measurement, state_id);
        }

        let mut begins_discontinuity = false;
        let mut ends_discontinuity = false;

        // the last edge of the route into this state, looking further back past node-to-node
        // routes
        let mut prev_edge = GraphId::INVALID;
        let mut node_id = GraphId::INVALID;
        let mut t = time;
        while t > 0 && !prev_edge.is_valid() {
            let prev_state_id = stateids[t - 1];
            if !prev_state_id.is_valid() {
                if t == time {
                    ends_discontinuity = true;
                }
                break;
            }
            let prev_state = container.state(prev_state_id);
            let state = container.state(stateids[t]);
            let mut rbegin = prev_state.route_begin(state);
            if rbegin == prev_state.route_end() {
                break;
            }
            node_id = rbegin.get().nodeid();
            for label in rbegin.by_ref() {
                prev_edge = label.edgeid();
                if prev_edge.is_valid() {
                    break;
                }
            }
            t -= 1;
        }

        // the first edge of the route out of this state, looking further ahead past node-to-node
        // routes
        let mut next_edge = GraphId::INVALID;
        let mut t = time;
        while t + 1 < stateids.len() && !next_edge.is_valid() {
            let next_state_id = stateids[t + 1];
            if !next_state_id.is_valid() {
                if t == time {
                    begins_discontinuity = true;
                }
                break;
            }
            let next_state = container.state(next_state_id);
            let state = container.state(stateids[t]);
            let rbegin = state.route_begin(next_state);
            if rbegin == state.route_end() {
                break;
            }
            for label in rbegin {
                if label.nodeid().is_valid() {
                    node_id = label.nodeid();
                }
                if label.edgeid().is_valid() {
                    next_edge = label.edgeid();
                }
            }
            t += 1;
        }

        let state = container.state(state_id);
        let candidate_edges = edges(state.candidate());
        if !prev_edge.is_valid() && !next_edge.is_valid() {
            // no route on either side
            if !node_id.is_valid() {
                return create_match_result(measurement, state_id);
            }
            // a node to node route: any candidate edge will do
            let candidate = &candidate_edges[0];
            return candidate_result(
                candidate,
                GraphId::from_value(candidate.graph_id),
                candidate.percent_along,
                measurement,
                state_id,
                begins_discontinuity,
                ends_discontinuity,
            );
        }

        // which candidate edge did the routes use
        let mut tile: Option<GraphTilePtr> = None;
        for edge in candidate_edges {
            if edge.graph_id == prev_edge.value || edge.graph_id == next_edge.value {
                return candidate_result(
                    edge,
                    GraphId::from_value(edge.graph_id),
                    edge.percent_along,
                    measurement,
                    state_id,
                    begins_discontinuity,
                    ends_discontinuity,
                );
            }

            // other edges can only match at intersections
            if edge.percent_along > 0.0 && edge.percent_along < 1.0 {
                continue;
            }

            let candidate_nodes =
                reader.get_directed_edge_nodes_by_id(GraphId::from_value(edge.graph_id), &mut tile);
            let candidate_node = if edge.percent_along == 0.0 {
                candidate_nodes.0
            } else {
                candidate_nodes.1
            };

            let prev_de = reader.directededge(prev_edge, &mut tile);
            if prev_de
                .as_ref()
                .is_some_and(|de| de.endnode() == candidate_node)
            {
                return candidate_result(
                    edge,
                    prev_edge,
                    1.0,
                    measurement,
                    state_id,
                    begins_discontinuity,
                    ends_discontinuity,
                );
            }

            let next_opp_de = reader.get_opposing_edge(next_edge, &mut tile);
            if next_opp_de
                .as_ref()
                .is_some_and(|de| de.endnode() == candidate_node)
            {
                return candidate_result(
                    edge,
                    next_edge,
                    0.0,
                    measurement,
                    state_id,
                    begins_discontinuity,
                    ends_discontinuity,
                );
            }

            // snap at the same node on another level
            let transition_infos = [
                (prev_de, prev_edge, 1.0f32),
                (next_opp_de, next_edge, 0.0f32),
            ];
            for (target_de, target_edge_id, distance_along) in transition_infos {
                let Some(target_de) = target_de else {
                    continue;
                };
                if GraphId::from_value(edge.graph_id).level() == target_de.endnode().level() {
                    continue;
                }
                let end_node = target_de.endnode();
                // C++ indexes the node in whatever tile is held (tile->GetNodeTransitions)
                let transitions: Vec<GraphId> = tile
                    .as_ref()
                    .and_then(|t| {
                        let node = t.node(end_node.id() as usize).ok()?;
                        Some(
                            t.node_transitions(node)
                                .ok()?
                                .iter()
                                .map(baldr::NodeTransition::endnode)
                                .collect(),
                        )
                    })
                    .unwrap_or_default();
                for trans_end in transitions {
                    if trans_end.level() != candidate_node.level() {
                        continue;
                    }
                    tile = reader.get_graph_tile(trans_end);
                    if tile.is_none() || trans_end != candidate_node {
                        break;
                    }
                    return candidate_result(
                        edge,
                        target_edge_id,
                        f64::from(distance_along),
                        measurement,
                        state_id,
                        begins_discontinuity,
                        ends_discontinuity,
                    );
                }
            }
        }

        create_match_result(measurement, state_id)
    }

    /// `InterpolateMeasurement`: the route position with the lowest transition + emission cost.
    fn interpolate_measurement(
        &self,
        measurement: &Measurement,
        route: &[EdgeSegment],
        begin: usize,
        begin_source_offset: f32,
        match_measurement_distance: f32,
        match_measurement_time: f32,
        left_most_projected_point: &PointLL,
        right_most_projected_point: &PointLL,
    ) -> Option<Interpolation> {
        let mut tile: Option<GraphTilePtr> = None;
        let projector = Projector::new(measurement.lnglat());
        let mut segment_begin_route_distance = 0.0f32;
        let mut minimal_cost = f32::INFINITY;
        let mut best_interp: Option<Interpolation> = None;
        let end = route.len();

        for (idx, segment) in route.iter().enumerate().skip(begin) {
            let Some(directededge) = self.graphreader.directededge(segment.edgeid, &mut tile)
            else {
                continue;
            };
            let Some(t) = tile.as_ref() else {
                continue;
            };
            let Ok(edgeinfo) = t.edgeinfo(&directededge) else {
                continue;
            };
            let mut shape = edgeinfo.lazy_shape();
            if shape.empty() {
                continue;
            }

            let (mut projected_point, sq_distance, _, offset) =
                geometry_helpers::project(&projector, &mut shape, 0.0);
            let mut sq_distance = sq_distance as f32;
            let mut offset = offset as f32;
            if !directededge.forward() {
                offset = 1.0 - offset;
            }

            // clip to the match boundaries
            if idx == begin && offset < begin_source_offset {
                offset = begin_source_offset;
                sq_distance = projector.approx.distance_squared(left_most_projected_point) as f32;
                projected_point = *left_most_projected_point;
            }
            if idx == end - 1 && f64::from(offset) > segment.target {
                offset = segment.target as f32;
                sq_distance = projector
                    .approx
                    .distance_squared(right_most_projected_point)
                    as f32;
                projected_point = *right_most_projected_point;
            }

            let length = f64::from(directededge.length());
            let distance_to_segment_ends = (length * (f64::from(offset) - segment.source)).abs();
            let route_distance = f64::from(segment_begin_route_distance) + distance_to_segment_ends;
            let edge_percent = segment.target - segment.source;
            let route_time = f64::from(
                self.costing()
                    .edge_cost(&directededge, segment.edgeid, t)
                    .secs,
            ) * edge_percent;

            let interp = Interpolation {
                projected: projected_point,
                edgeid: segment.edgeid,
                sq_distance: f64::from(sq_distance),
                route_distance,
                route_time,
                edge_distance: f64::from(offset),
                segment: idx,
            };
            let cost = interp.sortcost(
                &self.emission_cost_model,
                &self.transition_cost_model,
                match_measurement_distance,
                match_measurement_time,
            );
            if cost < minimal_cost {
                minimal_cost = cost;
                best_interp = Some(interp);
            }

            // segments are assumed connected
            segment_begin_route_distance =
                (f64::from(segment_begin_route_distance) + length * edge_percent) as f32;
        }
        best_interp
    }

    /// `InterpolateMeasurements`: place the measurements between two states along their route.
    fn interpolate_measurements(
        &self,
        measurements: &[Measurement],
        stateid: StateId,
        next_stateid: StateId,
        first_result: &MatchResult,
        last_result: Option<&MatchResult>,
    ) -> Result<Vec<MatchResult>> {
        if measurements.is_empty() {
            return Ok(Vec::new());
        }

        let mut results = Vec::with_capacity(measurements.len());
        let last_result = match last_result {
            Some(r) if stateid.is_valid() && next_stateid.is_valid() => r,
            _ => {
                results.extend(
                    measurements
                        .iter()
                        .map(|m| create_match_result(m, StateId::default())),
                );
                return Ok(results);
            }
        };

        let container = self.container.borrow();
        let mut route = Vec::new();
        merge_route(
            container.state(stateid),
            container.state(next_stateid),
            &mut route,
            last_result,
        )?;

        let mut left_most_segment = 0usize;
        let mut left_most_offset = route.first().map_or(0.0, |s| s.source as f32);
        let mut left_most_projection = first_result.lnglat;
        for measurement in measurements {
            let match_measurement = container.measurement(stateid.time());
            let match_measurement_distance = measurement.distance(match_measurement);
            let match_measurement_time = clock_distance(measurement, match_measurement);

            let interp = self.interpolate_measurement(
                measurement,
                &route,
                left_most_segment,
                left_most_offset,
                match_measurement_distance,
                match_measurement_time,
                &left_most_projection,
                &last_result.lnglat,
            );

            match interp {
                Some(interp) if interp.edgeid.is_valid() => {
                    left_most_segment = interp.segment;
                    left_most_offset = interp.edge_distance as f32;
                    left_most_projection = interp.projected;
                    results.push(create_interpolated_result(measurement, &interp));
                }
                _ => results.push(create_match_result(measurement, StateId::default())),
            }
        }
        Ok(results)
    }
}
