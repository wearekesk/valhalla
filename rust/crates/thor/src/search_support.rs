//! Search plumbing shared by the matrix, isochrone, dijkstras and optimizer ports (agent C2).
//!
//! Several of these are C2-local versions of pieces of `valhalla/thor/edgestatus.h`,
//! `pathalgorithm.h`, `pathinfo.h` and `astarheuristic.h`, which belong to the routing port
//! (agent C1). They are to be deduplicated against C1's modules once both are merged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use baldr::double_bucket_queue::SortCost;
use baldr::{GraphId, GraphTile, K_INVALID_LABEL, TimeInfo, TransitDeparture};
use errors::ValhallaError;
use loki::graph::GraphAccess;
use midgard::{DistanceApproximator, PointLL};
use proto::{Location, Options};
use sif::{Cost, EdgeLabel, TravelMode};

/// `thor::kBucketCount`
pub const K_BUCKET_COUNT: u32 = 20000;
/// `thor::kInterruptIterationsInterval`
pub const K_INTERRUPT_ITERATIONS_INTERVAL: u32 = 5000;

/// Errors of the thor search algorithms: `valhalla_exception_t` and the C++ `std::` exceptions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThorError {
    /// `valhalla_exception_t`
    Valhalla(ValhallaError),
    /// `std::runtime_error` (and `tile_gone_error_t`)
    Runtime(String),
    /// `std::logic_error`
    Logic(String),
}

impl ThorError {
    pub fn runtime(msg: impl Into<String>) -> Self {
        Self::Runtime(msg.into())
    }

    pub fn logic(msg: impl Into<String>) -> Self {
        Self::Logic(msg.into())
    }

    pub fn code(code: u32) -> Self {
        Self::Valhalla(ValhallaError::from_code(code))
    }

    pub fn code_with(code: u32, extra: &str) -> Self {
        Self::Valhalla(ValhallaError::new(code, extra))
    }

    /// The text of `e.what()`.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Valhalla(e) => &e.message,
            Self::Runtime(m) | Self::Logic(m) => m,
        }
    }
}

impl std::fmt::Display for ThorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ThorError {}

impl From<ValhallaError> for ThorError {
    fn from(e: ValhallaError) -> Self {
        Self::Valhalla(e)
    }
}

impl From<baldr::Error> for ThorError {
    fn from(e: baldr::Error) -> Self {
        match e {
            baldr::Error::Logic(m) => Self::Logic(m),
            baldr::Error::Runtime(m) => Self::Runtime(m),
        }
    }
}

impl From<sif::Error> for ThorError {
    fn from(e: sif::Error) -> Self {
        match e {
            sif::Error::Valhalla(v) => Self::Valhalla(v),
            sif::Error::Runtime(m) => Self::Runtime(m),
            sif::Error::Logic(m) => Self::Logic(m),
        }
    }
}

impl From<midgard::MidgardError> for ThorError {
    fn from(e: midgard::MidgardError) -> Self {
        match e {
            midgard::MidgardError::Logic(m) => Self::Logic(m),
            midgard::MidgardError::Runtime(m) | midgard::MidgardError::InvalidArgument(m) => {
                Self::Runtime(m)
            }
        }
    }
}

pub type Result<T, E = ThorError> = std::result::Result<T, E>;

/// The C++ `const std::function<void()>* interrupt_`: called periodically, an `Err` aborts
/// the search (the C++ callback throws).
pub type Interrupt = Arc<dyn Fn() -> Result<()> + Send + Sync>;

/// One call of the C++ `expansion_callback_t`. Dijkstras and the path algorithms pass no
/// `expansion_index` (0); only the matrix algorithms set it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpansionEvent {
    pub edgeid: GraphId,
    pub prev_edgeid: GraphId,
    pub algorithm: &'static str,
    /// `valhalla::Expansion::EdgeStatus`
    pub status: proto::expansion::EdgeStatus,
    pub duration: f32,
    pub distance: u32,
    pub cost: f32,
    /// `valhalla::Expansion::ExpansionType`
    pub expansion_type: proto::expansion::ExpansionType,
    pub flow_sources: u8,
    /// `valhalla::TravelMode` as its wire value; the algorithms pass
    /// `TravelMode_INT_MAX_SENTINEL_DO_NOT_USE_` ([`K_TRAVEL_MODE_SENTINEL`]).
    pub mode: i32,
    pub expansion_index: u32,
}

