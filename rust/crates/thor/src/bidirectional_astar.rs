//! Port of `valhalla/thor/bidirectional_astar.h` / `src/thor/bidirectional_astar.cc`.
//!
//! The forward and reverse searches alternate in lockstep on one thread (by lower sort cost),
//! exactly as upstream: splitting them would change expansion order and so routes.

use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::Arc;

use baldr::datetime::{TzSysInfoCache, get_tz_db, iso_date_time};
use baldr::{
    DirectedEdge, DoubleBucketQueue, GraphId, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL,
    K_INVALID_RESTRICTION, K_NO_FLOW_MASK, K_TRUCK_ACCESS, NodeInfo, TileHierarchy, TimeInfo, Use,
};
use errors::ValhallaError;
use graph_reader::{GraphReader, GraphTilePtr, TileCursor};
use midgard::PointLL;
use proto::expansion::{EdgeStatus as ExpEdgeStatus, ExpansionType as ExpType};
use proto::options::{DateTimeType, HasAlternates, ReverseTimeTracking};
use proto::{HierarchyLimits, Location, Options};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_BIDIR_ASTAR;
use sif::hierarchy_limits::{K_UNLIMITED_TRANSITIONS, stop_expanding_at};
use sif::{
    BDEdgeLabel, CostPtr, DynamicCost, InternalTurn, ModeCosting, PathEdgeLabel, TravelMode,
};

use crate::alternates::{
    filter_alternates_by_stretch, get_max_sharing, validate_alternate_by_local_optimality,
    validate_alternate_by_sharing, validate_alternate_by_stretch,
};
use crate::astarheuristic::AStarHeuristic;
use crate::edgestatus::{EdgeSet, EdgeStatus, EdgeStatusInfo};
use crate::pathalgorithm::{
    EdgeMetadata, ExpansionEvent, K_BUCKET_COUNT, K_INTERRUPT_ITERATIONS_INTERVAL, PathAlgorithm,
    PathAlgorithmBase, PathInfo, TRAVEL_MODE_SENTINEL, correlated_edges, emit, make_time_info,
    path_edge_ll, std_exception, tile_gone_error,
};

/// `kReverseTTHeuristicFactor`
pub const K_REVERSE_TT_HEURISTIC_FACTOR: f64 = 2.1;

/// Threshold (seconds) to extend the search once the first connection has been found.
const K_THRESHOLD_DELTA: f32 = 420.0;
/// Relative cost extension to find alternative routes.
const K_ALTERNATIVE_COST_EXTEND: f32 = 1.2;
/// Maximum number of additional iterations once the first connection has been found
/// (alternates).
const K_ALTERNATIVE_ITERATIONS_DELTA: u32 = 100_000;

type Label = BDEdgeLabel;

/// A connection between the forward and the reverse search trees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CandidateConnection {
    pub edgeid: GraphId,
    pub opp_edgeid: GraphId,
    pub cost: f32,
}

/// `find_percent_along`
fn find_percent_along(location: &Location, edge_id: GraphId) -> Option<f32> {
    correlated_edges(location)
        .iter()
        .find(|e| e.graph_id == edge_id.value)
        .map(|e| e.percent_along as f32)
}

/// `thor::BidirectionalAStar`.
pub struct BidirectionalAStar {
    base: PathAlgorithmBase,
    tz_cache: TzSysInfoCache,
    access_mode: u32,
    mode: TravelMode,
    travel_type: u8,
    hierarchy_limits_forward: Vec<HierarchyLimits>,
    hierarchy_limits_reverse: Vec<HierarchyLimits>,
    ignore_hierarchy_limits: bool,
    /// cost difference between the forward and reverse heuristics at the start
    cost_diff: f32,
    astarheuristic_forward: AStarHeuristic,
    astarheuristic_reverse: AStarHeuristic,
    edgelabels_forward: Vec<Label>,
    edgelabels_reverse: Vec<Label>,
    adjacencylist_forward: DoubleBucketQueue,
    adjacencylist_reverse: DoubleBucketQueue,
    edgestatus_forward: EdgeStatus,
    edgestatus_reverse: EdgeStatus,
    cost_threshold: f32,
    iterations_threshold: u32,
    desired_paths_count: u32,
    best_connections: Vec<CandidateConnection>,
    threshold_delta: f32,
    alternative_cost_extend: f32,
    alternative_iterations_delta: u32,
    extended_search: bool,
    pruning_disabled_at_origin: bool,
    pruning_disabled_at_destination: bool,
    /// tiles held for this search, so lookups skip the cache and its shared refcount
    tiles: TileCursor,
}

impl std::fmt::Debug for BidirectionalAStar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BidirectionalAStar")
            .field("base", &self.base)
            .field("desired_paths_count", &self.desired_paths_count)
            .finish_non_exhaustive()
    }
}

impl Default for BidirectionalAStar {
    fn default() -> Self {
        Self::new(&config::Config::default())
    }
}

impl BidirectionalAStar {
    /// Constructor from the `thor` config section.
    #[must_use]
    pub fn new(config: &config::Config) -> Self {
        Self {
            base: PathAlgorithmBase::new(
                config.get_or(
                    "max_reserved_labels_count_bidir_astar",
                    K_INITIAL_EDGE_LABEL_COUNT_BIDIR_ASTAR,
                ),
                config.get_or("clear_reserved_memory", false),
            ),
            tz_cache: TzSysInfoCache::default(),
            access_mode: u32::from(baldr::K_AUTO_ACCESS),
            mode: TravelMode::Drive,
            travel_type: 0,
            hierarchy_limits_forward: Vec::new(),
            hierarchy_limits_reverse: Vec::new(),
            ignore_hierarchy_limits: false,
            cost_diff: 0.0,
            astarheuristic_forward: AStarHeuristic::default(),
            astarheuristic_reverse: AStarHeuristic::default(),
            edgelabels_forward: Vec::new(),
            edgelabels_reverse: Vec::new(),
            adjacencylist_forward: DoubleBucketQueue::default(),
            adjacencylist_reverse: DoubleBucketQueue::default(),
            edgestatus_forward: EdgeStatus::default(),
            edgestatus_reverse: EdgeStatus::default(),
            cost_threshold: 0.0,
            iterations_threshold: 0,
            desired_paths_count: 1,
            best_connections: Vec::new(),
            threshold_delta: config
                .get_or("bidirectional_astar.threshold_delta", K_THRESHOLD_DELTA),
            alternative_cost_extend: config.get_or(
                "bidirectional_astar.alternative_cost_extend",
                K_ALTERNATIVE_COST_EXTEND,
            ),
            alternative_iterations_delta: config.get_or(
                "bidirectional_astar.alternative_iterations_delta",
                K_ALTERNATIVE_ITERATIONS_DELTA,
            ),
            extended_search: config.get_or("extended_search", false),
            pruning_disabled_at_origin: false,
            pruning_disabled_at_destination: false,
            tiles: TileCursor::default(),
        }
    }

    /// The capacities of the forward and reverse edge label vectors.
    #[must_use]
    pub fn edgelabels_capacity(&self) -> (usize, usize) {
        (
            self.edgelabels_forward.capacity(),
            self.edgelabels_reverse.capacity(),
        )
    }

    /// The travel type of the costing of the last search.
    #[must_use]
    pub fn travel_type(&self) -> u8 {
        self.travel_type
    }

    /// Initialize the A* heuristics and adjacency lists of both searches.
    fn init(&mut self, costing: &dyn DynamicCost, origll: &PointLL, destll: &PointLL) {
        let factor = costing.a_star_cost_factor();
        self.astarheuristic_forward.init(destll, factor);
        self.astarheuristic_reverse.init(origll, factor);

        let reserve = self.base.max_reserved_labels_count as usize;
        self.edgelabels_forward
            .reserve(reserve.saturating_sub(self.edgelabels_forward.len()));
        self.edgelabels_reverse
            .reserve(reserve.saturating_sub(self.edgelabels_reverse.len()));

        let bucketsize = costing.unit_size();
        let range = (K_BUCKET_COUNT * bucketsize) as f32;

        let mincostf = self.astarheuristic_forward.get(origll);
        // range > 0 and bucketsize >= 1 for every costing
        let _ = self
            .adjacencylist_forward
            .reuse(mincostf, range, bucketsize);
        let mincostr = self.astarheuristic_reverse.get(destll);
        let _ = self
            .adjacencylist_reverse
            .reuse(mincostr, range, bucketsize);

        self.edgestatus_forward.clear();
        self.edgestatus_reverse.clear();

        self.cost_diff = mincostf - mincostr;

        self.best_connections.clear();

        self.cost_threshold = f32::MAX;
        self.iterations_threshold = u32::MAX;
        let hierarchy_limits = costing.base().hierarchy_limits();
        let levels = TileHierarchy::levels().len();
        self.ignore_hierarchy_limits = hierarchy_limits[1..levels]
            .iter()
            .all(|limits| limits.max_up_transitions == K_UNLIMITED_TRANSITIONS);
        self.hierarchy_limits_forward.clear();
        self.hierarchy_limits_forward
            .extend_from_slice(hierarchy_limits);
        self.hierarchy_limits_reverse.clear();
        self.hierarchy_limits_reverse
            .extend_from_slice(hierarchy_limits);
    }

