//! Port of `valhalla/thor/unidirectional_astar.h` and `src/thor/unidirectional_astar.cc`: the
//! time-dependent A* searching from the origin (forward, depart-at) or from the destination
//! (reverse, arrive-by). The C++ template parameter `expansion_direction` is `FORWARD`.

use std::cell::OnceCell;

use baldr::{
    DirectedEdge, DoubleBucketQueue, GraphId, GraphTile, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL,
    K_INVALID_RESTRICTION, K_NO_FLOW_MASK, K_TRUCK_ACCESS, NodeInfo, TimeInfo, Use,
};
use errors::ValhallaError;
use graph_reader::{GraphReader, GraphTilePtr, TileCursor};
use midgard::PointLL;
use proto::expansion::{EdgeStatus as ExpansionEdgeStatus, ExpansionType as ExpansionKind};
use proto::{HierarchyLimits, Location, Options, PathEdge};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_ASTAR;
use sif::hierarchy_limits::stop_expanding_at;
use sif::{BDEdgeLabel, Cost, CostPtr, DynamicCost, InternalTurn, ModeCosting, TravelMode};

use crate::astarheuristic::AStarHeuristic;
use crate::edgestatus::{EdgeSet, EdgeStatus, EdgeStatusInfo};
use crate::pathalgorithm::{
    EdgeMetadata, ExpansionEvent, K_BUCKET_COUNT, K_INTERRUPT_ITERATIONS_INTERVAL, PathAlgorithm,
    PathAlgorithmBase, PathInfo, correlated_edges, emit, make_time_info, path_edge_ll,
    std_exception,
};

/// `kMaxIterationsWithoutConvergence`: iterations allowed with no convergence to the
/// destination.
pub const K_MAX_ITERATIONS_WITHOUT_CONVERGENCE: u32 = 1_800_000;

/// The expansion callback's travel mode argument. C++ passes
/// `TravelMode_INT_MAX_SENTINEL_DO_NOT_USE_`, which the prost enum cannot represent.
const CALLBACK_TRAVEL_MODE: i32 = crate::pathalgorithm::TRAVEL_MODE_SENTINEL;

/// A destination candidate edge (`destinations_` holds references to the location's
/// `PathEdge`s; only these fields are read).
#[derive(Debug, Clone, Copy)]
struct Destination {
    edgeid: GraphId,
    percent_along: f64,
    distance: f64,
}

/// `thor::UnidirectionalAStar<expansion_direction>`.
pub struct UnidirectionalAStar<const FORWARD: bool> {
    base: PathAlgorithmBase,
    mode: TravelMode,
    travel_type: u8,
    hierarchy_limits: Vec<HierarchyLimits>,
    astarheuristic: AStarHeuristic,
    edgelabels: Vec<BDEdgeLabel>,
    edgestatus: EdgeStatus,
    /// `std::unordered_multimap<GraphId, PathEdge>`: an equal range is visited newest first
    /// (libstdc++ inserts an equivalent key in front of the existing ones)
    destinations: Vec<Destination>,
    access_mode: u32,
    adjacencylist: DoubleBucketQueue,
    tiles: TileCursor,
}

impl<const FORWARD: bool> std::fmt::Debug for UnidirectionalAStar<FORWARD> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnidirectionalAStar")
            .field("forward", &FORWARD)
            .field("base", &self.base)
            .field("labels", &self.edgelabels.len())
            .finish_non_exhaustive()
    }
}

impl<const FORWARD: bool> Default for UnidirectionalAStar<FORWARD> {
    fn default() -> Self {
        Self::new(&config::Config::default())
    }
}

/// The per-expansion state handed down from `Expand` to `ExpandInner`.
struct ExpandCtx<'a> {
    reader: &'a GraphReader,
    costing: &'a dyn DynamicCost,
    pred: &'a BDEdgeLabel,
    opp_pred_edge: Option<&'a DirectedEdge>,
    pred_idx: u32,
    time_info: &'a TimeInfo,
}

impl<const FORWARD: bool> UnidirectionalAStar<FORWARD> {
    /// Constructor from the `thor` config section.
    #[must_use]
    pub fn new(config: &config::Config) -> Self {
        Self {
            base: PathAlgorithmBase::new(
                config.get_or(
                    "max_reserved_labels_count_astar",
                    K_INITIAL_EDGE_LABEL_COUNT_ASTAR,
                ),
                config.get_or("clear_reserved_memory", false),
            ),
            mode: TravelMode::Drive,
            travel_type: 0,
            hierarchy_limits: Vec::new(),
            astarheuristic: AStarHeuristic::new(),
            edgelabels: Vec::new(),
            edgestatus: EdgeStatus::new(),
            destinations: Vec::new(),
            access_mode: u32::from(baldr::K_AUTO_ACCESS),
            adjacencylist: DoubleBucketQueue::default(),
            tiles: TileCursor::default(),
        }
    }

    /// Capacity of the edge label vector (for the reserved-memory tests).
    #[must_use]
    pub fn edgelabels_capacity(&self) -> usize {
        self.edgelabels.capacity()
    }

    /// `max_reserved_labels_count_`
    #[must_use]
    pub fn max_reserved_labels_count(&self) -> u32 {
        self.base.max_reserved_labels_count
    }

