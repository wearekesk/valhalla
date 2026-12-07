//! Port of `valhalla/thor/route_matcher.h` and `src/thor/route_matcher.cc`: an "edge walking"
//! matcher for input shapes that are the exact shape of a prior Valhalla route. It walks the
//! shape comparing it to edge end node positions to form the list of edges.
//!
//! The walk is generic over [`WalkReader`], implemented for [`GraphReader`] (`trace_route`) and
//! for loki's [`GraphAccess`] (linear cost factors, through [`ThorRouteMatcher`]).

use baldr::datetime::{TzSysInfoCache, get_tz_db, seconds_to_date};
use baldr::tile_hierarchy::TileHierarchy;
use baldr::{
    DirectedEdge, GraphId, GraphTile, GraphTilePtr, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL,
    K_INVALID_RESTRICTION, LimitedGraphReader, TimeInfo, Use,
};
use errors::ValhallaError;
use graph_reader::GraphReader;
use loki::graph::GraphAccess;
use midgard::{Coord as _, PointLL};
use proto::{LinearFeatureCost, Location, Options, PathEdge};
use sif::{Cost, CostPtr, EdgeLabel, InternalTurn, ModeCosting, TravelMode};

use crate::pathalgorithm::{PathInfo, correlated_edges, correlation_mut, latlng_lat, latlng_lng};

/// Total distance match delta
const K_TOTAL_DISTANCE_EPSILON: f32 = 5.0;

/// Minimum tolerance for edge length
const K_MIN_LENGTH_TOLERANCE: f32 = 10.0;

/// The graph access the edge walk needs.
pub trait WalkReader {
    /// `GetGraphTile(id)`
    fn walk_tile(&self, id: GraphId) -> Option<GraphTilePtr>;
    /// `GetOpposingEdgeId(edgeid)`
    fn walk_opposing_edge_id(&self, edgeid: GraphId) -> GraphId;
    /// The reader handed to `TransitionCost`.
    fn walk_limited(&self) -> &dyn LimitedGraphReader;
}

impl WalkReader for GraphReader {
    fn walk_tile(&self, id: GraphId) -> Option<GraphTilePtr> {
        self.get_graph_tile(id)
    }
    fn walk_opposing_edge_id(&self, edgeid: GraphId) -> GraphId {
        self.get_opposing_edge_id(edgeid, &mut None)
    }
    fn walk_limited(&self) -> &dyn LimitedGraphReader {
        self
    }
}

impl WalkReader for dyn GraphAccess + '_ {
    fn walk_tile(&self, id: GraphId) -> Option<GraphTilePtr> {
        self.get_graph_tile(id)
    }
    fn walk_opposing_edge_id(&self, edgeid: GraphId) -> GraphId {
        self.get_opposing_edge_id(edgeid, &mut None)
    }
    fn walk_limited(&self) -> &dyn LimitedGraphReader {
        self
    }
}

/// The request types `FormPath` walks: `valhalla::Options` and `valhalla::LinearFeatureCost`.
pub trait RouteShape {
    fn shape(&self) -> &[Location];
    fn shape_mut(&mut self) -> &mut Vec<Location>;
    fn locations(&self) -> &[Location];
}

impl RouteShape for Options {
    fn shape(&self) -> &[Location] {
        &self.shape
    }
    fn shape_mut(&mut self) -> &mut Vec<Location> {
        &mut self.shape
    }
    fn locations(&self) -> &[Location] {
        &self.locations
    }
}

impl RouteShape for LinearFeatureCost {
    fn shape(&self) -> &[Location] {
        &self.shape
    }
    fn shape_mut(&mut self) -> &mut Vec<Location> {
        &mut self.shape
    }
    fn locations(&self) -> &[Location] {
        &self.locations
    }
}

/// A C++ `std::runtime_error` / `std::logic_error`, reported by the worker as 499.
fn runtime_error(message: &str) -> ValhallaError {
    ValhallaError::new(499, message)
}

/// `to_ll(location.ll())`
fn to_ll(location: &Location) -> PointLL {
    location.ll.as_ref().map_or_else(
        || PointLL::new(0.0, 0.0),
        |ll| PointLL::new(latlng_lng(ll), latlng_lat(ll)),
    )
}