/// `TravelMode::TravelMode_INT_MAX_SENTINEL_DO_NOT_USE_`
pub const K_TRAVEL_MODE_SENTINEL: i32 = i32::MAX;

/// `expansion_callback_t`; shared between algorithms like the C++ lambda copies.
pub type ExpansionCallback =
    Arc<Mutex<dyn FnMut(&dyn GraphAccess, &ExpansionEvent) + Send>>;

/// Invokes an expansion callback.
pub fn emit(cb: &ExpansionCallback, reader: &dyn GraphAccess, event: &ExpansionEvent) {
    let mut f = cb.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(reader, event);
}

/// `thor::ExpansionType`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpansionType {
    Forward = 0,
    Reverse = 1,
    Multimodal = 2,
}

/// A label in a [`baldr::DoubleBucketQueue`]-backed container: the queue needs [`SortCost`],
/// which cannot be implemented for the sif label types outside sif.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[repr(transparent)]
pub struct Queued<L>(pub L);

impl<L: AsRef<EdgeLabel>> SortCost for Queued<L> {
    #[inline]
    fn sortcost(&self) -> f32 {
        self.0.as_ref().sortcost()
    }
}

impl<L: AsRef<EdgeLabel>> AsRef<EdgeLabel> for Queued<L> {
    #[inline]
    fn as_ref(&self) -> &EdgeLabel {
        self.0.as_ref()
    }
}

impl<L> std::ops::Deref for Queued<L> {
    type Target = L;
    #[inline]
    fn deref(&self) -> &L {
        &self.0
    }
}

impl<L> std::ops::DerefMut for Queued<L> {
    #[inline]
    fn deref_mut(&mut self) -> &mut L {
        &mut self.0
    }
}

// ---------------------------------------------------------------------------------------------
// edgestatus.h (C2-local copy)
// ---------------------------------------------------------------------------------------------

/// `thor::EdgeSet`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EdgeSet {
    #[default]
    UnreachedOrReset = 0,
    Permanent = 1,
    Temporary = 2,
    Skipped = 3,
}

/// `thor::EdgeStatusInfo`: a 28-bit label index and the 4-bit set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EdgeStatusInfo(u32);

impl EdgeStatusInfo {
    #[must_use]
    pub fn new(set: EdgeSet, index: u32) -> Self {
        Self((index & 0x0fff_ffff) | ((set as u32) << 28))
    }

    #[must_use]
    pub fn index(self) -> u32 {
        self.0 & 0x0fff_ffff
    }

    #[must_use]
    pub fn set(self) -> EdgeSet {
        match self.0 >> 28 {
            1 => EdgeSet::Permanent,
            2 => EdgeSet::Temporary,
            3 => EdgeSet::Skipped,
            _ => EdgeSet::UnreachedOrReset,
        }
    }

    fn with_set(self, set: EdgeSet) -> Self {
        Self((self.0 & 0x0fff_ffff) | ((set as u32) << 28))
    }
}

#[inline]
fn shift_path_id(path_id: u8) -> u32 {
    u32::from(path_id) << 25
}

/// `thor::EdgeStatus`: per tile (and path id) arrays of [`EdgeStatusInfo`]. A missing entry is
/// unreached. The C++ `GetPtr` pointer arithmetic is expressed with [`EdgeStatus::get`] and
/// [`EdgeStatus::set_info`] on the same keys.
#[derive(Debug, Default)]
pub struct EdgeStatus {
    edgestatus: HashMap<u32, Vec<EdgeStatusInfo>>,
}

