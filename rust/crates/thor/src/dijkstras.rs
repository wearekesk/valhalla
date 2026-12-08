//! Port of `src/thor/dijkstras.cc` / `valhalla/thor/dijkstras.h`: the forward, reverse and
//! multimodal Dijkstra expansions behind isochrones, centroids and loki's exact reach.
//!
//! The C++ base class with virtual `ExpandingNode`/`ShouldExpand`/`GetExpansionHints` becomes
//! [`Dijkstras`] (the state) driven through a [`DijkstrasHooks`] implementation.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use baldr::datetime as dt;
use baldr::{
    DirectedEdge, DoubleBucketQueue, GraphId, GraphTile, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL,
    K_INVALID_RESTRICTION, K_MAX_MULTI_PATH_ID, K_NO_FLOW_MASK, K_TRUCK_ACCESS, LimitedGraphReader,
    NodeInfo, NodeType, TimeInfo, Use,
};
use config::Config;
use graph_reader::{GraphReader, GraphTilePtr, TileCursor};
use loki::reach::{ReachExpansion, ReachVisitor};
use proto::expansion::{EdgeStatus as ExpansionEdgeStatus, ExpansionType as ProtoExpansionType};
use proto::{Api, Location, Options};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS;
use sif::{
    BDEdgeLabel, Cost, CostPtr, DynamicCost, EdgeLabel, InternalTurn, MMEdgeLabel, ModeCosting,
    OptionsExt, TravelMode,
};

use crate::edgestatus::{EdgeSet, EdgeStatus};
use crate::pathalgorithm::{
    ExpansionCallback, ExpansionEvent, ExpansionType, Result, TRAVEL_MODE_SENTINEL,
    correlated_edges, emit, make_time_info, std_error, std_exception,
};

/// `thor::ExpansionRecommendation`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpansionRecommendation {
    ContinueExpansion,
    StopExpansion,
    PruneExpansion,
}

/// What `ExpandingNode` sees: the node being expanded from and the label that reached it.
pub struct ExpandingNodeCtx<'a> {
    pub reader: &'a GraphReader,
    pub tile: &'a Arc<GraphTile>,
    pub node: &'a NodeInfo,
    /// the node's id (`tile->header()->graphid()` with `node - tile->node(0)`)
    pub node_id: GraphId,
    pub current: &'a EdgeLabel,
    pub previous: Option<&'a EdgeLabel>,
    pub edgestatus: &'a EdgeStatus,
}

/// The virtual methods of `thor::Dijkstras`.
pub trait DijkstrasHooks {
    /// `ExpandingNode`
    fn expanding_node(&mut self, ctx: &ExpandingNodeCtx<'_>);

    /// `ShouldExpand`. `previous` is the label of `pred`'s predecessor. The hook may replace the
    /// expansion callback the way `Isochrone::ShouldExpand` swaps `expansion_callback_`.
    fn should_expand(
        &mut self,
        reader: &GraphReader,
        pred: &EdgeLabel,
        previous: Option<&EdgeLabel>,
        route_type: ExpansionType,
        expansion_callback: &mut Option<ExpansionCallback>,
    ) -> Result<ExpansionRecommendation>;

    /// `GetExpansionHints`: `(bucket_count, edge_label_reservation)`.
    fn expansion_hints(&self) -> (u32, u32);
}

/// Mutable access to a costing of the mode costing array, which the multimodal expansion
/// changes in place (the C++ mutates through the shared pointer).
fn cost_mut(
    mode_costing: &mut ModeCosting,
    mode: TravelMode,
) -> Result<&mut (dyn DynamicCost + 'static)> {
    let slot = mode_costing
        .get_mut(mode.0 as usize)
        .and_then(Option::as_mut)
        .ok_or_else(|| std_exception("No costing for travel mode"))?;
    Arc::get_mut(slot).ok_or_else(|| std_exception("Costing is shared and cannot be modified"))
}

fn cost_at(mode_costing: &ModeCosting, mode: TravelMode) -> Result<CostPtr> {
    mode_costing
        .get(mode.0 as usize)
        .and_then(Clone::clone)
        .ok_or_else(|| std_exception("No costing for travel mode"))
}

/// `thor::Dijkstras`.
pub struct Dijkstras {
    pub mode: TravelMode,
    access_mode: u32,

    date_set: bool,
    date_before_tile: bool,
    date: u32,
    dow: u32,
    day: u32,
    max_transfer_distance: u32,
    max_walking_dist: u32,
    origin_date_time: String,
    operators: HashMap<String, u32>,
    processed_tiles: HashSet<u32>,

    costing: Option<CostPtr>,

    pub bdedgelabels: Vec<BDEdgeLabel>,
    pub mmedgelabels: Vec<MMEdgeLabel>,
    pub max_reserved_labels_count: u32,
    pub clear_reserved_memory: bool,

    adjacencylist: DoubleBucketQueue,
    mmadjacencylist: DoubleBucketQueue,

    pub edgestatus: EdgeStatus,

    pub expansion_callback: Option<ExpansionCallback>,

    /// track the locations' paths separately (`path_id` = location index)
    pub multipath: bool,

    tiles: TileCursor,
}

impl std::fmt::Debug for Dijkstras {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dijkstras")
            .field("bdedgelabels", &self.bdedgelabels.len())
            .field("mmedgelabels", &self.mmedgelabels.len())
            .field("multipath", &self.multipath)
            .finish_non_exhaustive()
    }
}