/// `location.time()`
fn location_time(location: &Location) -> f64 {
    match location.has_time {
        Some(proto::location::HasTime::Time(t)) => t,
        None => 0.0,
    }
}

/// The end edge candidate and the partial distance along it.
type EndEdge = (PathEdge, f32);

/// `end_node_t`: start node of each end edge (the first inserted wins, as `unordered_map::insert`).
#[derive(Default)]
struct EndNodes(Vec<(GraphId, EndEdge)>);

impl EndNodes {
    fn insert(&mut self, node: GraphId, value: EndEdge) {
        if self.find(node).is_none() {
            self.0.push((node, value));
        }
    }
    fn find(&self, node: GraphId) -> Option<&EndEdge> {
        self.0.iter().find(|(n, _)| *n == node).map(|(_, v)| v)
    }
}

/// `followed_edges_t`: per shape index and level, the last edge (from the node's first edge)
/// and transition followed.
type FollowedEdges = Vec<Vec<(u32, u32)>>;

/// The length to compare to an edge length.
fn length_comparison(length: f32, exact_match: bool) -> f32 {
    let (t, max_t) = if exact_match {
        (length * 0.05f32, 25.0f32)
    } else {
        (length * 0.1f32, 100.0f32)
    };
    let tolerance = if t < K_MIN_LENGTH_TOLERANCE {
        K_MIN_LENGTH_TOLERANCE
    } else if t > max_t {
        max_t
    } else {
        t
    };
    length + tolerance
}

/// Are the intermediate shape points also on the edge?
fn check_shape(tile: &GraphTile, de: &DirectedEdge, shape: &[Location], from: u32, to: u32) -> bool {
    if to - from == 1 && de.length() == 0 {
        return true;
    }
    let Some(edge_shape) = tile.edgeinfo(de).ok().and_then(|ei| ei.shape().ok()) else {
        return false;
    };
    let size = edge_shape.len() as u32;
    let mut i = size.wrapping_sub(to - from) as i32;
    if i < 1 || (from > 0 && i != 1) {
        return false;
    }
    let forward = de.forward();
    let mut j = from + 1;
    while j < to {
        let shape_idx = if forward {
            i as u32
        } else {
            size - 1 - i as u32
        };
        if !to_ll(&shape[j as usize]).approximately_equal(&edge_shape[shape_idx as usize]) {
            return false;
        }
        i += 1;
        j += 1;
    }
    true
}

/// `GetEndEdges`: the end edges by the node that terminates the edge walk.
fn get_end_edges<R: WalkReader + ?Sized>(
    reader: &R,
    destination: &Location,
) -> Result<EndNodes, ValhallaError> {
    let mut end_nodes = EndNodes::default();
    for edge in correlated_edges(destination) {
        // If destination is at a node - skip any outbound edge
        let graphid = GraphId::from_value(edge.graph_id);
        if edge.begin_node || !graphid.is_valid() {
            continue;
        }

        // The start of the end edge, unless the end edge ends at a node
        if edge.end_node {
            let tile = reader
                .walk_tile(graphid)
                .ok_or_else(|| runtime_error("Couldn't get the end edge tile"))?;
            let directededge = &tile.directed_edges()[graphid.id() as usize];
            end_nodes.insert(directededge.endnode(), (edge.clone(), 0.0));
        } else {
            let opp_edge_id = reader.walk_opposing_edge_id(graphid);
            let Some(tile) = reader.walk_tile(opp_edge_id) else {
                return Err(runtime_error("Couldn't get the opposing edge tile"));
            };
            let opp_edge = &tile.directed_edges()[opp_edge_id.id() as usize];

            // Partial distance along end edge
            let dist = (f64::from(opp_edge.length()) * edge.percent_along) as f32;
            end_nodes.insert(opp_edge.endnode(), (edge.clone(), dist));
        }
    }
    if end_nodes.0.is_empty() {
        return Err(runtime_error("No valid end edges are found"));
    }
    Ok(end_nodes)
}

/// The costing of the travel mode.
fn costing_of(mode_costing: &ModeCosting, mode: TravelMode) -> Result<&CostPtr, ValhallaError> {
    mode_costing
        .get(mode.0 as usize)
        .and_then(Option::as_ref)
        .ok_or_else(|| runtime_error("No costing for the travel mode"))
}