impl EdgeStatus {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.edgestatus.clear();
    }

    /// `Set(edgeid, set, index, tile, path_id)`.
    pub fn set(&mut self, edgeid: GraphId, set: EdgeSet, index: u32, tile: &GraphTile, path_id: u8) {
        let key = edgeid.tile_value() | shift_path_id(path_id);
        let count = tile.header().directededgecount() as usize;
        let arr = self
            .edgestatus
            .entry(key)
            .or_insert_with(|| vec![EdgeStatusInfo::default(); count]);
        arr[edgeid.id() as usize] = EdgeStatusInfo::new(set, index);
    }

    /// `*GetPtr(edgeid, tile, path_id) = info`: allocates the tile's array when missing.
    pub fn set_info(&mut self, edgeid: GraphId, info: EdgeStatusInfo, tile: &GraphTile, path_id: u8) {
        self.set(edgeid, info.set(), info.index(), tile, path_id);
    }

    /// `GetPtr(edgeid, tile, path_id)` without writing: makes sure the tile's array exists.
    pub fn ensure(&mut self, edgeid: GraphId, tile: &GraphTile, path_id: u8) {
        let key = edgeid.tile_value() | shift_path_id(path_id);
        let count = tile.header().directededgecount() as usize;
        self.edgestatus
            .entry(key)
            .or_insert_with(|| vec![EdgeStatusInfo::default(); count]);
    }

    /// `Update(edgeid, set, path_id)`.
    ///
    /// # Errors
    /// "EdgeStatus Update on edge not previously set", like the C++ `std::runtime_error`.
    pub fn update(&mut self, edgeid: GraphId, set: EdgeSet, path_id: u8) -> Result<()> {
        let key = edgeid.tile_value() | shift_path_id(path_id);
        match self.edgestatus.get_mut(&key) {
            Some(arr) => {
                let e = &mut arr[edgeid.id() as usize];
                *e = e.with_set(set);
                Ok(())
            }
            None => Err(ThorError::runtime("EdgeStatus Update on edge not previously set")),
        }
    }

    /// `Get(edgeid, path_id)`.
    #[must_use]
    pub fn get(&self, edgeid: GraphId, path_id: u8) -> EdgeStatusInfo {
        let key = edgeid.tile_value() | shift_path_id(path_id);
        self.edgestatus
            .get(&key)
            .and_then(|a| a.get(edgeid.id() as usize).copied())
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------------------------
// pathinfo.h (C2-local copy)
// ---------------------------------------------------------------------------------------------

/// `thor::PathInfo`: one edge of a formed path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathInfo {
    pub mode: TravelMode,
    pub elapsed_cost: Cost,
    pub edgeid: GraphId,
    pub trip_id: u32,
    pub path_distance: u32,
    pub restriction_index: u8,
    pub transition_cost: Cost,
    pub start_node_is_recosted: bool,
}

