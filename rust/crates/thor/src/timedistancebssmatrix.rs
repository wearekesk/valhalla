//! Port of `src/thor/timedistancebssmatrix.cc` / `valhalla/thor/timedistancebssmatrix.h`:
//! the one-to-many matrix for bike share, switching between walking and cycling at bike share
//! stations.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use baldr::{
    DirectedEdge, DoubleBucketQueue, GraphId, GraphTile, K_INVALID_LABEL, K_INVALID_RESTRICTION,
    LimitedGraphReader, NodeType, TimeInfo,
};
use config::Config;
use graph_reader::{GraphReader, GraphTilePtr, TileCursor};
use midgard::constants::K_MPH_TO_METERS_PER_SEC;
use proto::matrix::Algorithm;
use proto::{Api, Location, Options, ShapeFormat};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS;
use sif::{Cost, CostPtr, EdgeLabel, InternalTurn, ModeCosting, TravelMode};

use crate::edgestatus::{EdgeSet, EdgeStatus, EdgeStatusInfo};
use crate::matrixalgorithm::{
    Destination, K_MAX_COST, MatrixBase, add_warning, reserve_pbf_arrays,
};
use crate::pathalgorithm::{
    K_INTERRUPT_ITERATIONS_INTERVAL, Result, correlated_edges, is_trivial, std_error, std_exception,
};
use loki::pbf::OptionsExt;

/// `get_other_travel_mode`
fn get_other_travel_mode(current_mode: TravelMode) -> TravelMode {
    if current_mode == TravelMode::Pedestrian {
        TravelMode::Bicycle
    } else {
        TravelMode::Pedestrian
    }
}

/// `thor::TimeDistanceBSSMatrix`
pub struct TimeDistanceBSSMatrix {
    pub base: MatrixBase,
    settled_count: u32,
    current_cost_threshold: f32,
    max_reserved_labels_count: u32,
    pedestrian_costing: Option<CostPtr>,
    bicycle_costing: Option<CostPtr>,
    edgelabels: Vec<EdgeLabel>,
    adjacencylist: DoubleBucketQueue,
    pedestrian_edgestatus: EdgeStatus,
    bicycle_edgestatus: EdgeStatus,
    destinations: Vec<Destination>,
    dest_edges: HashMap<u64, Vec<u32>>,
    tiles: TileCursor,
}

impl std::fmt::Debug for TimeDistanceBSSMatrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimeDistanceBSSMatrix")
            .field("base", &self.base)
            .field("destinations", &self.destinations.len())
            .finish_non_exhaustive()
    }
}

impl Default for TimeDistanceBSSMatrix {
    fn default() -> Self {
        Self::new(&Config::default())
    }
}