/// The C++ `EdgeLabel` built with the 11-argument constructor.
fn walk_label(
    edge_id: GraphId,
    de: &DirectedEdge,
    mode: TravelMode,
    has_measured_speed: bool,
    turn: InternalTurn,
) -> EdgeLabel {
    EdgeLabel::new(
        K_INVALID_LABEL,
        edge_id,
        de,
        Cost::default(),
        0.0,
        mode,
        0,
        K_INVALID_RESTRICTION,
        true,
        has_measured_speed,
        turn,
        0,
        false,
        false,
        0,
    )
}

/// The state of one edge walk shared by the recursive expansion.
struct Walk<'a, R: WalkReader + ?Sized> {
    costing: &'a CostPtr,
    mode: TravelMode,
    reader: &'a R,
    shape: &'a [Location],
    distances: &'a [(f32, f32)],
    time_info: TimeInfo,
    use_timestamps: bool,
    end_nodes: &'a EndNodes,
    use_shortcuts: bool,
    tz_cache: TzSysInfoCache,
}

impl<R: WalkReader + ?Sized> Walk<'_, R> {
    /// `expand_from_node`: walks the shape ahead from a correlated node to the next one. True
    /// once the end node is found (with the distance approximately what it should be).
    #[allow(clippy::too_many_arguments)]
    fn expand_from_node(
        &mut self,
        correlated_index: usize,
        tile: &GraphTilePtr,
        node: GraphId,
        prev_edge_label: &mut EdgeLabel,
        elapsed: &mut Cost,
        path_infos: &mut Vec<PathInfo>,
        from_transition: bool,
        end_node: &mut GraphId,
        followed_edges: &mut FollowedEdges,
    ) -> bool {
        // Done when the node is a stop node and the accumulated distance plus the partial last
        // edge distance is approximately the total distance
        if let Some(n) = self.end_nodes.find(node)
            && midgard::util_core::equal::<f32>(
                self.distances[correlated_index].1 + n.1,
                self.distances[self.distances.len() - 1].1,
                K_TOTAL_DISTANCE_EPSILON,
            )
        {
            // can't end on a shortcut
            return match path_infos.last() {
                Some(p) if p.is_shortcut => false,
                _ => {
                    *end_node = node;
                    true
                }
            };
        }

        // Get the last edge followed from this index
        let level = node.level() as usize;
        let start_de = followed_edges[correlated_index][level].0;

        let Ok(nodeinfo) = tile.node_by_id(node) else {
            return false;
        };
        let nodeinfo = *nodeinfo;
        // As in C++, the edge pointer and id start at the node's first edge even when resuming
        // from a later `start_de`.
        let mut edge_id = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        let edges = tile.directed_edges();
        for i in start_de..nodeinfo.edge_count() {
            let de = &edges[(nodeinfo.edge_index() + (i - start_de)) as usize];
            let this_edge_id = edge_id;
            edge_id.increment();
            // Mark the directed edge as already followed
            followed_edges[correlated_index][level].0 = i;

            // Skip shortcuts and transit connection edges
            if (!self.use_shortcuts && de.is_shortcut()) || de.use_type() == Use::TransitConnection {
                continue;
            }

            // Look back 1-2 edges to avoid loops on edges shorter than the lat,lng tolerance
            let n = path_infos.len();
            if n > 1
                && (this_edge_id == path_infos[n - 2].edgeid
                    || this_edge_id == path_infos[n - 1].edgeid)
            {
                continue;
            }

            // Get the end node LL and set up the length comparison
            let Some(end_node_tile) = self.reader.walk_tile(de.endnode()) else {
                continue;
            };
            let Ok(de_end_ll) = end_node_tile.node_ll(de.endnode()) else {
                continue;
            };
            let de_length = length_comparison(de.length() as f32, true);

            // Process the edge until the shape matches its end node or the shape is longer
            let mut index = correlated_index + 1;
            let mut length = 0.0f32;
            while index < self.shape.len() {
                // Exclude edge if length along shape is longer than the edge length
                length += self.distances[index].0;
                if length > de_length {
                    break;
                }

                // Found a match if shape equals directed edge LL within tolerance
                if to_ll(&self.shape[index]).approximately_equal(&de_end_ll)
                    && (de.length() as f32) < length_comparison(length, true)
                    && check_shape(tile, de, self.shape, correlated_index as u32, index as u32)
                {
                    // What time it is right now
                    let offset_time_info = self.time_info.forward(
                        elapsed.secs,
                        nodeinfo.timezone() as i32,
                        Some(&mut self.tz_cache),
                    );

                    // Cost of traversing the node and the edge
                    let transition_cost = self.costing.transition_cost(
                        de,
                        &nodeinfo,
                        prev_edge_label,
                        tile,
                        self.reader.walk_limited(),
                        false,
                    );
                    let mut flow_sources = 0u8;
                    let cost = transition_cost
                        + self.costing.edge_cost_at(
                            de,
                            this_edge_id,
                            tile,
                            &offset_time_info,
                            &mut flow_sources,
                        );
                    *elapsed += cost;
                    // overwrite time with timestamps
                    if self.use_timestamps {
                        elapsed.secs = (location_time(&self.shape[index])
                            - location_time(&self.shape[0])) as f32;
                    }

                    // Add edge and update correlated index
                    path_infos.push(PathInfo::with_all(
                        self.mode,
                        *elapsed,
                        this_edge_id,
                        0,
                        0.0,
                        K_INVALID_RESTRICTION,
                        transition_cost,
                        false,
                        de.is_shortcut(),
                    ));

                    let turn = self.costing.base().turn_type(
                        prev_edge_label.opp_local_idx(),
                        &nodeinfo,
                        de,
                        None,
                    );
                    *prev_edge_label = walk_label(
                        this_edge_id,
                        de,
                        self.mode,
                        (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                        turn,
                    );

                    // Continue walking shape to find the end edge
                    if self.expand_from_node(
                        index,
                        &end_node_tile,
                        de.endnode(),
                        prev_edge_label,
                        elapsed,
                        path_infos,
                        false,
                        end_node,
                        followed_edges,
                    ) {
                        return true;
                    }
                    // Match failed along this edge: undo it and try the next edge
                    *elapsed -= cost;
                    path_infos.pop();
                    break;
                }
                index += 1;
            }
        }

        // Get the last transition followed from this index
        let start_trans = followed_edges[correlated_index][level].1;

        // Handle transitions - expand from the transition end nodes
        if !from_transition && nodeinfo.transition_count() > 0 {
            let Ok(transitions) = tile.node_transitions(&nodeinfo) else {
                return false;
            };
            for i in start_trans..nodeinfo.transition_count() {
                let trans = transitions[i as usize];
                followed_edges[correlated_index][level].1 = i;
                let Some(end_node_tile) = self.reader.walk_tile(trans.endnode()) else {
                    continue;
                };
                if self.expand_from_node(
                    correlated_index,
                    &end_node_tile,
                    trans.endnode(),
                    prev_edge_label,
                    elapsed,
                    path_infos,
                    true,
                    end_node,
                    followed_edges,
                ) {
                    return true;
                }
            }
        }
        false
    }
}