    #[inline]
    fn labels(&self, forward: bool) -> &[Label] {
        if forward {
            &self.edgelabels_forward
        } else {
            &self.edgelabels_reverse
        }
    }

    /// `ExpandInner`: evaluates the edge in `meta` and puts it on the adjacency list.
    ///
    /// Returns false if u-turns are allowed, true if we will expand or have expanded from this
    /// edge (u-turns then disallowed). Edges we will not expand from (pruned not-thru edges) are
    /// still queued to connect both trees, and return false.
    #[inline]
    fn expand_inner<const FORWARD: bool>(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        pred: &BDEdgeLabel,
        opp_pred_edge: Option<&DirectedEdge>,
        nodeinfo: &NodeInfo,
        pred_idx: u32,
        meta: &EdgeMetadata,
        shortcuts: &mut u32,
        tile: &GraphTilePtr,
        time_info: &TimeInfo,
    ) -> bool {
        let edge = meta.edge(tile);
        // Skip if this is a regular edge superseded by a shortcut.
        if (*shortcuts & edge.superseded()) != 0 {
            return false;
        }

        let fetched = OnceCell::new();
        let mut t2: Option<&GraphTilePtr> = None;
        let mut opp_edge_id = GraphId::default();
        let get_opp_edge_data = || {
            reader
                .end_node_tile(edge, tile, &fetched)
                .map(|t| (t, t.opposing_edge_id(edge).unwrap_or(GraphId::INVALID)))
        };

        // Skip shortcut edges until we have stopped expanding on the next level. Use regular
        // edges while still expanding on the next level since we can still transition down to
        // that level. If using a shortcut, set the shortcuts mask.
        if edge.is_shortcut() {
            // Skip shortcuts if hierarchy limits are disabled
            if self.ignore_hierarchy_limits {
                return false;
            }
            let Some((t, id)) = get_opp_edge_data() else {
                return false;
            };
            (t2, opp_edge_id) = (Some(t), id);
            let opp_edge_set = if FORWARD {
                self.edgestatus_reverse.get(opp_edge_id, 0).set()
            } else {
                self.edgestatus_forward.get(opp_edge_id, 0).set()
            };
            let hierarchy_limits = if FORWARD {
                &self.hierarchy_limits_forward
            } else {
                &self.hierarchy_limits_reverse
            };
            // Synchronize shortcuts for both directions. If this shortcut has been already
            // encountered on the opposing search we should do the same now: skip or traverse.
            if (opp_edge_set != EdgeSet::Skipped
                && stop_expanding_at(
                    &hierarchy_limits[meta.edge_id.level() as usize + 1],
                    pred.distance(),
                ))
                || opp_edge_set == EdgeSet::Permanent
                || opp_edge_set == EdgeSet::Temporary
            {
                *shortcuts |= edge.shortcut();
            } else {
                // Mark this edge as "skipped".
                let es = if FORWARD {
                    &mut self.edgestatus_forward
                } else {
                    &mut self.edgestatus_reverse
                };
                *es.at_mut(meta.edge_status) = EdgeStatusInfo::new(EdgeSet::Skipped, 0);
                return false;
            }
        }

        let status = if FORWARD {
            self.edgestatus_forward.at(meta.edge_status)
        } else {
            self.edgestatus_reverse.at(meta.edge_status)
        };
        // Skip this edge if permanently labeled (best path already found to this directed edge)
        if status.set() == EdgeSet::Permanent {
            return true; // This is an edge we _could_ have expanded, so return true
        }

        let mut opp_edge: Option<&DirectedEdge> = None;
        if !FORWARD {
            // Check the access mode and skip this edge if access is not allowed in the reverse
            // direction. This avoids the (somewhat expensive) retrieval of the opposing directed
            // edge when no access is allowed in the reverse direction.
            if !costing.base().may_access(edge, false, self.access_mode) {
                return false;
            }
            if t2.is_none() {
                let Some((t, id)) = get_opp_edge_data() else {
                    return false;
                };
                (t2, opp_edge_id) = (Some(t), id);
            }
            let Some(t) = t2 else {
                return false;
            };
            match t.directededge(opp_edge_id.id() as usize) {
                Ok(e) => opp_edge = Some(e),
                Err(_) => return false,
            }
        }

        // Skip this edge if no access is allowed (based on costing method) or if a complex
        // restriction prevents transition onto this edge. If not time dependent, the time is 0
        // for Allowed and Restricted.
        let current_unix_time = if time_info.valid {
            time_info.unix_time
        } else {
            0
        };
        let tz_index = time_info.timezone_index as u32;
        let mut restriction_idx = K_INVALID_RESTRICTION;
        let mut destonly_restriction_mask = pred.destonly_access_restr_mask();
        let mut edge_destonly = false;
        if FORWARD {
            if !costing.allowed(
                edge,
                pred,
                tile,
                meta.edge_id,
                current_unix_time,
                tz_index,
                &mut restriction_idx,
                &mut destonly_restriction_mask,
                Some(&mut edge_destonly),
            ) {
                return false;
            }
            let edgestatus = &mut self.edgestatus_forward;
            if costing.base().restricted(
                edge,
                pred,
                &self.edgelabels_forward,
                tile,
                meta.edge_id,
                true,
                Some(&mut |id| {
                    let _ = edgestatus.update(id, EdgeSet::UnreachedOrReset, 0);
                }),
                current_unix_time,
                tz_index,
            ) {
                return false;
            }
        } else {
            let (Some(oe), Some(t)) = (opp_edge, t2) else {
                return false;
            };
            if !costing.allowed_reverse(
                edge,
                pred,
                oe,
                t,
                opp_edge_id,
                current_unix_time,
                tz_index,
                &mut restriction_idx,
                &mut destonly_restriction_mask,
                Some(&mut edge_destonly),
            ) {
                return false;
            }
            let edgestatus = &mut self.edgestatus_reverse;
            if costing.base().restricted(
                edge,
                pred,
                &self.edgelabels_reverse,
                tile,
                meta.edge_id,
                false,
                Some(&mut |id| {
                    let _ = edgestatus.update(id, EdgeSet::UnreachedOrReset, 0);
                }),
                current_unix_time,
                tz_index,
            ) {
                return false;
            }
        }

        // Get cost
        let mut flow_sources = 0u8;
        let mut newcost = *pred.cost()
            + if FORWARD {
                costing.edge_cost_at(edge, meta.edge_id, tile, time_info, &mut flow_sources)
            } else {
                costing.edge_cost_at(
                    opp_edge.unwrap_or(edge),
                    opp_edge_id,
                    t2.unwrap_or(tile),
                    time_info,
                    &mut flow_sources,
                )
            };

        // Separate out transition cost.
        let transition_cost = if FORWARD {
            costing.transition_cost(edge, nodeinfo, pred, tile, reader, edge_destonly)
        } else {
            costing.transition_cost_reverse(
                edge.localedgeidx(),
                nodeinfo,
                opp_edge.unwrap_or(edge),
                opp_pred_edge.unwrap_or(edge),
                pred,
                t2.unwrap_or(tile),
                reader,
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                pred.internal_turn(),
                edge_destonly,
            )
        };
        newcost += transition_cost;

        // Check if edge is temporarily labeled and this path has less cost. If less cost the
        // predecessor is updated and the sort cost is decremented by the difference in real
        // cost (A* heuristic doesn't change)
        if status.set() == EdgeSet::Temporary {
            let index = status.index();
            let (labels, adjacency) = if FORWARD {
                (
                    &mut self.edgelabels_forward,
                    &mut self.adjacencylist_forward,
                )
            } else {
                (
                    &mut self.edgelabels_reverse,
                    &mut self.adjacencylist_reverse,
                )
            };
            let lab = labels[index as usize];
            if newcost.cost < lab.cost().cost {
                let newsortcost = lab.sortcost() - (lab.cost().cost - newcost.cost);
                adjacency.decrease(labels, index, newsortcost);
                labels[index as usize].update(
                    pred_idx,
                    newcost,
                    newsortcost,
                    transition_cost,
                    restriction_idx,
                );
            }
            // Returning true since this means we approved the edge
            return true;
        }

        // Get end node tile (skip if tile is not found) and opposing edge Id
        if t2.is_none() {
            let Some((t, id)) = get_opp_edge_data() else {
                return false;
            };
            (t2, opp_edge_id) = (Some(t), id);
        }
        let Some(t2) = t2 else {
            return false;
        };
        let Ok(end_node_ll) = t2.node_ll(edge.endnode()) else {
            return false;
        };

        // Find the sort cost (with A* heuristic) using the lat,lng at the end node of the
        // directed edge.
        let mut dist = 0.0f32;
        let sortcost = newcost.cost
            + if FORWARD {
                self.astarheuristic_forward
                    .get_with_distance(&end_node_ll, &mut dist)
            } else {
                self.astarheuristic_reverse
                    .get_with_distance(&end_node_ll, &mut dist)
            };

        // not_thru_pruning is only cleared on the 2nd pass in route_action. We allow settling
        // not_thru edges so we can connect both trees on them.
        let not_thru_pruning = if self.base.not_thru_pruning {
            pred.not_thru_pruning() || !edge.not_thru()
        } else {
            false
        };

        // Add edge label, add to the adjacency list and set edge status
        let idx;
        if FORWARD {
            idx = self.edgelabels_forward.len() as u32;
            if self.hierarchy_limits_forward[meta.edge_id.level() as usize].max_up_transitions
                != K_UNLIMITED_TRANSITIONS
            {
                // Override distance to the destination with a distance from the origin.
                // It will be used by hierarchy limits
                dist = self.astarheuristic_reverse.get_distance(&end_node_ll);
            }
            self.edgelabels_forward.push(BDEdgeLabel::new(
                pred_idx,
                meta.edge_id,
                opp_edge_id,
                edge,
                newcost,
                sortcost,
                dist,
                self.mode,
                transition_cost,
                not_thru_pruning,
                pred.closure_pruning() || !costing.is_closed(edge, tile),
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                costing
                    .base()
                    .turn_type(pred.opp_local_idx(), nodeinfo, edge, None),
                restriction_idx,
                0,
                edge_destonly,
                (edge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0,
                destonly_restriction_mask,
            ));
            self.adjacencylist_forward
                .add(&self.edgelabels_forward, idx);
            *self.edgestatus_forward.at_mut(meta.edge_status) =
                EdgeStatusInfo::new(EdgeSet::Temporary, idx);
        } else {
            let oe = opp_edge.unwrap_or(edge);
            idx = self.edgelabels_reverse.len() as u32;
            if self.hierarchy_limits_reverse[meta.edge_id.level() as usize].max_up_transitions
                != K_UNLIMITED_TRANSITIONS
            {
                // Override distance to the origin with a distance from the destination.
                // It will be used by hierarchy limits
                dist = self.astarheuristic_forward.get_distance(&end_node_ll);
            }
            self.edgelabels_reverse.push(BDEdgeLabel::new(
                pred_idx,
                meta.edge_id,
                opp_edge_id,
                edge,
                newcost,
                sortcost,
                dist,
                self.mode,
                transition_cost,
                not_thru_pruning,
                pred.closure_pruning() || !costing.is_closed(oe, t2),
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                costing
                    .base()
                    .turn_type(edge.localedgeidx(), nodeinfo, oe, opp_pred_edge),
                restriction_idx,
                0,
                edge_destonly,
                (oe.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0,
                destonly_restriction_mask,
            ));
            self.adjacencylist_reverse
                .add(&self.edgelabels_reverse, idx);
            *self.edgestatus_reverse.at_mut(meta.edge_status) =
                EdgeStatusInfo::new(EdgeSet::Temporary, idx);
        }

        // setting this edge as reached
        if self.base.expansion_callback.is_some() {
            let prev_pred = if pred.predecessor() == K_INVALID_LABEL {
                GraphId::default()
            } else {
                self.labels(FORWARD)[pred.predecessor() as usize].edgeid()
            };
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid: if FORWARD { meta.edge_id } else { opp_edge_id },
                        prev_edgeid: prev_pred,
                        algorithm: "bidirectional_astar",
                        status: ExpEdgeStatus::Reached,
                        duration: newcost.secs,
                        distance: pred.path_distance() + edge.length(),
                        cost: newcost.cost,
                        expansion_type: if FORWARD {
                            ExpType::Forward
                        } else {
                            ExpType::Reverse
                        },
                        flow_sources,
                        mode: TRAVEL_MODE_SENTINEL,
                        expansion_index: 0,
                    },
                );
            }
        }

