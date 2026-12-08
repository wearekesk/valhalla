//! Port of `src/thor/costmatrix.cc` / `valhalla/thor/costmatrix.h`: the many-to-many
//! bidirectional matrix. One forward tree per source and one reverse tree per target expand in
//! lockstep (all targets, then all sources, per iteration) and connections are checked as edges
//! settle.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use baldr::datetime as dt;
use baldr::{
    DirectedEdge, DoubleBucketQueue, GraphId, GraphTile, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL,
    K_INVALID_RESTRICTION, K_NO_FLOW_MASK, K_TRUCK_ACCESS, LimitedGraphReader, NodeInfo, TimeInfo,
};
use config::Config;
use graph_reader::{GraphReader, TileCursor};
use midgard::PointLL;
use midgard::encoded::encode;
use midgard::util::trim_shape;
use proto::expansion::{EdgeStatus as ExpansionEdgeStatus, ExpansionType as ProtoExpansionType};
use proto::matrix::Algorithm;
use proto::{Api, HierarchyLimits, Location, Options, PathEdge, ShapeFormat};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_BIDIR_DIJKSTRA;
use sif::hierarchy_limits::{K_UNLIMITED_TRANSITIONS, stop_expanding_at};
use sif::recost::recost_forward;
use sif::{BDEdgeLabel, Cost, CostPtr, InternalTurn, ModeCosting, PathEdgeLabel, TravelMode};

use crate::astarheuristic::AStarHeuristic;
use crate::edgestatus::{EdgeSet, EdgeStatus};
use crate::matrixalgorithm::{K_MAX_COST, MatrixBase, reserve_pbf_arrays};
use crate::pathalgorithm::{
    ExpansionEvent, K_BUCKET_COUNT, K_INTERRUPT_ITERATIONS_INTERVAL, Result, TRAVEL_MODE_SENTINEL,
    correlated_edges, emit, make_time_info, path_edge_ll, std_error, std_exception,
    tile_gone_error,
};
use errors::ValhallaError;
use loki::pbf::OptionsExt;

const K_MAX_MATRIX_ITERATIONS: u32 = 2_000_000;
const K_MAX_THRESHOLD: i32 = i32::MAX;
const K_MAX_LOCATION_RESERVATION: u32 = 25;
const K_DEFAULT_MIN_ITERATIONS: u32 = 100;
const K_DEFAULT_MAX_ITERATIONS: u32 = 2800;
const K_DEFAULT_DIJKSTRA_DISTANCE: u32 = 0;

/// `kCostThresholdAutoDivisor`
pub const K_COST_THRESHOLD_AUTO_DIVISOR: f32 = 56.0;
/// `kCostThresholdBicycleDivisor`
pub const K_COST_THRESHOLD_BICYCLE_DIVISOR: f32 = 56.0;
/// `kCostThresholdPedestrianDivisor`
pub const K_COST_THRESHOLD_PEDESTRIAN_DIVISOR: f32 = 28.0;

/// `MATRIX_REV` / `MATRIX_FORW` as array indices.
const REV: usize = 0;
const FORW: usize = 1;

/// `is_super_trivial`
fn is_super_trivial(edge: &PathEdge, other_edges: &HashMap<u64, Vec<f64>>) -> bool {
    other_edges
        .get(&edge.graph_id)
        .is_some_and(|pcts| pcts.contains(&edge.percent_along))
}

/// `GetThreshold`
fn get_threshold(
    mode: TravelMode,
    label_count: u32,
    max_iterations: u32,
    min_iterations: u32,
) -> i32 {
    if mode == TravelMode::Drive {
        max_iterations.min(min_iterations.max(label_count / 3)) as i32
    } else {
        500
    }
}

/// `find_correlated_edge`
fn find_correlated_edge(location: &Location, edge_id: GraphId) -> Result<&PathEdge> {
    correlated_edges(location)
        .iter()
        .find(|e| e.graph_id == edge_id.value)
        .ok_or_else(|| std_exception("Could not find candidate edge used for label"))
}

/// `check_invariant_reverse_time`
fn check_invariant_reverse_time(options: &Options) -> bool {
    if options.date_time_type != proto::options::DateTimeType::Invariant as i32
        || options.sources.is_empty()
        || options.sources[0].date_time.is_empty()
    {
        return false;
    }
    options.sources[1..]
        .iter()
        .all(|s| s.date_time == options.sources[0].date_time)
}

/// `thor::BestCandidate`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BestCandidate {
    pub found: bool,
    pub edgeid: GraphId,
    pub opp_edgeid: GraphId,
    pub cost: Cost,
    pub distance: u32,
    pub max_iterations: u32,
}

impl BestCandidate {
    fn new(e1: GraphId, e2: GraphId, c: Cost, d: u32) -> Self {
        Self {
            found: false,
            edgeid: e1,
            opp_edgeid: e2,
            cost: c,
            distance: d,
            max_iterations: 0,
        }
    }

    fn update(&mut self, e1: GraphId, e2: GraphId, c: Cost, d: u32) {
        self.edgeid = e1;
        self.opp_edgeid = e2;
        self.cost = c;
        self.distance = d;
    }
}

/// `CostMatrix::LocationStatus`
#[derive(Debug, Clone)]
struct LocationStatus {
    threshold: i32,
    unfound_connections: HashSet<u32>,
}

/// `EdgeMetadata` with the status looked up by id.
#[derive(Debug, Clone, Copy)]
struct Meta<'a> {
    edge: &'a DirectedEdge,
    edge_id: GraphId,
}

/// `thor::CostMatrix`
pub struct CostMatrix {
    pub base: MatrixBase,
    max_reserved_labels_count: u32,
    max_reserved_locations_count: u32,
    check_reverse_connection: bool,
    min_iterations: u32,
    max_iterations: u32,
    dijkstra_distance: u32,
    access_mode: u32,
    mode: TravelMode,
    costing: Option<CostPtr>,
    locs_count: [u32; 2],
    locs_remaining: [u32; 2],
    current_pathdist_threshold: f32,
    locs_status: [Vec<LocationStatus>; 2],
    hierarchy_limits: [Vec<Vec<HierarchyLimits>>; 2],
    adjacency: [Vec<DoubleBucketQueue>; 2],
    edgelabel: [Vec<Vec<BDEdgeLabel>>; 2],
    edgestatus: [Vec<EdgeStatus>; 2],
    astar_heuristics: [Vec<AStarHeuristic>; 2],
    best_connection: Vec<BestCandidate>,
    ignore_hierarchy_limits: bool,
    targets: HashMap<u64, Vec<u32>>,
    sources: HashMap<u64, Vec<u32>>,
    tiles: TileCursor,
}

impl std::fmt::Debug for CostMatrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CostMatrix")
            .field("base", &self.base)
            .field("locs_count", &self.locs_count)
            .finish_non_exhaustive()
    }
}

impl Default for CostMatrix {
    fn default() -> Self {
        Self::new(&Config::default())
    }
}