/// `init_time_info`: from the epoch timestamp of the first shape point or its local date time,
/// in the timezone of the first origin candidate whose end node has one.
fn init_time_info<R: WalkReader + ?Sized, O: RouteShape>(reader: &R, options: &mut O) -> TimeInfo {
    let edges: Vec<GraphId> = options
        .locations()
        .first()
        .map(|l| {
            correlated_edges(l)
                .iter()
                .map(|e| GraphId::from_value(e.graph_id))
                .collect()
        })
        .unwrap_or_default();
    for graphid in edges {
        if !graphid.is_valid() {
            continue;
        }
        let Some(tile) = reader.walk_tile(graphid) else {
            continue;
        };
        let directededge = tile.directed_edges()[graphid.id() as usize];
        let Some(end_tile) = reader.walk_tile(directededge.endnode()) else {
            continue;
        };
        let Ok(nodeinfo) = end_tile.node_by_id(directededge.endnode()) else {
            continue;
        };
        let timezone = nodeinfo.timezone();
        let Some(tz) = get_tz_db().from_index(timezone as usize) else {
            continue;
        };
        let Some(shape0) = options.shape_mut().first_mut() else {
            return TimeInfo::invalid();
        };
        // timestamp based: convert to a date time string on the location
        let time = location_time(shape0);
        if shape0.date_time.is_empty() && time != -1.0 {
            shape0.date_time = seconds_to_date(time as u64, Some(tz), false);
        }
        return make_time_info_with_default(reader, shape0, timezone as i32);
    }
    TimeInfo::invalid()
}

