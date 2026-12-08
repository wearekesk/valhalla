//! Port of `src/thor/timedistancematrix.cc` / `valhalla/thor/timedistancematrix.h`: one
//! Dijkstra expansion per origin (sources forward, or targets in reverse when there are fewer
//! targets) that settles the destinations it reaches.

use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use baldr::datetime as dt;
use baldr::{
    DirectedEdge, DoubleBucketQueue, GraphId, GraphTile, K_DEFAULT_FLOW_MASK, K_INVALID_LABEL,
    K_INVALID_RESTRICTION, K_TRUCK_ACCESS, LimitedGraphReader, TimeInfo,
};
use config::Config;
use graph_reader::{GraphReader, GraphTilePtr, TileCursor, TileEdge};
use midgard::constants::K_MPH_TO_METERS_PER_SEC;
use proto::matrix::Algorithm;
use proto::{Api, Location, Options, ShapeFormat};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_DIJKSTRAS;
use sif::{Cost, CostPtr, EdgeLabel, InternalTurn, ModeCosting, TravelMode};

use crate::edgestatus::{EdgeSet, EdgeStatus};
use crate::matrixalgorithm::{
    Destination, K_MAX_COST, MatrixBase, add_warning, reserve_pbf_arrays,
};
use crate::pathalgorithm::{
    K_INTERRUPT_ITERATIONS_INTERVAL, Result, correlated_edges, is_trivial, make_time_info,
    std_error, std_exception,
};
use loki::pbf::OptionsExt;

/// `thor::TimeDistanceMatrix`
pub struct TimeDistanceMatrix {
    pub base: MatrixBase,
    settled_count: u32,
    current_cost_threshold: f32,
    max_reserved_labels_count: u32,
    max_expansion_distance: u32,
    destinations: Vec<Destination>,
    costing: Option<CostPtr>,
    dest_edges: HashMap<u64, Vec<u32>>,
    edgelabels: Vec<EdgeLabel>,
    adjacencylist: DoubleBucketQueue,
    edgestatus: EdgeStatus,
    mode: TravelMode,
    tiles: TileCursor,
}

impl std::fmt::Debug for TimeDistanceMatrix {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimeDistanceMatrix")
            .field("base", &self.base)
            .field("destinations", &self.destinations.len())
            .finish_non_exhaustive()
    }
}

impl Default for TimeDistanceMatrix {
    fn default() -> Self {
        Self::new(&Config::default())
    }
}