    /// `clear_reserved_memory_`
    #[must_use]
    pub fn clear_reserved_memory(&self) -> bool {
        self.base.clear_reserved_memory
    }

    #[inline]
    fn expansion_kind() -> ExpansionKind {
        if FORWARD {
            ExpansionKind::Forward
        } else {
            ExpansionKind::Reverse
        }
    }

    #[inline]
    fn prev_pred_edgeid(&self, pred: &BDEdgeLabel) -> GraphId {
        if pred.predecessor() == K_INVALID_LABEL {
            GraphId::default()
        } else {
            self.edgelabels[pred.predecessor() as usize].edgeid()
        }
    }

    /// `Init`: the A* heuristic, adjacency list, edge status and hierarchy limits.
    fn init(
        &mut self,
        costing: &dyn DynamicCost,
        origll: &PointLL,
        destll: &PointLL,
    ) -> Result<(), ValhallaError> {
        let mincost = if FORWARD {
            self.astarheuristic
                .init(destll, costing.a_star_cost_factor());
            self.astarheuristic.get(origll)
        } else {
            self.astarheuristic
                .init(origll, costing.a_star_cost_factor());
            self.astarheuristic.get(destll)
        };
        let reserve = self
            .base
            .max_reserved_labels_count
            .min(K_INITIAL_EDGE_LABEL_COUNT_ASTAR) as usize;
        self.edgelabels
            .reserve(reserve.saturating_sub(self.edgelabels.len()));

        let bucketsize = costing.unit_size();
        let range = (K_BUCKET_COUNT * bucketsize) as f32;
        self.adjacencylist
            .reuse(mincost, range, bucketsize)
            .map_err(|e| std_exception(e.to_string()))?;
        self.edgestatus.clear();

        // a copy since the transition counts are incremented
        self.hierarchy_limits = costing.base().hierarchy_limits().to_vec();
        Ok(())
    }

    /// `ModifyHierarchyLimits`: widen the arterial expansion radius on shorter routes.
    fn modify_hierarchy_limits(&mut self, costing: &dyn DynamicCost, dist: f32, _density: u32) {
        if !costing.base().default_hierarchy_limits() {
            return;
        }
        let mut factor = 1.0f32;
        if 25000.0f32 < dist && dist < 100_000.0f32 {
            factor = 3.0f32.min(100_000.0f32 / dist);
        }
        if let Some(limits) = self.hierarchy_limits.get_mut(1) {
            limits.expand_within_dist *= factor;
        }
    }

    /// `SetDestination`: records the destination candidates; returns the tile density.
    fn set_destination(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        dest: &Location,
    ) -> u32 {
        let edges = correlated_edges(dest);
        // only skip outbound edges if we have other options
        let has_other_edges = edges
            .iter()
            .any(|e| !(if FORWARD { e.begin_node } else { e.end_node }));

        let mut density = 0;
        for edge in edges {
            // if the destination is at a node skip any outbound edges
            if has_other_edges
                && (if FORWARD {
                    edge.begin_node
                } else {
                    edge.end_node
                })
            {
                continue;
            }
            let edgeid = GraphId::from_value(edge.graph_id);
            let Some(tile) = reader.get_graph_tile(edgeid) else {
                continue;
            };
            // disallow user avoided edges if the avoid location is behind the destination
            let avoided = if FORWARD {
                costing
                    .base()
                    .avoid_as_destination_edge(edgeid, edge.percent_along as f32)
            } else {
                costing
                    .base()
                    .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
            };
            if avoided {
                continue;
            }
            // stored by edge id, not the opposing edge id
            self.destinations.push(Destination {
                edgeid,
                percent_along: edge.percent_along,
                distance: edge.distance,
            });
            density = tile.header().density();
        }
        density
    }

