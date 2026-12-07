//! Port of `valhalla/thor/multimodal_astar.h` and `src/thor/multimodal_astar.cc`: forward A*
//! switching between two travel modes at mode transition nodes (bike share stations for
//! `bikeshare`, parking for `auto_pedestrian`).

use std::collections::BTreeMap;

use baldr::{
    DoubleBucketQueue, GraphId, K_INVALID_LABEL, K_INVALID_RESTRICTION, K_NO_FLOW_MASK, NodeType,
    Use,
};
use errors::ValhallaError;
use graph_reader::GraphReader;
use midgard::PointLL;
use proto::costing::Type as CostingType;
use proto::{HierarchyLimits, Location, Options};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_ASTAR;
use sif::hierarchy_limits::stop_expanding_at;
use sif::{
    BDEdgeLabel, Cost, CostPtr, CostingExt, DynamicCost, InternalTurn, ModeCosting, OptionsExt,
    TravelMode,
};

use crate::astarheuristic::AStarHeuristic;
use crate::edgestatus::{EdgeSet, EdgeStatus};
use crate::pathalgorithm::{
    EdgeMetadata, ExpansionEvent, K_BUCKET_COUNT, K_INTERRUPT_ITERATIONS_INTERVAL, PathAlgorithm,
    PathAlgorithmBase, PathInfo, correlated_edges, emit, is_trivial, path_edge_ll, std_exception,
};

/// Number of iterations to allow with no convergence to the destination.
const K_MAX_ITERATIONS_WITHOUT_CONVERGENCE: u32 = 200_000;

/// The costing of a mode; C++ dereferences the (possibly null) `mode_costing` entry.
pub(crate) fn mode_cost(
    mode_costing: &ModeCosting,
    mode: TravelMode,
) -> Result<&CostPtr, ValhallaError> {
    mode_costing
        .get(mode.0 as usize)
        .and_then(Option::as_ref)
        .ok_or_else(|| std_exception(format!("No costing for travel mode {}", mode.0)))
}

/// `thor::MultimodalAStar`.
pub struct MultimodalAStar {
    base: PathAlgorithmBase,
    /// Current travel mode
    mode: TravelMode,
    start_mode: TravelMode,
    /// Not the start travel mode
    other_mode: TravelMode,
    end_mode: TravelMode,
    start_astarheuristic: AStarHeuristic,
    end_astarheuristic: AStarHeuristic,
    start_costing: Option<CostPtr>,
    other_costing: Option<CostPtr>,
    edgelabels: Vec<BDEdgeLabel>,
    adjacencylist: DoubleBucketQueue,
    edge_status: [EdgeStatus; 2],
    hierarchy_limits: [Vec<HierarchyLimits>; 2],
    destinations: BTreeMap<u64, Cost>,
    mode_transition: NodeType,
    max_walking_distance: u32,
    max_mode_transitions: usize,
}

impl std::fmt::Debug for MultimodalAStar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MultimodalAStar")
            .field("base", &self.base)
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

impl Default for MultimodalAStar {
    fn default() -> Self {
        Self::new(&config::Config::default())
    }
}