        // we've just added this edge to the queue, but we won't expand from it if it's a
        // not-thru edge that will be pruned. In that case we want to allow uturns.
        !(pred.not_thru_pruning() && edge.not_thru())
    }

    /// `Expand`: expands from the end node of `pred` in the search direction. `held` is a tile
    /// the caller holds, used if it is the node's.
    fn expand<const FORWARD: bool>(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        held: Option<&GraphTilePtr>,
        node: GraphId,
        pred: &mut BDEdgeLabel,
        pred_idx: u32,
        opp_pred_edge: Option<&DirectedEdge>,
        time_info: &TimeInfo,
        invariant: bool,
    ) {
        // Get the tile and the node info. Skip if tile is null (can happen with regional data
        // sets) or if no access at the node.
        if let Some(tile) = held.filter(|t| t.id() == node.tile_base()) {
            self.expand_in_tile::<FORWARD>(
                reader,
                costing,
                node,
                tile,
                pred,
                pred_idx,
                opp_pred_edge,
                time_info,
                invariant,
            );
            return;
        }
        if let Some(tile) = self.tiles.take(reader, node) {
            self.expand_in_tile::<FORWARD>(
                reader,
                costing,
                node,
                &tile,
                pred,
                pred_idx,
                opp_pred_edge,
                time_info,
                invariant,
            );
            self.tiles.put(tile);
        }
    }

    fn expand_in_tile<const FORWARD: bool>(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        node: GraphId,
        tile: &GraphTilePtr,
        pred: &mut BDEdgeLabel,
        pred_idx: u32,
        opp_pred_edge: Option<&DirectedEdge>,
        time_info: &TimeInfo,
        invariant: bool,
    ) {
        let Ok(nodeinfo) = tile.node_by_id(node) else {
            return;
        };

        // Keep track of superseded edges
        let mut shortcuts = 0u32;

        // Update the time information even if time is invariant to account for timezones
        let seconds_offset = if invariant { 0.0 } else { pred.cost().secs };
        let offset_time = if FORWARD {
            time_info.forward(
                seconds_offset,
                nodeinfo.timezone() as i32,
                Some(&mut self.tz_cache),
            )
        } else {
            time_info.reverse(
                seconds_offset,
                nodeinfo.timezone() as i32,
                Some(&mut self.tz_cache),
            )
        };

        // If we encounter a node with an access restriction like a barrier we allow a uturn
        if !costing.allowed_node(nodeinfo) {
            let mut opp_tile = Some(Arc::clone(tile));
            let (opp_edge_id, opp_edge) =
                reader.get_opposing_edge_with(pred.edgeid(), &mut opp_tile);
            // Mark the predecessor as a deadend to be consistent with how the edgelabels are set
            // when an *actual* deadend (i.e. some dangling OSM geometry) is labelled
            pred.set_deadend(true);
            // Check if edge is null before using it (can happen with regional data sets)
            if opp_edge.is_some()
                && let Some(opp_tile) = opp_tile
            {
                let es = if FORWARD {
                    &mut self.edgestatus_forward
                } else {
                    &mut self.edgestatus_reverse
                };
                let meta = EdgeMetadata::for_edge(opp_edge_id, &opp_tile, es);
                let pred_copy = *pred;
                self.expand_inner::<FORWARD>(
                    reader,
                    costing,
                    &pred_copy,
                    opp_pred_edge,
                    nodeinfo,
                    pred_idx,
                    &meta,
                    &mut shortcuts,
                    &opp_tile,
                    &offset_time,
                );
            }
            return;
        }

        let mut disable_uturn = false;
        let es = if FORWARD {
            &mut self.edgestatus_forward
        } else {
            &mut self.edgestatus_reverse
        };
        let mut meta = EdgeMetadata::make(node, nodeinfo, tile, es);
        let mut uturn_meta: Option<EdgeMetadata> = None;
        let pred_copy = *pred;

        // Expand from end node in the search direction.
        for _ in 0..nodeinfo.edge_count() {
            // Begin by checking if this is the opposing edge to pred. If so, it means we are
            // attempting a u-turn. In that case, lets wait with evaluating this edge until last.
            // If any other edges were emplaced, it means we should not even try to evaluate a
            // u-turn since u-turns should only happen for deadends
            let is_uturn = pred_copy.opp_local_idx() == meta.edge(tile).localedgeidx();
            if is_uturn {
                uturn_meta = Some(meta);
            }

            // Expand but only if this isnt the uturn, we'll try that later if nothing else works
            disable_uturn = (!is_uturn
                && self.expand_inner::<FORWARD>(
                    reader,
                    costing,
                    &pred_copy,
                    opp_pred_edge,
                    nodeinfo,
                    pred_idx,
                    &meta,
                    &mut shortcuts,
                    tile,
                    &offset_time,
                ))
                || disable_uturn;
            meta.increment();
        }

        // Handle transitions - expand from the end node of each transition
        if nodeinfo.transition_count() > 0 {
            let trans_list = tile.node_transitions(nodeinfo).unwrap_or(&[]);
            for trans in trans_list {
                // if this is a downward transition (ups are always allowed) AND we are no longer
                // allowed OR we cant get the tile at that level (local extracts could have this
                // problem) THEN bail
                let hierarchy_limits = if FORWARD {
                    &self.hierarchy_limits_forward
                } else {
                    &self.hierarchy_limits_reverse
                };
                if !trans.up()
                    && !self.ignore_hierarchy_limits
                    && stop_expanding_at(
                        &hierarchy_limits[trans.endnode().level() as usize],
                        pred_copy.distance(),
                    )
                {
                    continue;
                }
                let Some(trans_tile) = self.tiles.take(reader, trans.endnode()) else {
                    continue;
                };

                // setup for expansion at this level
                let hierarchy_limits = if FORWARD {
                    &mut self.hierarchy_limits_forward
                } else {
                    &mut self.hierarchy_limits_reverse
                };
                let level = node.level() as usize;
                hierarchy_limits[level].up_transition_count += u32::from(trans.up());
                let Ok(trans_node) = trans_tile.node_by_id(trans.endnode()) else {
                    self.tiles.put(trans_tile);
                    continue;
                };
                let es = if FORWARD {
                    &mut self.edgestatus_forward
                } else {
                    &mut self.edgestatus_reverse
                };
                let mut trans_meta =
                    EdgeMetadata::make(trans.endnode(), trans_node, &trans_tile, es);
                let mut trans_shortcuts = 0u32;
                // expand the edges from this node at this level
                for _ in 0..trans_node.edge_count() {
                    disable_uturn = self.expand_inner::<FORWARD>(
                        reader,
                        costing,
                        &pred_copy,
                        opp_pred_edge,
                        trans_node,
                        pred_idx,
                        &trans_meta,
                        &mut trans_shortcuts,
                        &trans_tile,
                        &offset_time,
                    ) || disable_uturn;
                    trans_meta.increment();
                }
                self.tiles.put(trans_tile);
            }
        }

        // Now, after having looked at all the edges, including edges on other levels, we can say
        // if this is a deadend or not, and if so, evaluate the uturn-edge (if it exists)
        if !disable_uturn && let Some(uturn_meta) = uturn_meta {
            // If we found no suitable edge to add, it means we're at a deadend so lets go back
            // and re-evaluate a potential u-turn
            pred.set_deadend(true);
            let pred_copy = *pred;

            // Expand the uturn possibility
            self.expand_inner::<FORWARD>(
                reader,
                costing,
                &pred_copy,
                opp_pred_edge,
                nodeinfo,
                pred_idx,
                &uturn_meta,
                &mut shortcuts,
                tile,
                &offset_time,
            );
        }
    }

    /// Sets the cost threshold (and iteration limit with alternates) from a connection cost.
    fn update_thresholds(&mut self, c: f32) {
        if self.cost_threshold == f32::MAX || c < self.best_connections[0].cost {
            if self.desired_paths_count == 1 {
                self.cost_threshold = c + self.threshold_delta;
            } else {
                // For short routes it may be not enough to use just scale to extend the cost
                // threshold. So, we also add the delta to find more alternatives.
                self.cost_threshold = self.alternative_cost_extend * c + self.threshold_delta;
                self.iterations_threshold =
                    (self.edgelabels_forward.len() + self.edgelabels_reverse.len()) as u32
                        + self.alternative_iterations_delta;
            }
        }
    }

    /// Keep the best connection at the front, all others to the back.
    fn push_connection(&mut self, connection: CandidateConnection) {
        let c = connection.cost;
        self.best_connections.push(connection);
        if c < self.best_connections[0].cost {
            let last = self.best_connections.len() - 1;
            self.best_connections.swap(0, last);
        }
    }

    /// `SetForwardConnection`: the forward edge connects to a reached edge of the reverse tree.
    fn set_forward_connection(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        pred: &BDEdgeLabel,
    ) -> Result<bool, ValhallaError> {
        // Find pred on opposite side
        let oppedge = pred.opp_edgeid();
        let oppedgestatus = self.edgestatus_reverse.get(oppedge, 0);
        let opp_pred = self.edgelabels_reverse[oppedgestatus.index() as usize];

        // Disallow connections that are part of an uturn on an internal edge
        if pred.internal_turn() != InternalTurn::NoTurn {
            return Ok(false);
        }

        // Disallow connections that are part of a complex restriction
        if pred.on_complex_rest()
            && is_bridging_edge_restricted(
                reader,
                &self.edgelabels_forward,
                &self.edgelabels_reverse,
                pred,
                &opp_pred,
                costing,
            )?
        {
            return Ok(false);
        }

        // Get the opposing edge - a candidate shortest path has been found to the end node of
        // this directed edge. Get total cost.
        let c = if pred.predecessor() != K_INVALID_LABEL {
            self.edgelabels_forward[pred.predecessor() as usize]
                .cost()
                .cost
                + opp_pred.cost().cost
                + pred.transition_cost().cost
        } else {
            let predidx = opp_pred.predecessor();
            let oppcost = if predidx == K_INVALID_LABEL {
                0.0
            } else {
                self.edgelabels_reverse[predidx as usize].cost().cost
            };
            pred.cost().cost + oppcost + opp_pred.transition_cost().cost
        };

        self.update_thresholds(c);
        self.push_connection(CandidateConnection {
            edgeid: pred.edgeid(),
            opp_edgeid: oppedge,
            cost: c,
        });

        // setting this edge as connected
        if self.base.expansion_callback.is_some() {
            let prev_pred = if pred.predecessor() == K_INVALID_LABEL {
                GraphId::default()
            } else {
                self.edgelabels_forward[pred.predecessor() as usize].edgeid()
            };
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid: pred.edgeid(),
                        prev_edgeid: prev_pred,
                        algorithm: "bidirectional_astar",
                        status: ExpEdgeStatus::Connected,
                        duration: pred.cost().secs,
                        distance: pred.path_distance(),
                        cost: pred.cost().cost,
                        expansion_type: ExpType::Forward,
                        flow_sources: K_NO_FLOW_MASK,
                        mode: TRAVEL_MODE_SENTINEL,
                        expansion_index: 0,
                    },
                );
            }
        }
        Ok(true)
    }

    /// `SetReverseConnection`: the reverse edge connects to a reached edge of the forward tree.
    fn set_reverse_connection(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        rev_pred: &BDEdgeLabel,
    ) -> Result<bool, ValhallaError> {
        let fwd_edge_id = rev_pred.opp_edgeid();
        let fwd_edge_status = self.edgestatus_forward.get(fwd_edge_id, 0);
        let fwd_pred = self.edgelabels_forward[fwd_edge_status.index() as usize];

        // Disallow connections that are part of an uturn on an internal edge
        if rev_pred.internal_turn() != InternalTurn::NoTurn {
            return Ok(false);
        }

        // Disallow connections that are part of a complex restriction
        if rev_pred.on_complex_rest()
            && is_bridging_edge_restricted(
                reader,
                &self.edgelabels_forward,
                &self.edgelabels_reverse,
                &fwd_pred,
                rev_pred,
                costing,
            )?
        {
            return Ok(false);
        }

        let c = if rev_pred.predecessor() != K_INVALID_LABEL {
            self.edgelabels_reverse[rev_pred.predecessor() as usize]
                .cost()
                .cost
                + fwd_pred.cost().cost
                + rev_pred.transition_cost().cost
        } else {
            let predidx = fwd_pred.predecessor();
            let oppcost = if predidx == K_INVALID_LABEL {
                0.0
            } else {
                self.edgelabels_forward[predidx as usize].cost().cost
            };
            rev_pred.cost().cost + oppcost + fwd_pred.transition_cost().cost
        };

        self.update_thresholds(c);
        self.push_connection(CandidateConnection {
            edgeid: fwd_edge_id,
            opp_edgeid: rev_pred.edgeid(),
            cost: c,
        });

        // setting this edge as connected, sending the opposing because this is the reverse tree
        if self.base.expansion_callback.is_some() {
            let prev_pred = if fwd_pred.predecessor() == K_INVALID_LABEL {
                GraphId::default()
            } else {
                self.edgelabels_forward[fwd_pred.predecessor() as usize].edgeid()
            };
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid: fwd_edge_id,
                        prev_edgeid: prev_pred,
                        algorithm: "bidirectional_astar",
                        status: ExpEdgeStatus::Connected,
                        duration: fwd_pred.cost().secs,
                        distance: fwd_pred.path_distance(),
                        cost: fwd_pred.cost().cost,
                        expansion_type: ExpType::Reverse,
                        flow_sources: K_NO_FLOW_MASK,
                        mode: TRAVEL_MODE_SENTINEL,
                        expansion_index: 0,
                    },
                );
            }
        }
        Ok(true)
    }

    /// `SetOrigin`: adds the origin edges to the forward adjacency list.
    fn set_origin(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        origin: &mut Location,
        time_info: &TimeInfo,
    ) {
        let edges = correlated_edges(origin);
        // Only skip inbound edges if we have other options
        let has_other_edges = edges.iter().any(|e| !e.end_node);

        let mut closest_tz: Option<u32> = None;
        for edge in edges {
            // If origin is at a node - skip any inbound edge (dist = 1)
            if has_other_edges && edge.end_node {
                continue;
            }

            // Disallow any user avoid edges if the avoid location is ahead of the origin
            let edgeid = GraphId::from_value(edge.graph_id);
            if costing
                .base()
                .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
            {
                continue;
            }

            let Some(tile) = reader.get_graph_tile(edgeid) else {
                continue;
            };
            let Ok(directededge) = tile.directededge(edgeid.id() as usize) else {
                continue;
            };

            // Get the tile at the end node. Skip if tile not found as we won't be able to expand
            // from this origin edge.
            let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
                continue;
            };
            let Ok(nodeinfo) = endtile.node_by_id(directededge.endnode()) else {
                continue;
            };
            let mut flow_sources = 0u8;
            let mut cost = costing.partial_edge_cost_at(
                directededge,
                edgeid,
                &tile,
                time_info,
                &mut flow_sources,
                edge.percent_along as f32,
                1.0,
            );

            // Store a node-info for later timezone retrieval (approximate for closest)
            if closest_tz.is_none() {
                closest_tz = Some(nodeinfo.timezone());
            }

            // Penalize this location based on its score (distance in meters from input),
            // assuming 1m/s.
            cost.cost = (f64::from(cost.cost) + edge.distance) as f32;
            let end_ll = nodeinfo.latlng(endtile.header().base_ll());
            let mut dist = self.astarheuristic_forward.get_distance(&end_ll);
            let sortcost = cost.cost + self.astarheuristic_forward.get_from_distance(dist);

            // Add EdgeLabel to the adjacency list. Set the predecessor edge index to invalid to
            // indicate the origin of the path.
            let idx = self.edgelabels_forward.len() as u32;
            self.edgestatus_forward
                .set(edgeid, EdgeSet::Temporary, idx, &tile, 0);
            if self.hierarchy_limits_forward[edgeid.level() as usize].max_up_transitions
                != K_UNLIMITED_TRANSITIONS
            {
                // Override distance to the destination with a distance from the origin.
                dist = self.astarheuristic_reverse.get_distance(&end_ll);
            }

            // find out if we're starting on access restrictions with a local traffic exemption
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

            self.edgelabels_forward.push(BDEdgeLabel::without_opposing(
                K_INVALID_LABEL,
                edgeid,
                directededge,
                cost,
                sortcost,
                dist,
                self.mode,
                K_INVALID_RESTRICTION,
                !costing.is_closed(directededge, &tile),
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                InternalTurn::NoTurn,
                0,
                edge_destonly,
                (directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0,
                destonly_restriction_mask,
            ));
            self.adjacencylist_forward
                .add(&self.edgelabels_forward, idx);

            // setting this edge as reached
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid,
                        prev_edgeid: GraphId::default(),
                        algorithm: "bidirectional_astar",
                        status: ExpEdgeStatus::Reached,
                        duration: cost.secs,
                        distance: (edge.distance + 0.5) as u32,
                        cost: cost.cost,
                        expansion_type: ExpType::Forward,
                        flow_sources,
                        mode: TRAVEL_MODE_SENTINEL,
                        expansion_index: 0,
                    },
                );
            }

            // Set the initial not_thru flag to false. There is an issue with not_thru flags on
            // small loops. Set this to false here to override this for now.
            let back = self
                .edgelabels_forward
                .last_mut()
                .expect("label was just pushed");
            back.set_not_thru(false);

            self.pruning_disabled_at_origin = self.pruning_disabled_at_origin
                || !back.closure_pruning()
                || !back.not_thru_pruning()
                || back.destonly();
        }

        // Set the origin timezone
        if let Some(tz) = closest_tz
            && origin.date_time == "current"
        {
            origin.date_time = iso_date_time(get_tz_db().from_index(tz as usize));
        }
    }

    /// `SetDestination`: adds the destination edges to the reverse adjacency list.
    fn set_destination(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        dest: &Location,
        time_info: &TimeInfo,
    ) {
        let edges = correlated_edges(dest);
        // Only skip outbound edges if we have other options
        let has_other_edges = edges.iter().any(|e| !e.begin_node);

        let c = sif::Cost::default();
        for edge in edges {
            // If the destination is at a node, skip any outbound edges (so any opposing inbound
            // edges are not considered)
            if has_other_edges && edge.begin_node {
                continue;
            }

            // Disallow any user avoided edges if the avoid location is behind the destination
            let edgeid = GraphId::from_value(edge.graph_id);
            if costing
                .base()
                .avoid_as_destination_edge(edgeid, edge.percent_along as f32)
            {
                continue;
            }
            let Some(tile) = reader.get_graph_tile(edgeid) else {
                continue;
            };
            let Ok(directededge) = tile.directededge(edgeid.id() as usize) else {
                continue;
            };

            // Get the opposing directed edge, continue if we cannot get it
            let mut opp_tile = Some(Arc::clone(&tile));
            let (opp_edge_id, opp_dir_edge) = reader.get_opposing_edge_with(edgeid, &mut opp_tile);
            let (Some(opp_dir_edge), Some(opp_tile)) = (opp_dir_edge, opp_tile) else {
                continue;
            };

            // Cost and sort cost (from the end node of the opposing edge to the origin, with
            // the reverse heuristic). The directed edge is costed, as this is the forward
            // direction along the destination edge.
            let mut flow_sources = 0u8;
            let mut cost = costing.partial_edge_cost_at(
                directededge,
                edgeid,
                &tile,
                time_info,
                &mut flow_sources,
                0.0,
                edge.percent_along as f32,
            );

            // Penalize this location based on its score, assuming 1m/s.
            cost.cost = (f64::from(cost.cost) + edge.distance) as f32;

            let Ok(end_node_ll) = tile.node_ll(opp_dir_edge.endnode()) else {
                continue;
            };
            let mut dist = self.astarheuristic_reverse.get_distance(&end_node_ll);
            let sortcost = cost.cost + self.astarheuristic_reverse.get_from_distance(dist);

            // Add EdgeLabel to the adjacency list. Make sure the opposing edge (edgeid) is set.
            let idx = self.edgelabels_reverse.len() as u32;
            self.edgestatus_reverse
                .set(opp_edge_id, EdgeSet::Temporary, idx, &opp_tile, 0);
            if self.hierarchy_limits_reverse[opp_edge_id.level() as usize].max_up_transitions
                != K_UNLIMITED_TRANSITIONS
            {
                // Override distance to the origin with a distance from the destination.
                dist = self.astarheuristic_forward.get_distance(&end_node_ll);
            }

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

            self.edgelabels_reverse.push(BDEdgeLabel::new(
                K_INVALID_LABEL,
                opp_edge_id,
                edgeid,
                &opp_dir_edge,
                cost,
                sortcost,
                dist,
                self.mode,
                c,
                !opp_dir_edge.not_thru(),
                !costing.is_closed(directededge, &tile),
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                InternalTurn::NoTurn,
                K_INVALID_RESTRICTION,
                0,
                edge_destonly,
                (directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0,
                destonly_restriction_mask,
            ));
            self.adjacencylist_reverse
                .add(&self.edgelabels_reverse, idx);

            // setting this edge as reached, sending the opposing because this is the reverse tree
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid,
                        prev_edgeid: GraphId::default(),
                        algorithm: "bidirectional_astar",
                        status: ExpEdgeStatus::Reached,
                        duration: cost.secs,
                        distance: (edge.distance + 0.5) as u32,
                        cost: cost.cost,
                        expansion_type: ExpType::Reverse,
                        flow_sources,
                        mode: TRAVEL_MODE_SENTINEL,
                        expansion_index: 0,
                    },
                );
            }

            // Set the initial not_thru flag to false (small loops issue).
            let back = self
                .edgelabels_reverse
                .last_mut()
                .expect("label was just pushed");
            back.set_not_thru(false);

            self.pruning_disabled_at_destination = self.pruning_disabled_at_destination
                || !back.closure_pruning()
                || !back.not_thru_pruning()
                || back.destonly();
        }
    }

    /// `FormPath`: the paths through the best connections (more than one with alternates).
    fn form_path(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        options: &Options,
        origin: &Location,
        dest: &Location,
        time_info: &TimeInfo,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        tracing::debug!(
            "Found connections before stretch filter: {}",
            self.best_connections.len()
        );

        if self.desired_paths_count > 1 {
            // Cull alternate paths longer than maximum stretch
            filter_alternates_by_stretch(&mut self.best_connections);
        }
        // For looking up edge ids on previously chosen best paths
        let mut shared_edgeids: Vec<HashSet<GraphId>> = Vec::new();

        // get maximum amount of sharing parameter based on origin->destination distance
        let max_sharing = if self.desired_paths_count > 1 {
            get_max_sharing(origin, dest)
        } else {
            0.0
        };

        tracing::debug!(
            "Connections after stretch filter: {}",
            self.best_connections.len()
        );

        // we quit making paths as soon as we've reached the number of paths that were requested
        // or we run out of paths that we can actually make
        let mut paths: Vec<Vec<PathInfo>> = Vec::new();
        let connections = std::mem::take(&mut self.best_connections);
        for best_connection in &connections {
            if paths.len() >= self.desired_paths_count as usize {
                break;
            }
            // Get the indexes where the connection occurs.
            let idx1 = self
                .edgestatus_forward
                .get(best_connection.edgeid, 0)
                .index();
            let idx2 = self
                .edgestatus_reverse
                .get(best_connection.opp_edgeid, 0)
                .index();

            tracing::debug!(
                "path_cost::{}",
                self.edgelabels_forward[idx1 as usize].cost().cost
                    + self.edgelabels_reverse[idx2 as usize].cost().cost
            );

            // set of edges recovered from shortcuts (excluding shortcut's start edges)
            let mut recovered_inner_edges: HashSet<GraphId> = HashSet::new();

            // A place to keep the path
            let mut path_edges: Vec<GraphId> = Vec::with_capacity(if paths.is_empty() {
                0
            } else {
                (paths[paths.len() - 1].len() as f32 * 1.2) as usize
            });

            // Work backwards on the forward path
            let mut tile: Option<GraphTilePtr> = None;
            let mut edgelabel_index = idx1;
            while edgelabel_index != K_INVALID_LABEL {
                let edgelabel = self.edgelabels_forward[edgelabel_index as usize];
                let Some(edge) = reader.directededge(edgelabel.edgeid(), &mut tile) else {
                    connections_restore(&mut self.best_connections, connections);
                    return Err(tile_gone_error(
                        "BidirectionalAStar::FormPath failed",
                        edgelabel.edgeid(),
                    ));
                };

                if edge.is_shortcut() {
                    let superseded = reader.recover_shortcut(edgelabel.edgeid());
                    recovered_inner_edges.extend(superseded.iter().skip(1).copied());
                    path_edges.extend(superseded.iter().rev().copied());
                } else {
                    path_edges.push(edgelabel.edgeid());
                }

                // Check if this is a ferry
                if edgelabel.use_type() == Use::Ferry {
                    self.base.has_ferry = true;
                }
                edgelabel_index = edgelabel.predecessor();
            }

            // Reverse the list
            path_edges.reverse();

            // Append the reverse path from the destination - use opposing edges. The first edge
            // on the reverse path is the same as the last on the forward path, so get the
            // predecessor.
            let mut edgelabel_index = self.edgelabels_reverse[idx2 as usize].predecessor();
            while edgelabel_index != K_INVALID_LABEL {
                let edgelabel = self.edgelabels_reverse[edgelabel_index as usize];
                let (opp_edge_id, opp_edge) =
                    reader.get_opposing_edge_with(edgelabel.edgeid(), &mut tile);
                let Some(opp_edge) = opp_edge else {
                    connections_restore(&mut self.best_connections, connections);
                    return Err(tile_gone_error(
                        "BidirectionalAStar::FormPath failed",
                        edgelabel.edgeid(),
                    ));
                };

                if opp_edge.is_shortcut() {
                    let superseded = reader.recover_shortcut(opp_edge_id);
                    recovered_inner_edges.extend(superseded.iter().skip(1).copied());
                    path_edges.extend(superseded.iter().copied());
                } else {
                    path_edges.push(opp_edge_id);
                }

                // Check if this is a ferry
                if edgelabel.use_type() == Use::Ferry {
                    self.base.has_ferry = true;
                }
                edgelabel_index = edgelabel.predecessor();
            }

            // bidirectional a* fails trivial routes on a one way edge where the origin is near
            // the end of the edge and the destination near its beginning
            if path_edges.len() == 1 {
                tracing::warn!("Trivial route with bidirectional A* should not be allowed");
            }

            // once we recovered the whole path we should construct list of PathInfo objects
            let mut path: Vec<PathInfo> = Vec::with_capacity(path_edges.len());

            let Some(source_pct) = find_percent_along(origin, path_edges[0]) else {
                connections_restore(&mut self.best_connections, connections);
                return Err(std_exception(
                    "Could not find candidate edge used for origin label",
                ));
            };
            let Some(target_pct) = find_percent_along(dest, path_edges[path_edges.len() - 1])
            else {
                connections_restore(&mut self.best_connections, connections);
                return Err(std_exception(
                    "Could not find candidate edge used for destination label",
                ));
            };

            // recost edges in final path; ignore access restrictions
            let mut edge_itr = path_edges.iter();
            let mut edge_cb = || edge_itr.next().copied().unwrap_or_default();
            let mut label_cb = |label: &PathEdgeLabel| {
                path.push(PathInfo::with_all(
                    label.mode(),
                    *label.cost(),
                    label.edgeid(),
                    0,
                    label.path_distance() as f32,
                    label.restriction_idx(),
                    label.transition_cost(),
                    recovered_inner_edges.contains(&label.edgeid()),
                    false,
                ));
            };
            let invariant = options.date_time_type == DateTimeType::Invariant as i32;
            if let Err(e) = sif::recost::recost_forward(
                reader,
                costing,
                &mut edge_cb,
                &mut label_cb,
                source_pct,
                target_pct,
                time_info,
                invariant,
                true,
            ) {
                tracing::error!("Bi-directional astar failed to recost final path: {e}");
                continue;
            }

            // For the first path just add it, for subsequent paths only add if it passes
            // viability tests
            if paths.is_empty()
                || (validate_alternate_by_sharing(&mut shared_edgeids, &paths, &path, max_sharing)
                    && validate_alternate_by_stretch(&paths[0], &path)
                    && validate_alternate_by_local_optimality(&path))
            {
                paths.push(path);
            }
        }
        connections_restore(&mut self.best_connections, connections);
        Ok(paths)
    }

    fn get_best_path_inner(
        &mut self,
        origin: &mut Location,
        destination: &mut Location,
        reader: &GraphReader,
        costing: &CostPtr,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let costing: &dyn DynamicCost = &**costing;
        self.travel_type = costing.travel_type();
        self.access_mode = costing.access_mode();

        self.desired_paths_count = 1;
        if let Some(HasAlternates::Alternates(a)) = options.has_alternates
            && a != 0
        {
            self.desired_paths_count += a;
        }

        // Initialize - create adjacency list, edgestatus support, A*, etc.
        let origin_new = path_edge_ll(&correlated_edges(origin)[0]);
        let destination_new = path_edge_ll(&correlated_edges(destination)[0]);
        self.init(costing, &origin_new, &destination_new);

        // we use a non varying time for all time dependent routes until we can figure out how to
        // vary the time during the path computation in the bidirectional algorithm
        let invariant = options.date_time_type == DateTimeType::Invariant as i32;
        let arrive_by = options.date_time_type == DateTimeType::ArriveBy as i32;

        // Get time information for forward and backward searches and determine which strategy
        // to use on the far end
        let forward_time_info;
        let reverse_time_info;
        let rtt_heuristic =
            options.reverse_time_tracking == ReverseTimeTracking::RttHeuristic as i32;
        if arrive_by {
            reverse_time_info = make_time_info(destination, reader);
            forward_time_info = if rtt_heuristic {
                estimate_reverse_start_time(
                    reader,
                    origin,
                    destination,
                    K_REVERSE_TT_HEURISTIC_FACTOR,
                    &reverse_time_info,
                    costing,
                    arrive_by,
                )
            } else {
                TimeInfo::invalid()
            };
        } else {
            forward_time_info = make_time_info(origin, reader);
            reverse_time_info = if invariant {
                make_time_info(destination, reader)
            } else if rtt_heuristic {
                estimate_reverse_start_time(
                    reader,
                    origin,
                    destination,
                    K_REVERSE_TT_HEURISTIC_FACTOR,
                    &forward_time_info,
                    costing,
                    arrive_by,
                )
            } else {
                TimeInfo::invalid()
            };
        }

        // Set origin and destination locations - seeds the adj. lists
        self.set_origin(reader, costing, origin, &forward_time_info);
        self.set_destination(reader, costing, destination, &reverse_time_info);

        // Find shortest path. Switch between a forward direction and a reverse direction search
        // based on the current costs.
        let mut n: usize = 0;
        let mut forward_pred_idx: u32 = 0;
        let mut reverse_pred_idx: u32 = 0;
        let mut fwd_pred = BDEdgeLabel::default();
        let mut rev_pred = BDEdgeLabel::default();
        let mut expand_forward = true;
        let mut expand_reverse = true;
        let levels = TileHierarchy::levels().len();
        loop {
            // Allow this process to be aborted
            if self.base.interrupt.is_some() {
                n += 1;
                if n.is_multiple_of(K_INTERRUPT_ITERATIONS_INTERVAL) {
                    self.base.check_interrupt()?;
                }
            }

            // Terminate if the iterations threshold has been exceeded.
            if (self.edgelabels_reverse.len() + self.edgelabels_forward.len())
                > self.iterations_threshold as usize
            {
                return self.form_path(
                    reader,
                    costing,
                    options,
                    origin,
                    destination,
                    &forward_time_info,
                );
            }

            // Get the next predecessor (based on which direction was expanded in prior step)
            if expand_forward {
                forward_pred_idx = self.adjacencylist_forward.pop(&self.edgelabels_forward);
                if forward_pred_idx != K_INVALID_LABEL {
                    fwd_pred = self.edgelabels_forward[forward_pred_idx as usize];

                    // Forward path to this edge can't be improved, so we can settle it right now.
                    let _ =
                        self.edgestatus_forward
                            .update(fwd_pred.edgeid(), EdgeSet::Permanent, 0);

                    // Terminate if the cost threshold has been exceeded.
                    if fwd_pred.sortcost() + self.cost_diff > self.cost_threshold {
                        return self.form_path(
                            reader,
                            costing,
                            options,
                            origin,
                            destination,
                            &forward_time_info,
                        );
                    }

                    // Check if the edge on the forward search connects to a settled edge on the
                    // reverse search tree. Do not expand further past this edge since it will
                    // just result in other connections. Handle special edge case when we
                    // encountered the destination edge that wasn't still pulled out of the queue.
                    let opp_status = self.edgestatus_reverse.get(fwd_pred.opp_edgeid(), 0);
                    if (opp_status.set() == EdgeSet::Permanent
                        || (opp_status.set() == EdgeSet::Temporary
                            && self.edgelabels_reverse[opp_status.index() as usize].predecessor()
                                == K_INVALID_LABEL))
                        && self.set_forward_connection(reader, costing, &fwd_pred)?
                    {
                        continue;
                    }
                } else {
                    // Search is exhausted. If a connection has been found, return it
                    if !self.best_connections.is_empty() {
                        return self.form_path(
                            reader,
                            costing,
                            options,
                            origin,
                            destination,
                            &forward_time_info,
                        );
                    }
                    tracing::error!(
                        "Forward search exhausted: n = {},{}",
                        self.edgelabels_forward.len(),
                        self.edgelabels_reverse.len()
                    );
                    // The search may have exhausted on a closure or not_thru edge leading up to
                    // the destination: extend the search in the other direction if allowed by
                    // "thor.extended_search" and the destination started on such an edge.
                    if !self.extended_search || !self.pruning_disabled_at_destination {
                        return Ok(Vec::new());
                    }
                    tracing::debug!(
                        "Extending search in reverse direction. Destination pruning disabled? {}",
                        u8::from(self.pruning_disabled_at_destination)
                    );
                }
            }
            if expand_reverse {
                reverse_pred_idx = self.adjacencylist_reverse.pop(&self.edgelabels_reverse);
                if reverse_pred_idx != K_INVALID_LABEL {
                    rev_pred = self.edgelabels_reverse[reverse_pred_idx as usize];

                    // Reverse path to this edge can't be improved, so we can settle it right now.
                    let _ =
                        self.edgestatus_reverse
                            .update(rev_pred.edgeid(), EdgeSet::Permanent, 0);

                    // Terminate if the cost threshold has been exceeded.
                    if rev_pred.sortcost() > self.cost_threshold {
                        return self.form_path(
                            reader,
                            costing,
                            options,
                            origin,
                            destination,
                            &forward_time_info,
                        );
                    }

                    // Check if the edge on the reverse search connects to a settled edge on the
                    // forward search tree.
                    let opp_status = self.edgestatus_forward.get(rev_pred.opp_edgeid(), 0);
                    if (opp_status.set() == EdgeSet::Permanent
                        || (opp_status.set() == EdgeSet::Temporary
                            && self.edgelabels_forward[opp_status.index() as usize].predecessor()
                                == K_INVALID_LABEL))
                        && self.set_reverse_connection(reader, costing, &rev_pred)?
                    {
                        continue;
                    }
                } else {
                    // Search is exhausted. If a connection has been found, return it
                    if !self.best_connections.is_empty() {
                        return self.form_path(
                            reader,
                            costing,
                            options,
                            origin,
                            destination,
                            &forward_time_info,
                        );
                    }
                    tracing::error!(
                        "Reverse search exhausted: n = {},{}",
                        self.edgelabels_reverse.len(),
                        self.edgelabels_forward.len()
                    );
                    if !self.extended_search || !self.pruning_disabled_at_origin {
                        return Ok(Vec::new());
                    }
                    tracing::debug!(
                        "Extending search in forward direction. Origin pruning disabled? {}",
                        u8::from(self.pruning_disabled_at_origin)
                    );
                }
            }

            let forward_exhausted = forward_pred_idx == K_INVALID_LABEL;
            let reverse_exhausted = reverse_pred_idx == K_INVALID_LABEL;
            // If both directions have exhausted, we've failed to find a route. Abort
            if forward_exhausted && reverse_exhausted {
                tracing::error!(
                    "Bi-directional route failure - search exhausted: n = {},{}",
                    self.edgelabels_forward.len(),
                    self.edgelabels_reverse.len()
                );
                return Ok(Vec::new());
            }

            // Exhaust hierarchy limits simultaneously in both directions. As soon as one search
            // exhausts limits on a hierarchy level it stops and waits until the other search
            // exhausts limits on the same level.
            let mut force_forward = false;
            let mut force_reverse = false;
            if !self.ignore_hierarchy_limits {
                let mut level = levels - 1;
                while level > 0 {
                    let rev_stop = stop_expanding_at(
                        &self.hierarchy_limits_reverse[level],
                        rev_pred.distance(),
                    );
                    let fwd_stop = stop_expanding_at(
                        &self.hierarchy_limits_forward[level],
                        fwd_pred.distance(),
                    );
                    if rev_stop && !fwd_stop {
                        force_forward = true;
                        break;
                    } else if fwd_stop && !rev_stop {
                        force_reverse = true;
                        break;
                    }
                    level -= 1;
                }
            }

            // Expand from the search direction with lower sort cost. If one direction is
            // exhausted, we force search in the remaining direction
            if !forward_exhausted
                && ((!force_reverse
                    && (fwd_pred.sortcost() + self.cost_diff) < rev_pred.sortcost())
                    || force_forward
                    || reverse_exhausted)
            {
                // Expand forward - set to get next edge from forward adj. list on the next pass
                expand_forward = true;
                expand_reverse = false;

                // setting this edge as settled
                if self.base.expansion_callback.is_some() {
                    let prev_pred = if fwd_pred.predecessor() == K_INVALID_LABEL {
                        GraphId::default()
                    } else {
                        self.edgelabels_forward[fwd_pred.predecessor() as usize].edgeid()
                    };
                    if let Some(cb) = &self.base.expansion_callback {
                        emit(
                            cb,
                            reader,
                            &ExpansionEvent {
                                edgeid: fwd_pred.edgeid(),
                                prev_edgeid: prev_pred,
                                algorithm: "bidirectional_astar",
                                status: ExpEdgeStatus::Settled,
                                duration: fwd_pred.cost().secs,
                                distance: fwd_pred.path_distance(),
                                cost: fwd_pred.cost().cost,
                                expansion_type: ExpType::Forward,
                                flow_sources: K_NO_FLOW_MASK,
                                mode: TRAVEL_MODE_SENTINEL,
                                expansion_index: 0,
                            },
                        );
                    }
                }

                // Prune path if predecessor is not a through edge or if the maximum number of
                // upward transitions has been exceeded on this hierarchy level.
                if (fwd_pred.not_thru() && fwd_pred.not_thru_pruning())
                    || (!self.ignore_hierarchy_limits
                        && stop_expanding_at(
                            &self.hierarchy_limits_forward[fwd_pred.endnode().level() as usize],
                            fwd_pred.distance(),
                        ))
                {
                    continue;
                }

                // Reach-based pruning for bidirectional A*:
                // https://repub.eur.nl/pub/16100/ei2009-10.pdf
                if self.cost_threshold != f32::MAX && fwd_pred.predecessor() != K_INVALID_LABEL {
                    let Some(tile) = self.tiles.take(reader, fwd_pred.endnode()) else {
                        // Failed to get tile for the endnode. Skip expansion from this node.
                        continue;
                    };
                    let node_ll = tile.node_ll(fwd_pred.endnode()).unwrap_or_default();
                    self.tiles.put(tile);
                    // Lower bound of the shortest path through the current edge.
                    let route_lower_bound = self.edgelabels_forward
                        [fwd_pred.predecessor() as usize]
                        .cost()
                        .cost
                        + fwd_pred.transition_cost().cost
                        + rev_pred.sortcost()
                        - self.astarheuristic_reverse.get(&node_ll);
                    if route_lower_bound > self.cost_threshold {
                        continue;
                    }
                }

                // Expand from the end node in forward direction.
                self.expand::<true>(
                    reader,
                    costing,
                    None,
                    fwd_pred.endnode(),
                    &mut fwd_pred,
                    forward_pred_idx,
                    None,
                    &forward_time_info,
                    invariant,
                );
            } else {
                // Expand reverse - set to get next edge from reverse adj. list on the next pass
                expand_forward = false;
                expand_reverse = true;

                // setting this edge as settled, sending the opposing because this is the
                // reverse tree
                if self.base.expansion_callback.is_some() {
                    let prev_pred = if rev_pred.predecessor() == K_INVALID_LABEL {
                        GraphId::default()
                    } else {
                        self.edgelabels_reverse[rev_pred.predecessor() as usize].edgeid()
                    };
                    if let Some(cb) = &self.base.expansion_callback {
                        emit(
                            cb,
                            reader,
                            &ExpansionEvent {
                                edgeid: rev_pred.edgeid(),
                                prev_edgeid: prev_pred,
                                algorithm: "bidirectional_astar",
                                status: ExpEdgeStatus::Settled,
                                duration: rev_pred.cost().secs,
                                distance: rev_pred.path_distance(),
                                cost: rev_pred.cost().cost,
                                expansion_type: ExpType::Reverse,
                                flow_sources: K_NO_FLOW_MASK,
                                mode: TRAVEL_MODE_SENTINEL,
                                expansion_index: 0,
                            },
                        );
                    }
                }

                // Prune path if predecessor is not a through edge
                if (rev_pred.not_thru() && rev_pred.not_thru_pruning())
                    || (!self.ignore_hierarchy_limits
                        && stop_expanding_at(
                            &self.hierarchy_limits_reverse[rev_pred.endnode().level() as usize],
                            rev_pred.distance(),
                        ))
                {
                    continue;
                }

                // Get the opposing predecessor directed edge. Need to make sure we get the
                // correct one if a transition occurred
                let Some(rev_pred_tile) = self.tiles.take(reader, rev_pred.opp_edgeid()) else {
                    continue;
                };
                let Ok(opp_pred_edge) =
                    rev_pred_tile.directededge(rev_pred.opp_edgeid().id() as usize)
                else {
                    self.tiles.put(rev_pred_tile);
                    continue;
                };

                // Reach-based pruning
                if self.cost_threshold != f32::MAX && rev_pred.predecessor() != K_INVALID_LABEL {
                    let node_ll = if rev_pred.endnode().tile_base() == rev_pred_tile.id() {
                        rev_pred_tile
                            .node_ll(rev_pred.endnode())
                            .unwrap_or_default()
                    } else {
                        let Some(tile) = self.tiles.take(reader, rev_pred.endnode()) else {
                            self.tiles.put(rev_pred_tile);
                            continue;
                        };
                        let node_ll = tile.node_ll(rev_pred.endnode()).unwrap_or_default();
                        self.tiles.put(tile);
                        node_ll
                    };
                    let route_lower_bound = self.edgelabels_reverse
                        [rev_pred.predecessor() as usize]
                        .cost()
                        .cost
                        + rev_pred.transition_cost().cost
                        + fwd_pred.sortcost()
                        - self.astarheuristic_forward.get(&node_ll);
                    if route_lower_bound > self.cost_threshold {
                        self.tiles.put(rev_pred_tile);
                        continue;
                    }
                }

                // Expand from the end node in reverse direction.
                self.expand::<false>(
                    reader,
                    costing,
                    Some(&rev_pred_tile),
                    rev_pred.endnode(),
                    &mut rev_pred,
                    reverse_pred_idx,
                    Some(opp_pred_edge),
                    &reverse_time_info,
                    invariant,
                );
                self.tiles.put(rev_pred_tile);
            }
        }
    }
}