impl Default for Dijkstras {
    fn default() -> Self {
        Self::new(&Config::default())
    }
}

impl Dijkstras {
    /// `Dijkstras(config)`: `config` is the `thor` section.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            mode: TravelMode::Drive,
            access_mode: u32::from(baldr::K_AUTO_ACCESS),
            date_set: false,
            date_before_tile: false,
            date: 0,
            dow: 0,
            day: 0,
            max_transfer_distance: 0,
            max_walking_dist: 0,
            origin_date_time: String::new(),
            operators: HashMap::new(),
            processed_tiles: HashSet::new(),
            costing: None,
            bdedgelabels: Vec::new(),
            mmedgelabels: Vec::new(),
            max_reserved_labels_count: config.get_or(
                "max_reserved_labels_count_dijkstras",
                K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS,
            ),
            clear_reserved_memory: config.get_or("clear_reserved_memory", false),
            adjacencylist: DoubleBucketQueue::default(),
            mmadjacencylist: DoubleBucketQueue::default(),
            edgestatus: EdgeStatus::new(),
            expansion_callback: None,
            multipath: false,
            tiles: TileCursor::default(),
        }
    }

    /// `set_track_expansion`.
    pub fn set_track_expansion(&mut self, cb: Option<ExpansionCallback>) {
        self.expansion_callback = cb;
    }

    /// `Clear`.
    pub fn clear(&mut self) {
        let reservation = if self.clear_reserved_memory {
            0
        } else {
            self.max_reserved_labels_count as usize
        };
        if self.bdedgelabels.len() > reservation {
            self.bdedgelabels.truncate(reservation);
            self.bdedgelabels.shrink_to_fit();
        }
        self.bdedgelabels.clear();
        if self.mmedgelabels.len() > reservation {
            self.mmedgelabels.truncate(reservation);
            self.mmedgelabels.shrink_to_fit();
        }
        self.mmedgelabels.clear();

        self.adjacencylist.clear();
        self.mmadjacencylist.clear();
        self.edgestatus.clear();
        self.tiles.clear();
    }

    /// `Initialize`: sizes the queue from the hooks' hints.
    fn initialize(
        queue: &mut DoubleBucketQueue,
        reserve: impl FnOnce(usize),
        max_reserved: u32,
        hints: (u32, u32),
        bucket_size: u32,
    ) -> Result<()> {
        let (bucket_count, _edge_label_reservation) = hints;
        reserve(max_reserved as usize);
        let range = bucket_count.wrapping_mul(bucket_size) as f32;
        queue
            .reuse(0.0, range, bucket_size)
            .map_err(|e| std_exception(e.to_string()))
    }

    /// `SetTime`
    fn set_time(locations: &mut [Location], reader: &GraphReader) -> Vec<TimeInfo> {
        locations
            .iter_mut()
            .map(|l| make_time_info(l, reader))
            .collect()
    }

    /// `Expand(expansion_type, api, reader, costings, mode)`: expands from
    /// `api.options.locations`.
    pub fn expand(
        &mut self,
        expansion_type: ExpansionType,
        api: &mut Api,
        reader: &GraphReader,
        mode_costing: &mut ModeCosting,
        mode: TravelMode,
        hooks: &mut dyn DijkstrasHooks,
    ) -> Result<()> {
        let options = api.options.get_or_insert_with(Options::default);
        match expansion_type {
            ExpansionType::Forward | ExpansionType::Reverse => self.compute(
                expansion_type == ExpansionType::Forward,
                &mut options.locations,
                reader,
                mode_costing,
                mode,
                hooks,
            ),
            ExpansionType::Multimodal => {
                let mut locations = std::mem::take(&mut options.locations);
                let r = self.compute_multimodal(
                    &mut locations,
                    reader,
                    mode_costing,
                    mode,
                    options,
                    hooks,
                );
                options.locations = locations;
                r
            }
        }
    }

    /// `Compute<forward|reverse>`.
    pub fn compute(
        &mut self,
        forward: bool,
        locations: &mut [Location],
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        hooks: &mut dyn DijkstrasHooks,
    ) -> Result<()> {
        self.mode = mode;
        let costing = cost_at(mode_costing, mode)?;
        self.costing = Some(costing.clone());
        self.access_mode = costing.access_mode();

        let labels = &mut self.bdedgelabels;
        Self::initialize(
            &mut self.adjacencylist,
            |n| labels.reserve(n),
            self.max_reserved_labels_count,
            hooks.expansion_hints(),
            costing.unit_size(),
        )?;

        let time_infos = Self::set_time(locations, reader);

        if forward {
            self.set_origin_locations(reader, locations, &time_infos, &costing)?;
        } else {
            self.set_destination_locations(reader, locations, &time_infos, &costing)?;
        }
        let first_time = time_infos
            .first()
            .copied()
            .unwrap_or_else(TimeInfo::invalid);
        let route_type = if forward {
            ExpansionType::Forward
        } else {
            ExpansionType::Reverse
        };

        let mut cb_decision = ExpansionRecommendation::ContinueExpansion;
        while cb_decision != ExpansionRecommendation::StopExpansion {
            let predindex = self.adjacencylist.pop(&self.bdedgelabels);
            if predindex == K_INVALID_LABEL {
                break;
            }

            let pred = self.bdedgelabels[predindex as usize];
            self.edgestatus
                .update(pred.edgeid(), EdgeSet::Permanent, pred.path_id())
                .map_err(std_error)?;

            // the opposing edge of pred lives in the tile of pred's end node, which is
            // expanded next
            let pred_tile = if forward {
                None
            } else {
                let Some(t) = self.tiles.take(reader, pred.edgeid()) else {
                    continue;
                };
                Some(t)
            };
            let fetched = OnceCell::new();
            let mut opp_pred_tile = None;
            let mut opp_pred_edge = None;
            if let Some(t) = &pred_tile {
                let (id, opp_tile) = reader.get_opposing_edge_id_in(pred.edgeid(), t, &fetched);
                if id.is_valid()
                    && let Some(ot) = opp_tile
                {
                    opp_pred_edge = ot.directededge(id.id() as usize).ok();
                    opp_pred_tile = Some(ot);
                }
                if opp_pred_edge.is_none() {
                    if let Some(t) = pred_tile {
                        self.tiles.put(t);
                    }
                    continue;
                }
            }

            let previous = (pred.predecessor() != K_INVALID_LABEL)
                .then(|| self.bdedgelabels[pred.predecessor() as usize].base);
            cb_decision = hooks.should_expand(
                reader,
                &pred,
                previous.as_ref(),
                route_type,
                &mut self.expansion_callback,
            )?;
            if cb_decision != ExpansionRecommendation::PruneExpansion {
                self.expand_inner(
                    forward,
                    reader,
                    opp_pred_tile,
                    pred.endnode(),
                    &pred,
                    predindex,
                    opp_pred_edge,
                    false,
                    &first_time,
                    hooks,
                )?;
            }
            if let Some(t) = pred_tile {
                self.tiles.put(t);
            }

            if let Some(cb) = &self.expansion_callback {
                let prev_pred = previous.map_or(GraphId::INVALID, |p| p.edgeid());
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid: pred.edgeid(),
                        prev_edgeid: prev_pred,
                        algorithm: "dijkstras",
                        status: ExpansionEdgeStatus::Settled,
                        duration: pred.cost().secs,
                        distance: pred.path_distance(),
                        cost: pred.cost().cost,
                        expansion_type: if forward {
                            ProtoExpansionType::Forward
                        } else {
                            ProtoExpansionType::Reverse
                        },
                        flow_sources: K_NO_FLOW_MASK,
                        mode: TRAVEL_MODE_SENTINEL,
                        expansion_index: 0,
                    },
                );
            }
        }
        Ok(())
    }

    /// `ExpandInner<forward|reverse>`.
    #[allow(clippy::too_many_arguments)]
    fn expand_inner(
        &mut self,
        forward: bool,
        reader: &GraphReader,
        held: Option<&GraphTilePtr>,
        node: GraphId,
        pred: &BDEdgeLabel,
        pred_idx: u32,
        opp_pred_edge: Option<&DirectedEdge>,
        from_transition: bool,
        time_info: &TimeInfo,
        hooks: &mut dyn DijkstrasHooks,
    ) -> Result<()> {
        if let Some(tile) = held.filter(|t| t.id() == node.tile_base()) {
            return self.expand_in_tile(
                forward,
                reader,
                node,
                tile,
                pred,
                pred_idx,
                opp_pred_edge,
                from_transition,
                time_info,
                hooks,
            );
        }
        let Some(tile) = self.tiles.take(reader, node) else {
            return Ok(());
        };
        let r = self.expand_in_tile(
            forward,
            reader,
            node,
            &tile,
            pred,
            pred_idx,
            opp_pred_edge,
            from_transition,
            time_info,
            hooks,
        );
        self.tiles.put(tile);
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_in_tile(
        &mut self,
        forward: bool,
        reader: &GraphReader,
        node: GraphId,
        tile: &GraphTilePtr,
        pred: &BDEdgeLabel,
        pred_idx: u32,
        opp_pred_edge: Option<&DirectedEdge>,
        from_transition: bool,
        time_info: &TimeInfo,
        hooks: &mut dyn DijkstrasHooks,
    ) -> Result<()> {
        let nodeinfo = *tile.node(node.id() as usize).map_err(std_error)?;

        if !from_transition {
            let previous = (pred.predecessor() != K_INVALID_LABEL)
                .then(|| &self.bdedgelabels[pred.predecessor() as usize].base);
            hooks.expanding_node(&ExpandingNodeCtx {
                reader,
                tile,
                node: &nodeinfo,
                node_id: node,
                current: pred,
                previous,
                edgestatus: &self.edgestatus,
            });
        }

        let costing = self
            .costing
            .clone()
            .ok_or_else(|| std_exception("No costing"))?;
        if !costing.allowed_node(&nodeinfo) {
            return Ok(());
        }

        let tz = nodeinfo.timezone() as i32;
        let offset_time = if from_transition {
            *time_info
        } else if forward {
            time_info.forward(pred.cost().secs, tz, None)
        } else {
            time_info.reverse(pred.cost().secs, tz, None)
        };

        let limited: &dyn LimitedGraphReader = reader;
        let base_edge = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        self.edgestatus.get_ptr(base_edge, tile, pred.path_id());
        for i in 0..nodeinfo.edge_count() {
            let edgeid = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index() + i);
            let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;
            let es = self.edgestatus.get(edgeid, pred.path_id());
            if directededge.is_shortcut()
                || es.set() == EdgeSet::Permanent
                || !costing
                    .base()
                    .may_access(directededge, forward, self.access_mode)
            {
                continue;
            }

            // only the reverse search needs the opposing edge up front
            let mut oppedgeid = GraphId::INVALID;
            let fetched = OnceCell::new();
            let mut t2: Option<&GraphTilePtr> = None;
            let mut opp_edge: Option<&DirectedEdge> = None;
            if !forward {
                (oppedgeid, t2) = reader.get_opposing_edge_id_in(edgeid, tile, &fetched);
                let Some(t) = t2 else {
                    continue;
                };
                opp_edge = Some(t.directededge(oppedgeid.id() as usize).map_err(std_error)?);
            }

            let mut restriction_idx = K_INVALID_RESTRICTION;
            let mut destonly_restriction_mask = pred.destonly_access_restr_mask();
            let mut edge_destonly = false;
            let (current_time, tz_index) = if offset_time.valid {
                (offset_time.unix_time, nodeinfo.timezone())
            } else {
                (0, 0)
            };
            let allowed = if forward {
                costing.allowed(
                    directededge,
                    pred,
                    tile,
                    edgeid,
                    current_time,
                    tz_index,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    Some(&mut edge_destonly),
                )
            } else {
                costing.allowed_reverse(
                    directededge,
                    pred,
                    opp_edge.as_ref().unwrap_or(&directededge),
                    t2.unwrap_or(tile),
                    oppedgeid,
                    current_time,
                    tz_index,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    Some(&mut edge_destonly),
                )
            };
            if !allowed
                || costing.base().restricted(
                    directededge,
                    pred,
                    &self.bdedgelabels,
                    tile,
                    edgeid,
                    true,
                    None,
                    current_time,
                    tz_index,
                )
            {
                continue;
            }

            let mut flow_sources = 0u8;
            let (transition_cost, newcost) = if forward {
                let tc = costing.transition_cost(
                    directededge,
                    &nodeinfo,
                    pred,
                    tile,
                    limited,
                    edge_destonly,
                );
                let ec = costing.edge_cost_at(
                    directededge,
                    edgeid,
                    tile,
                    &offset_time,
                    &mut flow_sources,
                );
                (tc, *pred.cost() + ec + tc)
            } else {
                let (Some(opp_edge), Some(t2), Some(opp_pred_edge)) =
                    (opp_edge.as_ref(), t2.as_ref(), opp_pred_edge)
                else {
                    continue;
                };
                let tc = costing.transition_cost_reverse(
                    directededge.localedgeidx(),
                    &nodeinfo,
                    opp_edge,
                    opp_pred_edge,
                    pred,
                    t2,
                    limited,
                    pred.has_measured_speed(),
                    pred.internal_turn(),
                    edge_destonly,
                );
                let ec =
                    costing.edge_cost_at(opp_edge, oppedgeid, t2, &offset_time, &mut flow_sources);
                (tc, *pred.cost() + ec + tc)
            };
            let path_dist = pred.path_distance() + directededge.length();

            if es.set() == EdgeSet::Temporary {
                let idx = es.index();
                let lab = self.bdedgelabels[idx as usize];
                if newcost.cost < lab.cost().cost {
                    let newsortcost = lab.sortcost() - (lab.cost().cost - newcost.cost);
                    self.adjacencylist
                        .decrease(&self.bdedgelabels, idx, newsortcost);
                    self.bdedgelabels[idx as usize].update_with_distance(
                        pred_idx,
                        newcost,
                        newsortcost,
                        transition_cost,
                        path_dist,
                        restriction_idx,
                    );
                }
                continue;
            }

            let idx = self.bdedgelabels.len() as u32;
            self.edgestatus
                .set(edgeid, EdgeSet::Temporary, idx, tile, pred.path_id());
            let label = if forward {
                BDEdgeLabel::with_path_distance(
                    pred_idx,
                    edgeid,
                    oppedgeid,
                    directededge,
                    newcost,
                    self.mode,
                    transition_cost,
                    path_dist,
                    false,
                    pred.closure_pruning() || !costing.is_closed(directededge, tile),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    costing
                        .base()
                        .turn_type(pred.opp_local_idx(), &nodeinfo, directededge, None),
                    restriction_idx,
                    pred.path_id(),
                    edge_destonly,
                    directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                )
            } else {
                let (Some(opp_edge), Some(t2)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    continue;
                };
                BDEdgeLabel::with_path_distance(
                    pred_idx,
                    edgeid,
                    oppedgeid,
                    directededge,
                    newcost,
                    self.mode,
                    transition_cost,
                    path_dist,
                    false,
                    pred.closure_pruning() || !costing.is_closed(opp_edge, t2),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    costing.base().turn_type(
                        directededge.localedgeidx(),
                        &nodeinfo,
                        opp_edge,
                        opp_pred_edge,
                    ),
                    restriction_idx,
                    pred.path_id(),
                    edge_destonly,
                    opp_edge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                )
            };
            self.bdedgelabels.push(label);
            self.adjacencylist.add(&self.bdedgelabels, idx);
        }

        if !from_transition && nodeinfo.transition_count() > 0 {
            let transitions: Vec<_> = tile
                .node_transitions(&nodeinfo)
                .map_err(std_error)?
                .to_vec();
            for trans in transitions {
                self.expand_inner(
                    forward,
                    reader,
                    None,
                    trans.endnode(),
                    pred,
                    pred_idx,
                    opp_pred_edge,
                    true,
                    &offset_time,
                    hooks,
                )?;
            }
        }
        Ok(())
    }

    /// `SetOriginLocations`
    fn set_origin_locations(
        &mut self,
        reader: &GraphReader,
        locations: &[Location],
        time_infos: &[TimeInfo],
        costing: &CostPtr,
    ) -> Result<()> {
        if self.multipath && locations.len() > usize::from(K_MAX_MULTI_PATH_ID) {
            return Err(std_exception("Max number of locations exceeded"));
        }

        let mut loc_idx: u8 = u8::MAX;
        for location in locations {
            loc_idx = loc_idx.wrapping_add(1);
            let edges = correlated_edges(location);
            let has_other_edges = edges.iter().any(|e| !e.end_node);
            let time_info = time_infos[loc_idx as usize];

            for edge in edges {
                if has_other_edges && edge.end_node {
                    continue;
                }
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
                let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;

                let mut opp_tile = None;
                let opp_edge_id = reader.get_opposing_edge_id(edgeid, &mut opp_tile);
                if !opp_edge_id.is_valid() {
                    continue;
                }

                let mut flow_sources = 0u8;
                let mut cost = costing.partial_edge_cost_at(
                    directededge,
                    edgeid,
                    &tile,
                    &time_info,
                    &mut flow_sources,
                    edge.percent_along as f32,
                    1.0,
                );
                let path_dist = f64::from(directededge.length()) * (1.0 - edge.percent_along);
                cost.cost = (f64::from(cost.cost) + edge.distance) as f32;

                let idx = self.bdedgelabels.len() as u32;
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
                let path_id = if self.multipath { loc_idx } else { 0 };
                let mut label = BDEdgeLabel::with_path_distance(
                    K_INVALID_LABEL,
                    edgeid,
                    opp_edge_id,
                    directededge,
                    cost,
                    self.mode,
                    Cost::default(),
                    path_dist as u32,
                    false,
                    !costing.is_closed(directededge, &tile),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    InternalTurn::NoTurn,
                    K_INVALID_RESTRICTION,
                    path_id,
                    edge_destonly,
                    directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                );
                label.set_origin();
                self.bdedgelabels.push(label);
                self.adjacencylist.add(&self.bdedgelabels, idx);
                self.edgestatus
                    .set(edgeid, EdgeSet::Temporary, idx, &tile, path_id);
            }
        }
        Ok(())
    }

    /// `SetDestinationLocations`
    fn set_destination_locations(
        &mut self,
        reader: &GraphReader,
        locations: &[Location],
        time_infos: &[TimeInfo],
        costing: &CostPtr,
    ) -> Result<()> {
        if self.multipath && locations.len() > usize::from(K_MAX_MULTI_PATH_ID) {
            return Err(std_exception("Max number of locations exceeded"));
        }

        let mut loc_idx: u8 = u8::MAX;
        for location in locations {
            loc_idx = loc_idx.wrapping_add(1);
            let time_info = time_infos[loc_idx as usize];
            let edges = correlated_edges(location);
            let has_other_edges = edges.iter().any(|e| !e.begin_node);

            for edge in edges {
                if has_other_edges && edge.begin_node {
                    continue;
                }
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
                let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;

                let mut opp_tile = Some(tile.clone());
                let (opp_edge_id, opp_dir_edge) =
                    reader.get_opposing_edge_with(edgeid, &mut opp_tile);
                let (Some(opp_dir_edge), Some(opp_tile)) = (opp_dir_edge, opp_tile) else {
                    continue;
                };

                let mut flow_sources = 0u8;
                let mut cost = costing.partial_edge_cost_at(
                    directededge,
                    edgeid,
                    &tile,
                    &time_info,
                    &mut flow_sources,
                    0.0,
                    edge.percent_along as f32,
                );
                let path_dist = f64::from(directededge.length()) * edge.percent_along;
                cost.cost = (f64::from(cost.cost) + edge.distance) as f32;

                let idx = self.bdedgelabels.len() as u32;
                // int restriction_idx = -1
                let restriction_idx = u8::MAX;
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
                let path_id = if self.multipath { loc_idx } else { 0 };
                let label = BDEdgeLabel::with_path_distance(
                    K_INVALID_LABEL,
                    opp_edge_id,
                    edgeid,
                    &opp_dir_edge,
                    cost,
                    self.mode,
                    Cost::default(),
                    path_dist as u32,
                    false,
                    !costing.is_closed(directededge, &tile),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    InternalTurn::NoTurn,
                    restriction_idx,
                    path_id,
                    edge_destonly,
                    directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                );
                self.bdedgelabels.push(label);
                self.adjacencylist.add(&self.bdedgelabels, idx);
                self.edgestatus
                    .set(opp_edge_id, EdgeSet::Temporary, idx, &opp_tile, path_id);
            }
        }
        Ok(())
    }

    /// `ComputeMultiModal`: forward expansion over walking and transit.
    pub fn compute_multimodal(
        &mut self,
        origin_locations: &mut [Location],
        reader: &GraphReader,
        mode_costing: &mut ModeCosting,
        mode: TravelMode,
        options: &Options,
        hooks: &mut dyn DijkstrasHooks,
    ) -> Result<()> {
        if origin_locations
            .first()
            .is_none_or(|l| l.date_time.is_empty())
        {
            tracing::error!("No date time set on the origin location");
            return Ok(());
        }

        cost_mut(mode_costing, TravelMode::Pedestrian)?.set_allow_transit_connections(true);
        let pc = cost_at(mode_costing, TravelMode::Pedestrian)?;

        self.mode = mode;

        self.max_transfer_distance = pc.get_max_transfer_distance_mm();
        self.max_walking_dist = options
            .costings
            .get(&(proto::costing::Type::Pedestrian as i32))
            .map_or(0, |c| {
                sif::CostingExt::options(c).transit_start_end_max_distance()
            });

        let time_infos = Self::set_time(origin_locations, reader);

        let unit_size = cost_at(mode_costing, self.mode)?.unit_size();
        let labels = &mut self.mmedgelabels;
        Self::initialize(
            &mut self.mmadjacencylist,
            |n| labels.reserve(n),
            self.max_reserved_labels_count,
            hooks.expansion_hints(),
            unit_size,
        )?;
        self.set_origin_locations_multimodal(reader, origin_locations, &pc)?;

        self.date_set = false;
        self.date_before_tile = false;
        self.origin_date_time = origin_locations[0].date_time.clone();

        self.operators.clear();
        self.processed_tiles.clear();

        let first_time = time_infos
            .first()
            .copied()
            .unwrap_or_else(TimeInfo::invalid);
        let mut cb_decision = ExpansionRecommendation::ContinueExpansion;
        while cb_decision != ExpansionRecommendation::StopExpansion {
            let predindex = self.mmadjacencylist.pop(&self.mmedgelabels);
            if predindex == K_INVALID_LABEL {
                break;
            }

            let pred = self.mmedgelabels[predindex as usize];
            self.edgestatus
                .update(pred.edgeid(), EdgeSet::Permanent, pred.path_id())
                .map_err(std_error)?;

            let previous = (pred.predecessor() != K_INVALID_LABEL)
                .then(|| self.mmedgelabels[pred.predecessor() as usize].base);
            cb_decision = hooks.should_expand(
                reader,
                &pred,
                previous.as_ref(),
                ExpansionType::Multimodal,
                &mut self.expansion_callback,
            )?;
            if cb_decision != ExpansionRecommendation::PruneExpansion {
                if let Some(cb) = &self.expansion_callback {
                    let pred_edge = previous.map_or(GraphId::INVALID, |p| p.edgeid());
                    emit(
                        cb,
                        reader,
                        &ExpansionEvent {
                            edgeid: pred.edgeid(),
                            prev_edgeid: pred_edge,
                            algorithm: "multimodal",
                            status: ExpansionEdgeStatus::Reached,
                            duration: pred.cost().secs,
                            distance: pred.path_distance(),
                            cost: pred.cost().cost,
                            expansion_type: ProtoExpansionType::Forward,
                            flow_sources: K_NO_FLOW_MASK,
                            mode: TRAVEL_MODE_SENTINEL,
                            expansion_index: 0,
                        },
                    );
                }
                self.expand_forward_multimodal(
                    reader,
                    pred.endnode(),
                    &pred,
                    predindex,
                    false,
                    mode_costing,
                    &first_time,
                    hooks,
                )?;
            }
        }
        Ok(())
    }

    /// `ExpandForwardMultiModal`
    #[allow(clippy::too_many_arguments)]
    fn expand_forward_multimodal(
        &mut self,
        reader: &GraphReader,
        node: GraphId,
        pred: &MMEdgeLabel,
        pred_idx: u32,
        from_transition: bool,
        mode_costing: &mut ModeCosting,
        time_info: &TimeInfo,
        hooks: &mut dyn DijkstrasHooks,
    ) -> Result<()> {
        let Some(tile) = reader.get_graph_tile(node) else {
            return Ok(());
        };
        let nodeinfo = *tile.node(node.id() as usize).map_err(std_error)?;

        if !from_transition {
            let previous = (pred.predecessor() != K_INVALID_LABEL)
                .then(|| &self.mmedgelabels[pred.predecessor() as usize].base);
            hooks.expanding_node(&ExpandingNodeCtx {
                reader,
                tile: &tile,
                node: &nodeinfo,
                node_id: node,
                current: pred,
                previous,
                edgestatus: &self.edgestatus,
            });
        }

        if nodeinfo.node_type() == NodeType::MultiUseTransitPlatform
            || nodeinfo.node_type() == NodeType::TransitStation
        {
            if !self.processed_tiles.contains(&tile.id().tileid()) {
                cost_mut(mode_costing, TravelMode::PublicTransit)?.add_to_exclude_list(&tile);
                self.processed_tiles.insert(tile.id().tileid());
            }
            if cost_at(mode_costing, TravelMode::PublicTransit)?.is_excluded_node(&tile, &nodeinfo)
            {
                return Ok(());
            }
        }

        if !cost_at(mode_costing, self.mode)?.allowed_node(&nodeinfo) {
            return Ok(());
        }

        let pc = cost_at(mode_costing, TravelMode::Pedestrian)?;
        let tc = cost_at(mode_costing, TravelMode::PublicTransit)?;
        let limited: &dyn LimitedGraphReader = reader;

        let tz = nodeinfo.timezone() as i32;
        let offset_time = if from_transition {
            *time_info
        } else {
            time_info.forward(pred.cost().secs, tz, None)
        };

        let mut transfer_cost = tc.default_transfer_cost();

        self.mode = pred.mode();
        let mut has_transit = pred.has_transit();
        let mut prior_stop = pred.prior_stopid();
        let mut operator_id = pred.transit_operator();
        if nodeinfo.node_type() == NodeType::MultiUseTransitPlatform {
            if self.mode == TravelMode::Pedestrian && prior_stop.is_valid() && has_transit {
                transfer_cost = tc.transfer_cost();
            }

            // the C++ discards the result of this forward() (a no-op)
            if self.mode == TravelMode::Pedestrian && !from_transition {
                let _ = offset_time.forward(transfer_cost.secs, tz, None);
            }

            prior_stop = node;

            if !self.date_set {
                self.date =
                    dt::days_from_pivot_date(dt::get_formatted_date(&self.origin_date_time));
                self.dow = dt::day_of_week_mask(&self.origin_date_time);
                let date_created = tile.header().date_created();
                if self.date < date_created {
                    self.date_before_tile = true;
                } else {
                    self.day = self.date - date_created;
                }
                self.date_set = true;
            }
        }

        let mut mode_change = false;

        let base_edge = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        self.edgestatus.get_ptr(base_edge, &tile, pred.path_id());
        for i in 0..nodeinfo.edge_count() {
            let edgeid = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index() + i);
            let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;
            let es = self.edgestatus.get(edgeid, pred.path_id());
            if directededge.is_shortcut() || es.set() == EdgeSet::Permanent {
                continue;
            }

            let mut newcost = *pred.cost();
            let mut walking_distance = pred.walking_distance();
            let path_distance = pred.path_distance();

            let mut tripid = 0u32;
            let mut blockid = 0u32;
            let mut restriction_idx = K_INVALID_RESTRICTION;
            let mut destonly_restriction_mask = 0u8;
            if directededge.is_transit_line() {
                if !tc.allowed(
                    directededge,
                    pred,
                    &tile,
                    edgeid,
                    0,
                    0,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    None,
                ) {
                    continue;
                }
                if tc.is_excluded_edge(&tile, directededge) {
                    continue;
                }

                let mut departure = tile
                    .get_next_departure(
                        directededge.lineid(),
                        offset_time.day_seconds(),
                        self.day,
                        self.dow,
                        self.date_before_tile,
                        tc.wheelchair(),
                        tc.bicycle(),
                    )
                    .map_err(std_error)?;
                let Some(dep) = departure else {
                    continue;
                };
                mode_change = self.mode == TravelMode::Pedestrian;
                tripid = dep.tripid();
                blockid = dep.blockid();
                has_transit = true;

                if tripid == pred.tripid() || (blockid != 0 && blockid == pred.blockid()) {
                    operator_id = pred.transit_operator();
                } else {
                    if pred.tripid() > 0 && offset_time.day_seconds() + 30 > dep.departure_time() {
                        departure = tile
                            .get_next_departure(
                                directededge.lineid(),
                                offset_time.day_seconds() + 30,
                                self.day,
                                self.dow,
                                self.date_before_tile,
                                tc.wheelchair(),
                                tc.bicycle(),
                            )
                            .map_err(std_error)?;
                        if departure.is_none() {
                            continue;
                        }
                    }
                    let routeindex = departure.map_or(0, |d| d.routeindex());
                    operator_id = tile
                        .get_transit_operator_id(routeindex, &mut self.operators)
                        .map_err(std_error)?;

                    if pred.transit_operator() > 0 && pred.transit_operator() != operator_id {
                        newcost.cost += 300.0;
                    } else {
                        newcost.cost += transfer_cost.cost;
                    }
                }

                self.mode = TravelMode::PublicTransit;
                newcost += tc.edge_cost_transit(
                    directededge,
                    departure.as_ref(),
                    offset_time.day_seconds(),
                )?;
            } else {
                if self.mode == TravelMode::PublicTransit {
                    self.mode = TravelMode::Pedestrian;
                    walking_distance = 0;
                    mode_change = true;
                } else {
                    walking_distance += directededge.length();
                    if nodeinfo.node_type() == NodeType::TransitEgress
                        && pred.use_type() == Use::TransitConnection
                        && directededge.use_type() == Use::TransitConnection
                    {
                        continue;
                    }
                }

                if !pc.allowed(
                    directededge,
                    pred,
                    &tile,
                    edgeid,
                    0,
                    0,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    None,
                ) || walking_distance > self.max_walking_dist
                {
                    continue;
                }

                let mut c = pc.edge_cost(directededge, edgeid, &tile);
                c.cost *= pc.get_mode_factor();
                newcost += c;
            }

            let mut transition_cost = Cost::default();
            if !mode_change {
                transition_cost = cost_at(mode_costing, self.mode)?.transition_cost(
                    directededge,
                    &nodeinfo,
                    pred,
                    &tile,
                    limited,
                    false,
                );
            }
            newcost += transition_cost;

            if directededge.use_type() == Use::PlatformConnection
                && directededge.endnode() == pred.prior_stopid()
            {
                continue;
            }
            if directededge.use_type() == Use::PlatformConnection
                && pred.prior_stopid().is_valid()
                && walking_distance > self.max_transfer_distance
            {
                continue;
            }

            if es.set() == EdgeSet::Temporary {
                let idx = es.index();
                let lab = self.mmedgelabels[idx as usize];
                if newcost.cost < lab.cost().cost {
                    let newsortcost = lab.sortcost() - (lab.cost().cost - newcost.cost);
                    self.mmadjacencylist
                        .decrease(&self.mmedgelabels, idx, newsortcost);
                    self.mmedgelabels[idx as usize].update(
                        pred_idx,
                        newcost,
                        newsortcost,
                        path_distance,
                        walking_distance,
                        tripid,
                        blockid,
                        transition_cost,
                        restriction_idx,
                    );
                }
                continue;
            }

            let idx = self.mmedgelabels.len() as u32;
            self.edgestatus
                .set(edgeid, EdgeSet::Temporary, idx, &tile, pred.path_id());
            self.mmedgelabels.push(MMEdgeLabel::new(
                pred_idx,
                edgeid,
                directededge,
                newcost,
                newcost.cost,
                0.0,
                self.mode,
                path_distance,
                walking_distance,
                tripid,
                prior_stop,
                blockid,
                operator_id,
                has_transit,
                transition_cost,
                restriction_idx,
                pred.path_id(),
                false,
            ));
            self.mmadjacencylist.add(&self.mmedgelabels, idx);
        }

        if !from_transition && nodeinfo.transition_count() > 0 {
            let transitions: Vec<_> = tile
                .node_transitions(&nodeinfo)
                .map_err(std_error)?
                .to_vec();
            for trans in transitions {
                self.expand_forward_multimodal(
                    reader,
                    trans.endnode(),
                    pred,
                    pred_idx,
                    true,
                    mode_costing,
                    &offset_time,
                    hooks,
                )?;
            }
        }
        Ok(())
    }

    /// `SetOriginLocationsMultiModal`
    fn set_origin_locations_multimodal(
        &mut self,
        reader: &GraphReader,
        origin_locations: &mut [Location],
        costing: &CostPtr,
    ) -> Result<()> {
        for origin in origin_locations.iter_mut() {
            let edges = correlated_edges(origin).to_vec();
            let has_other_edges = edges.iter().any(|e| !e.end_node);

            let mut closest_ni: Option<NodeInfo> = None;
            for edge in &edges {
                if has_other_edges && edge.end_node {
                    continue;
                }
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
                let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;

                let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
                    continue;
                };
                if closest_ni.is_none() {
                    closest_ni = Some(
                        *endtile
                            .node(directededge.endnode().id() as usize)
                            .map_err(std_error)?,
                    );
                }

                let mut cost = costing.partial_edge_cost(
                    directededge,
                    edgeid,
                    &tile,
                    edge.percent_along as f32,
                    1.0,
                );
                cost.cost = (f64::from(cost.cost) + edge.distance) as f32;

                let d = (f64::from(directededge.length()) * (1.0 - edge.percent_along)) as u32;
                let mut edge_label = MMEdgeLabel::new(
                    K_INVALID_LABEL,
                    edgeid,
                    directededge,
                    cost,
                    cost.cost,
                    0.0,
                    self.mode,
                    d,
                    d,
                    0,
                    GraphId::INVALID,
                    0,
                    0,
                    false,
                    Cost::default(),
                    K_INVALID_RESTRICTION,
                    0,
                    false,
                );
                edge_label.set_origin();

                let idx = self.mmedgelabels.len() as u32;
                self.mmedgelabels.push(edge_label);
                self.mmadjacencylist.add(&self.mmedgelabels, idx);
                self.edgestatus
                    .set(edgeid, EdgeSet::Temporary, idx, &tile, 0);
            }

            if let Some(ni) = closest_ni
                && !origin.date_time.is_empty()
                && origin.date_time == "current"
            {
                origin.date_time =
                    dt::iso_date_time(dt::get_tz_db().from_index(ni.timezone() as usize));
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// loki::Reach's exact expansion
// ---------------------------------------------------------------------------------------------

/// `loki::Reach : thor::Dijkstras`: drives [`Dijkstras`] for [`loki::reach::Reach`]'s exact
/// reach check.
#[derive(Debug, Default)]
pub struct DijkstrasReach {
    pub dijkstras: Dijkstras,
}

impl DijkstrasReach {
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            dijkstras: Dijkstras::new(config),
        }
    }
}