impl CostMatrix {
    /// `CostMatrix(config)`: `config` is the `thor` section.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            base: MatrixBase::new(config),
            max_reserved_labels_count: config.get_or(
                "max_reserved_labels_count_bidir_dijkstras",
                K_INITIAL_EDGE_LABEL_COUNT_BIDIR_DIJKSTRA,
            ),
            max_reserved_locations_count: config.get_or(
                "costmatrix.max_reserved_locations",
                K_MAX_LOCATION_RESERVATION,
            ),
            check_reverse_connection: config.get_or("costmatrix.check_reverse_connection", true),
            min_iterations: config
                .get_or("costmatrix.min_iterations", K_DEFAULT_MIN_ITERATIONS)
                .max(1),
            max_iterations: config
                .get_or("costmatrix.max_iterations", K_DEFAULT_MAX_ITERATIONS)
                .max(1),
            dijkstra_distance: config
                .get_or("costmatrix.dijkstra_distance", K_DEFAULT_DIJKSTRA_DISTANCE),
            access_mode: u32::from(baldr::K_AUTO_ACCESS),
            mode: TravelMode::Drive,
            costing: None,
            locs_count: [0, 0],
            locs_remaining: [0, 0],
            current_pathdist_threshold: 0.0,
            locs_status: [Vec::new(), Vec::new()],
            hierarchy_limits: [Vec::new(), Vec::new()],
            adjacency: [Vec::new(), Vec::new()],
            edgelabel: [Vec::new(), Vec::new()],
            edgestatus: [Vec::new(), Vec::new()],
            astar_heuristics: [Vec::new(), Vec::new()],
            best_connection: Vec::new(),
            ignore_hierarchy_limits: false,
            targets: HashMap::new(),
            sources: HashMap::new(),
            tiles: TileCursor::default(),
        }
    }

    /// `name()`
    #[must_use]
    pub fn name(&self) -> &'static str {
        "costmatrix"
    }

    #[must_use]
    pub fn max_reserved_labels_count(&self) -> u32 {
        self.max_reserved_labels_count
    }

    #[must_use]
    pub fn max_reserved_locations_count(&self) -> u32 {
        self.max_reserved_locations_count
    }

    /// `locs_count_`: `[targets, sources]` of the last request.
    #[must_use]
    pub fn locs_count(&self) -> [u32; 2] {
        self.locs_count
    }

    /// Capacities of the per-location containers: `(edgelabel, astar_heuristics, adjacency,
    /// edgestatus)` for the reverse (`0`) or forward (`1`) trees.
    #[must_use]
    pub fn location_capacities(&self, is_fwd: usize) -> (usize, usize, usize, usize) {
        (
            self.edgelabel[is_fwd].capacity(),
            self.astar_heuristics[is_fwd].capacity(),
            self.adjacency[is_fwd].capacity(),
            self.edgestatus[is_fwd].capacity(),
        )
    }

    /// Label counts per location of the reverse (`0`) or forward (`1`) trees, and their capacities.
    #[must_use]
    pub fn edgelabel_sizes(&self, is_fwd: usize) -> Vec<(usize, usize)> {
        self.edgelabel[is_fwd]
            .iter()
            .map(|l| (l.len(), l.capacity()))
            .collect()
    }

    /// Drops the costing of the last request so that it can be changed in place.
    pub fn release_costing(&mut self) {
        self.costing = None;
    }

    /// `Clear`
    pub fn clear(&mut self) {
        if self.base.clear_reserved_memory {
            self.targets = HashMap::new();
        } else {
            self.targets.clear();
        }
        if self.check_reverse_connection {
            if self.base.clear_reserved_memory {
                self.sources = HashMap::new();
            } else {
                self.sources.clear();
            }
        }

        let label_reservation = if self.base.clear_reserved_memory {
            0
        } else {
            self.max_reserved_labels_count as usize
        };
        let locs_reservation = if self.base.clear_reserved_memory {
            0
        } else {
            self.max_reserved_locations_count
        };
        for is_fwd in [FORW, REV] {
            if self.locs_count[is_fwd] > locs_reservation {
                let n = locs_reservation as usize;
                self.edgelabel[is_fwd].truncate(n);
                self.edgelabel[is_fwd].shrink_to_fit();
                self.adjacency[is_fwd].truncate(n);
                self.adjacency[is_fwd].shrink_to_fit();
                self.edgestatus[is_fwd].truncate(n);
                self.edgestatus[is_fwd].shrink_to_fit();
                self.astar_heuristics[is_fwd].truncate(n);
                self.astar_heuristics[is_fwd].shrink_to_fit();
            }
            for iter in &mut self.edgelabel[is_fwd] {
                if iter.len() > label_reservation {
                    iter.truncate(label_reservation);
                    iter.shrink_to_fit();
                }
                iter.clear();
            }
            for iter in &mut self.edgestatus[is_fwd] {
                iter.clear();
            }
            for iter in &mut self.adjacency[is_fwd] {
                iter.clear();
            }
            self.hierarchy_limits[is_fwd].clear();
            self.locs_status[is_fwd].clear();
            self.astar_heuristics[is_fwd].clear();
        }
        self.best_connection.clear();
        self.tiles.clear();
        self.base.not_thru_pruning = true;
        self.ignore_hierarchy_limits = false;
        self.costing = None;
    }

    fn costing(&self) -> Result<CostPtr> {
        self.costing
            .clone()
            .ok_or_else(|| std_exception("No costing"))
    }

    /// `SourceToTarget`: fills `request.matrix`; false if a connection was not found.
    pub fn source_to_target(
        &mut self,
        request: &mut Api,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        max_matrix_distance: f32,
    ) -> Result<bool> {
        request
            .matrix
            .get_or_insert_with(Default::default)
            .algorithm = Algorithm::CostMatrix as i32;
        let options = request.options.get_or_insert_with(Options::default);
        let invariant = options.date_time_type == proto::options::DateTimeType::Invariant as i32;

        self.mode = mode;
        let costing = mode_costing
            .get(mode.0 as usize)
            .and_then(Clone::clone)
            .ok_or_else(|| std_exception("No costing for travel mode"))?;
        self.access_mode = costing.access_mode();
        self.costing = Some(costing.clone());

        self.current_pathdist_threshold = max_matrix_distance / 2.0;

        let time_infos: Vec<TimeInfo> = options
            .sources
            .iter_mut()
            .map(|s| make_time_info(s, reader))
            .collect();

        let mut reverse_time_info = TimeInfo::invalid();
        if check_invariant_reverse_time(options)
            && time_infos
                .iter()
                .all(|ti| ti.valid && ti.unix_time == time_infos[0].unix_time)
        {
            reverse_time_info = time_infos[0];
        }

        let options = request.options.clone().unwrap_or_default();
        let matrix = request.matrix.clone().unwrap_or_default();
        self.initialize(&options.sources, &options.targets, &matrix)?;

        self.set_sources(reader, &options.sources, &time_infos, &options.targets)?;
        self.set_targets(
            reader,
            &options.targets,
            &reverse_time_info,
            &options.sources,
        )?;

        let mut n: u32 = 0;
        let mut interrupt_n: usize = 0;
        loop {
            for i in 0..self.locs_count[REV] {
                let iu = i as usize;
                if self.locs_status[REV][iu].threshold > 0 {
                    self.locs_status[REV][iu].threshold -= 1;
                    self.expand(false, i, n, reader, &options, &reverse_time_info, invariant)?;
                    if self.locs_status[REV][iu].threshold == 0 {
                        for source in 0..self.locs_count[FORW] as usize {
                            let status = &mut self.locs_status[FORW][source];
                            if status.unfound_connections.remove(&i)
                                && status.unfound_connections.is_empty()
                                && status.threshold > 0
                            {
                                status.threshold = -1;
                                if self.locs_remaining[FORW] > 0 {
                                    self.locs_remaining[FORW] -= 1;
                                }
                            }
                        }
                        self.locs_status[REV][iu].threshold = -1;
                        if self.locs_remaining[REV] > 0 {
                            self.locs_remaining[REV] -= 1;
                        }
                    }
                }
            }

            for i in 0..self.locs_count[FORW] {
                let iu = i as usize;
                if self.locs_status[FORW][iu].threshold > 0 {
                    self.locs_status[FORW][iu].threshold -= 1;
                    self.expand(true, i, n, reader, &options, &time_infos[iu], invariant)?;
                    if self.locs_status[FORW][iu].threshold == 0 {
                        for target in 0..self.locs_count[REV] as usize {
                            let status = &mut self.locs_status[REV][target];
                            if status.unfound_connections.remove(&i)
                                && status.unfound_connections.is_empty()
                                && status.threshold > 0
                            {
                                status.threshold = -1;
                                if self.locs_remaining[REV] > 0 {
                                    self.locs_remaining[REV] -= 1;
                                }
                            }
                        }
                        self.locs_status[FORW][iu].threshold = -1;
                        if self.locs_remaining[FORW] > 0 {
                            self.locs_remaining[FORW] -= 1;
                        }
                    }
                }
            }

            if self.locs_remaining[FORW] == 0 && self.locs_remaining[REV] == 0 {
                tracing::debug!("SourceToTarget iterations: n = {n}");
                break;
            }

            if n >= K_MAX_MATRIX_ITERATIONS {
                return Err(ValhallaError::from_code(430));
            }
            if self.base.interrupt.is_some() {
                let check = interrupt_n.is_multiple_of(K_INTERRUPT_ITERATIONS_INTERVAL);
                interrupt_n = interrupt_n.wrapping_add(1);
                if check {
                    self.base.check_interrupt()?;
                }
            }
            n += 1;
        }

        let verbose = options.verbose();
        let pass = costing.pass();
        {
            let matrix = request.matrix.get_or_insert_with(Default::default);
            reserve_pbf_arrays(matrix, self.best_connection.len(), verbose, pass);
        }

        let mut connection_failed = false;
        let target_count = options.targets.len().max(1);
        for connection_idx in 0..self.best_connection.len() {
            let mut best_connection = self.best_connection[connection_idx];
            if pass > 0
                && !request
                    .matrix
                    .as_ref()
                    .is_some_and(|m| m.second_pass.get(connection_idx).copied().unwrap_or(false))
            {
                continue;
            }
            let target_idx = (connection_idx % target_count) as u32;
            let source_idx = (connection_idx / target_count) as u32;

            let shape = self.recost_form_path(
                reader,
                &mut best_connection,
                request,
                source_idx,
                target_idx,
                connection_idx,
                &time_infos[source_idx as usize],
                invariant,
            )?;

            let time = best_connection.cost.secs;
            let matrix = request.matrix.get_or_insert_with(Default::default);
            if time < K_MAX_COST && verbose {
                let out_tz = match self.edgelabel[REV][target_idx as usize].first() {
                    None => 0,
                    Some(l) => reader.get_timezone_from_edge(l.edgeid(), &mut None),
                };
                let dt_info = dt::offset_date(
                    &options.sources[source_idx as usize].date_time,
                    time_infos[source_idx as usize].timezone_index as u32,
                    out_tz,
                    time,
                );
                matrix.date_times[connection_idx] = dt_info.date_time;
                matrix.time_zone_offsets[connection_idx] = dt_info.time_zone_offset;
                matrix.time_zone_names[connection_idx] = dt_info.time_zone_name;
            } else if time == K_MAX_COST {
                matrix.second_pass[connection_idx] = true;
                connection_failed = true;
            }

            matrix.from_indices[connection_idx] = source_idx;
            matrix.to_indices[connection_idx] = target_idx;
            matrix.distances[connection_idx] = best_connection.distance;
            matrix.times[connection_idx] = time;
            matrix.costs[connection_idx] = best_connection.cost.cost;
            matrix.shapes[connection_idx] = shape;
        }

        Ok(!connection_failed)
    }

    /// `Initialize`
    fn initialize(
        &mut self,
        source_locations: &[Location],
        target_locations: &[Location],
        matrix: &proto::Matrix,
    ) -> Result<()> {
        let costing = self.costing()?;
        self.locs_count[FORW] = source_locations.len() as u32;
        self.locs_count[REV] = target_locations.len() as u32;
        self.astar_heuristics[FORW].resize(target_locations.len(), AStarHeuristic::default());
        self.astar_heuristics[REV].resize(source_locations.len(), AStarHeuristic::default());

        let hlimits: Vec<HierarchyLimits> = costing.base().hierarchy_limits().to_vec();
        self.ignore_hierarchy_limits = hlimits
            .iter()
            .all(|l| l.max_up_transitions == K_UNLIMITED_TRANSITIONS);

        let bucketsize = costing.unit_size();
        let range = K_BUCKET_COUNT.wrapping_mul(bucketsize) as f32;

        for is_fwd in [FORW, REV] {
            let count = self.locs_count[is_fwd] as usize;
            let other_count = self.locs_count[1 - is_fwd] as usize;
            let locations = if is_fwd == FORW {
                source_locations
            } else {
                target_locations
            };
            let other_locations = if is_fwd == FORW {
                target_locations
            } else {
                source_locations
            };

            self.locs_status[is_fwd].reserve(count);
            self.hierarchy_limits[is_fwd].resize(count, Vec::new());
            self.adjacency[is_fwd].resize_with(count, DoubleBucketQueue::default);
            self.edgestatus[is_fwd].resize_with(count, EdgeStatus::new);
            self.edgelabel[is_fwd].resize_with(count, Vec::new);

            for _ in 0..count {
                let mut unfound = HashSet::new();
                unfound.reserve(other_count);
                self.locs_status[is_fwd].push(LocationStatus {
                    threshold: K_MAX_THRESHOLD,
                    unfound_connections: unfound,
                });
            }

            for i in 0..count {
                let labels = &mut self.edgelabel[is_fwd][i];
                labels.reserve_exact(
                    (self.max_reserved_labels_count as usize).saturating_sub(labels.len()),
                );
                self.hierarchy_limits[is_fwd][i].clone_from(&hlimits);
                let ll = loki::pbf::to_ll(&locations[i]);
                self.astar_heuristics[1 - is_fwd][i].init(&ll, costing.a_star_cost_factor());

                let mut min_heuristic = f32::MAX;
                for other in other_locations.iter().take(other_count) {
                    let heuristic =
                        self.astar_heuristics[1 - is_fwd][i].get(&loki::pbf::to_ll(other));
                    if heuristic < min_heuristic {
                        min_heuristic = heuristic;
                    }
                }
                self.adjacency[is_fwd][i]
                    .reuse(
                        if self.dijkstra_distance != 0 {
                            0.0
                        } else {
                            min_heuristic
                        },
                        range,
                        bucketsize,
                    )
                    .map_err(|e| std_exception(e.to_string()))?;
            }
        }

        let empty = GraphId::INVALID;
        let max_cost = Cost::new(K_MAX_COST, K_MAX_COST);
        self.best_connection
            .reserve((self.locs_count[FORW] * self.locs_count[REV]) as usize);
        for i in 0..self.locs_count[FORW] {
            for j in 0..self.locs_count[REV] {
                let connection_idx = (i * target_locations.len() as u32 + j) as usize;
                let found_before = costing.pass() > 0
                    && !matrix
                        .second_pass
                        .get(connection_idx)
                        .copied()
                        .unwrap_or(false);
                if found_before {
                    let mut c = BestCandidate::new(
                        empty,
                        empty,
                        Cost::new(
                            0.0,
                            matrix.times.get(connection_idx).copied().unwrap_or(0.0),
                        ),
                        matrix.distances.get(connection_idx).copied().unwrap_or(0),
                    );
                    c.found = true;
                    self.best_connection.push(c);
                } else {
                    self.best_connection.push(BestCandidate::new(
                        empty,
                        empty,
                        max_cost,
                        K_MAX_COST as u32,
                    ));
                    self.locs_status[FORW][i as usize]
                        .unfound_connections
                        .insert(j);
                    self.locs_status[REV][j as usize]
                        .unfound_connections
                        .insert(i);
                }
            }
        }

        for is_fwd in [FORW, REV] {
            self.locs_remaining[is_fwd] = 0;
            for s in &mut self.locs_status[is_fwd] {
                if s.unfound_connections.is_empty() {
                    s.threshold = 0;
                } else {
                    self.locs_remaining[is_fwd] += 1;
                }
            }
        }
        Ok(())
    }

    /// `ExpandInner<FORWARD>`
    #[allow(clippy::too_many_arguments)]
    fn expand_inner(
        &mut self,
        forward: bool,
        reader: &GraphReader,
        index: u32,
        pred: &BDEdgeLabel,
        opp_pred_edge: Option<&DirectedEdge>,
        nodeinfo: &NodeInfo,
        pred_idx: u32,
        meta: &Meta<'_>,
        shortcuts: &mut u32,
        tile: &Arc<GraphTile>,
        time_info: &TimeInfo,
    ) -> Result<bool> {
        let fw = usize::from(forward);
        let idx_u = index as usize;
        let costing = self.costing()?;
        let limited: &dyn LimitedGraphReader = reader;

        if *shortcuts & meta.edge.superseded() != 0 {
            return Ok(false);
        }

        let fetched = OnceCell::new();
        let mut t2: Option<&Arc<GraphTile>> = None;
        let mut opp_edge_id = GraphId::INVALID;

        if meta.edge.is_shortcut() {
            if self.ignore_hierarchy_limits {
                return Ok(false);
            }
            t2 = reader.end_node_tile(meta.edge, tile, &fetched);
            let Some(t) = t2 else {
                return Ok(false);
            };
            opp_edge_id = t.opposing_edge_id(meta.edge).map_err(std_error)?;
            let level = meta.edge_id.level() as usize + 1;
            if stop_expanding_at(
                &self.hierarchy_limits[fw][idx_u][level],
                pred.path_distance() as f32,
            ) {
                *shortcuts |= meta.edge.shortcut();
            } else {
                return Ok(false);
            }
        }

        let status = self.edgestatus[fw][idx_u].get(meta.edge_id, 0);
        if status.set() == EdgeSet::Permanent {
            return Ok(true);
        }

        let mut opp_edge: Option<&DirectedEdge> = None;
        if !forward {
            if !costing
                .base()
                .may_access(meta.edge, false, self.access_mode)
            {
                return Ok(false);
            }
            if t2.is_none() {
                t2 = reader.end_node_tile(meta.edge, tile, &fetched);
                let Some(t) = t2 else {
                    return Ok(false);
                };
                opp_edge_id = t.opposing_edge_id(meta.edge).map_err(std_error)?;
            }
            if let Some(t) = t2 {
                opp_edge = Some(
                    t.directededge(opp_edge_id.id() as usize)
                        .map_err(std_error)?,
                );
            }
        }

        let mut restriction_idx = K_INVALID_RESTRICTION;
        let mut destonly_restriction_mask = pred.destonly_access_restr_mask();
        let mut edge_destonly = false;
        let tz = time_info.timezone_index as u32;
        {
            let (labels_all, status_all) = (&self.edgelabel, &mut self.edgestatus);
            let edgelabels = &labels_all[fw][idx_u];
            let es = &mut status_all[fw][idx_u];
            let allowed = if forward {
                costing.allowed(
                    meta.edge,
                    pred,
                    tile,
                    meta.edge_id,
                    time_info.unix_time,
                    tz,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    Some(&mut edge_destonly),
                )
            } else {
                let (Some(oe), Some(t)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    return Ok(false);
                };
                costing.allowed_reverse(
                    meta.edge,
                    pred,
                    oe,
                    t,
                    opp_edge_id,
                    time_info.unix_time,
                    tz,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    Some(&mut edge_destonly),
                )
            };
            if !allowed {
                return Ok(false);
            }
            let mut reset = |id: GraphId| {
                let _ = es.update(id, EdgeSet::UnreachedOrReset, 0);
            };
            if costing.base().restricted(
                meta.edge,
                pred,
                edgelabels,
                tile,
                meta.edge_id,
                forward,
                Some(&mut reset),
                time_info.unix_time,
                tz,
            ) {
                return Ok(false);
            }
        }

        let mut flow_sources = 0u8;
        let mut newcost = *pred.cost()
            + if forward {
                costing.edge_cost_at(meta.edge, meta.edge_id, tile, time_info, &mut flow_sources)
            } else {
                let (Some(oe), Some(t)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    return Ok(false);
                };
                costing.edge_cost_at(oe, opp_edge_id, t, time_info, &mut flow_sources)
            };
        let tc = if forward {
            costing.transition_cost(meta.edge, nodeinfo, pred, tile, limited, edge_destonly)
        } else {
            let (Some(oe), Some(t), Some(ope)) = (opp_edge.as_ref(), t2.as_ref(), opp_pred_edge)
            else {
                return Ok(false);
            };
            costing.transition_cost_reverse(
                meta.edge.localedgeidx(),
                nodeinfo,
                oe,
                ope,
                pred,
                t,
                limited,
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                pred.internal_turn(),
                edge_destonly,
            )
        };
        newcost += tc;

        let pred_dist = pred.path_distance() + meta.edge.length();
        // re-read: a restriction may have reset it
        let status = self.edgestatus[fw][idx_u].get(meta.edge_id, 0);
        if status.set() == EdgeSet::Temporary {
            let li = status.index();
            let lab = self.edgelabel[fw][idx_u][li as usize];
            if newcost.cost < lab.cost().cost {
                let newsortcost = lab.sortcost() - (lab.cost().cost - newcost.cost);
                self.adjacency[fw][idx_u].decrease(&self.edgelabel[fw][idx_u], li, newsortcost);
                self.edgelabel[fw][idx_u][li as usize].update_with_distance(
                    pred_idx,
                    newcost,
                    newsortcost,
                    tc,
                    pred_dist,
                    restriction_idx,
                );
            }
            return Ok(true);
        }

        if t2.is_none() {
            t2 = reader.end_node_tile(meta.edge, tile, &fetched);
            let Some(t) = t2 else {
                return Ok(false);
            };
            opp_edge_id = t.opposing_edge_id(meta.edge).map_err(std_error)?;
        }
        let t2 = t2.ok_or_else(|| std_exception("No end node tile"))?;

        let not_thru_pruning = if self.base.not_thru_pruning {
            pred.not_thru_pruning() || !meta.edge.not_thru()
        } else {
            false
        };

        let idx = self.edgelabel[fw][idx_u].len() as u32;
        self.edgestatus[fw][idx_u].set(meta.edge_id, EdgeSet::Temporary, idx, tile, 0);
        let mut label = if forward {
            BDEdgeLabel::with_path_distance(
                pred_idx,
                meta.edge_id,
                opp_edge_id,
                meta.edge,
                newcost,
                self.mode,
                tc,
                pred_dist,
                not_thru_pruning,
                pred.closure_pruning() || !costing.is_closed(meta.edge, tile),
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                costing
                    .base()
                    .turn_type(pred.opp_local_idx(), nodeinfo, meta.edge, None),
                restriction_idx,
                0,
                edge_destonly,
                meta.edge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                destonly_restriction_mask,
            )
        } else {
            let oe = opp_edge.ok_or_else(|| std_exception("No opposing edge"))?;
            BDEdgeLabel::with_path_distance(
                pred_idx,
                meta.edge_id,
                opp_edge_id,
                meta.edge,
                newcost,
                self.mode,
                tc,
                pred_dist,
                not_thru_pruning,
                pred.closure_pruning() || !costing.is_closed(oe, t2),
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                costing
                    .base()
                    .turn_type(meta.edge.localedgeidx(), nodeinfo, oe, opp_pred_edge),
                restriction_idx,
                0,
                edge_destonly,
                oe.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                destonly_restriction_mask,
            )
        };
        let newsortcost = self.get_astar_heuristic(
            forward,
            index,
            &t2.node_ll(meta.edge.endnode()).map_err(std_error)?,
            pred_dist,
        );
        label.set_sortcost(newcost.cost + newsortcost);
        self.edgelabel[fw][idx_u].push(label);
        self.adjacency[fw][idx_u].add(&self.edgelabel[fw][idx_u], idx);

        if !forward {
            self.targets
                .entry(meta.edge_id.value)
                .or_default()
                .push(index);
        } else if self.check_reverse_connection {
            self.sources
                .entry(meta.edge_id.value)
                .or_default()
                .push(index);
        }

        if let Some(cb) = &self.base.expansion_callback {
            emit(
                cb,
                reader,
                &ExpansionEvent {
                    edgeid: meta.edge_id,
                    prev_edgeid: pred.edgeid(),
                    algorithm: "costmatrix",
                    status: ExpansionEdgeStatus::Reached,
                    duration: newcost.secs,
                    distance: pred_dist,
                    cost: newcost.cost,
                    expansion_type: expansion_type(forward),
                    flow_sources,
                    mode: TRAVEL_MODE_SENTINEL,
                    expansion_index: index,
                },
            );
        }

        Ok(!(pred.not_thru_pruning() && meta.edge.not_thru()))
    }

    /// `Expand<expansion_direction>`
    #[allow(clippy::too_many_arguments)]
    fn expand(
        &mut self,
        forward: bool,
        index: u32,
        n: u32,
        reader: &GraphReader,
        options: &Options,
        time_info: &TimeInfo,
        invariant: bool,
    ) -> Result<bool> {
        let fw = usize::from(forward);
        let idx_u = index as usize;
        let costing = self.costing()?;

        let pred_idx = self.adjacency[fw][idx_u].pop(&self.edgelabel[fw][idx_u]);
        if pred_idx == K_INVALID_LABEL {
            for st in 0..self.locs_count[1 - fw] {
                self.update_status(forward, index, st);
            }
            self.locs_status[fw][idx_u].threshold = 0;
            return Ok(false);
        }

        let mut pred = self.edgelabel[fw][idx_u][pred_idx as usize];
        if pred.path_distance() as f32 > self.current_pathdist_threshold {
            self.locs_status[fw][idx_u].threshold = 0;
            return Ok(false);
        }

        self.edgestatus[fw][idx_u]
            .update(pred.edgeid(), EdgeSet::Permanent, 0)
            .map_err(std_error)?;
        if let Some(cb) = &self.base.expansion_callback {
            let prev_pred = if pred.predecessor() == K_INVALID_LABEL {
                GraphId::INVALID
            } else {
                self.edgelabel[fw][idx_u][pred.predecessor() as usize].edgeid()
            };
            emit(
                cb,
                reader,
                &ExpansionEvent {
                    edgeid: pred.edgeid(),
                    prev_edgeid: prev_pred,
                    algorithm: "costmatrix",
                    status: ExpansionEdgeStatus::Settled,
                    duration: pred.cost().secs,
                    distance: pred.path_distance(),
                    cost: pred.cost().cost,
                    expansion_type: expansion_type(forward),
                    flow_sources: K_NO_FLOW_MASK,
                    mode: TRAVEL_MODE_SENTINEL,
                    expansion_index: index,
                },
            );
        }

        self.check_connections(forward, index, &pred, n, reader, options)?;

        let node = pred.endnode();
        if (pred.not_thru() && pred.not_thru_pruning())
            || (!self.ignore_hierarchy_limits
                && stop_expanding_at(
                    &self.hierarchy_limits[fw][idx_u][node.level() as usize],
                    pred.path_distance() as f32,
                ))
        {
            return Ok(false);
        }

        let Some(tile) = self.tiles.take(reader, node) else {
            return Ok(false);
        };
        let r = self.expand_from_node(
            forward, index, reader, &costing, &mut pred, pred_idx, &tile, time_info, invariant,
        );
        self.tiles.put(tile);
        r
    }

    /// The part of `Expand` from the end node of `pred` on, which lies in `tile`.
    #[allow(clippy::too_many_arguments)]
    fn expand_from_node(
        &mut self,
        forward: bool,
        index: u32,
        reader: &GraphReader,
        costing: &CostPtr,
        pred: &mut BDEdgeLabel,
        pred_idx: u32,
        tile: &Arc<GraphTile>,
        time_info: &TimeInfo,
        invariant: bool,
    ) -> Result<bool> {
        let fw = usize::from(forward);
        let idx_u = index as usize;
        let node = pred.endnode();
        let nodeinfo = *tile.node(node.id() as usize).map_err(std_error)?;

        let seconds_offset = if invariant { 0.0 } else { pred.cost().secs };
        let tz = nodeinfo.timezone() as i32;
        let offset_time = if forward {
            time_info.forward(seconds_offset, tz, None)
        } else {
            time_info.reverse(seconds_offset, tz, None)
        };

        let mut opp_pred_edge: Option<DirectedEdge> = None;
        if !forward {
            let fetched;
            let rev_pred_tile = if pred.opp_edgeid().tile_base() == tile.id() {
                tile
            } else {
                fetched = reader.get_graph_tile(pred.opp_edgeid());
                let Some(t) = fetched.as_ref() else {
                    return Ok(false);
                };
                t
            };
            opp_pred_edge = Some(
                *rev_pred_tile
                    .directededge(pred.opp_edgeid().id() as usize)
                    .map_err(std_error)?,
            );
        }

        let mut shortcuts: u32 = 0;
        if !costing.allowed_node(&nodeinfo) {
            let mut opp_tile = Some(tile.clone());
            let (opp_edge_id, opp_edge) =
                reader.get_opposing_edge_with(pred.edgeid(), &mut opp_tile);
            pred.set_deadend(true);
            let (Some(opp_edge), Some(opp_tile)) = (opp_edge, opp_tile) else {
                return Ok(false);
            };
            self.edgestatus[fw][idx_u].get_ptr(opp_edge_id, &opp_tile, 0);
            return self.expand_inner(
                forward,
                reader,
                index,
                pred,
                opp_pred_edge.as_ref(),
                &nodeinfo,
                pred_idx,
                &Meta {
                    edge: &opp_edge,
                    edge_id: opp_edge_id,
                },
                &mut shortcuts,
                &opp_tile,
                &offset_time,
            );
        }

        let mut disable_uturn = false;
        let mut uturn_meta: Option<Meta<'_>> = None;
        let base_edge = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        self.edgestatus[fw][idx_u].get_ptr(base_edge, tile, 0);
        for i in 0..nodeinfo.edge_count() {
            let edge_id = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index() + i);
            let meta = Meta {
                edge: tile
                    .directededge(edge_id.id() as usize)
                    .map_err(std_error)?,
                edge_id,
            };
            let is_uturn = pred.opp_local_idx() == meta.edge.localedgeidx();
            if is_uturn {
                uturn_meta = Some(meta);
            }
            disable_uturn = (!is_uturn
                && self.expand_inner(
                    forward,
                    reader,
                    index,
                    pred,
                    opp_pred_edge.as_ref(),
                    &nodeinfo,
                    pred_idx,
                    &meta,
                    &mut shortcuts,
                    tile,
                    &offset_time,
                )?)
                || disable_uturn;
        }

        if nodeinfo.transition_count() > 0 {
            let transitions: Vec<_> = tile
                .node_transitions(&nodeinfo)
                .map_err(std_error)?
                .to_vec();
            for trans in transitions {
                if !trans.up()
                    && !self.ignore_hierarchy_limits
                    && stop_expanding_at(
                        &self.hierarchy_limits[fw][idx_u][trans.endnode().level() as usize],
                        pred.path_distance() as f32,
                    )
                {
                    continue;
                }
                let Some(trans_tile) = self.tiles.take(reader, trans.endnode()) else {
                    continue;
                };

                let hl = &mut self.hierarchy_limits[fw][idx_u][node.level() as usize];
                hl.up_transition_count += u32::from(trans.up());
                let trans_node = *trans_tile
                    .node(trans.endnode().id() as usize)
                    .map_err(std_error)?;
                let trans_base = GraphId::new(
                    trans.endnode().tileid(),
                    trans.endnode().level(),
                    trans_node.edge_index(),
                );
                self.edgestatus[fw][idx_u].get_ptr(trans_base, &trans_tile, 0);
                let mut trans_shortcuts: u32 = 0;
                for i in 0..trans_node.edge_count() {
                    let edge_id = GraphId::new(
                        trans.endnode().tileid(),
                        trans.endnode().level(),
                        trans_node.edge_index() + i,
                    );
                    let trans_meta = Meta {
                        edge: trans_tile
                            .directededge(edge_id.id() as usize)
                            .map_err(std_error)?,
                        edge_id,
                    };
                    disable_uturn = self.expand_inner(
                        forward,
                        reader,
                        index,
                        pred,
                        opp_pred_edge.as_ref(),
                        &trans_node,
                        pred_idx,
                        &trans_meta,
                        &mut trans_shortcuts,
                        &trans_tile,
                        &offset_time,
                    )? || disable_uturn;
                }
                self.tiles.put(trans_tile);
            }
        }

        if !disable_uturn && let Some(uturn_meta) = uturn_meta {
            pred.set_deadend(true);
            disable_uturn = self.expand_inner(
                forward,
                reader,
                index,
                pred,
                opp_pred_edge.as_ref(),
                &nodeinfo,
                pred_idx,
                &uturn_meta,
                &mut shortcuts,
                tile,
                &offset_time,
            )?;
        }

        Ok(disable_uturn)
    }

    /// `CheckConnections<expansion_direction>`
    fn check_connections(
        &mut self,
        forward: bool,
        loc_idx: u32,
        pred: &BDEdgeLabel,
        n: u32,
        reader: &GraphReader,
        options: &Options,
    ) -> Result<()> {
        let fw = usize::from(forward);
        if !forward && !self.check_reverse_connection {
            return Ok(());
        }
        if pred.internal_turn() != InternalTurn::NoTurn {
            return Ok(());
        }
        if pred.on_complex_rest() {
            return Ok(());
        }

        let opp_edgeid = pred.opp_edgeid();
        let map = if forward {
            &self.targets
        } else {
            &self.sources
        };
        let Some(opp_locs) = map.get(&opp_edgeid.value).cloned() else {
            return Ok(());
        };

        for opp_loc_idx in opp_locs {
            let idx = ((if forward { loc_idx } else { opp_loc_idx }) * self.locs_count[REV]
                + (if forward { opp_loc_idx } else { loc_idx })) as usize;

            if self.best_connection[idx].found {
                continue;
            }

            if self.best_connection[idx].max_iterations > 0
                && n > self.best_connection[idx].max_iterations
            {
                self.best_connection[idx].found = true;
                self.update_status(forward, loc_idx, opp_loc_idx);
                continue;
            }

            let opp_edgestatus = self.edgestatus[1 - fw][opp_loc_idx as usize].get(opp_edgeid, 0);
            if !forward && opp_edgestatus.set() == EdgeSet::UnreachedOrReset {
                continue;
            }

            let edgelabels = &self.edgelabel[fw][loc_idx as usize];
            let opp_edgelabels = &self.edgelabel[1 - fw][opp_loc_idx as usize];
            let Some(opp_label) = opp_edgelabels.get(opp_edgestatus.index() as usize).copied()
            else {
                continue;
            };
            let opp_predidx = opp_label.predecessor();

            if pred.predecessor() == K_INVALID_LABEL && opp_predidx == K_INVALID_LABEL {
                if pred.path_id() == 0 {
                    return Ok(());
                }

                let (source_edge, target_edge, traversed_portion, opp_traversed_portion);
                if forward {
                    source_edge =
                        find_correlated_edge(&options.sources[loc_idx as usize], pred.edgeid())?;
                    target_edge = find_correlated_edge(
                        &options.targets[opp_loc_idx as usize],
                        pred.edgeid(),
                    )?;
                    traversed_portion = (1.0 - source_edge.percent_along) as f32;
                    opp_traversed_portion = target_edge.percent_along as f32;
                } else {
                    source_edge = find_correlated_edge(
                        &options.sources[opp_loc_idx as usize],
                        opp_label.edgeid(),
                    )?;
                    target_edge = find_correlated_edge(
                        &options.targets[loc_idx as usize],
                        opp_label.edgeid(),
                    )?;
                    traversed_portion = target_edge.percent_along as f32;
                    opp_traversed_portion = (1.0 - source_edge.percent_along) as f32;
                }

                if target_edge.percent_along < source_edge.percent_along {
                    continue;
                }

                let partial_primary_cost = *pred.cost() - pred.transition_cost();
                let partial_opposing_cost = *opp_label.cost() - opp_label.transition_cost();

                let traversed_fraction =
                    (target_edge.percent_along - source_edge.percent_along) as f32;
                let partial_cost = ((partial_primary_cost
                    * (1.0 / traversed_portion)
                    * traversed_fraction)
                    + (partial_opposing_cost * (1.0 / opp_traversed_portion) * traversed_fraction)
                    + pred.transition_cost()
                    + opp_label.transition_cost())
                    * 0.5;

                let mut tile = None;
                let de = reader
                    .directededge(GraphId::from_value(source_edge.graph_id), &mut tile)
                    .ok_or_else(|| std_exception("Source edge not found"))?;
                let d = (pred.path_distance() as i32 + opp_label.path_distance() as i32
                    - de.length() as i32)
                    .unsigned_abs();
                let cost = if traversed_fraction == 0.0 {
                    (pred.transition_cost() + opp_label.transition_cost()) * 0.5
                } else {
                    partial_cost
                };
                let threshold = get_threshold(
                    self.mode,
                    (edgelabels.len() + opp_edgelabels.len()) as u32,
                    self.max_iterations,
                    self.min_iterations,
                );
                let best = &mut self.best_connection[idx];
                best.update(
                    if forward { pred.edgeid() } else { opp_edgeid },
                    if forward { opp_edgeid } else { pred.edgeid() },
                    cost,
                    d,
                );
                if best.max_iterations == 0 {
                    best.max_iterations = n.wrapping_add(threshold as u32);
                }
            } else {
                let opp_connecting_label = if opp_predidx == K_INVALID_LABEL {
                    opp_label
                } else {
                    opp_edgelabels[opp_predidx as usize]
                };
                let pred_connecting_label = if opp_predidx == K_INVALID_LABEL {
                    edgelabels[pred.predecessor() as usize]
                } else {
                    *pred
                };

                let total_cost = *pred_connecting_label.cost()
                    + *opp_connecting_label.cost()
                    + if opp_predidx == K_INVALID_LABEL {
                        pred.transition_cost()
                    } else {
                        opp_label.transition_cost()
                    };
                if total_cost.cost < self.best_connection[idx].cost.cost {
                    let total_dist = pred_connecting_label.path_distance()
                        + opp_connecting_label.path_distance();
                    let threshold = get_threshold(
                        self.mode,
                        (edgelabels.len() + opp_edgelabels.len()) as u32,
                        self.max_iterations,
                        self.min_iterations,
                    );
                    let best = &mut self.best_connection[idx];
                    best.update(
                        if forward { pred.edgeid() } else { opp_edgeid },
                        if forward { opp_edgeid } else { pred.edgeid() },
                        total_cost,
                        total_dist,
                    );
                    if best.max_iterations == 0 {
                        best.max_iterations = n.wrapping_add(threshold as u32);
                    }
                }
            }

            if let Some(cb) = &self.base.expansion_callback {
                let prev_pred = if pred.predecessor() == K_INVALID_LABEL {
                    GraphId::INVALID
                } else {
                    self.edgelabel[fw][loc_idx as usize][pred.predecessor() as usize].edgeid()
                };
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid: pred.edgeid(),
                        prev_edgeid: prev_pred,
                        algorithm: "costmatrix",
                        status: ExpansionEdgeStatus::Connected,
                        duration: pred.cost().secs,
                        distance: pred.path_distance(),
                        cost: pred.cost().cost,
                        expansion_type: expansion_type(forward),
                        flow_sources: K_NO_FLOW_MASK,
                        mode: TRAVEL_MODE_SENTINEL,
                        expansion_index: loc_idx,
                    },
                );
            }
        }
        Ok(())
    }

    /// `UpdateStatus<expansion_direction>`
    fn update_status(&mut self, forward: bool, loc_idx: u32, opp_loc_idx: u32) {
        for direction in [FORW, REV] {
            let same = (direction == FORW) == forward;
            let index = if same { loc_idx } else { opp_loc_idx } as usize;
            let counter_index = if same { opp_loc_idx } else { loc_idx };
            let label_count = (self.edgelabel[direction][index].len()
                + self.edgelabel[1 - direction][counter_index as usize].len())
                as u32;
            let threshold = get_threshold(
                self.mode,
                label_count,
                self.max_iterations,
                self.min_iterations,
            );
            let status = &mut self.locs_status[direction][index];
            if status.unfound_connections.remove(&counter_index)
                && status.unfound_connections.is_empty()
                && status.threshold > 0
            {
                status.threshold = threshold;
            }
        }
    }

    /// `SetSources`
    fn set_sources(
        &mut self,
        reader: &GraphReader,
        sources: &[Location],
        time_infos: &[TimeInfo],
        targets: &[Location],
    ) -> Result<()> {
        let costing = self.costing()?;
        let mut target_edges: HashMap<u64, Vec<f64>> = HashMap::new();
        for t in targets {
            for e in correlated_edges(t) {
                target_edges
                    .entry(e.graph_id)
                    .or_default()
                    .push(e.percent_along);
            }
        }

        for (index, origin) in sources.iter().enumerate() {
            let edges = correlated_edges(origin);
            let has_other_edges = edges.iter().any(|e| !e.end_node);
            let time_info = time_infos[index];

            for edge in edges {
                if has_other_edges && edge.end_node && !is_super_trivial(edge, &target_edges) {
                    continue;
                }
                let edgeid = GraphId::from_value(edge.graph_id);
                if costing
                    .base()
                    .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
                {
                    continue;
                }

                let tile = reader
                    .get_graph_tile(edgeid)
                    .ok_or_else(|| tile_gone_error("CostMatrix::SetSources failed", edgeid))?;
                let mut opp_tile = Some(tile.clone());
                let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;
                let oppedgeid = reader.get_opposing_edge_id(edgeid, &mut opp_tile);

                let mut flow_sources = 0u8;
                let mut edgecost = costing.partial_edge_cost_at(
                    directededge,
                    edgeid,
                    &tile,
                    &time_info,
                    &mut flow_sources,
                    edge.percent_along as f32,
                    1.0,
                );
                let d =
                    (f64::from(directededge.length()) * (1.0 - edge.percent_along)).round() as u32;

                let distance_penalty = Cost::new(edge.distance as f32, 0.0);
                edgecost += distance_penalty;

                let mut edge_destonly = false;
                let destonly_restriction_mask = costing.base().get_exempted_access_restrictions(
                    directededge,
                    &tile,
                    edgeid,
                    if time_info.valid {
                        time_info.unix_time
                    } else {
                        0
                    },
                    time_info.timezone_index as u32,
                    Some(&mut edge_destonly),
                );

                let mut edge_label = BDEdgeLabel::with_path_distance(
                    K_INVALID_LABEL,
                    edgeid,
                    oppedgeid,
                    directededge,
                    edgecost,
                    self.mode,
                    distance_penalty,
                    d,
                    !directededge.not_thru(),
                    !costing.is_closed(directededge, &tile),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    InternalTurn::NoTurn,
                    K_INVALID_RESTRICTION,
                    u8::from(costing.allowed_edge(directededge, &tile, edgeid, 0)),
                    edge_destonly,
                    directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                );
                let opp_tile = opp_tile
                    .ok_or_else(|| tile_gone_error("CostMatrix::SetSources failed", edgeid))?;
                let newsortcost = self.get_astar_heuristic(
                    true,
                    index as u32,
                    &opp_tile
                        .node_ll(directededge.endnode())
                        .map_err(std_error)?,
                    d,
                );
                edge_label.set_sortcost(edgecost.cost + newsortcost);
                edge_label.set_not_thru(false);

                let idx = self.edgelabel[FORW][index].len() as u32;
                self.edgelabel[FORW][index].push(edge_label);
                self.adjacency[FORW][index].add(&self.edgelabel[FORW][index], idx);
                self.edgestatus[FORW][index].set(edgeid, EdgeSet::Temporary, idx, &tile, 0);
                if self.check_reverse_connection {
                    self.sources
                        .entry(edgeid.value)
                        .or_default()
                        .push(index as u32);
                }
            }
        }
        Ok(())
    }

    /// `SetTargets`
    fn set_targets(
        &mut self,
        reader: &GraphReader,
        targets: &[Location],
        time_info: &TimeInfo,
        sources: &[Location],
    ) -> Result<()> {
        let costing = self.costing()?;
        let mut source_edges: HashMap<u64, Vec<f64>> = HashMap::new();
        for s in sources {
            for e in correlated_edges(s) {
                source_edges
                    .entry(e.graph_id)
                    .or_default()
                    .push(e.percent_along);
            }
        }

        for (index, dest) in targets.iter().enumerate() {
            let edges = correlated_edges(dest);
            let has_other_edges = edges.iter().any(|e| !e.begin_node);

            for edge in edges {
                if has_other_edges && edge.begin_node && !is_super_trivial(edge, &source_edges) {
                    continue;
                }
                let edgeid = GraphId::from_value(edge.graph_id);
                if costing
                    .base()
                    .avoid_as_destination_edge(edgeid, edge.percent_along as f32)
                {
                    continue;
                }

                let tile = reader
                    .get_graph_tile(edgeid)
                    .ok_or_else(|| tile_gone_error("CostMatrix::SetTargets failed", edgeid))?;
                let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;

                let mut opp_tile = Some(tile.clone());
                let opp_edge_id = reader.get_opposing_edge_id(edgeid, &mut opp_tile);
                if !opp_edge_id.is_valid() {
                    continue;
                }
                let opp_tile = opp_tile
                    .ok_or_else(|| tile_gone_error("CostMatrix::SetTargets failed", edgeid))?;
                let opp_dir_edge = *opp_tile
                    .directededge(opp_edge_id.id() as usize)
                    .map_err(std_error)?;

                let mut flow_sources = 0u8;
                let mut edgecost = costing.partial_edge_cost_at(
                    directededge,
                    edgeid,
                    &tile,
                    time_info,
                    &mut flow_sources,
                    0.0,
                    edge.percent_along as f32,
                );
                let d = (f64::from(directededge.length()) * edge.percent_along).round() as u32;

                let distance_penalty = Cost::new(edge.distance as f32, 0.0);
                edgecost += distance_penalty;

                let mut edge_destonly = false;
                let destonly_restriction_mask = costing.base().get_exempted_access_restrictions(
                    directededge,
                    &tile,
                    edgeid,
                    if time_info.valid {
                        time_info.unix_time
                    } else {
                        0
                    },
                    time_info.timezone_index as u32,
                    Some(&mut edge_destonly),
                );

                let mut edge_label = BDEdgeLabel::with_path_distance(
                    K_INVALID_LABEL,
                    opp_edge_id,
                    edgeid,
                    &opp_dir_edge,
                    edgecost,
                    self.mode,
                    distance_penalty,
                    d,
                    !opp_dir_edge.not_thru(),
                    !costing.is_closed(directededge, &tile),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    InternalTurn::NoTurn,
                    K_INVALID_RESTRICTION,
                    u8::from(costing.allowed_edge(directededge, &tile, edgeid, 0)),
                    edge_destonly,
                    directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                );
                let newsortcost = self.get_astar_heuristic(
                    false,
                    index as u32,
                    &tile.node_ll(opp_dir_edge.endnode()).map_err(std_error)?,
                    d,
                );
                edge_label.set_sortcost(edgecost.cost + newsortcost);
                edge_label.set_not_thru(false);

                let idx = self.edgelabel[REV][index].len() as u32;
                self.edgelabel[REV][index].push(edge_label);
                self.adjacency[REV][index].add(&self.edgelabel[REV][index], idx);
                self.edgestatus[REV][index].set(opp_edge_id, EdgeSet::Temporary, idx, &opp_tile, 0);
                self.targets
                    .entry(opp_edge_id.value)
                    .or_default()
                    .push(index as u32);
            }
        }
        Ok(())
    }

    /// `RecostFormPath`: recovers the path of a connection, recosts it for time dependent
    /// requests and returns its encoded shape when one is asked for.
    #[allow(clippy::too_many_arguments)]
    fn recost_form_path(
        &self,
        reader: &GraphReader,
        connection: &mut BestCandidate,
        request: &mut Api,
        source_idx: u32,
        target_idx: u32,
        connection_idx: usize,
        time_info: &TimeInfo,
        invariant: bool,
    ) -> Result<String> {
        let options = request.options.clone().unwrap_or_default();
        let shape_format =
            ShapeFormat::try_from(options.shape_format()).unwrap_or(ShapeFormat::Polyline6);
        let verbose = options.verbose();
        if (!self.base.has_time && shape_format == ShapeFormat::NoShape && !verbose)
            || connection.distance as f32 == K_MAX_COST
        {
            return Ok(String::new());
        }

        let connedge_idx1 = self.edgestatus[FORW][source_idx as usize]
            .get(connection.edgeid, 0)
            .index();
        let connedge_idx2 = self.edgestatus[REV][target_idx as usize]
            .get(connection.opp_edgeid, 0)
            .index();

        let mut path_edges: Vec<GraphId> = Vec::new();

        let source_labels = &self.edgelabel[FORW][source_idx as usize];
        let mut tile = None;
        let mut l = connedge_idx1;
        while l != K_INVALID_LABEL {
            let edgelabel = &source_labels[l as usize];
            let edge = reader
                .directededge(edgelabel.edgeid(), &mut tile)
                .ok_or_else(|| {
                    tile_gone_error("CostMatrix::RecostPaths failed", edgelabel.edgeid())
                })?;
            if edge.is_shortcut() {
                let superseded = reader.recover_shortcut(edgelabel.edgeid());
                path_edges.extend(superseded.iter().rev());
            } else {
                path_edges.push(edgelabel.edgeid());
            }
            l = edgelabel.predecessor();
        }
        path_edges.reverse();

        let target_labels = &self.edgelabel[REV][target_idx as usize];
        let mut l = target_labels[connedge_idx2 as usize].predecessor();
        while l != K_INVALID_LABEL {
            let edgelabel = &target_labels[l as usize];
            let (opp_edge_id, opp_edge) =
                reader.get_opposing_edge_with(edgelabel.edgeid(), &mut tile);
            let opp_edge = opp_edge.ok_or_else(|| {
                tile_gone_error("CostMatrix::RecostPaths failed", edgelabel.edgeid())
            })?;
            if opp_edge.is_shortcut() {
                path_edges.extend(reader.recover_shortcut(opp_edge_id));
            } else {
                path_edges.push(opp_edge_id);
            }
            l = edgelabel.predecessor();
        }

        let (Some(&front), Some(&back)) = (path_edges.first(), path_edges.last()) else {
            return Ok(String::new());
        };
        let source_edge =
            find_correlated_edge(&options.sources[source_idx as usize], front)?.clone();
        let target_edge =
            find_correlated_edge(&options.targets[target_idx as usize], back)?.clone();
        let source_pct = source_edge.percent_along as f32;
        let target_pct = target_edge.percent_along as f32;

        if self.base.has_time {
            let costing = self.costing()?;
            let mut edge_itr = path_edges.iter();
            let mut edge_cb = || edge_itr.next().copied().unwrap_or(GraphId::INVALID);
            let mut new_cost = Cost::new(0.0, 0.0);
            let mut new_distance = 0u32;
            let mut label_cb = |label: &PathEdgeLabel| {
                new_cost = *label.cost();
                new_distance = label.path_distance();
            };
            if let Err(e) = recost_forward(
                reader,
                &*costing,
                &mut edge_cb,
                &mut label_cb,
                source_pct,
                target_pct,
                time_info,
                invariant,
                true,
            ) {
                tracing::error!("CostMatrix failed to recost final paths: {}", e);
                return Ok(String::new());
            }
            connection.cost = new_cost;
            connection.distance = new_distance;
        }

        if verbose {
            let matrix = request.matrix.get_or_insert_with(Default::default);
            let s_ll = path_edge_ll(&source_edge);
            let t_ll = path_edge_ll(&target_edge);
            matrix.begin_lat[connection_idx] = s_ll.lat();
            matrix.begin_lon[connection_idx] = s_ll.lng();
            matrix.end_lat[connection_idx] = t_ll.lat();
            matrix.end_lon[connection_idx] = t_ll.lng();
            matrix.begin_heading[connection_idx] = source_edge.heading;
            matrix.end_heading[connection_idx] = target_edge.heading;
        }

        if shape_format == ShapeFormat::NoShape {
            return Ok(String::new());
        }

        let source_vertex = path_edge_ll(&source_edge);
        let target_vertex = path_edge_ll(&target_edge);
        let mut points: Vec<PointLL> = Vec::new();
        let last = path_edges.len() - 1;
        for (i, path_edge) in path_edges.iter().enumerate() {
            let is_first_edge = i == 0;
            let is_last_edge = i == last;

            let de = reader
                .directededge(*path_edge, &mut tile)
                .ok_or_else(|| tile_gone_error("CostMatrix::RecostPaths failed", *path_edge))?;
            let t = tile
                .as_ref()
                .ok_or_else(|| tile_gone_error("CostMatrix::RecostPaths failed", *path_edge))?;
            let mut edge_shp = t
                .edgeinfo(&de)
                .map_err(std_error)?
                .shape()
                .map_err(std_error)?;

            if is_first_edge || is_last_edge {
                if !de.forward() {
                    edge_shp.reverse();
                }
                let total = de.length() as f32;
                if is_first_edge && is_last_edge {
                    trim_shape(
                        source_pct * total,
                        source_vertex,
                        target_pct * total,
                        target_vertex,
                        &mut edge_shp,
                    );
                } else if is_first_edge {
                    let back = *edge_shp.last().unwrap_or(&PointLL::default());
                    trim_shape(
                        source_pct * total,
                        source_vertex,
                        total,
                        back,
                        &mut edge_shp,
                    );
                } else {
                    let front = *edge_shp.first().unwrap_or(&PointLL::default());
                    trim_shape(0.0, front, target_pct * total, target_vertex, &mut edge_shp);
                }
                let skip = usize::from(!is_first_edge).min(edge_shp.len());
                points.extend_from_slice(&edge_shp[skip..]);
            } else if de.forward() {
                points.extend(edge_shp.iter().skip(1));
            } else {
                points.extend(edge_shp.iter().rev().skip(1));
            }
        }

        let precision = if shape_format == ShapeFormat::Polyline5 {
            100_000
        } else {
            1_000_000
        };
        Ok(encode(&points, precision))
    }

    /// `GetAstarHeuristic<expansion_direction>`
    fn get_astar_heuristic(
        &self,
        forward: bool,
        loc_idx: u32,
        ll: &PointLL,
        path_distance: u32,
    ) -> f32 {
        let fw = usize::from(forward);
        let status = &self.locs_status[fw][loc_idx as usize];
        if path_distance < self.dijkstra_distance || status.unfound_connections.is_empty() {
            return 0.0;
        }
        let mut min_cost = f32::MAX;
        for &other_idx in &status.unfound_connections {
            let cost = self.astar_heuristics[fw][other_idx as usize].get(ll);
            if cost < min_cost {
                min_cost = cost;
            }
        }
        min_cost
    }
}

/// `static_cast<Expansion_ExpansionType>(!expansion_direction)`
fn expansion_type(forward: bool) -> ProtoExpansionType {
    if forward {
        ProtoExpansionType::Forward
    } else {
        ProtoExpansionType::Reverse
    }
}