impl MultimodalAStar {
    /// Constructor from the thor config section.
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
            start_mode: TravelMode::Drive,
            other_mode: TravelMode::Drive,
            end_mode: TravelMode::Drive,
            start_astarheuristic: AStarHeuristic::new(),
            end_astarheuristic: AStarHeuristic::new(),
            start_costing: None,
            other_costing: None,
            edgelabels: Vec::new(),
            adjacencylist: DoubleBucketQueue::default(),
            edge_status: [EdgeStatus::new(), EdgeStatus::new()],
            hierarchy_limits: [Vec::new(), Vec::new()],
            destinations: BTreeMap::new(),
            mode_transition: NodeType::BikeShare,
            max_walking_distance: 0,
            max_mode_transitions: 0,
        }
    }

    /// Capacity of the edge label vector (what `Clear` keeps reserved).
    #[must_use]
    pub fn edgelabels_capacity(&self) -> usize {
        self.edgelabels.capacity()
    }

    fn start_costing(&self) -> &dyn DynamicCost {
        self.start_costing
            .as_deref()
            .expect("start costing set in get_best_path")
    }

    fn other_costing(&self) -> &dyn DynamicCost {
        self.other_costing
            .as_deref()
            .expect("other costing set in get_best_path")
    }

    /// `Init`
    fn init(&mut self, origll: &PointLL, destll: &PointLL) -> Result<(), ValhallaError> {
        // the min of both factors keeps the estimate an underestimate
        let common_astar_cost = self
            .start_costing()
            .a_star_cost_factor()
            .min(self.other_costing().a_star_cost_factor());

        self.start_astarheuristic.init(destll, common_astar_cost);
        self.end_astarheuristic.init(destll, common_astar_cost);

        let mincost = self
            .start_astarheuristic
            .get(origll)
            .min(self.end_astarheuristic.get(origll));

        self.edgelabels
            .reserve(self.base.max_reserved_labels_count as usize);

        let bucketsize = self
            .start_costing()
            .unit_size()
            .max(self.other_costing().unit_size());
        let range = (K_BUCKET_COUNT * bucketsize) as f32;
        self.adjacencylist
            .reuse(mincost, range, bucketsize)
            .map_err(|e| std_exception(e.to_string()))?;
        for es in &mut self.edge_status {
            es.clear();
        }
        self.hierarchy_limits[0] = self.start_costing().base().hierarchy_limits().to_vec();
        self.hierarchy_limits[1] = self.other_costing().base().hierarchy_limits().to_vec();
        Ok(())
    }

    /// `ExpandForward`: expands from `node` in `current_mode`; immediately expands the end
    /// nodes of transitions (unless `from_transition`) and, at mode transition nodes, the same
    /// node in the other mode.
    #[allow(clippy::too_many_arguments)]
    fn expand_forward(
        &mut self,
        reader: &GraphReader,
        node: GraphId,
        pred: &BDEdgeLabel,
        pred_idx: u32,
        from_transition: bool,
        from_mode_change: bool,
        current_mode: TravelMode,
        destination: &Location,
        best_path: &mut (i32, f32),
        mode_transition_count: usize,
    ) {
        let is_start = current_mode == self.start_mode;
        let current_costing = if is_start {
            self.start_costing.clone()
        } else {
            self.other_costing.clone()
        }
        .expect("costing set in get_best_path");
        let current_heuristic = if is_start {
            self.start_astarheuristic
        } else {
            self.end_astarheuristic
        };
        let es_idx = usize::from(!is_start);

        let Some(tile) = reader.get_graph_tile(node) else {
            return;
        };
        let nodeinfo = &tile.nodes()[node.id() as usize];
        if !current_costing.allowed_node(nodeinfo) {
            return;
        }

        let mut shortcuts: u32 = 0;
        let max_shortcut_length = (pred.distance() * 0.5f32) as u32;

        let mut meta = EdgeMetadata::make(node, nodeinfo, &tile, &mut self.edge_status[es_idx]);

        for _ in 0..nodeinfo.edge_count() {
            let edge = meta.edge(&tile);
            let status = self.edge_status[es_idx].at(meta.edge_status);
            let cur = meta;
            meta.increment();

            if edge.is_shortcut() {
                let hierarchy_limits = &self.hierarchy_limits[es_idx];
                if (current_costing.base().use_hierarchy_limits()
                    && stop_expanding_at(
                        &hierarchy_limits[cur.edge_id.level() as usize],
                        pred.distance(),
                    ))
                    // keeps the previous logic for shortcuts in bikeshare mode
                    || (pred.distance() < 10000.0f32 || edge.length() > max_shortcut_length)
                {
                    continue;
                }
                shortcuts |= edge.shortcut();
            } else if (shortcuts & edge.superseded()) != 0 {
                continue;
            }

            let mut has_time_restrictions: u8 = u8::MAX;
            let mut destonly_restriction_mask: u8 = 0;
            if status.set() == EdgeSet::Permanent
                || !current_costing.allowed(
                    edge,
                    pred,
                    &tile,
                    cur.edge_id,
                    0,
                    0,
                    &mut has_time_restrictions,
                    &mut destonly_restriction_mask,
                    None,
                )
                || current_costing.base().restricted(
                    edge,
                    pred,
                    &self.edgelabels,
                    &tile,
                    cur.edge_id,
                    true,
                    None,
                    0,
                    0,
                )
            {
                continue;
            }

            let edge_cost = current_costing.edge_cost(edge, cur.edge_id, &tile);
            let normalized_edge_cost = Cost::new(
                edge_cost.cost * current_costing.get_mode_factor(),
                edge_cost.secs,
            );
            let transition_cost =
                current_costing.transition_cost(edge, nodeinfo, pred, &tile, reader, false);

            let mut newcost = *pred.cost() + normalized_edge_cost + transition_cost;

            // a destination edge: subtract the partial cost from the location to the edge end
            let p = if current_mode == self.end_mode {
                self.destinations.get(&cur.edge_id.value).copied()
            } else {
                None
            };
            if let Some(remainder) = p {
                newcost -= remainder;
                for destination_edge in correlated_edges(destination) {
                    if destination_edge.graph_id == cur.edge_id.value {
                        newcost.cost += destination_edge.distance as f32;
                    }
                }
                newcost.cost = 0.0f32.max(newcost.cost);

                // the best connection, in case the convergence test fails
                if best_path.0 == -1 || newcost.cost < best_path.1 {
                    best_path.0 = if status.set() == EdgeSet::Temporary {
                        status.index() as i32
                    } else {
                        self.edgelabels.len() as i32
                    };
                    best_path.1 = newcost.cost;
                }
            }

            if status.set() == EdgeSet::Temporary {
                let idx = status.index();
                let lab = &self.edgelabels[idx as usize];
                if newcost.cost < lab.cost().cost {
                    let newsortcost = lab.sortcost() - (lab.cost().cost - newcost.cost);
                    self.adjacencylist
                        .decrease(&self.edgelabels, idx, newsortcost);
                    self.edgelabels[idx as usize].update(
                        pred_idx,
                        newcost,
                        newsortcost,
                        transition_cost,
                        has_time_restrictions,
                    );
                }
                continue;
            }

            // destination edges have a zero heuristic
            let mut dist = 0.0f32;
            let mut sortcost = newcost.cost;
            if p.is_none() {
                let t2 = if edge.leaves_tile() {
                    reader.get_graph_tile(edge.endnode())
                } else {
                    Some(tile.clone())
                };
                let Some(t2) = t2 else {
                    continue;
                };
                let ll = t2.node_ll(edge.endnode()).unwrap_or_default();
                sortcost += current_heuristic.get_with_distance(&ll, &mut dist);
            }

            let idx = self.edgelabels.len() as u32;
            self.edgelabels.push(BDEdgeLabel::new(
                pred_idx,
                cur.edge_id,
                GraphId::default(),
                edge,
                newcost,
                sortcost,
                dist,
                current_mode,
                transition_cost,
                false,
                false,
                false,
                InternalTurn::NoTurn,
                K_INVALID_RESTRICTION,
                0,
                false,
                false,
                0,
            ));
            *self.edge_status[es_idx].at_mut(cur.edge_status) =
                crate::edgestatus::EdgeStatusInfo::new(EdgeSet::Temporary, idx);
            self.adjacencylist.add(&self.edgelabels, idx);
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid: cur.edge_id,
                        prev_edgeid: pred.edgeid(),
                        algorithm: "multimodal_a*",
                        status: proto::expansion::EdgeStatus::Reached,
                        duration: newcost.secs,
                        distance: dist as u32,
                        cost: newcost.cost,
                        expansion_type: proto::expansion::ExpansionType::Forward,
                        flow_sources: K_NO_FLOW_MASK,
                        mode: i32::from(current_mode.0),
                        expansion_index: 0,
                    },
                );
            }
        }

        if !from_mode_change
            && nodeinfo.node_type() == self.mode_transition
            // avoids pedestrian mode changes farther away than the user is willing to walk
            && pred.distance() <= self.max_walking_distance as f32
            && mode_transition_count < self.max_mode_transitions
        {
            let new_mode = if current_mode == self.start_mode {
                self.other_mode
            } else {
                self.start_mode
            };
            self.expand_forward(
                reader,
                node,
                pred,
                pred_idx,
                from_transition,
                true,
                new_mode,
                destination,
                best_path,
                mode_transition_count + 1,
            );
        }

        if !from_transition && nodeinfo.transition_count() > 0 {
            let start = nodeinfo.transition_index() as usize;
            let count = nodeinfo.transition_count() as usize;
            for i in start..start + count {
                let trans = tile.transitions()[i];
                if current_costing.base().use_hierarchy_limits()
                    && (!trans.up()
                        && stop_expanding_at(
                            &self.hierarchy_limits[es_idx][trans.endnode().level() as usize],
                            pred.distance(),
                        ))
                {
                    continue;
                }
                self.expand_forward(
                    reader,
                    trans.endnode(),
                    pred,
                    pred_idx,
                    true,
                    from_mode_change,
                    current_mode,
                    destination,
                    best_path,
                    mode_transition_count,
                );
            }
        }
    }

    fn connected_callback(
        &mut self,
        reader: &GraphReader,
        pred: &BDEdgeLabel,
        status: proto::expansion::EdgeStatus,
    ) {
        if self.base.expansion_callback.is_none() {
            return;
        }
        let prev = if pred.predecessor() == K_INVALID_LABEL {
            GraphId::INVALID
        } else {
            self.edgelabels[pred.predecessor() as usize].edgeid()
        };
        if let Some(cb) = &self.base.expansion_callback {
            emit(
                cb,
                reader,
                &ExpansionEvent {
                    edgeid: pred.edgeid(),
                    prev_edgeid: prev,
                    algorithm: "multimodal_a*",
                    status,
                    duration: pred.cost().secs,
                    distance: pred.distance() as u32,
                    cost: pred.cost().cost,
                    expansion_type: proto::expansion::ExpansionType::Forward,
                    flow_sources: K_NO_FLOW_MASK,
                    mode: i32::from(pred.mode().0),
                    expansion_index: 0,
                },
            );
        }
    }

    /// `SetOrigin`
    fn set_origin(&mut self, reader: &GraphReader, origin: &mut Location, destination: &Location) {
        // only skip inbound edges if there are other options
        let has_other_edges = correlated_edges(origin).iter().any(|e| !e.end_node);

        let trivial_at_node = |this: &Self, edge: &proto::PathEdge| {
            this.destinations.contains_key(&edge.graph_id)
                && correlated_edges(destination)
                    .iter()
                    .any(|d| d.graph_id == edge.graph_id)
        };

        let mut closest_tz: Option<u32> = None;
        let edges = correlated_edges(origin).to_vec();
        for edge in &edges {
            // at a node: skip inbound edges unless the destination is at the same end node
            if has_other_edges && edge.end_node && !trivial_at_node(self, edge) {
                continue;
            }

            let edgeid = GraphId::from_value(edge.graph_id);
            if self
                .start_costing()
                .base()
                .avoid_as_origin_edge(edgeid, edge.percent_along as f32)
            {
                continue;
            }

            let Some(tile) = reader.get_graph_tile(edgeid) else {
                continue;
            };
            let directededge = &tile.directed_edges()[edgeid.id() as usize];

            let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
                continue;
            };

            let nodeinfo = &endtile.nodes()[directededge.endnode().id() as usize];
            let mut cost = self.start_costing().partial_edge_cost(
                directededge,
                edgeid,
                &tile,
                edge.percent_along as f32,
                1.0,
            );
            let mut dist = self
                .start_astarheuristic
                .get_distance(&endtile.node_ll(directededge.endnode()).unwrap_or_default());

            // penalize by the location's score (meters from the input, at 1 m/s)
            cost.cost += edge.distance as f32;

            if let Some(remainder) = self.destinations.get(&edgeid.value).copied()
                && is_trivial(edgeid, origin, destination)
            {
                for destination_edge in correlated_edges(destination) {
                    if destination_edge.graph_id == edgeid.value {
                        // the destination is on this edge: nothing remains after it
                        let id = GraphId::from_value(destination_edge.graph_id);
                        let dest_diredge = &tile.directed_edges()[id.id() as usize];
                        let dest_cost = self.start_costing().partial_edge_cost(
                            dest_diredge,
                            id,
                            &tile,
                            destination_edge.percent_along as f32,
                            1.0,
                        );
                        cost.secs -= remainder.secs;
                        cost.cost -= dest_cost.cost;
                        cost.cost += destination_edge.distance as f32;
                        cost.cost = 0.0f32.max(cost.cost);
                        dist = 0.0;
                    }
                }
            }

            if closest_tz.is_none() {
                closest_tz = Some(nodeinfo.timezone());
            }

            let sortcost = cost.cost + self.start_astarheuristic.get_from_distance(dist);

            // the origin: invalid predecessor, status not set (keeps trivial oneway paths)
            let d = (directededge.length() as f32 * (1.0f32 - edge.percent_along as f32)) as u32;
            let mut edge_label = BDEdgeLabel::without_opposing(
                K_INVALID_LABEL,
                edgeid,
                directededge,
                cost,
                sortcost,
                dist,
                self.start_mode,
                K_INVALID_RESTRICTION,
                false,
                false,
                InternalTurn::NoTurn,
                0,
                false,
                false,
                0,
            );
            edge_label.set_origin();
            edge_label.set_path_distance(d as f32);

            let idx = self.edgelabels.len() as u32;
            self.edgelabels.push(edge_label);
            self.adjacencylist.add(&self.edgelabels, idx);
            if let Some(cb) = &self.base.expansion_callback {
                emit(
                    cb,
                    reader,
                    &ExpansionEvent {
                        edgeid,
                        prev_edgeid: GraphId::INVALID,
                        algorithm: "multimodal_a*",
                        status: proto::expansion::EdgeStatus::Reached,
                        duration: cost.secs,
                        distance: d,
                        cost: cost.cost,
                        expansion_type: proto::expansion::ExpansionType::Forward,
                        flow_sources: K_NO_FLOW_MASK,
                        mode: i32::from(self.start_mode.0),
                        expansion_index: 0,
                    },
                );
            }
        }

        if let Some(tz) = closest_tz
            && origin.date_time == "current"
        {
            origin.date_time = baldr::datetime::iso_date_time(
                baldr::datetime::get_tz_db().from_index(tz as usize),
            );
        }
    }

    /// `SetDestination`
    fn set_destination(&mut self, reader: &GraphReader, dest: &Location) {
        // only skip outbound edges if there are other options
        let has_other_edges = correlated_edges(dest).iter().any(|e| !e.begin_node);

        for edge in correlated_edges(dest) {
            if has_other_edges && edge.begin_node {
                continue;
            }

            let edgeid = GraphId::from_value(edge.graph_id);
            if self
                .start_costing()
                .base()
                .avoid_as_destination_edge(edgeid, edge.percent_along as f32)
            {
                continue;
            }

            // the cost of the remainder of the edge, subtracted when the edge is reached
            let Some(tile) = reader.get_graph_tile(edgeid) else {
                continue;
            };
            let directededge = &tile.directed_edges()[edgeid.id() as usize];
            let costing = if self.start_mode == self.end_mode {
                self.start_costing()
            } else {
                self.other_costing()
            };
            let c = costing.partial_edge_cost(
                directededge,
                edgeid,
                &tile,
                edge.percent_along as f32,
                1.0,
            );
            self.destinations.insert(edge.graph_id, c);
        }
    }

    /// `FormPath`: the path back from label `dest`.
    fn form_path(&mut self, dest: u32) -> Vec<PathInfo> {
        tracing::debug!("path_cost::{}", self.edgelabels[dest as usize].cost().cost);
        tracing::debug!("path_iterations::{}", self.edgelabels.len());

        let mut path = Vec::new();
        let mut old = self.start_mode;
        let mut mode_change_count = 0;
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
            if edgelabel.mode() != old {
                old = edgelabel.mode();
                mode_change_count += 1;
            }
            edgelabel_index = edgelabel.predecessor();
        }
        debug_assert!(mode_change_count <= 2);
        path.reverse();
        path
    }
}