impl TimeDistanceMatrix {
    /// `TimeDistanceMatrix(config)`: `config` is the `thor` section.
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
            max_expansion_distance: 0,
            destinations: Vec::new(),
            costing: None,
            dest_edges: HashMap::new(),
            edgelabels: Vec::new(),
            adjacencylist: DoubleBucketQueue::default(),
            edgestatus: EdgeStatus::new(),
            mode: TravelMode::Drive,
            tiles: TileCursor::default(),
        }
    }

    /// `name()`
    #[must_use]
    pub fn name(&self) -> &'static str {
        "timedistancematrix"
    }

    /// `SourceToTarget`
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
            .algorithm = Algorithm::TimeDistanceMatrix as i32;
        let options = request.options.get_or_insert_with(Options::default);
        if options.shape_format() != ShapeFormat::NoShape as i32 {
            add_warning(request, 207, "");
        }

        self.mode = mode;
        self.costing = Some(
            mode_costing
                .get(mode.0 as usize)
                .and_then(Clone::clone)
                .ok_or_else(|| std_exception("No costing for travel mode"))?,
        );
        let options = request.options.get_or_insert_with(Options::default);
        self.max_expansion_distance = options.expansion_max_distance;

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
            self.edgelabels.truncate(reservation);
            self.edgelabels.shrink_to_fit();
        }
        self.reset();
        self.destinations.clear();
        self.dest_edges.clear();
        self.costing = None;
        self.tiles.clear();
    }

    fn reset(&mut self) {
        for dest in &mut self.destinations {
            dest.reset();
        }
        self.edgelabels.clear();
        self.adjacencylist.clear();
        self.edgestatus.clear();
    }

    fn costing(&self) -> Result<CostPtr> {
        self.costing
            .clone()
            .ok_or_else(|| std_exception("No costing"))
    }

    /// `GetCostThreshold`
    fn get_cost_threshold(&self, max_matrix_distance: f32) -> f32 {
        let average_speed_mph = if self.mode == TravelMode::Bicycle {
            10.0f32
        } else if self.mode == TravelMode::Pedestrian || self.mode == TravelMode::PublicTransit {
            2.0
        } else {
            35.0
        };
        max_matrix_distance / (average_speed_mph * K_MPH_TO_METERS_PER_SEC)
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
        time_info: &TimeInfo,
        invariant: bool,
    ) -> Result<()> {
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
            from_transition,
            time_info,
            invariant,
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
        pred: &EdgeLabel,
        pred_idx: u32,
        from_transition: bool,
        time_info: &TimeInfo,
        invariant: bool,
    ) -> Result<()> {
        let nodeinfo = *tile.node(node.id() as usize).map_err(std_error)?;
        let costing = self.costing()?;
        if !costing.allowed_node(&nodeinfo) {
            return Ok(());
        }
        let limited: &dyn LimitedGraphReader = reader;

        let tz = nodeinfo.timezone() as i32;
        let secs = if invariant { 0.0 } else { pred.cost().secs };
        let offset_time = if from_transition {
            *time_info
        } else if forward {
            time_info.forward(secs, tz, None)
        } else {
            time_info.reverse(secs, tz, None)
        };

        // the edge leaving the node in the opposite direction of pred (or past the last edge)
        let mut opp_pred_edge: Option<&DirectedEdge> = None;
        if !forward {
            let mut idx = nodeinfo.edge_index();
            for _ in 0..nodeinfo.edge_count() {
                let e = tile.directededge(idx as usize).map_err(std_error)?;
                if e.localedgeidx() == pred.opp_local_idx() {
                    break;
                }
                idx += 1;
            }
            opp_pred_edge = tile.directededge(idx as usize).ok();
        }

        let base_edge = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        self.edgestatus.get_ptr(base_edge, tile, 0);
        for i in 0..nodeinfo.edge_count() {
            let edgeid = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index() + i);
            let directededge = tile.directededge(edgeid.id() as usize).map_err(std_error)?;
            let es = self.edgestatus.get(edgeid, 0);
            if directededge.is_shortcut() || es.set() == EdgeSet::Permanent {
                continue;
            }

            let fetched = OnceCell::new();
            let mut t2: Option<&GraphTilePtr> = None;
            let mut opp_edge_id = GraphId::INVALID;
            let mut opp_edge: Option<&DirectedEdge> = None;
            if !forward {
                t2 = reader.end_node_tile(directededge, tile, &fetched);
                let Some(t) = t2 else {
                    continue;
                };
                opp_edge_id = t.opposing_edge_id(directededge).map_err(std_error)?;
                opp_edge = Some(
                    t.directededge(opp_edge_id.id() as usize)
                        .map_err(std_error)?,
                );
            }

            let mut restriction_idx = K_INVALID_RESTRICTION;
            let mut destonly_restriction_mask = pred.destonly_access_restr_mask();
            let mut edge_destonly = false;
            let tz_index = nodeinfo.timezone();
            if forward {
                if !costing.allowed(
                    directededge,
                    pred,
                    tile,
                    edgeid,
                    offset_time.unix_time,
                    tz_index,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    Some(&mut edge_destonly),
                ) || costing.base().restricted(
                    directededge,
                    pred,
                    &self.edgelabels,
                    tile,
                    edgeid,
                    true,
                    None,
                    offset_time.unix_time,
                    tz_index,
                ) {
                    continue;
                }
            } else {
                let (Some(oe), Some(t)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    continue;
                };
                if !costing.allowed_reverse(
                    directededge,
                    pred,
                    oe,
                    t,
                    opp_edge_id,
                    offset_time.unix_time,
                    tz_index,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    Some(&mut edge_destonly),
                ) || costing.base().restricted(
                    directededge,
                    pred,
                    &self.edgelabels,
                    tile,
                    edgeid,
                    false,
                    None,
                    offset_time.unix_time,
                    tz_index,
                ) {
                    continue;
                }
            }

            let mut flow_sources = 0u8;
            let mut newcost;
            let transition_cost;
            if forward {
                newcost = costing.edge_cost_at(
                    directededge,
                    edgeid,
                    tile,
                    &offset_time,
                    &mut flow_sources,
                );
                transition_cost = costing.transition_cost(
                    directededge,
                    &nodeinfo,
                    pred,
                    tile,
                    limited,
                    edge_destonly,
                );
            } else {
                let (Some(oe), Some(t)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    continue;
                };
                newcost = costing.edge_cost_at(oe, opp_edge_id, t, &offset_time, &mut flow_sources);
                // the C++ dereferences the opposing predecessor edge found above
                let ope = opp_pred_edge.unwrap_or(directededge);
                transition_cost = costing.transition_cost_reverse(
                    directededge.localedgeidx(),
                    &nodeinfo,
                    oe,
                    ope,
                    pred,
                    t,
                    limited,
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    pred.internal_turn(),
                    edge_destonly,
                );
            }
            newcost += *pred.cost() + transition_cost;
            let path_distance = pred.path_distance() + directededge.length();
            if self.max_expansion_distance > 0 && path_distance > self.max_expansion_distance {
                continue;
            }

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
            let label = if forward {
                EdgeLabel::new(
                    pred_idx,
                    edgeid,
                    directededge,
                    newcost,
                    newcost.cost,
                    self.mode,
                    path_distance,
                    restriction_idx,
                    pred.closure_pruning() || !costing.is_closed(directededge, tile),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    costing
                        .base()
                        .turn_type(pred.opp_local_idx(), &nodeinfo, directededge, None),
                    0,
                    edge_destonly,
                    directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                )
            } else {
                let (Some(oe), Some(t)) = (opp_edge.as_ref(), t2.as_ref()) else {
                    continue;
                };
                EdgeLabel::new(
                    pred_idx,
                    edgeid,
                    directededge,
                    newcost,
                    newcost.cost,
                    self.mode,
                    path_distance,
                    restriction_idx,
                    pred.closure_pruning() || !costing.is_closed(oe, t),
                    (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                    costing.base().turn_type(
                        directededge.localedgeidx(),
                        &nodeinfo,
                        oe,
                        opp_pred_edge,
                    ),
                    0,
                    edge_destonly,
                    oe.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                    destonly_restriction_mask,
                )
            };
            self.edgelabels.push(label);
            self.edgestatus
                .set(edgeid, EdgeSet::Temporary, idx, tile, 0);
            self.adjacencylist.add(&self.edgelabels, idx);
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
                    &offset_time,
                    false,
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
        let costing = self.costing()?;
        let options = request.options.get_or_insert_with(Options::default);
        let invariant = options.date_time_type == proto::options::DateTimeType::Invariant as i32;
        let matrix_locations = options.matrix_locations();
        let verbose = options.verbose();
        let target_count = options.targets.len();

        let bucketsize = costing.unit_size();

        let (mut origins, destinations) = if forward {
            (
                std::mem::take(&mut options.sources),
                options.targets.clone(),
            )
        } else {
            (
                std::mem::take(&mut options.targets),
                options.sources.clone(),
            )
        };
        let num_elements = origins.len() * destinations.len();
        let time_infos: Vec<TimeInfo> = origins
            .iter_mut()
            .map(|o| make_time_info(o, reader))
            .collect();
        if forward {
            options.sources.clone_from(&origins);
        } else {
            options.targets.clone_from(&origins);
        }

        self.init_destinations(forward, reader, &destinations)?;
        reserve_pbf_arrays(
            request.matrix.get_or_insert_with(Default::default),
            num_elements,
            verbose,
            costing.pass(),
        );

        for (origin_index, origin) in origins.iter().enumerate() {
            let labels_len = self.edgelabels.len();
            self.edgelabels
                .reserve((self.max_reserved_labels_count as usize).saturating_sub(labels_len));
            let time_info = time_infos[origin_index];

            self.current_cost_threshold = self.get_cost_threshold(max_matrix_distance);

            self.adjacencylist
                .reuse(0.0, self.current_cost_threshold, bucketsize)
                .map_err(|e| std_exception(e.to_string()))?;

            self.settled_count = 0;
            self.set_origin(forward, reader, origin, &time_info)?;
            self.set_destination_edges();

            let mut n: usize = 0;
            let mut dest_edge_ids: HashMap<u32, GraphId> =
                HashMap::with_capacity(destinations.len());

            loop {
                let predindex = self.adjacencylist.pop(&self.edgelabels);
                if predindex == K_INVALID_LABEL {
                    self.form_time_distance_matrix(
                        request,
                        reader,
                        forward,
                        origin_index as u32,
                        &origin.date_time,
                        time_info.timezone_index,
                        &dest_edge_ids,
                        target_count,
                    );
                    break;
                }

                let pred = self.edgelabels[predindex as usize];

                if !pred.origin() {
                    self.edgestatus
                        .update(pred.edgeid(), EdgeSet::Permanent, 0)
                        .map_err(std_error)?;
                }

                if let Some(dests) = self.dest_edges.get(&pred.edgeid().value).cloned() {
                    let tile = reader
                        .get_graph_tile(pred.edgeid())
                        .ok_or_else(|| std_exception("Destination edge tile not found"))?;
                    let edge = tile
                        .directededge(pred.edgeid().id() as usize)
                        .map_err(std_error)?;
                    for &dest_id in &dests {
                        dest_edge_ids.insert(dest_id, pred.edgeid());
                    }
                    if self.update_destinations(
                        forward,
                        origin,
                        &destinations,
                        &dests,
                        edge,
                        &tile,
                        reader,
                        &pred,
                        &time_info,
                        matrix_locations,
                    )? {
                        self.form_time_distance_matrix(
                            request,
                            reader,
                            forward,
                            origin_index as u32,
                            &origin.date_time,
                            time_info.timezone_index,
                            &dest_edge_ids,
                            target_count,
                        );
                        break;
                    }
                }

                if pred.cost().cost > self.current_cost_threshold {
                    self.form_time_distance_matrix(
                        request,
                        reader,
                        forward,
                        origin_index as u32,
                        &origin.date_time,
                        time_info.timezone_index,
                        &dest_edge_ids,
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
                    &time_info,
                    invariant,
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
    fn set_origin(
        &mut self,
        forward: bool,
        reader: &GraphReader,
        origin: &Location,
        time_info: &TimeInfo,
    ) -> Result<()> {
        let costing = self.costing()?;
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
                costing
                    .base()
                    .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
            } else {
                costing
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
            let mut cost;
            let dist: f32;
            let mut opp_edge_id = GraphId::INVALID;
            let mut opp_dir_edge: Option<TileEdge> = None;
            if forward {
                let percent_along = 1.0 - edge.percent_along;
                cost = costing.partial_edge_cost_at(
                    directededge,
                    edgeid,
                    &tile,
                    time_info,
                    &mut flow_sources,
                    edge.percent_along as f32,
                    1.0,
                );
                dist = (f64::from(directededge.length()) * percent_along) as u32 as f32;
            } else {
                let mut t = None;
                opp_edge_id = reader.get_opposing_edge_id(edgeid, &mut t);
                if !opp_edge_id.is_valid() {
                    continue;
                }
                let mut t = None;
                let Some(ode) = reader.get_opposing_edge(edgeid, &mut t) else {
                    continue;
                };
                cost = costing.partial_edge_cost_at(
                    &ode,
                    opp_edge_id,
                    &endtile,
                    time_info,
                    &mut flow_sources,
                    0.0,
                    edge.percent_along as f32,
                );
                dist = (f64::from(directededge.length()) * edge.percent_along) as u32 as f32;
                opp_dir_edge = Some(ode);
            }

            cost.cost = (f64::from(cost.cost) + edge.distance) as f32;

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
            let (label_id, label_edge) = if forward {
                (edgeid, directededge)
            } else {
                (opp_edge_id, opp_dir_edge.as_deref().unwrap_or(directededge))
            };
            let mut label = EdgeLabel::new(
                K_INVALID_LABEL,
                label_id,
                label_edge,
                cost,
                cost.cost,
                self.mode,
                dist as u32,
                K_INVALID_RESTRICTION,
                !costing.is_closed(directededge, &tile),
                (flow_sources & K_DEFAULT_FLOW_MASK) != 0,
                InternalTurn::NoTurn,
                0,
                edge_destonly,
                directededge.forwardaccess() & u32::from(K_TRUCK_ACCESS) != 0,
                destonly_restriction_mask,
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
        let costing = self.costing()?;
        for (idx, loc) in locations.iter().enumerate() {
            let mut first_edge = true;
            for edge in correlated_edges(loc) {
                let mut edgeid = GraphId::from_value(edge.graph_id);
                let avoid = if forward {
                    costing
                        .base()
                        .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
                } else {
                    costing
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
                let mut c = costing.edge_cost(directededge, edgeid, &tile).cost;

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

    /// `UpdateDestinations<expansion_direction>`: true when all destinations are settled or
    /// `matrix_locations` of them are.
    #[allow(clippy::too_many_arguments)]
    fn update_destinations(
        &mut self,
        forward: bool,
        origin: &Location,
        locations: &[Location],
        destinations: &[u32],
        edge: &DirectedEdge,
        tile: &Arc<GraphTile>,
        reader: &GraphReader,
        pred: &EdgeLabel,
        time_info: &TimeInfo,
        matrix_locations: u32,
    ) -> Result<bool> {
        let costing = self.costing()?;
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

            let (o_ll, d_ll) = (loki::pbf::to_ll(origin), loki::pbf::to_ll(dest_loc));
            let same_ll = o_ll.lat() == d_ll.lat() && o_ll.lng() == d_ll.lng();
            if same_ll {
                dest.best_cost = Cost::new(0.0, 0.0);
                dest.distance = 0;
                dest.dest_edges_available.remove(&pred.edgeid().value);
                if dest.dest_edges_available.is_empty() {
                    dest.settled = true;
                    self.settled_count += 1;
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

            let mut flow_sources = 0u8;
            let mut t = None;
            let opp_edge_id = reader.get_opposing_edge_id(pred.edgeid(), &mut t);
            let opp_tile = reader
                .get_graph_tile(opp_edge_id)
                .ok_or_else(|| std_exception("Opposing edge tile not found"))?;
            let mut begin_tile = Some(opp_tile.clone());
            let begin_node = reader.get_begin_node_id(edge, &mut begin_tile);
            let begin_tile =
                begin_tile.ok_or_else(|| std_exception("Begin node tile not found"))?;
            let timezone_index = begin_tile
                .node(begin_node.id() as usize)
                .map_err(std_error)?
                .timezone() as i32;

            let secs = if pred.predecessor() == K_INVALID_LABEL {
                0.0
            } else {
                self.edgelabels[pred.predecessor() as usize].cost().secs
            };
            let offset_time = if forward {
                time_info.forward(secs, timezone_index, None)
            } else {
                time_info.reverse(secs, timezone_index, None)
            };
            let newcost = *pred.cost()
                - costing.edge_cost_at(edge, pred.edgeid(), tile, &offset_time, &mut flow_sources)
                    * remainder;
            let dest = &mut self.destinations[dest_idx as usize];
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

        if self.settled_count as usize == self.destinations.len() {
            Ok(true)
        } else if self.settled_count >= matrix_locations {
            for d in &mut self.destinations {
                if !d.settled {
                    d.distance = 0;
                }
            }
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// `FormTimeDistanceMatrix`
    #[allow(clippy::too_many_arguments)]
    fn form_time_distance_matrix(
        &self,
        request: &mut Api,
        reader: &GraphReader,
        forward: bool,
        origin_index: u32,
        origin_dt: &str,
        origin_tz: u64,
        edge_ids: &HashMap<u32, GraphId>,
        target_count: usize,
    ) {
        let matrix = request.matrix.get_or_insert_with(Default::default);
        for (i, dest) in self.destinations.iter().enumerate() {
            let pbf_idx = if forward {
                origin_index as usize * target_count + i
            } else {
                i * target_count + origin_index as usize
            };
            matrix.from_indices[pbf_idx] = if forward { origin_index } else { i as u32 };
            matrix.to_indices[pbf_idx] = if forward { i as u32 } else { origin_index };
            matrix.distances[pbf_idx] = dest.distance;
            matrix.times[pbf_idx] = dest.best_cost.secs;
            matrix.costs[pbf_idx] = dest.best_cost.cost;

            // edge_ids[i] default-inserts an invalid id in C++
            let edge = edge_ids
                .get(&(i as u32))
                .copied()
                .unwrap_or(GraphId::INVALID);
            let dt_info = dt::offset_date(
                origin_dt,
                origin_tz as u32,
                reader.get_timezone_from_edge(edge, &mut None),
                dest.best_cost.secs as u64 as f32,
            );
            matrix.date_times[pbf_idx] = dt_info.date_time;
            matrix.time_zone_names[pbf_idx] = dt_info.time_zone_name;
            matrix.time_zone_offsets[pbf_idx] = dt_info.time_zone_offset;
        }
    }
}