impl PathInfo {
    #[must_use]
    pub fn new(
        mode: TravelMode,
        elapsed_cost: Cost,
        edgeid: GraphId,
        trip_id: u32,
        path_distance: u32,
        restriction_index: u8,
        transition_cost: Cost,
    ) -> Self {
        Self {
            mode,
            elapsed_cost,
            edgeid,
            trip_id,
            path_distance,
            restriction_index,
            transition_cost,
            start_node_is_recosted: false,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// astarheuristic.h (C2-local copy)
// ---------------------------------------------------------------------------------------------

/// `thor::AStarHeuristic`.
#[derive(Debug, Clone, Copy)]
pub struct AStarHeuristic {
    distapprox: DistanceApproximator<f64>,
    costfactor: f32,
}

impl Default for AStarHeuristic {
    fn default() -> Self {
        Self {
            distapprox: DistanceApproximator::new(&PointLL::default()),
            costfactor: 1.0,
        }
    }
}

impl AStarHeuristic {
    /// `Init(ll, factor)`.
    pub fn init(&mut self, ll: &PointLL, factor: f32) {
        self.distapprox.set_test_point(ll);
        self.costfactor = factor;
    }

    /// `GetDistance(ll)`: `sqrtf` of the double squared distance.
    #[must_use]
    pub fn get_distance(&self, ll: &PointLL) -> f32 {
        (self.distapprox.distance_squared(ll) as f32).sqrt()
    }

    /// `Get(ll)`.
    #[must_use]
    pub fn get(&self, ll: &PointLL) -> f32 {
        (self.distapprox.distance_squared(ll) as f32).sqrt() * self.costfactor
    }

    /// `Get(distance)`.
    #[must_use]
    pub fn get_from_distance(&self, distance: f32) -> f32 {
        distance * self.costfactor
    }
}

// ---------------------------------------------------------------------------------------------
// pathalgorithm.h helpers (C2-local copies)
// ---------------------------------------------------------------------------------------------

/// `thor::IsTrivial`: is the path from `origin` to `destination` along `edgeid` alone?
#[must_use]
pub fn is_trivial(edgeid: GraphId, origin: &Location, destination: &Location) -> bool {
    for destination_edge in correlated_edges(destination) {
        if destination_edge.graph_id == edgeid.value {
            for origin_edge in correlated_edges(origin) {
                if origin_edge.graph_id == edgeid.value
                    && origin_edge.percent_along <= destination_edge.percent_along
                {
                    return true;
                }
            }
        }
    }
    false
}

/// The correlated edges of a location (`location.correlation().edges()`).
#[must_use]
pub fn correlated_edges(location: &Location) -> &[proto::PathEdge] {
    location.correlation.as_ref().map_or(&[][..], |c| &c.edges[..])
}

/// `location.ll()` as a [`PointLL`] (the proto default is 0,0).
#[must_use]
pub fn location_ll(location: &Location) -> PointLL {
    loki::pbf::to_ll(location)
}

/// `path_edge.ll()` as a [`PointLL`].
#[must_use]
pub fn path_edge_ll(edge: &proto::PathEdge) -> PointLL {
    loki::pbf::point_ll(&edge.ll.unwrap_or_default())
}

/// `TimeInfo::make(location, reader, tz_cache)`: the timezone of the end node of the first
/// correlated edge that has one. May replace a `"current"` date time on the location.
pub fn time_info_make(location: &mut Location, reader: &dyn GraphAccess) -> TimeInfo {
    if location.date_time.is_empty() {
        return TimeInfo::invalid();
    }
    let mut tzs = Vec::new();
    for pe in correlated_edges(location) {
        let mut tile = None;
        let Some(edge) = reader.directededge(GraphId::from_value(pe.graph_id), &mut tile) else {
            // the C++ dereferences a null edge here
            tzs.push(0);
            continue;
        };
        let end = edge.endnode();
        let tz = if reader.get_graph_tile_reuse(end, &mut tile) {
            tile.as_ref()
                .and_then(|t| t.node(end.id() as usize).ok())
                .map_or(0, |n| n.timezone() as i32)
        } else {
            0
        };
        tzs.push(tz);
        if tz != 0 {
            break;
        }
    }
    TimeInfo::make_from_candidates(&mut location.date_time, tzs, None)
}

/// `GraphReader::GetTimezone(node, tile)`.
#[must_use]
pub fn get_timezone(reader: &dyn GraphAccess, node: GraphId) -> u32 {
    reader
        .get_graph_tile(node)
        .and_then(|t| t.node(node.id() as usize).ok().map(baldr::NodeInfo::timezone))
        .unwrap_or(0)
}

/// `GraphReader::GetTimezoneFromEdge(edge, tile)`.
#[must_use]
pub fn get_timezone_from_edge(reader: &dyn GraphAccess, edge: GraphId) -> u32 {
    let mut tile = None;
    let Some(de) = reader.directededge(edge, &mut tile) else {
        return 0;
    };
    // GetDirectedEdgeNodes: (begin node, end node)
    let mut opp_tile = tile.clone();
    let begin = reader.get_begin_node_id(&de, &mut opp_tile);
    let end = de.endnode();
    let mut t = None;
    if let Some(n) = reader.nodeinfo(begin, &mut t) {
        return n.timezone();
    }
    let mut t = None;
    if let Some(n) = reader.nodeinfo(end, &mut t) {
        return n.timezone();
    }
    0
}

/// `GraphTile::GetNextDeparture`: the next departure along `lineid` at or after `current_time`
/// valid on the given day.
#[allow(clippy::fn_params_excessive_bools)]
#[must_use]
pub fn get_next_departure(
    tile: &GraphTile,
    lineid: u32,
    current_time: u32,
    day: u32,
    dow: u32,
    date_before_tile: bool,
    wheelchair: bool,
    bicycle: bool,
) -> Option<TransitDeparture> {
    use baldr::transit::{K_FIXED_SCHEDULE, K_FREQUENCY_SCHEDULE};
    let departures = tile.transit_departures();
    let count = departures.len();
    if count == 0 {
        return None;
    }
    let mut low: i32 = 0;
    let mut high: i32 = count as i32 - 1;
    let mut found = count;
    while low <= high {
        let mid = (low + high) / 2;
        let dep = &departures[mid as usize];
        if lineid == dep.lineid()
            && ((current_time <= dep.departure_time() && dep.departure_type() == K_FIXED_SCHEDULE)
                || (current_time <= dep.end_time() && dep.departure_type() == K_FREQUENCY_SCHEDULE))
        {
            found = mid as usize;
            high = mid - 1;
        } else if lineid < dep.lineid() {
            high = mid - 1;
        } else {
            low = mid + 1;
        }
    }
    let schedules = tile.transit_schedules();
    while found < count && departures[found].lineid() == lineid {
        let d = &departures[found];
        let schedule_valid = schedules
            .get(d.schedule_index() as usize)
            .is_some_and(|s| s.is_valid(day, dow, date_before_tile));
        if (wheelchair && !d.wheelchair_accessible())
            || (bicycle && !d.bicycle_accessible())
            || !schedule_valid
        {
            found += 1;
            continue;
        }
        if d.departure_type() == K_FIXED_SCHEDULE {
            return Some(*d);
        }
        let mut departure_time = d.departure_time();
        let end_time = d.end_time();
        let frequency = d.frequency();
        while departure_time < current_time && departure_time < end_time {
            departure_time += frequency;
        }
        if departure_time >= end_time {
            found += 1;
            continue;
        }
        return TransitDeparture::new_frequency(
            d.lineid(),
            d.tripid(),
            d.routeindex(),
            d.blockid(),
            d.headsign_offset(),
            departure_time,
            d.end_time(),
            d.frequency(),
            d.elapsed_time(),
            d.schedule_index(),
            d.wheelchair_accessible(),
            d.bicycle_accessible(),
        )
        .ok();
    }
    None
}

/// `GraphTile::GetTransitOperatorId`.
pub fn get_transit_operator_id(
    tile: &GraphTile,
    routeid: u32,
    operators: &mut HashMap<String, u32>,
) -> Result<u32> {
    let routes = tile.transit_routes();
    if routes.is_empty() {
        return Ok(0);
    }
    let Some(route) = routes.get(routeid as usize) else {
        return Err(ThorError::runtime("GraphTile GetTransitRoute index out of bounds"));
    };
    if route.op_by_onestop_id_offset() != 0 {
        let operator_name = tile.get_name(route.op_by_onestop_id_offset())?;
        if let Some(id) = operators.get(&operator_name) {
            return Ok(*id);
        }
        let id = operators.len() as u32 + 1;
        operators.insert(operator_name, id);
        return Ok(id);
    }
    Ok(0)
}

// ---------------------------------------------------------------------------------------------
// Options accessors with the C++ protobuf getter defaults
// ---------------------------------------------------------------------------------------------

/// `options.verbose()`
#[must_use]
pub fn opt_verbose(o: &Options) -> bool {
    matches!(o.has_verbose, Some(proto::options::HasVerbose::Verbose(true)))
}

/// `options.shape_format()`
#[must_use]
pub fn opt_shape_format(o: &Options) -> proto::ShapeFormat {
    match o.has_shape_format {
        Some(proto::options::HasShapeFormat::ShapeFormat(v)) => {
            proto::ShapeFormat::try_from(v).unwrap_or(proto::ShapeFormat::Polyline6)
        }
        None => proto::ShapeFormat::Polyline6,
    }
}

/// `options.matrix_locations()`
#[must_use]
pub fn opt_matrix_locations(o: &Options) -> u32 {
    match o.has_matrix_locations {
        Some(proto::options::HasMatrixLocations::MatrixLocations(v)) => v,
        None => 0,
    }
}

/// `options.generalize()` and whether it is set.
#[must_use]
pub fn opt_generalize(o: &Options) -> Option<f32> {
    match o.has_generalize {
        Some(proto::options::HasGeneralize::Generalize(v)) => Some(v),
        None => None,
    }
}

/// `options.denoise()`
#[must_use]
pub fn opt_denoise(o: &Options) -> f32 {
    match o.has_denoise {
        Some(proto::options::HasDenoise::Denoise(v)) => v,
        None => 0.0,
    }
}

/// `options.expansion_action()`
#[must_use]
pub fn opt_expansion_action(o: &Options) -> i32 {
    match o.has_expansion_action {
        Some(proto::options::HasExpansionAction::ExpansionAction(v)) => v,
        None => 0,
    }
}

/// `options.date_time_type() == Options::invariant`
#[must_use]
pub fn opt_is_invariant(o: &Options) -> bool {
    o.date_time_type == proto::options::DateTimeType::Invariant as i32
}

/// The predecessor of a label, or `None` at an origin (`kInvalidLabel`).
#[inline]
#[must_use]
pub fn predecessor_of<L>(labels: &[L], label: &EdgeLabel) -> Option<usize> {
    let p = label.predecessor();
    (p != K_INVALID_LABEL && (p as usize) < labels.len()).then_some(p as usize)
}

// ---------------------------------------------------------------------------------------------
// worker.cc helpers (C2-local copies)
// ---------------------------------------------------------------------------------------------

/// `kMaxDistances` of `thor/worker.cc`: the maximum candidate score per costing.
const K_MAX_DISTANCES: [(&str, f32); 15] = [
    ("auto", 43200.0),
    ("auto_data_fix", 43200.0),
    ("auto_shorter", 43200.0),
    ("bicycle", 7200.0),
    ("bus", 43200.0),
    ("hov", 43200.0),
    ("motor_scooter", 14400.0),
    ("motorcycle", 14400.0),
    ("multimodal", 7200.0),
    ("pedestrian", 7200.0),
    ("transit", 14400.0),
    ("truck", 43200.0),
    ("taxi", 43200.0),
    ("bikeshare", 7200.0),
    ("auto_pedestrian", 43200.0),
];
const K_DISTANCE_SCALE: f32 = 10.0;

/// `thor_worker_t::adjust_locations`: moves filtered candidates up when they are the only ones,
/// penalizes filtered candidates, squares and normalizes the scores and clamps them.
pub fn adjust_locations(request: &mut proto::Api) {
    let Some(options) = request.options.as_mut() else {
        return;
    };
    let costing = sif::parse::costing_enum_name_i32(options.costing_type);
    let max_score = K_MAX_DISTANCES
        .iter()
        .find(|(n, _)| *n == costing)
        .map(|(_, d)| *d);
    let mut warnings = 0usize;
    for locations in [&mut options.locations, &mut options.sources, &mut options.targets] {
        for location in locations.iter_mut() {
            let skip_ranking = location.skip_ranking_candidates;
            let correlation = location.correlation.get_or_insert_with(Default::default);

            if correlation.edges.is_empty() && !correlation.filtered_edges.is_empty() {
                let filtered = std::mem::take(&mut correlation.filtered_edges);
                correlation.edges.extend(filtered);
                warnings += 1;
            }

            if !correlation.edges.is_empty() && !correlation.filtered_edges.is_empty() {
                let mut max_dist = correlation.edges[0].distance;
                for e in &correlation.edges[1..] {
                    if max_dist < e.distance {
                        max_dist = e.distance;
                    }
                }
                for filtered_edge in &mut correlation.filtered_edges {
                    filtered_edge.distance = filtered_edge.distance + 3600.0 + max_dist;
                }
            }

            let mut min_score = f32::MAX;
            for candidate in correlation
                .edges
                .iter_mut()
                .chain(correlation.filtered_edges.iter_mut())
            {
                if skip_ranking {
                    candidate.distance = 0.0;
                } else {
                    candidate.distance =
                        candidate.distance * candidate.distance * f64::from(K_DISTANCE_SCALE);
                }
                if f64::from(min_score) > candidate.distance {
                    min_score = candidate.distance as f32;
                }
            }

            for candidate in correlation
                .edges
                .iter_mut()
                .chain(correlation.filtered_edges.iter_mut())
            {
                candidate.distance -= f64::from(min_score);
                if let Some(max_score) = max_score
                    && candidate.distance > f64::from(max_score)
                {
                    candidate.distance = f64::from(max_score);
                }
            }
        }
    }
    // the C++ adds the code only, without a description
    for _ in 0..warnings {
        request
            .info
            .get_or_insert_with(Default::default)
            .warnings
            .push(proto::CodedDescription {
                description: String::new(),
                code: 215,
            });
    }
}