/// Puts the connections back after `form_path` iterated them.
fn connections_restore(slot: &mut Vec<CandidateConnection>, connections: Vec<CandidateConnection>) {
    *slot = connections;
}

impl PathAlgorithm for BidirectionalAStar {
    fn base(&self) -> &PathAlgorithmBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut PathAlgorithmBase {
        &mut self.base
    }

    fn get_best_path(
        &mut self,
        origin: &mut Location,
        dest: &mut Location,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        self.mode = mode;
        let Some(costing) = mode_costing[mode.0 as usize].clone() else {
            return Err(std_exception("No costing for the travel mode"));
        };
        self.get_best_path_inner(origin, dest, reader, &costing, options)
    }

    fn name(&self) -> &'static str {
        "bidirectional_a*"
    }

    fn clear(&mut self) {
        let reservation = if self.base.clear_reserved_memory {
            0
        } else {
            self.base.max_reserved_labels_count as usize
        };
        if self.edgelabels_forward.len() > reservation {
            self.edgelabels_forward.truncate(reservation);
            self.edgelabels_forward.shrink_to_fit();
        }
        if self.edgelabels_reverse.len() > reservation {
            self.edgelabels_reverse.truncate(reservation);
            self.edgelabels_reverse.shrink_to_fit();
        }
        self.edgelabels_forward.clear();
        self.edgelabels_reverse.clear();

        self.adjacencylist_forward.clear();
        self.adjacencylist_reverse.clear();
        self.edgestatus_forward.clear();
        self.edgestatus_reverse.clear();
        self.tiles.clear();

        self.base.has_ferry = false;
        self.base.not_thru_pruning = true;
        self.pruning_disabled_at_origin = false;
        self.pruning_disabled_at_destination = false;
        self.ignore_hierarchy_limits = false;
    }
}