impl TimeDistanceBSSMatrix {
    /// `TimeDistanceBSSMatrix(config)`: `config` is the `thor` section.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        Self {
            base: MatrixBase::new(config),
            settled_count: 0,
            current_cost_threshold: 0.0,
            max_reserved_labels_count: config.get_or(
                "max_reserved_labels_count_dijkstras",
                K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS,
            ),
            pedestrian_costing: None,
            bicycle_costing: None,
            edgelabels: Vec::new(),
            adjacencylist: DoubleBucketQueue::default(),
            pedestrian_edgestatus: EdgeStatus::new(),
            bicycle_edgestatus: EdgeStatus::new(),
            destinations: Vec::new(),
            dest_edges: HashMap::new(),
            tiles: TileCursor::default(),
        }
    }

    /// `name()`
    #[must_use]
    pub fn name(&self) -> &'static str {
        "timedistancebssmatrix"
    }

    /// `SourceToTarget` (the travel mode is ignored: pedestrian and bicycle are both used).
    pub fn source_to_target(
        &mut self,
        request: &mut Api,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        _mode: TravelMode,
        max_matrix_distance: f32,
    ) -> Result<bool> {
        request
            .matrix
            .get_or_insert_with(Default::default)
            .algorithm = Algorithm::TimeDistanceMatrix as i32;
        let options = request.options.get_or_insert_with(Options::default);
        if options.shape_format() != ShapeFormat::NoShape as i32 {
            add_warning(request, 207, "");
        }

        let get = |m: TravelMode| {
            mode_costing
                .get(m.0 as usize)
                .and_then(Clone::clone)
                .ok_or_else(|| std_exception("No costing for travel mode"))
        };
        self.pedestrian_costing = Some(get(TravelMode::Pedestrian)?);
        self.bicycle_costing = Some(get(TravelMode::Bicycle)?);

        let options = request.options.get_or_insert_with(Options::default);
        let forward_search = options.sources.len() <= options.targets.len();
        self.compute_matrix(forward_search, request, reader, max_matrix_distance)
    }

    /// `Clear`
    pub fn clear(&mut self) {
        let reservation = if self.base.clear_reserved_memory {
            0
        } else {
            self.max_reserved_labels_count as usize
        };
        if self.edgelabels.len() > reservation {
            // the C++ resizes to max_reserved_labels_count_ either way
            self.edgelabels
                .truncate(self.max_reserved_labels_count as usize);
            self.edgelabels.shrink_to_fit();
        }
        self.reset();
        self.destinations.clear();
        self.dest_edges.clear();
        self.pedestrian_costing = None;
        self.bicycle_costing = None;
        self.tiles.clear();
    }

    fn reset(&mut self) {
        let reservation = if self.base.clear_reserved_memory {
            0
        } else {
            self.max_reserved_labels_count as usize
        };
        if self.edgelabels.len() > reservation {
            self.edgelabels
                .truncate(self.max_reserved_labels_count as usize);
            self.edgelabels.shrink_to_fit();
        }
        self.edgelabels.clear();
        for dest in &mut self.destinations {
            dest.reset();
        }
        self.adjacencylist.clear();
        self.pedestrian_edgestatus.clear();
        self.bicycle_edgestatus.clear();
    }

    fn costings(&self) -> Result<(CostPtr, CostPtr)> {
        match (&self.pedestrian_costing, &self.bicycle_costing) {
            (Some(p), Some(b)) => Ok((p.clone(), b.clone())),
            _ => Err(std_exception("No costing")),
        }
    }

    /// `GetCostThreshold`
    fn get_cost_threshold(max_matrix_distance: f32) -> f32 {
        max_matrix_distance / (2.0 * K_MPH_TO_METERS_PER_SEC)
    }

    /// `Expand<expansion_direction>`
    #[allow(clippy::too_many_arguments)]
    fn expand(
        &mut self,
        forward: bool,
        reader: &GraphReader,
        node: GraphId,
        pred: &EdgeLabel,
        pred_idx: u32,
        from_transition: bool,
        from_bss: bool,
        mode: TravelMode,
    ) -> Result<()> {
        let costings = self.costings()?;
        let Some(tile) = self.tiles.take(reader, node) else {
            return Ok(());
        };
        let r = self.expand_in_tile(
            forward,
            reader,
            node,
            &tile,
            costings,
            pred,
            pred_idx,
            from_transition,
            from_bss,
            mode,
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
        (pedestrian, bicycle): (CostPtr, CostPtr),
        pred: &EdgeLabel,
        pred_idx: u32,
        from_transition: bool,
        from_bss: bool,
        mode: TravelMode,
    ) -> Result<()> {
        let current_costing = if mode == TravelMode::Pedestrian {
            pedestrian
        } else {
            bicycle
        };
        let limited: &dyn LimitedGraphReader = reader;

        let nodeinfo = *tile.node(node.id() as usize).map_err(std_error)?;
        if !current_costing.allowed_node(&nodeinfo) {
            return Ok(());
        }

        let mut opp_pred_edge: Option<&DirectedEdge> = None;
        if !forward {
            let mut idx = nodeinfo.edge_index();
            for _ in 0..nodeinfo.edge_count() {
                if tile
                    .directededge(idx as usize)
                    .map_err(std_error)?
                    .localedgeidx()
                    == pred.opp_local_idx()
                {
                    break;
                }
                idx += 1;
            }
            opp_pred_edge = tile.directededge(idx as usize).ok();
        }

        let base_edge = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        if mode == TravelMode::Pedestrian {
            self.pedestrian_edgestatus.get_ptr(base_edge, tile, 0);
        } else {
            self.bicycle_edgestatus.get_ptr(base_edge, tile, 0);
        }
        for i in 0..nodeinfo.edge_count() {
            let edgeid = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index() + i);
            let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;
            let es = if mode == TravelMode::Pedestrian {
                self.pedestrian_edgestatus.get(edgeid, 0)
            } else {
                self.bicycle_edgestatus.get(edgeid, 0)
            };
            if directededge.is_shortcut() || es.set() == EdgeSet::Permanent {
                continue;
            }

            // the C++ shadows opp_edge_id inside the reverse block, so the id used below stays
            // invalid
            let opp_edge_id = GraphId::INVALID;
            let fetched = OnceCell::new();
            let mut t2: Option<&GraphTilePtr> = None;
            let mut opp_edge: Option<&DirectedEdge> = None;
            if !forward {
                t2 = reader.end_node_tile(directededge, tile, &fetched);
                let Some(t) = t2 else {
                    continue;
                };
                let shadowed_opp_edge_id = t.opposing_edge_id(directededge).map_err(std_error)?;
                opp_edge = Some(
                    t.directededge(shadowed_opp_edge_id.id() as usize)
                        .map_err(std_error)?,
                );
            }

            let mut restriction_idx = K_INVALID_RESTRICTION;
            let mut destonly_restriction_mask = 0u8;
            if forward {
                if !current_costing.allowed(
                    directededge,
                    pred,
                    tile,
                    edgeid,
                    0,
                    0,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    None,
                ) || current_costing.base().restricted(
                    directededge,
                    pred,
                    &self.edgelabels,
                    tile,
                    edgeid,
                    true,
                    None,
                    0,
                    0,
                ) {
                    continue;
                }
            } else {
                let (Some(oe), Some(t)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    continue;
                };
                if !current_costing.allowed_reverse(
                    directededge,
                    pred,
                    oe,
                    t,
                    opp_edge_id,
                    0,
                    0,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    None,
                ) || current_costing.base().restricted(
                    directededge,
                    pred,
                    &self.edgelabels,
                    tile,
                    edgeid,
                    false,
                    None,
                    0,
                    0,
                ) {
                    continue;
                }
            }

            let (edge_cost, transition_cost) = if forward {
                (
                    current_costing.edge_cost(directededge, edgeid, tile),
                    current_costing.transition_cost(
                        directededge,
                        &nodeinfo,
                        pred,
                        tile,
                        limited,
                        false,
                    ),
                )
            } else {
                let (Some(oe), Some(t)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    continue;
                };
                let ope = opp_pred_edge.unwrap_or(directededge);
                (
                    current_costing.edge_cost(oe, opp_edge_id, t),
                    current_costing.transition_cost_reverse(
                        directededge.localedgeidx(),
                        &nodeinfo,
                        oe,
                        ope,
                        pred,
                        t,
                        limited,
                        false,
                        InternalTurn::NoTurn,
                        false,
                    ),
                )
            };

            let normalized_edge_cost = Cost::new(
                edge_cost.cost * current_costing.get_mode_factor(),
                edge_cost.secs,
            );
            let newcost = *pred.cost() + normalized_edge_cost + transition_cost;

            let path_distance = pred.path_distance() + directededge.length();

            if es.set() == EdgeSet::Temporary {
                let li = es.index();
                let lab = self.edgelabels[li as usize];
                if newcost.cost < lab.cost().cost {
                    self.adjacencylist
                        .decrease(&self.edgelabels, li, newcost.cost);
                    self.edgelabels[li as usize].update(
                        pred_idx,
                        newcost,
                        newcost.cost,
                        path_distance,
                        restriction_idx,
                    );
                }
                continue;
            }

            let idx = self.edgelabels.len() as u32;
            self.edgelabels.push(EdgeLabel::new(
                pred_idx,
                edgeid,
                directededge,
                newcost,
                newcost.cost,
                mode,
                path_distance,
                restriction_idx,
                false,
                false,
                InternalTurn::NoTurn,
                0,
                false,
                false,
                0,
            ));
            let info = EdgeStatusInfo::new(EdgeSet::Temporary, idx);
            if mode == TravelMode::Pedestrian {
                self.pedestrian_edgestatus
                    .set(edgeid, info.set(), info.index(), tile, 0);
            } else {
                self.bicycle_edgestatus
                    .set(edgeid, info.set(), info.index(), tile, 0);
            }
            self.adjacencylist.add(&self.edgelabels, idx);
        }

        if !from_bss && nodeinfo.node_type() == NodeType::BikeShare {
            let other_mode = get_other_travel_mode(pred.mode());
            self.expand(
                forward,
                reader,
                node,
                pred,
                pred_idx,
                from_transition,
                true,
                other_mode,
            )?;
        }
        if !from_transition && nodeinfo.transition_count() > 0 {
            let transitions: Vec<_> = tile
                .node_transitions(&nodeinfo)
                .map_err(std_error)?
                .to_vec();
            for trans in transitions {
                self.expand(
                    forward,
                    reader,
                    trans.endnode(),
                    pred,
                    pred_idx,
                    true,
                    from_bss,
                    mode,
                )?;
            }
        }
        Ok(())
    }

    /// `ComputeMatrix<expansion_direction>`
    fn compute_matrix(
        &mut self,
        forward: bool,
        request: &mut Api,
        reader: &GraphReader,
        max_matrix_distance: f32,
    ) -> Result<bool> {
        let (pedestrian, bicycle) = self.costings()?;
        let options = request.options.clone().unwrap_or_default();
        let matrix_locations = options.matrix_locations();
        let target_count = options.targets.len();

        let (origins, destinations) = if forward {
            (&options.sources, &options.targets)
        } else {
            (&options.targets, &options.sources)
        };

        let bucketsize = pedestrian.unit_size().max(bicycle.unit_size());

        self.init_destinations(forward, reader, destinations)?;

        reserve_pbf_arrays(
            request.matrix.get_or_insert_with(Default::default),
            origins.len() * destinations.len(),
            options.verbose(),
            0,
        );

        for (origin_index, origin) in origins.iter().enumerate() {
            let labels_len = self.edgelabels.len();
            self.edgelabels
                .reserve((self.max_reserved_labels_count as usize).saturating_sub(labels_len));

            self.current_cost_threshold = Self::get_cost_threshold(max_matrix_distance);
            self.adjacencylist
                .reuse(0.0, self.current_cost_threshold, bucketsize)
                .map_err(|e| std_exception(e.to_string()))?;

            self.settled_count = 0;
            self.set_origin(forward, reader, origin)?;
            self.set_destination_edges();

            let mut n: usize = 0;
            loop {
                let predindex = self.adjacencylist.pop(&self.edgelabels);
                if predindex == K_INVALID_LABEL {
                    self.form_time_distance_matrix(
                        request,
                        forward,
                        origin_index as u32,
                        target_count,
                    );
                    break;
                }

                let pred = self.edgelabels[predindex as usize];

                if !pred.origin() && pred.mode() == TravelMode::Pedestrian {
                    self.pedestrian_edgestatus
                        .update(pred.edgeid(), EdgeSet::Permanent, 0)
                        .map_err(std_error)?;
                }
                if !pred.origin() && pred.mode() == TravelMode::Bicycle {
                    self.bicycle_edgestatus
                        .update(pred.edgeid(), EdgeSet::Permanent, 0)
                        .map_err(std_error)?;
                }

                if pred.mode() == TravelMode::Pedestrian
                    && let Some(dests) = self.dest_edges.get(&pred.edgeid().value).cloned()
                {
                    let tile = reader
                        .get_graph_tile(pred.edgeid())
                        .ok_or_else(|| std_exception("Destination edge tile not found"))?;
                    let edge = tile
                        .directededge(pred.edgeid().id() as usize)
                        .map_err(std_error)?;
                    if self.update_destinations(
                        forward,
                        origin,
                        destinations,
                        &dests,
                        edge,
                        &tile,
                        &pred,
                        matrix_locations,
                    )? {
                        self.form_time_distance_matrix(
                            request,
                            forward,
                            origin_index as u32,
                            target_count,
                        );
                        break;
                    }
                }

                if pred.cost().cost > self.current_cost_threshold {
                    self.form_time_distance_matrix(
                        request,
                        forward,
                        origin_index as u32,
                        target_count,
                    );
                    break;
                }

                self.expand(
                    forward,
                    reader,
                    pred.endnode(),
                    &pred,
                    predindex,
                    false,
                    false,
                    pred.mode(),
                )?;

                if self.base.interrupt.is_some() {
                    let check = n.is_multiple_of(K_INTERRUPT_ITERATIONS_INTERVAL);
                    n = n.wrapping_add(1);
                    if check {
                        self.base.check_interrupt()?;
                    }
                }
            }
            self.reset();
        }

        Ok(true)
    }

    /// `SetOrigin<expansion_direction>`
    fn set_origin(&mut self, forward: bool, reader: &GraphReader, origin: &Location) -> Result<()> {
        let (pedestrian, _) = self.costings()?;
        let edges = correlated_edges(origin);
        let has_other_edges = edges
            .iter()
            .any(|e| if forward { !e.end_node } else { !e.begin_node });

        for edge in edges {
            if (if forward {
                edge.end_node
            } else {
                edge.begin_node
            }) && has_other_edges
            {
                continue;
            }
            let edgeid = GraphId::from_value(edge.graph_id);
            let avoid = if forward {
                pedestrian
                    .base()
                    .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
            } else {
                pedestrian
                    .base()
                    .avoid_as_destination_edge(edgeid, edge.percent_along as f32)
            };
            if avoid {
                continue;
            }

            let tile = reader
                .get_graph_tile(edgeid)
                .ok_or_else(|| std_exception("Origin edge tile not found"))?;
            let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;

            let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
                continue;
            };

            let mut flow_sources = 0u8;
            let time_info = TimeInfo::invalid();
            let mut cost;
            let dist: f32;
            let label_id;
            let label_edge;
            if forward {
                let percent_along = 1.0 - edge.percent_along;
                cost = pedestrian.partial_edge_cost_at(
                    directededge,
                    edgeid,
                    &tile,
                    &time_info,
                    &mut flow_sources,
                    edge.percent_along as f32,
                    1.0,
                );
                dist = (f64::from(directededge.length()) * percent_along) as u32 as f32;
                label_id = edgeid;
                label_edge = *directededge;
            } else {
                let mut t = Some(endtile.clone());
                let opp_edge_id = reader.get_opposing_edge_id(edgeid, &mut t);
                if !opp_edge_id.is_valid() {
                    continue;
                }
                let mut t = Some(endtile.clone());
                let Some(opp_dir_edge) = reader.get_opposing_edge(edgeid, &mut t) else {
                    continue;
                };
                cost = pedestrian.partial_edge_cost_at(
                    &opp_dir_edge,
                    opp_edge_id,
                    &endtile,
                    &time_info,
                    &mut flow_sources,
                    0.0,
                    edge.percent_along as f32,
                );
                dist = (f64::from(directededge.length()) * edge.percent_along) as u32 as f32;
                label_id = opp_edge_id;
                label_edge = *opp_dir_edge;
            }

            cost.cost = (f64::from(cost.cost) + edge.distance) as f32;

            let mut label = EdgeLabel::new(
                K_INVALID_LABEL,
                label_id,
                &label_edge,
                cost,
                cost.cost,
                TravelMode::Pedestrian,
                dist as u32,
                K_INVALID_RESTRICTION,
                false,
                false,
                InternalTurn::NoTurn,
                0,
                false,
                false,
                0,
            );
            label.set_origin();
            self.edgelabels.push(label);
            self.adjacencylist
                .add(&self.edgelabels, (self.edgelabels.len() - 1) as u32);
        }
        Ok(())
    }

    /// `InitDestinations<expansion_direction>`
    fn init_destinations(
        &mut self,
        forward: bool,
        reader: &GraphReader,
        locations: &[Location],
    ) -> Result<()> {
        let (pedestrian, _) = self.costings()?;
        for (idx, loc) in locations.iter().enumerate() {
            let mut first_edge = true;
            let edges = correlated_edges(loc);
            let has_other_edges = edges
                .iter()
                .any(|e| if forward { !e.begin_node } else { !e.end_node });
            for edge in edges {
                if has_other_edges
                    && (if forward {
                        edge.begin_node
                    } else {
                        edge.end_node
                    })
                {
                    continue;
                }
                let mut edgeid = GraphId::from_value(edge.graph_id);
                let avoid = if forward {
                    pedestrian
                        .base()
                        .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
                } else {
                    pedestrian
                        .base()
                        .avoid_as_destination_edge(edgeid, edge.percent_along as f32)
                };
                if avoid {
                    continue;
                }

                if first_edge {
                    self.destinations.push(Destination::default());
                    first_edge = false;
                }

                let tile = reader
                    .get_graph_tile(edgeid)
                    .ok_or_else(|| std_exception("Destination edge tile not found"))?;
                let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;
                let mut c = pedestrian.edge_cost(directededge, edgeid, &tile).cost;

                if !forward {
                    let mut t = None;
                    edgeid = reader.get_opposing_edge_id(edgeid, &mut t);
                }
                let percent_along = if forward {
                    (1.0 - edge.percent_along) as f32
                } else {
                    edge.percent_along as f32
                };

                c = (f64::from(c) + edge.distance) as f32;
                let d = self.destinations.last_mut().expect("pushed above");
                if c > d.threshold {
                    d.threshold = c;
                }
                d.dest_edges_percent_along
                    .insert(edgeid.value, percent_along);
                self.dest_edges
                    .entry(edgeid.value)
                    .or_default()
                    .push(idx as u32);
            }
        }
        Ok(())
    }

    /// `SetDestinationEdges`
    fn set_destination_edges(&mut self) {
        for dest in &mut self.destinations {
            let ids: Vec<u64> = dest.dest_edges_percent_along.keys().copied().collect();
            dest.dest_edges_available.extend(ids);
        }
    }

    /// `UpdateDestinations<expansion_direction>`
    #[allow(clippy::too_many_arguments)]
    fn update_destinations(
        &mut self,
        forward: bool,
        origin: &Location,
        locations: &[Location],
        destinations: &[u32],
        edge: &DirectedEdge,
        tile: &Arc<GraphTile>,
        pred: &EdgeLabel,
        matrix_locations: u32,
    ) -> Result<bool> {
        let (pedestrian, _) = self.costings()?;
        for &dest_idx in destinations {
            let dest_loc = &locations[dest_idx as usize];
            let Some(dest) = self.destinations.get_mut(dest_idx as usize) else {
                continue;
            };
            if dest.settled {
                continue;
            }

            if !dest.dest_edges_available.contains(&pred.edgeid().value) {
                if !is_trivial(pred.edgeid(), origin, dest_loc) {
                    tracing::error!("Could not find the destination edge");
                }
                continue;
            }
            let remainder = dest
                .dest_edges_percent_along
                .get(&pred.edgeid().value)
                .copied()
                .unwrap_or(0.0);

            if pred.predecessor() == K_INVALID_LABEL && !is_trivial(pred.edgeid(), origin, dest_loc)
            {
                continue;
            }

            let (start, end) = if forward {
                (0.0, remainder)
            } else {
                (1.0 - remainder, 1.0)
            };

            let newcost =
                *pred.cost() - pedestrian.partial_edge_cost(edge, pred.edgeid(), tile, start, end);
            if newcost.cost < dest.best_cost.cost {
                dest.best_cost = newcost;
                dest.distance =
                    (pred.path_distance() as f32 - edge.length() as f32 * remainder) as u32;
            }

            dest.dest_edges_available.remove(&pred.edgeid().value);
            if dest.dest_edges_available.is_empty() {
                dest.settled = true;
                self.settled_count += 1;
            }
        }

        let mut allfound = true;
        let mut maxcost = 0.0f32;
        for d in &mut self.destinations {
            if d.settled {
                continue;
            }
            if d.best_cost.cost == K_MAX_COST {
                allfound = false;
            } else {
                if (d.best_cost.cost + d.threshold) < pred.cost().cost {
                    d.settled = true;
                    self.settled_count += 1;
                }
                maxcost = maxcost.max(d.best_cost.cost + d.threshold);
            }
        }

        if allfound {
            self.current_cost_threshold = maxcost;
        }

        Ok(self.settled_count as usize == self.destinations.len()
            || self.settled_count >= matrix_locations)
    }

    /// `FormTimeDistanceMatrix`: also appends (does not set) empty date times per destination.
    fn form_time_distance_matrix(
        &self,
        request: &mut Api,
        forward: bool,
        origin_index: u32,
        target_count: usize,
    ) {
        let matrix = request.matrix.get_or_insert_with(Default::default);
        for (i, dest) in self.destinations.iter().enumerate() {
            let time = dest.best_cost.secs + 0.5;
            let pbf_idx = if forward {
                origin_index as usize * target_count + i
            } else {
                i * target_count + origin_index as usize
            };
            matrix.from_indices[pbf_idx] = if forward { origin_index } else { i as u32 };
            matrix.to_indices[pbf_idx] = if forward { i as u32 } else { origin_index };
            matrix.distances[pbf_idx] = dest.distance;
            matrix.times[pbf_idx] = time;
            matrix.costs[pbf_idx] = dest.best_cost.cost;

            matrix.date_times.push(String::new());
            matrix.time_zone_offsets.push(String::new());
            matrix.time_zone_names.push(String::new());
        }
    }
}