impl PathAlgorithm for MultimodalAStar {
    fn base(&self) -> &PathAlgorithmBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut PathAlgorithmBase {
        &mut self.base
    }

    fn name(&self) -> &'static str {
        "multimodal_a*"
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
        for es in &mut self.edge_status {
            es.clear();
        }
        self.base.has_ferry = false;
    }

    fn get_best_path(
        &mut self,
        origin: &mut Location,
        destination: &mut Location,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let paths = self.search(origin, destination, reader, mode_costing, mode, options);
        // the caller changes the costings in place between passes
        self.start_costing = None;
        self.other_costing = None;
        paths
    }
}

impl MultimodalAStar {
    fn search(
        &mut self,
        origin: &mut Location,
        destination: &mut Location,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let costing = CostingType::try_from(options.costing_type).unwrap_or(CostingType::None);
        self.start_mode = mode;
        self.mode = mode;

        match costing {
            CostingType::Bikeshare => {
                self.end_mode = TravelMode::Pedestrian;
                self.other_mode = TravelMode::Bicycle;
                self.mode_transition = NodeType::BikeShare;
                self.max_walking_distance = u32::MAX;
                self.max_mode_transitions = 2;
            }
            CostingType::AutoPedestrian => {
                self.end_mode = TravelMode::Pedestrian;
                self.other_mode = TravelMode::Pedestrian;
                self.mode_transition = NodeType::Parking;
                // only for auto_pedestrian so bikeshare keeps its behavior
                self.max_walking_distance = options
                    .costings
                    .get(&(CostingType::Pedestrian as i32))
                    .map_or(0, |c| c.options().transit_start_end_max_distance());
                self.max_mode_transitions = 2;
            }
            _ => {
                return Err(std_exception(format!(
                    "Costing not handled by this algorithm: {}",
                    sif::costing_enum_name(costing)
                )));
            }
        }

        self.start_costing = Some(mode_cost(mode_costing, self.start_mode)?.clone());
        self.other_costing = Some(mode_cost(mode_costing, self.other_mode)?.clone());

        // only the first correlated edge sets the heuristics
        let origin_new = correlated_edges(origin)
            .first()
            .map(path_edge_ll)
            .ok_or_else(|| std_exception("origin has no correlated edges"))?;
        let destination_new = correlated_edges(destination)
            .first()
            .map(path_edge_ll)
            .ok_or_else(|| std_exception("destination has no correlated edges"))?;
        self.init(&origin_new, &destination_new)?;
        let mut mindist = self.start_astarheuristic.get_distance(&origin_new);

        // the destination first in case the origin edge includes a destination edge
        self.set_destination(reader, destination);
        self.set_origin(reader, origin, destination);

        let mut nc: u32 = 0;
        let mut best_path: (i32, f32) = (-1, 0.0);
        let mut n: usize = 0;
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
            let pred = self.edgelabels[predindex as usize];

            if pred.mode() == self.end_mode && self.destinations.contains_key(&pred.edgeid().value)
            {
                // a label without predecessor reaches the destination only on a trivial path
                if pred.predecessor() == K_INVALID_LABEL {
                    if is_trivial(pred.edgeid(), origin, destination) {
                        self.connected_callback(
                            reader,
                            &pred,
                            proto::expansion::EdgeStatus::Connected,
                        );
                        return Ok(vec![self.form_path(predindex)]);
                    }
                } else {
                    self.connected_callback(reader, &pred, proto::expansion::EdgeStatus::Connected);
                    return Ok(vec![self.form_path(predindex)]);
                }
            }

            // origin edges are not made permanent (allows loops around the block)
            if !pred.origin() {
                self.edge_status[usize::from(pred.mode() != self.start_mode)]
                    .update(pred.edgeid(), EdgeSet::Permanent, 0)
                    .map_err(std_exception)?;
            }
            self.connected_callback(reader, &pred, proto::expansion::EdgeStatus::Settled);

            // check the search converges towards the destination
            let dist2dest = pred.distance();
            if dist2dest < mindist {
                mindist = dist2dest;
                nc = 0;
            } else {
                let exceeded = nc > K_MAX_ITERATIONS_WITHOUT_CONVERGENCE;
                nc += 1;
                if exceeded {
                    if best_path.0 >= 0 {
                        self.connected_callback(
                            reader,
                            &pred,
                            proto::expansion::EdgeStatus::Connected,
                        );
                        return Ok(vec![self.form_path(best_path.0 as u32)]);
                    }
                    tracing::error!(
                        "No convergence to destination after = {}",
                        self.edgelabels.len()
                    );
                    return Ok(Vec::new());
                }
            }

            self.expand_forward(
                reader,
                pred.endnode(),
                &pred,
                predindex,
                false,
                false,
                pred.mode(),
                destination,
                &mut best_path,
                0,
            );
        }
    }
}