/// `IsBridgingEdgeRestricted`: does the connection of the two trees at `fwd_pred`/`rev_pred`
/// complete a complex restriction spanning both trees?
pub fn is_bridging_edge_restricted(
    reader: &GraphReader,
    edge_labels_fwd: &[BDEdgeLabel],
    edge_labels_rev: &[BDEdgeLabel],
    fwd_pred: &BDEdgeLabel,
    rev_pred: &BDEdgeLabel,
    costing: &dyn DynamicCost,
) -> Result<bool, ValhallaError> {
    const M: usize = 10;
    const PATCH_PATH_SIZE: usize = M * 2 + 1;

    // Begin by building the "patch" path
    let mut patch_path: Vec<GraphId> = Vec::with_capacity(PATCH_PATH_SIZE);
    patch_path.push(fwd_pred.edgeid());

    let mut next_fwd_pred = *fwd_pred;
    for _ in 0..M {
        // Walk M edges back and add each to patch path
        let next_pred_idx = next_fwd_pred.predecessor();
        if next_pred_idx == K_INVALID_LABEL {
            break;
        }
        next_fwd_pred = edge_labels_fwd[next_pred_idx as usize];
        if !next_fwd_pred.on_complex_rest() {
            // We can stop here if this edge is no longer part of any complex restriction
            break;
        }
        patch_path.push(next_fwd_pred.edgeid());
    }

    // Reverse patch_path so that the leftmost edge is first and original `pred` at the end
    // before pushing the right-hand edges (opposite direction) onto the back
    patch_path.reverse();

    let mut tile: Option<GraphTilePtr> = None;
    let access_mode = costing.access_mode();

    let mut next_rev_pred = *rev_pred;
    for _ in 0..PATCH_PATH_SIZE {
        let next_rev_pred_idx = next_rev_pred.predecessor();
        if next_rev_pred_idx == K_INVALID_LABEL {
            // We reached the end of the opposing tree, i.e. destination or origin
            break;
        }
        next_rev_pred = edge_labels_rev[next_rev_pred_idx as usize];
        if !next_rev_pred.on_complex_rest() {
            break;
        }

        // Check for double u-turn: both searches traverse edges of the same complex restriction,
        // reach its last edge, can't go further, u-turn and meet.
        if patch_path.contains(&next_rev_pred.opp_edgeid()) {
            return Ok(true);
        }

        // Since we are on the reverse expansion here, we want the opp_edgeid since we're
        // tracking everything in the forward direction
        let edgeid = next_rev_pred.opp_edgeid();
        patch_path.push(edgeid);

        // Also grab restrictions while walking for later comparison against patch_path
        if !reader.get_graph_tile_reuse(edgeid, &mut tile) {
            return Err(std_exception(
                "Tile pointer was null in IsBridgingEdgeRestricted",
            ));
        }
        let t = tile.as_deref().expect("tile was just set");
        let edge = t
            .directededge(edgeid.id() as usize)
            .map_err(|e| std_exception(e.to_string()))?;
        if (edge.end_restriction() & access_mode) != 0 {
            let restrictions = t.get_complex_restrictions(true, edgeid, u64::from(access_mode));
            if restrictions.is_empty() {
                return Err(std_exception(
                    "Found no restrictions in tile even though edge-label.on_complex_rest() == true",
                ));
            }
            for cr in &restrictions {
                // the end id plus vias plus the beginning, to track the full restriction
                let mut restriction_ids: Vec<GraphId> = Vec::new();
                restriction_ids.push(cr.to_graphid());
                restriction_ids.extend(cr.vias());
                restriction_ids.push(cr.from_graphid());
                restriction_ids.reverse();

                // Does this restriction match part of our patch_path?
                if patch_path
                    .windows(restriction_ids.len())
                    .any(|w| w == restriction_ids.as_slice())
                {
                    return Ok(true);
                }
            }
        }
    }

    // No restrictions matched our patch path
    Ok(false)
}

