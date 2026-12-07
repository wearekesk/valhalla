//! Port of `valhalla/thor/pathalgorithm.h` and `valhalla/thor/pathinfo.h`: the interface of
//! the route path algorithms, the path they return and helpers they share.

use std::sync::{Arc, LazyLock, Mutex};

use baldr::{DirectedEdge, GraphId, GraphTile, K_INVALID_RESTRICTION, NodeInfo, TimeInfo};
use errors::ValhallaError;
use graph_reader::{GraphReader, GraphTilePtr};
use proto::{Correlation, Location, Options, PathEdge};
use sif::{Cost, ModeCosting, TravelMode};

use crate::edgestatus::{EdgeStatus, EdgeStatusRef};

/// `kBucketCount`
pub const K_BUCKET_COUNT: u32 = 20000;
/// `kInterruptIterationsInterval`
pub const K_INTERRUPT_ITERATIONS_INTERVAL: usize = 5000;

/// `thor::ExpansionType`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ExpansionType {
    Forward = 0,
    Reverse = 1,
    Multimodal = 2,
}

/// The interrupt callback: C++ calls a `std::function<void()>` that throws to abort; here it
/// returns the error to abort with.
pub type InterruptFn = Arc<dyn Fn() -> Result<()> + Send + Sync>;

/// Errors of thor: `valhalla_exception_t`, with the C++ `std::exception`s as the 499 the thor
/// worker turns them into.
pub type Result<T, E = ValhallaError> = std::result::Result<T, E>;

/// One call of the C++ `expansion_callback_t`. Only the matrix algorithms set
/// `expansion_index`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpansionEvent {
    pub edgeid: GraphId,
    pub prev_edgeid: GraphId,
    pub algorithm: &'static str,
    pub status: proto::expansion::EdgeStatus,
    pub duration: f32,
    pub distance: u32,
    pub cost: f32,
    pub expansion_type: proto::expansion::ExpansionType,
    pub flow_sources: u8,
    /// the raw `valhalla::TravelMode` so [`TRAVEL_MODE_SENTINEL`] can be passed
    pub mode: i32,
    pub expansion_index: u32,
}

/// `expansion_callback_t`. C++ copies the one lambda into every algorithm, all writing to the
/// same expansion, so the callback is shared.
pub type ExpansionCallback = Arc<Mutex<dyn FnMut(&GraphReader, &ExpansionEvent) + Send>>;

/// Invokes an expansion callback.
pub fn emit(cb: &ExpansionCallback, reader: &GraphReader, event: &ExpansionEvent) {
    let mut f = cb.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(reader, event);
}

/// `TravelMode::TravelMode_INT_MAX_SENTINEL_DO_NOT_USE_`: "no travel mode" for the expansion
/// callback.
pub const TRAVEL_MODE_SENTINEL: i32 = i32::MAX;

/// `thor::PathInfo`: one edge of a path, passed from a path algorithm to the trip leg builder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathInfo {
    /// Travel mode along this edge
    pub mode: TravelMode,
    /// Elapsed cost at the end of the edge including any turn cost at the start
    pub elapsed_cost: Cost,
    /// Trip id (0 if not a transit edge)
    pub trip_id: u32,
    /// Directed edge id
    pub edgeid: GraphId,
    /// Distance (meters) from the start to the edge
    pub path_distance: f32,
    pub restriction_index: u8,
    /// Turn cost at the beginning of the edge
    pub transition_cost: Cost,
    /// The start node of the edge is an inner node of a recovered shortcut
    pub start_node_is_recovered: bool,
    pub is_shortcut: bool,
    /// The edge is not connected to the previous edge
    pub is_disconnected: bool,
}

impl PathInfo {
    /// The constructor with the C++ default arguments for the rest.
    #[must_use]
    pub fn new(mode: TravelMode, c: Cost, edge: GraphId, tripid: u32, path_distance: f32) -> Self {
        Self::with_all(
            mode,
            c,
            edge,
            tripid,
            path_distance,
            K_INVALID_RESTRICTION,
            Cost::default(),
            false,
            false,
        )
    }

    #[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]
    #[must_use]
    pub fn with_all(
        mode: TravelMode,
        c: Cost,
        edge: GraphId,
        tripid: u32,
        path_distance: f32,
        restriction_idx: u8,
        tc: Cost,
        start_node_is_recovered: bool,
        is_shortcut: bool,
    ) -> Self {
        Self {
            mode,
            elapsed_cost: c,
            trip_id: tripid,
            edgeid: edge,
            path_distance,
            restriction_index: restriction_idx,
            transition_cost: tc,
            start_node_is_recovered,
            is_shortcut,
            is_disconnected: false,
        }
    }
}