/// `TimeInfo::make(location, reader, tz_cache, default_timezone_index)`.
pub(crate) fn make_time_info_with_default<R: WalkReader + ?Sized>(
    reader: &R,
    location: &mut Location,
    default_timezone_index: i32,
) -> TimeInfo {
    if location.date_time.is_empty() {
        return TimeInfo::invalid();
    }
    let edges: Vec<GraphId> = correlated_edges(location)
        .iter()
        .map(|pe| GraphId::from_value(pe.graph_id))
        .collect();
    let timezones = edges.into_iter().map(|id| {
        reader
            .walk_tile(id)
            .and_then(|t| t.directed_edges().get(id.id() as usize).copied())
            .and_then(|edge| {
                let end = edge.endnode();
                reader
                    .walk_tile(end)
                    .and_then(|t| t.node_by_id(end).ok().map(|n| n.timezone() as i32))
            })
            .unwrap_or(0)
    });
    TimeInfo::make_from_candidates(
        &mut location.date_time,
        timezones,
        Some(default_timezone_index),
    )
}

/// `thor::RouteMatcher`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RouteMatcher;

impl RouteMatcher {
    /// `FormPath`: the route path by walking the edges of an exact route shape. `legs` gets one
    /// leg. Returns false when the shape could not be walked; the origin and destination
    /// candidates used are appended to the first and last shape point correlations.
    ///
    /// # Errors
    /// The C++ `std::runtime_error`s: a shape of less than 2 points, no valid end edges,
    /// invalid begin edges and missing tiles (code 499).
    #[allow(clippy::too_many_arguments)]
    pub fn form_path<R: WalkReader + ?Sized, O: RouteShape>(
        mode_costing: &ModeCosting,
        mode: TravelMode,
        reader: &R,
        options: &mut O,
        use_timestamps: bool,
        use_shortcuts: bool,
        legs: &mut Vec<Vec<PathInfo>>,
    ) -> Result<bool, ValhallaError> {
        legs.clear();
        legs.push(Vec::new());
        let mut path_infos = Vec::new();
        let result = Self::form_leg(
            mode_costing,
            mode,
            reader,
            options,
            use_timestamps,
            use_shortcuts,
            &mut path_infos,
        );
        legs[0] = path_infos;
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn form_leg<R: WalkReader + ?Sized, O: RouteShape>(
        mode_costing: &ModeCosting,
        mode: TravelMode,
        reader: &R,
        options: &mut O,
        use_timestamps: bool,
        use_shortcuts: bool,
        path_infos: &mut Vec<PathInfo>,
    ) -> Result<bool, ValhallaError> {
        if options.shape().len() < 2 {
            return Err(runtime_error("Invalid shape - less than 2 points"));
        }

        // Distances between shape points and accumulated distance to each shape point
        let mut total_distance = 0.0f32;
        let mut distances: Vec<(f32, f32)> = Vec::with_capacity(options.shape().len());
        distances.push((0.0, 0.0));
        for i in 1..options.shape().len() {
            let d = to_ll(&options.shape()[i]).distance(&to_ll(&options.shape()[i - 1])) as f32;
            total_distance += d;
            distances.push((d, total_distance));
        }

        // Followed edges and transitions from each shape index and level, which prevents
        // doubling back into an infinite loop
        let max_level = TileHierarchy::get_max_level() as usize;
        let mut followed_edges: FollowedEdges =
            vec![vec![(0u32, 0u32); max_level]; options.shape().len()];

        // The end edges (can be more than 1) by their start nodes
        let destination = options
            .locations()
            .last()
            .cloned()
            .ok_or_else(|| runtime_error("No valid end edges are found"))?;
        let end_nodes = get_end_edges(reader, &destination)?;

        // The epoch timestamp of the trace point or a local date time
        let time_info = init_time_info(reader, options);

        let costing = costing_of(mode_costing, mode)?;
        let origin_edges: Vec<PathEdge> = options
            .locations()
            .first()
            .map(|l| correlated_edges(l).to_vec())
            .unwrap_or_default();
        let shape = options.shape().to_vec();
        let mut walk = Walk {
            costing,
            mode,
            reader,
            shape: &shape,
            distances: &distances,
            time_info,
            use_timestamps,
            end_nodes: &end_nodes,
            use_shortcuts,
            tz_cache: TzSysInfoCache::default(),
        };

        // Walk from each origin candidate edge until one succeeds
        for edge in &origin_edges {
            // If origin is at a node - skip any inbound edge
            if edge.end_node {
                continue;
            }

            // Process and validate begin edge
            let graphid = GraphId::from_value(edge.graph_id);
            if !graphid.is_valid() {
                return Err(runtime_error("Invalid begin edge id"));
            }
            let Some(begin_edge_tile) = reader.walk_tile(graphid) else {
                return Err(runtime_error("Begin tile is null"));
            };

            // Process directed edge and info
            let de = begin_edge_tile.directed_edges()[graphid.id() as usize];
            let Some(end_node_tile) = reader.walk_tile(de.endnode()) else {
                return Err(runtime_error("End node tile is null"));
            };
            let de_end_ll = end_node_tile
                .node_ll(de.endnode())
                .map_err(|e| runtime_error(&e.to_string()))?;

            // Initialize indexes and shape
            let mut index = 1usize;
            let mut length = 0.0f32;
            let de_remaining_length = (f64::from(de.length()) * (1.0 - edge.percent_along)) as f32;
            let de_length = length_comparison(de_remaining_length, true);
            let mut elapsed = Cost::default();

            // Loop over shape to form path from matching edges
            while index < shape.len() {
                // bail on this edge if the input checked is already longer than the edge
                length += distances[index].0;
                if length > de_length {
                    break;
                }

                // Check if shape is within tolerance at the end node
                if to_ll(&shape[index]).approximately_equal(&de_end_ll)
                    && de_remaining_length < length_comparison(length, true)
                    && check_shape(&begin_edge_tile, &de, &shape, 0, index as u32)
                {
                    // The first iteration has no node yet: the time is the start time
                    let offset_time_info = time_info;

                    // Cost of traversing the edge
                    let mut flow_sources = 0u8;
                    elapsed += costing.partial_edge_cost_at(
                        &de,
                        graphid,
                        &begin_edge_tile,
                        &offset_time_info,
                        &mut flow_sources,
                        edge.percent_along as f32,
                        1.0,
                    );
                    if use_timestamps {
                        elapsed.secs =
                            (location_time(&shape[index]) - location_time(&shape[0])) as f32;
                    }

                    // Add begin edge
                    path_infos.push(PathInfo::new(mode, elapsed, graphid, 0, 0.0));

                    let mut prev_edge_label = walk_label(
                        graphid,
                        &de,
                        mode,
                        (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                        InternalTurn::NoTurn,
                    );

                    // Continue walking shape to find the end node
                    let mut end_node = GraphId::default();
                    if !walk.expand_from_node(
                        index,
                        &end_node_tile,
                        de.endnode(),
                        &mut prev_edge_label,
                        &mut elapsed,
                        path_infos,
                        false,
                        &mut end_node,
                        &mut followed_edges,
                    ) {
                        // Did not find an edge that correlates with the trace
                        return Ok(false);
                    }

                    // The edge we stopped on at the destination; not finding it means the greedy
                    // walk hit a local maximum
                    let Some(n) = end_nodes.find(end_node) else {
                        return Ok(false);
                    };

                    // A route ending at a node is ambiguous: only the first destination candidate
                    // ending there was kept, so find the candidate the path actually used
                    let dest_edges = correlated_edges(&destination);
                    let mut found_edge = None;
                    if n.0.end_node {
                        let last = path_infos.last().map(|p| p.edgeid.value);
                        found_edge = dest_edges.iter().find(|e| Some(e.graph_id) == last);
                        if found_edge.is_none() {
                            return Err(runtime_error(
                                "Could not find destination candidate in shape-walked path",
                            ));
                        }
                    }

                    // Store the matching edge candidates in the shape's locations
                    let end_edge = found_edge.unwrap_or(&n.0).clone();
                    let shape_mut = options.shape_mut();
                    correlation_mut(&mut shape_mut[0]).edges.push(edge.clone());
                    if let Some(last) = shape_mut.last_mut() {
                        correlation_mut(last).edges.push(end_edge.clone());
                    }

                    // Ending at a node: no partial time along a destination edge
                    if end_edge.end_node {
                        return Ok(true);
                    }

                    // Add transition time and partial time along the destination edge
                    let end_edge_graphid = GraphId::from_value(end_edge.graph_id);
                    let Some(end_edge_tile) = reader.walk_tile(end_edge_graphid) else {
                        return Err(runtime_error("End edge tile is null"));
                    };
                    let end_de = end_edge_tile.directed_edges()[end_edge_graphid.id() as usize];

                    // Cost of traversing the node and the remaining part of the edge
                    let nodeinfo = *end_edge_tile
                        .node_by_id(end_node)
                        .map_err(|e| runtime_error(&e.to_string()))?;
                    let transition_cost = costing.transition_cost(
                        &end_de,
                        &nodeinfo,
                        &prev_edge_label,
                        &end_edge_tile,
                        reader.walk_limited(),
                        false,
                    );
                    let mut flow_sources = 0u8;
                    elapsed += transition_cost
                        + costing.partial_edge_cost_at(
                            &end_de,
                            end_edge_graphid,
                            &end_edge_tile,
                            &offset_time_info,
                            &mut flow_sources,
                            0.0,
                            end_edge.percent_along as f32,
                        );
                    if use_timestamps {
                        elapsed.secs = (location_time(&shape[shape.len() - 1])
                            - location_time(&shape[0])) as f32;
                    }

                    // Add end edge
                    path_infos.push(PathInfo::with_all(
                        mode,
                        elapsed,
                        end_edge_graphid,
                        0,
                        0.0,
                        K_INVALID_RESTRICTION,
                        transition_cost,
                        false,
                        false,
                    ));
                    return Ok(true);
                }
                index += 1;
            }

            // Look for trivial cases if we didn't bail based on checking more than the edge length
            if length <= de_length {
                // Did not find the end of the origin edge: a trivial route on a single edge?
                for (_, end) in &end_nodes.0 {
                    if end.0.graph_id == edge.graph_id {
                        let mut flow_sources = 0u8;
                        elapsed += costing.partial_edge_cost_at(
                            &de,
                            GraphId::from_value(edge.graph_id),
                            &begin_edge_tile,
                            &time_info,
                            &mut flow_sources,
                            edge.percent_along as f32,
                            end.0.percent_along as f32,
                        );
                        if use_timestamps {
                            elapsed.secs = (location_time(&shape[shape.len() - 1])
                                - location_time(&shape[0])) as f32;
                        }

                        // Add end edge
                        path_infos.push(PathInfo::new(
                            mode,
                            elapsed,
                            GraphId::from_value(edge.graph_id),
                            0,
                            0.0,
                        ));
                        let shape_mut = options.shape_mut();
                        correlation_mut(&mut shape_mut[0]).edges.push(edge.clone());
                        if let Some(last) = shape_mut.last_mut() {
                            correlation_mut(last).edges.push(end.0.clone());
                        }
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
}

/// `thor::RouteMatcher::FormPath` as loki's linear cost factor edge walk.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThorRouteMatcher;

impl loki::linear_cost_factors::RouteMatcher for ThorRouteMatcher {
    fn form_path(
        &self,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        reader: &dyn GraphAccess,
        line: &LinearFeatureCost,
        use_timestamps: bool,
        use_shortcuts: bool,
    ) -> Option<Vec<Vec<loki::linear_cost_factors::PathInfo>>> {
        let mut line = line.clone();
        let mut legs = Vec::new();
        match RouteMatcher::form_path(
            mode_costing,
            mode,
            reader,
            &mut line,
            use_timestamps,
            use_shortcuts,
            &mut legs,
        ) {
            Ok(true) => Some(
                legs.iter()
                    .map(|leg| {
                        leg.iter()
                            .map(|p| loki::linear_cost_factors::PathInfo {
                                edgeid: p.edgeid,
                                is_shortcut: p.is_shortcut,
                            })
                            .collect()
                    })
                    .collect(),
            ),
            Ok(false) => None,
            Err(e) => {
                tracing::warn!("{}", e.message);
                None
            }
        }
    }
}