    /// `SetOrigin`: adds the origin candidate edges to the adjacency list.
    fn set_origin(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        origin: &Location,
        time_info: &TimeInfo,
    ) {
        let edges = correlated_edges(origin);
        // only skip inbound edges if we have other options
        let has_other_edges = edges
            .iter()
            .any(|e| if FORWARD { !e.end_node } else { !e.begin_node });

        for edge in edges {
            let edgeid = GraphId::from_value(edge.graph_id);
            // super trivial: both are node snapped to the same end of the same edge
            let super_trivial = || {
                self.destinations
                    .iter()
                    .rev()
                    .any(|d| d.edgeid == edgeid && edge.percent_along == d.percent_along)
            };
            if (if FORWARD {
                edge.end_node
            } else {
                edge.begin_node
            }) && has_other_edges
                && !super_trivial()
            {
                continue;
            }

            let percent_along = edge.percent_along;
            // disallow user avoided edges if the avoid location is behind the destination
            let avoided = if FORWARD {
                costing
                    .base()
                    .avoid_as_origin_edge(edgeid, percent_along as f32)
            } else {
                costing
                    .base()
                    .avoid_as_destination_edge(edgeid, percent_along as f32)
            };
            if avoided {
                continue;
            }

            let Some(tile) = reader.get_graph_tile(edgeid) else {
                continue;
            };
            let directededge = &tile.directed_edges()[edgeid.id() as usize];

            let mut opp_edge_id = GraphId::default();
            let mut opp_dir_edge = DirectedEdge::default();
            let endpoint = if FORWARD {
                let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
                    continue;
                };
                node_ll(&endtile, directededge.endnode())
            } else {
                opp_edge_id = reader.get_opposing_edge_id(edgeid, &mut None);
                if !opp_edge_id.is_valid() {
                    continue;
                }
                let Some(opp) = reader.get_opposing_edge(edgeid, &mut None) else {
                    continue;
                };
                opp_dir_edge = *opp;
                node_ll(&tile, opp_dir_edge.endnode())
            };

            // the plain origin label, then one per destination on the same edge (newest first)
            self.add_origin_label(
                reader,
                costing,
                edge,
                None,
                edgeid,
                &tile,
                directededge,
                opp_edge_id,
                &opp_dir_edge,
                &endpoint,
                time_info,
            );
            for i in (0..self.destinations.len()).rev() {
                let d = self.destinations[i];
                if d.edgeid == edgeid {
                    self.add_origin_label(
                        reader,
                        costing,
                        edge,
                        Some(d),
                        edgeid,
                        &tile,
                        directededge,
                        opp_edge_id,
                        &opp_dir_edge,
                        &endpoint,
                        time_info,
                    );
                }
            }
        }
    }

    /// The `add_label` lambda of `SetOrigin`.
    fn add_origin_label(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        edge: &PathEdge,
        dest_path_edge: Option<Destination>,
        edgeid: GraphId,
        tile: &GraphTile,
        directededge: &DirectedEdge,
        opp_edge_id: GraphId,
        opp_dir_edge: &DirectedEdge,
        endpoint: &PointLL,
        time_info: &TimeInfo,
    ) {
        let start: f64 = if FORWARD {
            edge.percent_along
        } else {
            dest_path_edge.map_or(0.0, |d| d.percent_along)
        };
        let end: f64 = if FORWARD {
            dest_path_edge.map_or(1.0, |d| d.percent_along)
        } else {
            edge.percent_along
        };
        let percent_traversed = end - start;
        if percent_traversed < 0.0 {
            // not trivial
            return;
        }

        let mut flow_sources = 0u8;
        let mut cost = costing.partial_edge_cost_at(
            directededge,
            edgeid,
            tile,
            time_info,
            &mut flow_sources,
            start as f32,
            end as f32,
        );
        cost.cost = (f64::from(cost.cost)
            + (edge.distance + dest_path_edge.map_or(0.0, |d| d.distance)))
            as f32;

        let mut dist = 0.0f32;
        let sortcost = cost.cost
            + if dest_path_edge.is_some() {
                self.astarheuristic.get_from_distance(0.0)
            } else {
                self.astarheuristic.get_with_distance(endpoint, &mut dist)
            };

        let path_distance = (f64::from(directededge.length()) * percent_traversed + 0.5) as u32;

        let idx = self.edgelabels.len() as u32;
        let mut edge_destonly = false;
        let destonly_restriction_mask = costing.base().get_exempted_access_restrictions(
            directededge,
            tile,
            edgeid,
            if time_info.valid {
                time_info.unix_time
            } else {
                0
            },
            time_info.timezone_index as u32,
            Some(&mut edge_destonly),
        );
        let closure_pruning = !costing.is_closed(directededge, tile);
        let has_measured_speed = (flow_sources & K_DEFAULT_FLOW_MASK) != 0;
        let hgv = (directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0;
        let mut label = if FORWARD {
            BDEdgeLabel::new(
                K_INVALID_LABEL,
                edgeid,
                GraphId::default(),
                directededge,
                cost,
                sortcost,
                dist,
                self.mode,
                Cost::default(),
                false,
                closure_pruning,
                has_measured_speed,
                InternalTurn::NoTurn,
                K_INVALID_RESTRICTION,
                0,
                edge_destonly,
                hgv,
                destonly_restriction_mask,
            )
        } else {
            BDEdgeLabel::new(
                K_INVALID_LABEL,
                opp_edge_id,
                edgeid,
                opp_dir_edge,
                cost,
                sortcost,
                dist,
                self.mode,
                Cost::default(),
                false,
                closure_pruning,
                has_measured_speed,
                InternalTurn::NoTurn,
                K_INVALID_RESTRICTION,
                0,
                edge_destonly,
                hgv,
                destonly_restriction_mask,
            )
        };
        if !FORWARD {
            // not_thru flags are unreliable on small loops
            label.set_not_thru(false);
        }
        label.update_with_distance(
            K_INVALID_LABEL,
            cost,
            sortcost,
            Cost::default(),
            path_distance,
            K_INVALID_RESTRICTION,
        );
        label.set_origin();
        if dest_path_edge.is_some() {
            label.set_destination();
        }
        self.edgelabels.push(label);

        if let Some(cb) = &self.base.expansion_callback {
            emit(
                cb,
                reader,
                &ExpansionEvent {
                    edgeid,
                    prev_edgeid: GraphId::default(),
                    algorithm: "unidirectional_astar",
                    status: ExpansionEdgeStatus::Reached,
                    duration: cost.secs,
                    distance: (edge.distance + 0.5) as u32,
                    cost: cost.cost,
                    expansion_type: Self::expansion_kind(),
                    flow_sources,
                    mode: CALLBACK_TRAVEL_MODE,
                    expansion_index: 0,
                },
            );
        }

        self.adjacencylist.add(&self.edgelabels, idx);
    }

    /// `Allowed`/`AllowedReverse` and `Restricted` for the move from the predecessor onto the
    /// edge; returns (restriction index, destination-only mask, edge destination-only).
    fn check_allowed(
        &mut self,
        ctx: &ExpandCtx<'_>,
        edge: &DirectedEdge,
        edge_id: GraphId,
        tile: &GraphTile,
        opp_edge: &DirectedEdge,
        opp_edge_id: GraphId,
        endtile: &GraphTile,
        tz_index: u32,
    ) -> Option<(u8, u8, bool)> {
        let mut restriction_idx = K_INVALID_RESTRICTION;
        let mut destonly_restriction_mask = ctx.pred.destonly_access_restr_mask();
        let mut edge_destonly = false;
        let unix_time = ctx.time_info.unix_time;
        let allowed = if FORWARD {
            ctx.costing.allowed(
                edge,
                &ctx.pred.base,
                tile,
                edge_id,
                unix_time,
                tz_index,
                &mut restriction_idx,
                &mut destonly_restriction_mask,
                Some(&mut edge_destonly),
            )
        } else {
            ctx.costing.allowed_reverse(
                edge,
                &ctx.pred.base,
                opp_edge,
                endtile,
                opp_edge_id,
                unix_time,
                tz_index,
                &mut restriction_idx,
                &mut destonly_restriction_mask,
                Some(&mut edge_destonly),
            )
        };
        if !allowed {
            return None;
        }
        let edgestatus = &mut self.edgestatus;
        let mut reset = |id: GraphId| {
            // C++ throws if the edge was never set; restriction edges always were
            let _ = edgestatus.update(id, EdgeSet::UnreachedOrReset, 0);
        };
        if ctx.costing.base().restricted(
            edge,
            &ctx.pred.base,
            &self.edgelabels,
            tile,
            edge_id,
            FORWARD,
            Some(&mut reset),
            unix_time,
            tz_index,
        ) {
            return None;
        }
        Some((restriction_idx, destonly_restriction_mask, edge_destonly))
    }

    /// `ExpandInner`: evaluates (and queues) one edge out of the predecessor's end node.
    /// Returns true if the edge could have been expanded.
    #[allow(clippy::too_many_arguments)]
    fn expand_inner(
        &mut self,
        ctx: &ExpandCtx<'_>,
        nodeinfo: &NodeInfo,
        meta: &EdgeMetadata,
        tile: &GraphTilePtr,
        best_path: &mut (i32, f32),
    ) -> bool {
        let edge = meta.edge(tile);
        // skip shortcut edges for time dependent routes
        if edge.is_shortcut() {
            return false;
        }
        if !FORWARD && !ctx.costing.base().may_access(edge, false, self.access_mode) {
            return false;
        }
        let status = self.edgestatus.at(meta.edge_status);
        if status.set() == EdgeSet::Permanent {
            // an edge we could have expanded
            return true;
        }

        let fetched = OnceCell::new();
        let Some(endtile) = ctx.reader.end_node_tile(edge, tile, &fetched) else {
            return false;
        };
        // edges handed to costing must live in their tile (speeds and closures are looked up
        // by the edge's position); forward searches never read `opp_edge`
        let mut opp_edge_id = GraphId::default();
        let opp_edge: &DirectedEdge = if FORWARD {
            edge
        } else {
            opp_edge_id = endtile.opposing_edge_id(edge).unwrap_or(GraphId::INVALID);
            &endtile.directed_edges()[opp_edge_id.id() as usize]
        };

        // cost to the end of this edge
        let mut flow_sources = 0u8;
        let edge_cost = if FORWARD {
            ctx.costing
                .edge_cost_at(edge, meta.edge_id, tile, ctx.time_info, &mut flow_sources)
        } else {
            ctx.costing.edge_cost_at(
                opp_edge,
                opp_edge_id,
                endtile,
                ctx.time_info,
                &mut flow_sources,
            )
        };
        let has_measured_speed = (flow_sources & K_DEFAULT_FLOW_MASK) != 0;
        let transition_cost_of = |edge_destonly: bool| -> Cost {
            if FORWARD {
                ctx.costing.transition_cost(
                    edge,
                    nodeinfo,
                    &ctx.pred.base,
                    tile,
                    ctx.reader,
                    edge_destonly,
                )
            } else {
                ctx.costing.transition_cost_reverse(
                    edge.localedgeidx(),
                    nodeinfo,
                    opp_edge,
                    ctx.opp_pred_edge.unwrap_or(opp_edge),
                    &ctx.pred.base,
                    endtile,
                    ctx.reader,
                    has_measured_speed,
                    ctx.pred.internal_turn(),
                    edge_destonly,
                )
            }
        };
        let endpoint = node_ll(endtile, edge.endnode());
        let tz_index = nodeinfo.timezone();

        let mut added;
        if status.set() == EdgeSet::Temporary {
            // the update_label lambda
            added = match self.check_allowed(
                ctx,
                edge,
                meta.edge_id,
                tile,
                opp_edge,
                opp_edge_id,
                endtile,
                tz_index,
            ) {
                None => false,
                Some((restriction_idx, _, edge_destonly)) => {
                    let index = status.index();
                    let transition_cost = transition_cost_of(edge_destonly);
                    let newcost = *ctx.pred.cost() + transition_cost + edge_cost;
                    let lab = self.edgelabels[index as usize];
                    if newcost.cost < lab.cost().cost {
                        let newsortcost = lab.sortcost() - (lab.cost().cost - newcost.cost);
                        self.adjacencylist
                            .decrease(&self.edgelabels, index, newsortcost);
                        self.edgelabels[index as usize].update(
                            ctx.pred_idx,
                            newcost,
                            newsortcost,
                            transition_cost,
                            restriction_idx,
                        );
                    }
                    if self.base.expansion_callback.is_some() {
                        let prev_pred = self.prev_pred_edgeid(ctx.pred);
                        let path_distance = self.edgelabels[index as usize].path_distance();
                        if let Some(cb) = &self.base.expansion_callback {
                            emit(
                                cb,
                                ctx.reader,
                                &ExpansionEvent {
                                    edgeid: if FORWARD { meta.edge_id } else { opp_edge_id },
                                    prev_edgeid: prev_pred,
                                    algorithm: "unidirectional_astar",
                                    status: ExpansionEdgeStatus::Reached,
                                    duration: newcost.secs,
                                    distance: path_distance,
                                    cost: newcost.cost,
                                    expansion_type: Self::expansion_kind(),
                                    flow_sources,
                                    mode: CALLBACK_TRAVEL_MODE,
                                    expansion_index: 0,
                                },
                            );
                        }
                    }
                    true
                }
            };
        } else {
            // add as normal edge, fixes #3585
            added = self.add_label(
                ctx,
                None,
                edge,
                meta,
                tile,
                opp_edge,
                opp_edge_id,
                endtile,
                edge_cost,
                &transition_cost_of,
                &endpoint,
                flow_sources,
                tz_index,
                nodeinfo,
                best_path,
            );
        }

        let key = if FORWARD { meta.edge_id } else { opp_edge_id };
        for i in (0..self.destinations.len()).rev() {
            let d = self.destinations[i];
            if d.edgeid == key {
                added = self.add_label(
                    ctx,
                    Some(d),
                    edge,
                    meta,
                    tile,
                    opp_edge,
                    opp_edge_id,
                    endtile,
                    edge_cost,
                    &transition_cost_of,
                    &endpoint,
                    flow_sources,
                    tz_index,
                    nodeinfo,
                    best_path,
                ) || added;
            }
        }
        added
    }

    /// The `add_label` lambda of `ExpandInner`.
    #[allow(clippy::too_many_arguments)]
    fn add_label(
        &mut self,
        ctx: &ExpandCtx<'_>,
        dest_path_edge: Option<Destination>,
        edge: &DirectedEdge,
        meta: &EdgeMetadata,
        tile: &GraphTile,
        opp_edge: &DirectedEdge,
        opp_edge_id: GraphId,
        endtile: &GraphTile,
        edge_cost: Cost,
        transition_cost_of: &dyn Fn(bool) -> Cost,
        endpoint: &PointLL,
        flow_sources: u8,
        tz_index: u32,
        nodeinfo: &NodeInfo,
        best_path: &mut (i32, f32),
    ) -> bool {
        let Some((restriction_idx, destonly_restriction_mask, edge_destonly)) = self.check_allowed(
            ctx,
            edge,
            meta.edge_id,
            tile,
            opp_edge,
            opp_edge_id,
            endtile,
            tz_index,
        ) else {
            return false;
        };
        let transition_cost = transition_cost_of(edge_destonly);
        let percent_traversed: f64 = match dest_path_edge {
            None => 1.0,
            Some(d) => {
                if FORWARD {
                    d.percent_along
                } else {
                    1.0 - d.percent_along
                }
            }
        };

        let mut cost = *ctx.pred.cost() + transition_cost + edge_cost * percent_traversed as f32;
        cost.cost = (f64::from(cost.cost) + dest_path_edge.map_or(0.0, |d| d.distance)) as f32;

        let mut dist = 0.0f32;
        let sortcost = cost.cost
            + if dest_path_edge.is_some() {
                self.astarheuristic.get_from_distance(0.0)
            } else {
                self.astarheuristic.get_with_distance(endpoint, &mut dist)
            };

        let path_distance = (f64::from(ctx.pred.path_distance())
            + f64::from(edge.length()) * percent_traversed
            + 0.5) as u32;

        let idx = self.edgelabels.len() as u32;
        if dest_path_edge.is_some() && (best_path.0 == -1 || cost.cost < best_path.1) {
            // the best connection so far, so a path can be formed even without convergence
            best_path.0 = idx as i32;
            best_path.1 = cost.cost;
        }

        let not_thru_pruning = ctx.pred.not_thru_pruning() || !edge.not_thru();
        let has_measured_speed = (flow_sources & K_DEFAULT_FLOW_MASK) != 0;
        let mut label = if FORWARD {
            BDEdgeLabel::new(
                ctx.pred_idx,
                meta.edge_id,
                opp_edge_id,
                edge,
                cost,
                sortcost,
                dist,
                self.mode,
                transition_cost,
                not_thru_pruning,
                ctx.pred.closure_pruning() || !ctx.costing.is_closed(edge, tile),
                has_measured_speed,
                ctx.costing
                    .base()
                    .turn_type(ctx.pred.opp_local_idx(), nodeinfo, edge, None),
                restriction_idx,
                0,
                edge_destonly,
                (edge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0,
                destonly_restriction_mask,
            )
        } else {
            BDEdgeLabel::new(
                ctx.pred_idx,
                meta.edge_id,
                opp_edge_id,
                edge,
                cost,
                sortcost,
                dist,
                self.mode,
                transition_cost,
                not_thru_pruning,
                ctx.pred.closure_pruning() || !ctx.costing.is_closed(opp_edge, endtile),
                has_measured_speed,
                ctx.costing.base().turn_type(
                    edge.localedgeidx(),
                    nodeinfo,
                    opp_edge,
                    ctx.opp_pred_edge,
                ),
                restriction_idx,
                0,
                edge_destonly,
                (opp_edge.forwardaccess() & u32::from(K_TRUCK_ACCESS)) != 0,
                destonly_restriction_mask,
            )
        };
        // the constructor cannot set both distance and path distance
        label.update_with_distance(
            ctx.pred_idx,
            cost,
            sortcost,
            transition_cost,
            path_distance,
            restriction_idx,
        );
        if dest_path_edge.is_some() {
            label.set_destination();
        }
        self.edgelabels.push(label);
        self.adjacencylist.add(&self.edgelabels, idx);
        if dest_path_edge.is_none() {
            // only non-destination labels get an edge status
            *self.edgestatus.at_mut(meta.edge_status) =
                EdgeStatusInfo::new(EdgeSet::Temporary, idx);
        }

        if self.base.expansion_callback.is_some() {
            let prev_pred = self.prev_pred_edgeid(ctx.pred);
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    ctx.reader,
                    &ExpansionEvent {
                        edgeid: if FORWARD { meta.edge_id } else { opp_edge_id },
                        prev_edgeid: prev_pred,
                        algorithm: "unidirectional_astar",
                        status: ExpansionEdgeStatus::Reached,
                        duration: cost.secs,
                        distance: path_distance,
                        cost: cost.cost,
                        expansion_type: Self::expansion_kind(),
                        flow_sources,
                        mode: CALLBACK_TRAVEL_MODE,
                        expansion_index: 0,
                    },
                );
            }
        }
        true
    }

    /// `Expand`: expands from the end node of the predecessor, including node transitions,
    /// and the u-turn at dead ends. Returns whether any edge could be expanded. `held` is a tile
    /// the caller holds, used if it is the node's.
    #[allow(clippy::too_many_arguments)]
    fn expand(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        node: GraphId,
        pred: &mut BDEdgeLabel,
        pred_idx: u32,
        opp_pred_edge: Option<&DirectedEdge>,
        time_info: &TimeInfo,
        best_path: &mut (i32, f32),
        held: Option<&GraphTilePtr>,
    ) -> bool {
        if let Some(tile) = held.filter(|t| t.id() == node.tile_base()) {
            return self.expand_in_tile(
                reader,
                costing,
                node,
                tile,
                pred,
                pred_idx,
                opp_pred_edge,
                time_info,
                best_path,
            );
        }
        let Some(tile) = self.tiles.take(reader, node) else {
            return false;
        };
        let expanded = self.expand_in_tile(
            reader,
            costing,
            node,
            &tile,
            pred,
            pred_idx,
            opp_pred_edge,
            time_info,
            best_path,
        );
        self.tiles.put(tile);
        expanded
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_in_tile(
        &mut self,
        reader: &GraphReader,
        costing: &dyn DynamicCost,
        node: GraphId,
        tile: &GraphTilePtr,
        pred: &mut BDEdgeLabel,
        pred_idx: u32,
        opp_pred_edge: Option<&DirectedEdge>,
        time_info: &TimeInfo,
        best_path: &mut (i32, f32),
    ) -> bool {
        let nodeinfo = tile.nodes()[node.id() as usize];

        // update the time information
        let offset_time = if FORWARD {
            time_info.forward(pred.cost().secs, nodeinfo.timezone() as i32, None)
        } else {
            time_info.reverse(pred.cost().secs, nodeinfo.timezone() as i32, None)
        };

        if !costing.allowed_node(&nodeinfo) {
            let mut opp_tile = Some(tile.clone());
            let (opp_edge_id, opp_edge) =
                reader.get_opposing_edge_with(pred.edgeid(), &mut opp_tile);
            pred.set_deadend(true);
            let (Some(_), Some(opp_tile)) = (opp_edge, opp_tile) else {
                return false;
            };
            let meta = EdgeMetadata::for_edge(opp_edge_id, &opp_tile, &mut self.edgestatus);
            let p = *pred;
            let ctx = ExpandCtx {
                reader,
                costing,
                pred: &p,
                opp_pred_edge,
                pred_idx,
                time_info: &offset_time,
            };
            return self.expand_inner(&ctx, &nodeinfo, &meta, &opp_tile, best_path);
        }

        let mut meta = EdgeMetadata::make(node, &nodeinfo, tile, &mut self.edgestatus);
        let mut disable_uturn = false;
        let mut uturn_meta: Option<EdgeMetadata> = None;

        {
            let p = *pred;
            let ctx = ExpandCtx {
                reader,
                costing,
                pred: &p,
                opp_pred_edge,
                pred_idx,
                time_info: &offset_time,
            };
            for _ in 0..nodeinfo.edge_count() {
                // the opposing edge of pred is a u-turn: only tried last, at dead ends
                let is_uturn = p.opp_local_idx() == meta.edge(tile).localedgeidx();
                if is_uturn {
                    uturn_meta = Some(meta);
                }
                disable_uturn = (!is_uturn
                    && self.expand_inner(&ctx, &nodeinfo, &meta, tile, best_path))
                    || disable_uturn;
                meta.increment();
            }

            // handle transitions - expand from the end node of each transition
            if nodeinfo.transition_count() > 0 {
                let first = nodeinfo.transition_index() as usize;
                for t in 0..nodeinfo.transition_count() as usize {
                    let trans = tile.transitions()[first + t];
                    // downward transitions stop with the hierarchy limits; ups always allowed
                    if !trans.up()
                        && stop_expanding_at(
                            &self.hierarchy_limits[trans.endnode().level() as usize],
                            p.distance(),
                        )
                    {
                        continue;
                    }
                    let Some(trans_tile) = self.tiles.take(reader, trans.endnode()) else {
                        continue;
                    };
                    let level = node.level() as usize;
                    self.hierarchy_limits[level].up_transition_count += u32::from(trans.up());
                    let trans_node = trans_tile.nodes()[trans.endnode().id() as usize];
                    let mut trans_meta = EdgeMetadata::make(
                        trans.endnode(),
                        &trans_node,
                        &trans_tile,
                        &mut self.edgestatus,
                    );
                    for _ in 0..trans_node.edge_count() {
                        disable_uturn = self.expand_inner(
                            &ctx,
                            &trans_node,
                            &trans_meta,
                            &trans_tile,
                            best_path,
                        ) || disable_uturn;
                        trans_meta.increment();
                    }
                    self.tiles.put(trans_tile);
                }
            }
        }

        // after all edges, including other levels: a dead end gets its u-turn
        if !disable_uturn && let Some(uturn) = uturn_meta {
            pred.set_deadend(true);
            let p = *pred;
            let ctx = ExpandCtx {
                reader,
                costing,
                pred: &p,
                opp_pred_edge,
                pred_idx,
                time_info: &offset_time,
            };
            disable_uturn =
                self.expand_inner(&ctx, &nodeinfo, &uturn, tile, best_path) || disable_uturn;
        }
        disable_uturn
    }

    /// `FormPath`: walks the labels back from `dest`.
    fn form_path(&mut self, dest: u32) -> Vec<PathInfo> {
        tracing::debug!("path_cost::{}", self.edgelabels[dest as usize].cost().cost);
        tracing::debug!("path_iterations::{}", self.edgelabels.len());
        let mut path = Vec::new();
        if FORWARD {
            let mut edgelabel_index = dest;
            while edgelabel_index != K_INVALID_LABEL {
                let edgelabel = &self.edgelabels[edgelabel_index as usize];
                path.push(PathInfo::with_all(
                    edgelabel.mode(),
                    *edgelabel.cost(),
                    edgelabel.edgeid(),
                    0,
                    edgelabel.path_distance() as f32,
                    edgelabel.restriction_idx(),
                    edgelabel.transition_cost(),
                    false,
                    false,
                ));
                if edgelabel.use_type() == Use::Ferry {
                    self.base.has_ferry = true;
                }
                edgelabel_index = edgelabel.predecessor();
            }
            path.reverse();
        } else {
            // the reverse path from the destination (true origin) using opposing edges
            let mut cost = Cost::default();
            let mut previous_transition_cost = Cost::default();
            let mut edgelabel_index = dest;
            while edgelabel_index != K_INVALID_LABEL {
                let edgelabel = self.edgelabels[edgelabel_index as usize];
                let predidx = edgelabel.predecessor();
                if predidx == K_INVALID_LABEL {
                    cost += *edgelabel.cost();
                } else {
                    cost += *edgelabel.cost() - *self.edgelabels[predidx as usize].cost();
                }
                // labels hold the transition at the end of the edge; the path wants the one at
                // its start, which is the previous label's
                cost -= edgelabel.transition_cost();
                cost += previous_transition_cost;

                path.push(PathInfo::with_all(
                    edgelabel.mode(),
                    cost,
                    edgelabel.opp_edgeid(),
                    0,
                    edgelabel.path_distance() as f32,
                    edgelabel.restriction_idx(),
                    previous_transition_cost,
                    false,
                    false,
                ));
                if edgelabel.use_type() == Use::Ferry {
                    self.base.has_ferry = true;
                }
                edgelabel_index = predidx;
                previous_transition_cost = edgelabel.transition_cost();
            }
        }
        path
    }

    fn callback_settled(
        &mut self,
        reader: &GraphReader,
        pred: &BDEdgeLabel,
        status: ExpansionEdgeStatus,
    ) {
        if self.base.expansion_callback.is_none() {
            return;
        }
        let prev_pred = self.prev_pred_edgeid(pred);
        if let Some(cb) = &self.base.expansion_callback {
            emit(
                cb,
                reader,
                &ExpansionEvent {
                    edgeid: pred.edgeid(),
                    prev_edgeid: prev_pred,
                    algorithm: "unidirectional_astar",
                    status,
                    duration: pred.cost().secs,
                    distance: pred.path_distance(),
                    cost: pred.cost().cost,
                    expansion_type: Self::expansion_kind(),
                    flow_sources: K_NO_FLOW_MASK,
                    mode: CALLBACK_TRAVEL_MODE,
                    expansion_index: 0,
                },
            );
        }
    }

    fn search(
        &mut self,
        origin: &mut Location,
        destination: &mut Location,
        reader: &GraphReader,
        costing: &CostPtr,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let costing: &dyn DynamicCost = costing.as_ref();
        self.travel_type = costing.travel_type();
        self.access_mode = costing.access_mode();

        if !FORWARD && destination.date_time.is_empty() {
            // date_time must be set on the destination; routes are still allowed for now
            tracing::error!("TimeDepReverse called without time set on the destination location");
        }

        let first_ll = |loc: &Location| -> Result<PointLL, ValhallaError> {
            correlated_edges(loc)
                .first()
                .map(path_edge_ll)
                .ok_or_else(|| std_exception("Location has no correlated edges"))
        };
        let origin_new = first_ll(origin)?;
        let destination_new = first_ll(destination)?;
        self.init(costing, &origin_new, &destination_new)?;
        let mut mindist = self.astarheuristic.get_distance(if FORWARD {
            &origin_new
        } else {
            &destination_new
        });

        let (startpoint, endpoint): (&mut Location, &Location) = if FORWARD {
            (origin, destination)
        } else {
            (destination, origin)
        };

        // time information at the start of the search
        let time_info = make_time_info(startpoint, reader);

        // the destination first, in case the origin edge includes a destination edge
        let density = self.set_destination(reader, costing, endpoint);
        self.set_origin(reader, costing, startpoint, &time_info);

        self.modify_hierarchy_limits(costing, mindist, density);

        let mut nc = 0u32;
        let mut best_path: (i32, f32) = (-1, 0.0);
        let mut n = 0usize;
        loop {
            if self.base.interrupt.is_some() {
                n += 1;
                if n.is_multiple_of(K_INTERRUPT_ITERATIONS_INTERVAL) {
                    self.base.check_interrupt()?;
                }
            }

            let predindex = self.adjacencylist.pop(&self.edgelabels);
            if predindex == K_INVALID_LABEL {
                tracing::error!("Route failed after iterations = {}", self.edgelabels.len());
                return Ok(Vec::new());
            }

            // copy the label for use in costing
            let mut pred = self.edgelabels[predindex as usize];

            if pred.destination() {
                self.callback_settled(reader, &pred, ExpansionEdgeStatus::Connected);
                return Ok(vec![self.form_path(predindex)]);
            }

            // permanently label, except origin edges (allows loops / around the block)
            if !pred.origin() {
                self.edgestatus
                    .update(pred.edgeid(), EdgeSet::Permanent, 0)
                    .map_err(std_exception)?;
            }

            self.callback_settled(reader, &pred, ExpansionEdgeStatus::Settled);

            // the distance must converge towards the destination
            let dist2dest = pred.distance();
            if dist2dest < mindist {
                mindist = dist2dest;
                nc = 0;
            } else {
                let exceeded = nc > K_MAX_ITERATIONS_WITHOUT_CONVERGENCE;
                nc += 1;
                if exceeded {
                    if best_path.0 >= 0 {
                        return Ok(vec![self.form_path(best_path.0 as u32)]);
                    }
                    tracing::error!(
                        "No convergence to destination after = {}",
                        self.edgelabels.len()
                    );
                    return Ok(Vec::new());
                }
            }

            // stop expanding by hierarchy level
            if stop_expanding_at(
                &self.hierarchy_limits[pred.endnode().level() as usize],
                dist2dest,
            ) {
                continue;
            }

            // the opposing predecessor edge (reverse only)
            let opp_pred_tile = if FORWARD {
                None
            } else {
                self.tiles.take(reader, pred.opp_edgeid())
            };
            let opp_pred_edge = opp_pred_tile
                .as_ref()
                .map(|t| &t.directed_edges()[pred.opp_edgeid().id() as usize]);

            self.expand(
                reader,
                costing,
                pred.endnode(),
                &mut pred,
                predindex,
                opp_pred_edge,
                &time_info,
                &mut best_path,
                opp_pred_tile.as_ref(),
            );
            if let Some(t) = opp_pred_tile {
                self.tiles.put(t);
            }
        }
    }
}

/// `GraphTile::get_node_ll`
#[inline]
fn node_ll(tile: &GraphTile, node: GraphId) -> PointLL {
    tile.nodes()[node.id() as usize].latlng(tile.base_ll())
}

impl<const FORWARD: bool> PathAlgorithm for UnidirectionalAStar<FORWARD> {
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
        _options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        self.mode = mode;
        let costing = mode_costing
            .get(mode.0 as usize)
            .and_then(Clone::clone)
            .ok_or_else(|| std_exception("No costing for the travel mode"))?;
        self.search(origin, dest, reader, &costing)
    }

    fn name(&self) -> &'static str {
        if FORWARD {
            "time_dependent_forward_a*"
        } else {
            "time_dependent_reverse_a*"
        }
    }

    fn clear(&mut self) {
        let reservation = if self.base.clear_reserved_memory {
            0
        } else {
            self.base.max_reserved_labels_count as usize
        };
        if self.edgelabels.len() > reservation {
            self.edgelabels.truncate(reservation);
            self.edgelabels.shrink_to_fit();
        }
        self.edgelabels.clear();
        self.destinations.clear();
        self.adjacencylist.clear();
        self.edgestatus.clear();
        self.tiles.clear();
        self.base.has_ferry = false;
    }
}