impl std::fmt::Display for PathInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "mode: {}, elapsed_time: {:.3}, elapsed_cost: {:.3}, trip_id: {}, edgeid: {}, \
             path_distance{:.3}, transition_time: {:.3}, transition_cost: {:.3}",
            self.mode.0,
            self.elapsed_cost.secs,
            self.elapsed_cost.cost,
            self.trip_id,
            self.edgeid,
            self.path_distance,
            self.transition_cost.secs,
            self.transition_cost.cost
        )
    }
}

/// State every C++ `PathAlgorithm` carries in the base class.
pub struct PathAlgorithmBase {
    pub interrupt: Option<InterruptFn>,
    /// The path includes a ferry
    pub has_ferry: bool,
    /// Whether to deny access into not-thru regions (cleared on the second pass)
    pub not_thru_pruning: bool,
    pub expansion_callback: Option<ExpansionCallback>,
    pub max_reserved_labels_count: u32,
    pub clear_reserved_memory: bool,
}

impl std::fmt::Debug for PathAlgorithmBase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PathAlgorithmBase")
            .field("has_ferry", &self.has_ferry)
            .field("not_thru_pruning", &self.not_thru_pruning)
            .field("max_reserved_labels_count", &self.max_reserved_labels_count)
            .field("clear_reserved_memory", &self.clear_reserved_memory)
            .finish_non_exhaustive()
    }
}

impl PathAlgorithmBase {
    #[must_use]
    pub fn new(max_reserved_labels_count: u32, clear_reserved_memory: bool) -> Self {
        Self {
            interrupt: None,
            has_ferry: false,
            not_thru_pruning: true,
            expansion_callback: None,
            max_reserved_labels_count,
            clear_reserved_memory,
        }
    }

    /// Calls the interrupt callback, if any.
    ///
    /// # Errors
    /// The error the callback aborts with.
    #[inline]
    pub fn check_interrupt(&self) -> Result<()> {
        match &self.interrupt {
            Some(f) => f(),
            None => Ok(()),
        }
    }
}

/// `thor::PathAlgorithm`: computes the best path(s) between two correlated locations.
pub trait PathAlgorithm {
    fn base(&self) -> &PathAlgorithmBase;
    fn base_mut(&mut self) -> &mut PathAlgorithmBase;