/// `EstimateReverseStartTime`: the time at the far end of the route, estimated from the bee
/// line distance between the first candidates of origin and destination.
pub fn estimate_reverse_start_time(
    reader: &GraphReader,
    origin: &Location,
    destination: &Location,
    factor: f64,
    time_info: &TimeInfo,
    costing: &dyn DynamicCost,
    arrive_by: bool,
) -> TimeInfo {
    // correlations are sorted by distance so we just take the beeline distance between the
    // origin and destination's first correlated points
    let origin_pathedge = &correlated_edges(origin)[0];
    let dest_pathedge = &correlated_edges(destination)[0];
    let origin_pt = path_edge_ll(origin_pathedge);
    let destination_pt = path_edge_ll(dest_pathedge);
    let dist = origin_pt.distance(&destination_pt);
    let seconds = costing.base().bee_line_time_estimate(dist, factor);
    tracing::debug!("Estimated seconds: {seconds}");

    let edge = if arrive_by {
        origin_pathedge
    } else {
        dest_pathedge
    };

    // we need to get the node info either from the edge's start or end node for the timezone
    let edgeid = GraphId::from_value(edge.graph_id);
    let Some(tile) = reader.get_graph_tile(edgeid) else {
        return TimeInfo::invalid();
    };
    let Ok(directededge) = tile.directededge(edgeid.id() as usize) else {
        return TimeInfo::invalid();
    };
    let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
        return TimeInfo::invalid();
    };
    let Ok(endnode) = endtile.node_by_id(directededge.endnode()) else {
        return TimeInfo::invalid();
    };

    let nodeinfo: &NodeInfo = if edge.percent_along > 0.5 {
        endnode
    } else {
        // get the start node if that one's closer
        let Ok(opp_edge) =
            endtile.directededge((endnode.edge_index() + directededge.opp_index()) as usize)
        else {
            return TimeInfo::invalid();
        };
        let Ok(n) = tile.node_by_id(opp_edge.endnode()) else {
            return TimeInfo::invalid();
        };
        n
    };

    if arrive_by {
        time_info.reverse(seconds as f32, nodeinfo.timezone() as i32, None)
    } else {
        time_info.forward(seconds as f32, nodeinfo.timezone() as i32, None)
    }
}