struct ReachHooks<'a> {
    visitor: &'a mut dyn ReachVisitor,
}

impl DijkstrasHooks for ReachHooks<'_> {
    fn expanding_node(&mut self, ctx: &ExpandingNodeCtx<'_>) {
        self.visitor.expanding_node(ctx.tile, ctx.node_id.id());
    }

    fn should_expand(
        &mut self,
        _reader: &GraphReader,
        _pred: &EdgeLabel,
        _previous: Option<&EdgeLabel>,
        _route_type: ExpansionType,
        _expansion_callback: &mut Option<ExpansionCallback>,
    ) -> Result<ExpansionRecommendation> {
        Ok(if self.visitor.should_expand() {
            ExpansionRecommendation::ContinueExpansion
        } else {
            ExpansionRecommendation::StopExpansion
        })
    }

    fn expansion_hints(&self) -> (u32, u32) {
        self.visitor.expansion_hints()
    }
}

impl ReachExpansion for DijkstrasReach {
    fn compute(
        &mut self,
        locations: &[Location],
        reader: &GraphReader,
        costing: &CostPtr,
        forward: bool,
        visitor: &mut dyn ReachVisitor,
    ) {
        self.dijkstras.clear();
        let mut costings: ModeCosting = Default::default();
        let mode = costing.travel_mode();
        costings[mode.0 as usize] = Some(costing.clone());
        let mut locations = locations.to_vec();
        let mut hooks = ReachHooks { visitor };
        if let Err(e) =
            self.dijkstras
                .compute(forward, &mut locations, reader, &costings, mode, &mut hooks)
        {
            tracing::error!("{}", e);
        }
        // do not keep the costing alive past the request
        self.dijkstras.costing = None;
    }
}