    /// `GetBestPath`: the path edges (with elapsed cost and mode at the end of each), one
    /// vector per path found (more than one with alternates).
    ///
    /// # Errors
    /// Interrupts and the C++ exceptions thrown while searching.
    fn get_best_path(
        &mut self,
        origin: &mut Location,
        dest: &mut Location,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError>;

    /// The name of the algorithm.
    fn name(&self) -> &'static str;

    /// Clear the temporary information generated during path construction.
    fn clear(&mut self);

    fn set_interrupt(&mut self, interrupt: Option<InterruptFn>) {
        self.base_mut().interrupt = interrupt;
    }

    /// Does the path include a ferry?
    fn has_ferry(&self) -> bool {
        self.base().has_ferry
    }

    /// Only cleared on the second pass, to allow entering not-thru regions.
    fn set_not_thru_pruning(&mut self, pruning: bool) {
        self.base_mut().not_thru_pruning = pruning;
    }

    fn not_thru_pruning(&self) -> bool {
        self.base().not_thru_pruning
    }

    fn set_track_expansion(&mut self, callback: Option<ExpansionCallback>) {
        self.base_mut().expansion_callback = callback;
    }
}

static EMPTY_CORRELATION: LazyLock<Correlation> = LazyLock::new(Correlation::default);

/// `location.correlation()`: the default message when unset.
#[inline]
#[must_use]
pub fn correlation(location: &Location) -> &Correlation {
    location.correlation.as_ref().unwrap_or(&EMPTY_CORRELATION)
}

/// `location.correlation().edges()`
#[inline]
#[must_use]
pub fn correlated_edges(location: &Location) -> &[PathEdge] {
    &correlation(location).edges
}

/// `location.mutable_correlation()`
#[inline]
pub fn correlation_mut(location: &mut Location) -> &mut Correlation {
    location
        .correlation
        .get_or_insert_with(Correlation::default)
}

/// The lat/lng of a correlated edge (`edge.ll()`), defaulting like protobuf.
#[inline]
#[must_use]
pub fn path_edge_ll(edge: &PathEdge) -> midgard::PointLL {
    edge.ll.as_ref().map_or_else(
        || midgard::PointLL::new(0.0, 0.0),
        |ll| midgard::PointLL::new(latlng_lng(ll), latlng_lat(ll)),
    )
}

/// `LatLng::lng()`
#[inline]
#[must_use]
pub fn latlng_lng(ll: &proto::LatLng) -> f64 {
    match ll.has_lng {
        Some(proto::lat_lng::HasLng::Lng(v)) => v,
        None => 0.0,
    }
}

/// `LatLng::lat()`
#[inline]
#[must_use]
pub fn latlng_lat(ll: &proto::LatLng) -> f64 {
    match ll.has_lat {
        Some(proto::lat_lng::HasLat::Lat(v)) => v,
        None => 0.0,
    }
}

/// `IsTrivial`: the origin and destination are on the same edge with the origin first.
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

/// `TimeInfo::make(Location&, GraphReader&, ...)`: the time at a location, in the timezone of
/// the end node of its first candidate edge that has one. "current" is replaced in the
/// location's `date_time`.
pub fn make_time_info(location: &mut Location, reader: &GraphReader) -> TimeInfo {
    if location.date_time.is_empty() {
        return TimeInfo::invalid();
    }
    let edges: Vec<GraphId> = correlated_edges(location)
        .iter()
        .map(|pe| GraphId::from_value(pe.graph_id))
        .collect();
    let timezones = edges.into_iter().map(|id| {
        let mut tile: Option<GraphTilePtr> = None;
        reader.directededge(id, &mut tile).map_or(0, |edge| {
            reader.get_timezone(edge.endnode(), &mut tile) as i32
        })
    });
    TimeInfo::make_from_candidates(&mut location.date_time, timezones, None)
}

/// `EdgeMetadata`: a directed edge, its id and a handle on its status, advanced together over
/// the outbound edges of a node.
#[derive(Debug, Clone, Copy)]
pub struct EdgeMetadata {
    /// index of the edge within its tile's directed edges
    pub edge_index: u32,
    pub edge_id: GraphId,
    pub edge_status: EdgeStatusRef,
}

impl EdgeMetadata {
    /// `EdgeMetadata::make`: the first outbound edge of `node`.
    #[inline]
    pub fn make(
        node: GraphId,
        nodeinfo: &NodeInfo,
        tile: &GraphTile,
        edge_status: &mut EdgeStatus,
    ) -> Self {
        Self::make_with_path(node, nodeinfo, tile, edge_status, 0)
    }

    /// `EdgeMetadata::make` with the path id used by multi-path searches.
    #[inline]
    pub fn make_with_path(
        node: GraphId,
        nodeinfo: &NodeInfo,
        tile: &GraphTile,
        edge_status: &mut EdgeStatus,
        path_id: u8,
    ) -> Self {
        let edge_id = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        let edge_status = edge_status.get_ptr(edge_id, tile, path_id);
        Self {
            edge_index: nodeinfo.edge_index(),
            edge_id,
            edge_status,
        }
    }

    /// An edge given by id (used for the u-turn at nodes that deny access).
    #[inline]
    pub fn for_edge(edge_id: GraphId, tile: &GraphTile, edge_status: &mut EdgeStatus) -> Self {
        Self {
            edge_index: edge_id.id(),
            edge_id,
            edge_status: edge_status.get_ptr(edge_id, tile, 0),
        }
    }

    /// The directed edge in `tile`.
    #[inline]
    #[must_use]
    pub fn edge<'t>(&self, tile: &'t GraphTile) -> &'t DirectedEdge {
        &tile.directed_edges()[self.edge_index as usize]
    }

    /// `++meta`
    #[inline]
    pub fn increment(&mut self) {
        self.edge_index += 1;
        self.edge_id.increment();
        self.edge_status.increment();
    }
}

/// The error a C++ `std::exception` (logic_error, runtime_error, tile_gone_error_t) becomes when
/// it reaches the thor worker: `valhalla_exception_t{499, e.what()}`.
#[must_use]
pub fn std_exception(message: impl AsRef<str>) -> ValhallaError {
    ValhallaError::new(499, message.as_ref())
}

/// A C++ `std::exception` from a call into baldr/midgard, as the 499 it becomes.
#[must_use]
pub fn std_error(e: impl std::fmt::Display) -> ValhallaError {
    std_exception(e.to_string())
}

/// `tile_gone_error_t(prefix, edgeid)`.
#[must_use]
pub fn tile_gone_error(prefix: &str, edgeid: GraphId) -> ValhallaError {
    std_exception(format!(
        "{prefix}, tile no longer available {}",
        edgeid.tile_base()
    ))
}
