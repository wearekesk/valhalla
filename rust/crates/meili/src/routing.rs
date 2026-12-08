//! `valhalla/meili/routing.h`, `src/meili/routing.cc`: meili's one-to-many shortest paths
//! between the candidates of two consecutive measurements.

use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};

use baldr::double_bucket_queue::{DoubleBucketQueue, SortCost};
use baldr::{DirectedEdge, GraphId, GraphTile, K_INVALID_LABEL, NodeInfo, Use};
use graph_reader::{GraphReader, GraphTilePtr, TileCursor};
use midgard::{DistanceApproximator, PointLL};
use proto::Location;
use sif::dynamic_cost::K_DISALLOW_SHORTCUT;
use sif::{Cost, CostPtr, EdgeLabel, InternalTurn, TravelMode};

use crate::error::{Error, Result};
use crate::pbf::{LocationType, edges, location_type};

/// `kInvalidDestination`
pub const K_INVALID_DESTINATION: u16 = u16::MAX;

/// `meili::Label`: a `sif::EdgeLabel` plus the node or destination it reaches, the covered
/// part of its edge and the accumulated turn cost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Label {
    base: EdgeLabel,
    nodeid: GraphId,
    dest: u16,
    source: f32,
    target: f32,
    turn_cost: f32,
}

impl Default for Label {
    /// `Label()`: no node, no edge, no predecessor. The C++ leaves `dest_`, `source_`,
    /// `target_` and `turn_cost_` uninitialized; they are only read after `InitAsOrigin`.
    fn default() -> Self {
        Self {
            base: EdgeLabel::default(),
            nodeid: GraphId::INVALID,
            dest: 0,
            source: 0.0,
            target: 0.0,
            turn_cost: 0.0,
        }
    }
}

impl SortCost for Label {
    fn sortcost(&self) -> f32 {
        self.base.sortcost()
    }
}

impl Label {
    /// `Label(nodeid, dest, edgeid, source, target, cost, turn_cost, sortcost, predecessor,
    /// edge, mode, restriction_idx)`.
    ///
    /// # Errors
    /// `source`/`target` outside `0 <= source <= target <= 1`, or a negative cost.
    pub fn new(
        nodeid: GraphId,
        dest: u16,
        edgeid: GraphId,
        source: f32,
        target: f32,
        cost: Cost,
        turn_cost: f32,
        sortcost: f32,
        predecessor: u32,
        edge: &DirectedEdge,
        mode: TravelMode,
        restriction_idx: u8,
    ) -> Result<Self> {
        let base = EdgeLabel::new(
            predecessor,
            edgeid,
            edge,
            cost,
            sortcost,
            mode,
            0,
            restriction_idx,
            true,
            false,
            InternalTurn::NoTurn,
            0,
            false,
            false,
            0,
        );
        if !(0.0 <= source && source <= target && target <= 1.0) {
            return Err(Error::InvalidArgument(format!(
                "invalid source ({:.6}) or target ({:.6})",
                f64::from(source),
                f64::from(target)
            )));
        }
        if cost.cost < 0.0 {
            return Err(Error::InvalidArgument(format!(
                "invalid cost = {:.6}",
                f64::from(cost.cost)
            )));
        }
        if turn_cost < 0.0 {
            return Err(Error::InvalidArgument(format!(
                "invalid transition_time = {:.6}",
                f64::from(turn_cost)
            )));
        }
        Ok(Self {
            base,
            nodeid,
            dest,
            source,
            target,
            turn_cost,
        })
    }

    /// The `sif::EdgeLabel` base.
    pub fn edge_label(&self) -> &EdgeLabel {
        &self.base
    }

    pub fn nodeid(&self) -> GraphId {
        self.nodeid
    }

    pub fn dest(&self) -> u16 {
        self.dest
    }

    pub fn source(&self) -> f32 {
        self.source
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn turn_cost(&self) -> f32 {
        self.turn_cost
    }

    pub fn edgeid(&self) -> GraphId {
        self.base.edgeid()
    }

    pub fn predecessor(&self) -> u32 {
        self.base.predecessor()
    }

    pub fn cost(&self) -> &Cost {
        self.base.cost()
    }

    pub fn sortcost(&self) -> f32 {
        self.base.sortcost()
    }

    pub fn opp_local_idx(&self) -> u32 {
        self.base.opp_local_idx()
    }

    pub fn restriction_idx(&self) -> u8 {
        self.base.restriction_idx()
    }

    /// `InitAsOrigin`: keep the edge of a prior label but zero its costs.
    pub fn init_as_origin(&mut self, mode: TravelMode, dest: u16, id: GraphId) {
        self.source = 0.0;
        self.target = 0.0;
        self.turn_cost = 0.0;
        let path_distance = self.base.path_distance();
        let restriction_idx = self.base.restriction_idx();
        self.base.update(
            K_INVALID_LABEL,
            Cost::default(),
            0.0,
            path_distance,
            restriction_idx,
        );
        self.base.set_mode(mode);
        self.dest = dest;
        self.nodeid = id;
    }
}

/// `Status`: the label of a node or destination and whether it is settled.
#[derive(Debug, Clone, Copy)]
struct Status {
    label_idx: u32,
    permanent: bool,
}

impl Status {
    fn new(idx: u32) -> Self {
        // label_idx is a 31-bit field
        Self {
            label_idx: idx & 0x7fff_ffff,
            permanent: false,
        }
    }
}

/// `LabelSet`: labels, their bucket queue and the node/destination status maps.
#[derive(Debug)]
pub struct LabelSet {
    labels: Vec<Label>,
    queue: DoubleBucketQueue,
    node_status: HashMap<GraphId, Status>,
    dest_status: HashMap<u16, Status>,
}

impl LabelSet {
    /// `LabelSet(max_cost, bucket_size = 1.0f)`.
    ///
    /// # Errors
    /// A non-positive `max_cost` or a bucket size below 1.
    pub fn new(max_cost: f32, bucket_size: f32) -> Result<Self> {
        let queue = DoubleBucketQueue::new(0.0, max_cost, bucket_size as u32)
            .map_err(|e| Error::Runtime(e.to_string()))?;
        Ok(Self {
            labels: Vec::new(),
            queue,
            node_status: HashMap::new(),
            dest_status: HashMap::new(),
        })
    }

    fn origin_label(edgelabel: Option<&Label>) -> Label {
        edgelabel.copied().unwrap_or_default()
    }

    /// `put(dest, mode, edgelabel)`: an origin on an edge (destination index `dest`).
    pub fn put_dest_origin(&mut self, dest: u16, mode: TravelMode, edgelabel: Option<&Label>) {
        if !self.dest_status.contains_key(&dest) {
            let idx = self.labels.len() as u32;
            self.dest_status.insert(dest, Status::new(idx));
            let mut label = Self::origin_label(edgelabel);
            label.init_as_origin(mode, dest, GraphId::INVALID);
            self.labels.push(label);
            self.queue.add(&self.labels, idx);
        }
    }

    /// `put(nodeid, mode, edgelabel)`: an origin at a node.
    pub fn put_node_origin(
        &mut self,
        nodeid: GraphId,
        mode: TravelMode,
        edgelabel: Option<&Label>,
    ) {
        if !self.node_status.contains_key(&nodeid) {
            let idx = self.labels.len() as u32;
            self.node_status.insert(nodeid, Status::new(idx));
            let mut label = Self::origin_label(edgelabel);
            label.init_as_origin(mode, K_INVALID_DESTINATION, nodeid);
            self.labels.push(label);
            self.queue.add(&self.labels, idx);
        }
    }

    /// `put(nodeid, edgeid, ...)`: reach a node.
    ///
    /// # Errors
    /// An invalid node id or an invalid label.
    pub fn put_node(
        &mut self,
        nodeid: GraphId,
        edgeid: GraphId,
        source: f32,
        target: f32,
        cost: Cost,
        turn_cost: f32,
        sortcost: f32,
        predecessor: u32,
        edge: &DirectedEdge,
        mode: TravelMode,
        restriction_idx: u8,
    ) -> Result<()> {
        if !nodeid.is_valid() {
            return Err(Error::Runtime("invalid nodeid".into()));
        }
        match self.node_status.get(&nodeid).copied() {
            None => {
                let idx = self.labels.len() as u32;
                self.labels.push(Label::new(
                    nodeid,
                    K_INVALID_DESTINATION,
                    edgeid,
                    source,
                    target,
                    cost,
                    turn_cost,
                    sortcost,
                    predecessor,
                    edge,
                    mode,
                    restriction_idx,
                )?);
                self.queue.add(&self.labels, idx);
                self.node_status.insert(nodeid, Status::new(idx));
            }
            Some(status) => {
                let i = status.label_idx as usize;
                if !status.permanent && sortcost < self.labels[i].sortcost() {
                    self.queue
                        .decrease(&self.labels, status.label_idx, sortcost);
                    self.labels[i] = Label::new(
                        nodeid,
                        K_INVALID_DESTINATION,
                        edgeid,
                        source,
                        target,
                        cost,
                        turn_cost,
                        sortcost,
                        predecessor,
                        edge,
                        mode,
                        restriction_idx,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// `put(dest, edgeid, ...)`: reach a destination on an edge.
    ///
    /// # Errors
    /// `kInvalidDestination` or an invalid label.
    pub fn put_dest(
        &mut self,
        dest: u16,
        edgeid: GraphId,
        source: f32,
        target: f32,
        cost: Cost,
        turn_cost: f32,
        sortcost: f32,
        predecessor: u32,
        edge: &DirectedEdge,
        mode: TravelMode,
        restriction_idx: u8,
    ) -> Result<()> {
        if dest == K_INVALID_DESTINATION {
            return Err(Error::Runtime("invalid destination".into()));
        }
        let inv = GraphId::INVALID;
        match self.dest_status.get(&dest).copied() {
            None => {
                let idx = self.labels.len() as u32;
                self.labels.push(Label::new(
                    inv,
                    dest,
                    edgeid,
                    source,
                    target,
                    cost,
                    turn_cost,
                    sortcost,
                    predecessor,
                    edge,
                    mode,
                    restriction_idx,
                )?);
                self.queue.add(&self.labels, idx);
                self.dest_status.insert(dest, Status::new(idx));
            }
            Some(status) => {
                let i = status.label_idx as usize;
                if !status.permanent && sortcost < self.labels[i].sortcost() {
                    self.queue
                        .decrease(&self.labels, status.label_idx, sortcost);
                    self.labels[i] = Label::new(
                        inv,
                        dest,
                        edgeid,
                        source,
                        target,
                        cost,
                        turn_cost,
                        sortcost,
                        predecessor,
                        edge,
                        mode,
                        restriction_idx,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// `pop`: the next label index (settling its node or destination), or `kInvalidLabel`.
    ///
    /// # Errors
    /// The status maps are out of sync with the queue (`std::logic_error`).
    pub fn pop(&mut self) -> Result<u32> {
        let idx = self.queue.pop(&self.labels);
        if idx != K_INVALID_LABEL {
            let label = &self.labels[idx as usize];
            let (status, what) = if label.nodeid().is_valid() {
                (
                    self.node_status.get_mut(&label.nodeid()).ok_or_else(|| {
                        Error::Logic("all nodes in the queue should have its status".into())
                    })?,
                    "node",
                )
            } else {
                (
                    self.dest_status.get_mut(&label.dest()).ok_or_else(|| {
                        Error::Logic("all dests in the queue should have its status".into())
                    })?,
                    "dest",
                )
            };
            if status.label_idx != idx {
                return Err(Error::Logic(format!(
                    "the index stored in the {what} status {} is not synced up with the index popped from the queue idx = {idx}",
                    status.label_idx
                )));
            }
            if status.permanent {
                return Err(Error::Logic(
                    "the principle of optimality is violated during routing, probably negative costs occurred"
                        .into(),
                ));
            }
            status.permanent = true;
        }
        Ok(idx)
    }

    /// `label(idx)`
    pub fn label(&self, label_idx: u32) -> &Label {
        &self.labels[label_idx as usize]
    }

    /// The number of labels.
    pub fn len(&self) -> usize {
        self.labels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    pub fn clear_queue(&mut self) {
        self.queue.clear();
    }

    pub fn clear_status(&mut self) {
        self.node_status.clear();
        self.dest_status.clear();
    }
}

/// `IsEdgeAllowed`: an origin edge the costing allows, the predecessor's own edge, or an edge
/// the costing allows after the predecessor.
fn is_edge_allowed(
    edge: &DirectedEdge,
    edgeid: GraphId,
    costing: &CostPtr,
    pred_edgelabel: &Label,
    tile: &GraphTile,
    restriction_idx: &mut u8,
    destonly_access_restr_mask: &mut u8,
) -> bool {
    let valid_pred = (!pred_edgelabel.edgeid().is_valid()
        && costing.allowed_edge(edge, tile, edgeid, K_DISALLOW_SHORTCUT))
        || edgeid == pred_edgelabel.edgeid();
    let restricted = !costing.allowed(
        edge,
        pred_edgelabel.edge_label(),
        tile,
        edgeid,
        0,
        0,
        restriction_idx,
        destonly_access_restr_mask,
        None,
    );
    valid_pred || !restricted
}

fn node_allowed(costing: &CostPtr, nodeinfo: Option<&NodeInfo>) -> bool {
    nodeinfo.is_some_and(|n| costing.allowed_node(n))
}

/// `set_origin`
fn set_origin(
    reader: &GraphReader,
    origin: &[&Location],
    origin_idx: u16,
    labelset: &mut LabelSet,
    travelmode: TravelMode,
    costing: &CostPtr,
    edgelabel: Option<&Label>,
) {
    let mut tile: Option<GraphTilePtr> = None;
    for edge in edges(origin[origin_idx as usize]) {
        if edge.begin_node || edge.end_node {
            let edge_nodes =
                reader.get_directed_edge_nodes_by_id(GraphId::from_value(edge.graph_id), &mut tile);
            let nodeid = if edge.begin_node {
                edge_nodes.0
            } else {
                edge_nodes.1
            };
            if nodeid.is_valid() {
                let nodeinfo = reader.nodeinfo(nodeid, &mut tile);
                if !node_allowed(costing, nodeinfo.as_ref()) {
                    continue;
                }
                labelset.put_node_origin(nodeid, travelmode, edgelabel);
            }
        } else {
            labelset.put_dest_origin(origin_idx, travelmode, edgelabel);
        }
    }
}

type Dests = HashMap<GraphId, BTreeSet<u16>>;

/// `set_destinations`: the origin is a destination too. Destination sets are ordered (C++
/// iterates `unordered_set<uint16_t>`, whose order is unspecified).
fn set_destinations(
    reader: &GraphReader,
    destinations: &[&Location],
    node_dests: &mut Dests,
    edge_dests: &mut Dests,
) {
    let mut tile: Option<GraphTilePtr> = None;
    for (dest, location) in destinations.iter().enumerate() {
        let dest = dest as u16;
        for edge in edges(location) {
            if edge.begin_node || edge.end_node {
                let edge_nodes = reader
                    .get_directed_edge_nodes_by_id(GraphId::from_value(edge.graph_id), &mut tile);
                let nodeid = if edge.begin_node {
                    edge_nodes.0
                } else {
                    edge_nodes.1
                };
                if !nodeid.is_valid() {
                    continue;
                }
                node_dests.entry(nodeid).or_default().insert(dest);
            } else {
                edge_dests
                    .entry(GraphId::from_value(edge.graph_id))
                    .or_default()
                    .insert(dest);
            }
        }
    }
}

fn clamp_heading(heading: f32) -> u16 {
    0.0f32.max(359.0f32.min(heading)) as u16
}

/// `get_inbound_edgelabel_heading`
fn get_inbound_edgelabel_heading(reader: &GraphReader, label: &Label, nodeinfo: &NodeInfo) -> u16 {
    let idx = label.opp_local_idx();
    if idx < 8 {
        return nodeinfo.heading(idx) as u16;
    }
    let mut tile: Option<GraphTilePtr> = None;
    let Some(directededge) = reader.directededge(label.edgeid(), &mut tile) else {
        return 0;
    };
    let Some(shape) = tile
        .as_ref()
        .and_then(|t| t.edgeinfo(&directededge).ok())
        .and_then(|ei| ei.shape().ok())
    else {
        return 0;
    };
    if shape.len() >= 2 {
        let n = shape.len();
        let heading = if directededge.forward() {
            shape[n - 1].heading(&shape[n - 2])
        } else {
            shape[0].heading(&shape[1])
        } as f32;
        clamp_heading(heading)
    } else {
        0
    }
}

/// `get_outbound_edge_heading`
fn get_outbound_edge_heading(
    tile: &GraphTile,
    outbound_edge: &DirectedEdge,
    nodeinfo: &NodeInfo,
) -> u16 {
    let idx = outbound_edge.localedgeidx();
    if idx < 8 {
        return nodeinfo.heading(idx) as u16;
    }
    let Some(shape) = tile
        .edgeinfo(outbound_edge)
        .ok()
        .and_then(|ei| ei.shape().ok())
    else {
        return 0;
    };
    if shape.len() >= 2 {
        let n = shape.len();
        let heading = if outbound_edge.forward() {
            shape[0].heading(&shape[1])
        } else {
            shape[n - 1].heading(&shape[n - 2])
        } as f32;
        clamp_heading(heading)
    } else {
        0
    }
}

struct Search<'a> {
    reader: &'a GraphReader,
    destinations: &'a [&'a Location],
    labelset: &'a mut LabelSet,
    costing: &'a CostPtr,
    travelmode: TravelMode,
    turn_cost_table: &'a [f32; 181],
    max_dist: f32,
    max_time: f32,
    approximator: &'a DistanceApproximator<f64>,
    search_radius: f32,
    search_rad2: f32,
    edge_dests: Dests,
    node_dests: Dests,
    label: Label,
    tiles: TileCursor,
}

impl Search<'_> {
    fn heuristic(&self, lnglat: &PointLL) -> f32 {
        let d2 = self.approximator.distance_squared(lnglat) as f32;
        if d2 < self.search_rad2 {
            0.0
        } else {
            d2.sqrt() - self.search_radius
        }
    }

    fn within_limits(&self, cost: Cost) -> bool {
        cost.cost < self.max_dist && (self.max_time < 0.0 || cost.secs < self.max_time)
    }

    fn expand(&mut self, node: GraphId, label_idx: u32, from_transition: bool) -> Result<()> {
        let Some(tile) = self.tiles.take(self.reader, node) else {
            return Ok(());
        };
        let r = self.expand_in_tile(node, &tile, label_idx, from_transition);
        self.tiles.put(tile);
        r
    }

    fn expand_in_tile(
        &mut self,
        node: GraphId,
        tile: &GraphTilePtr,
        label_idx: u32,
        from_transition: bool,
    ) -> Result<()> {
        let Ok(nodeinfo) = tile.node(node.id() as usize) else {
            return Ok(());
        };
        let nodeinfo = *nodeinfo;
        if !self.costing.allowed_node(&nodeinfo) {
            return Ok(());
        }

        let label = self.label;
        let inbound_hdg = if label.edgeid().is_valid() {
            get_inbound_edgelabel_heading(self.reader, &label, &nodeinfo)
        } else {
            0
        };

        let mut edgeid = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        for i in 0..nodeinfo.edge_count() {
            if i > 0 {
                edgeid.set_id(edgeid.id() + 1);
            }
            let Ok(directededge) = tile.directededge(edgeid.id() as usize) else {
                break;
            };
            if directededge.is_shortcut() || directededge.use_type() == Use::TransitConnection {
                continue;
            }

            let mut restriction_idx: u8 = u8::MAX;
            let mut destonly_restriction_mask: u8 = 0;
            if !is_edge_allowed(
                directededge,
                edgeid,
                self.costing,
                &label,
                tile,
                &mut restriction_idx,
                &mut destonly_restriction_mask,
            ) {
                continue;
            }

            let mut turn_cost = label.turn_cost();
            if label.edgeid().is_valid() {
                let outbound_hdg = get_outbound_edge_heading(tile, directededge, &nodeinfo);
                let degree = midgard::util::get_turn_degree180(inbound_hdg, outbound_hdg)
                    .map_err(|e| Error::InvalidArgument(e.to_string()))?;
                turn_cost += self.turn_cost_table[degree as usize];
            }

            // destinations on this edge
            if let Some(dests) = self.edge_dests.get(&edgeid) {
                let dests: Vec<u16> = dests.iter().copied().collect();
                for dest in dests {
                    for edge in edges(self.destinations[dest as usize]) {
                        if edge.graph_id == edgeid.value {
                            let length = f64::from(directededge.length());
                            let secs = self.costing.edge_cost(directededge, edgeid, tile).secs;
                            let cost = Cost::new(
                                (f64::from(label.cost().cost) + length * edge.percent_along) as f32,
                                (f64::from(label.cost().secs)
                                    + f64::from(secs) * edge.percent_along)
                                    as f32,
                            );
                            if self.within_limits(cost) {
                                self.labelset.put_dest(
                                    dest,
                                    edgeid,
                                    0.0,
                                    edge.percent_along as f32,
                                    cost,
                                    turn_cost,
                                    cost.cost,
                                    label_idx,
                                    directededge,
                                    self.travelmode,
                                    restriction_idx,
                                )?;
                            }
                        }
                    }
                }
            }

            // the end node of the edge
            let fetched = OnceCell::new();
            if let Some(endtile) = self.reader.end_node_tile(directededge, tile, &fetched) {
                let cost = Cost::new(
                    label.cost().cost + directededge.length() as f32,
                    label.cost().secs + self.costing.edge_cost(directededge, edgeid, tile).secs,
                );
                if self.within_limits(cost) {
                    let end_ll = endtile.node_ll(directededge.endnode()).unwrap_or_default();
                    let sortcost = cost.cost + self.heuristic(&end_ll);
                    self.labelset.put_node(
                        directededge.endnode(),
                        edgeid,
                        0.0,
                        1.0,
                        cost,
                        turn_cost,
                        sortcost,
                        label_idx,
                        directededge,
                        self.travelmode,
                        restriction_idx,
                    )?;
                }
            }
        }

        // the same node on the other levels
        if !from_transition && nodeinfo.transition_count() > 0 {
            let start = nodeinfo.transition_index() as usize;
            let ends: Vec<GraphId> = tile
                .transitions()
                .iter()
                .skip(start)
                .take(nodeinfo.transition_count() as usize)
                .map(baldr::NodeTransition::endnode)
                .collect();
            for end in ends {
                self.expand(end, label_idx, true)?;
            }
        }
        Ok(())
    }

    /// The origin label was popped: leave it along the origin's edges.
    fn expand_origin(&mut self, origin_idx: u16, label_idx: u32) -> Result<()> {
        let label = self.label;
        let origin = self.destinations[origin_idx as usize];
        let ty = location_type(origin);
        let allows_immediate_uturn = ty == LocationType::KBreak || ty == LocationType::KVia;
        for origin_edge in edges(origin) {
            let origin_id = GraphId::from_value(origin_edge.graph_id);
            let mut start_tile: Option<GraphTilePtr> = None;
            let directed_edge = self.reader.directededge(origin_id, &mut start_tile);
            let mut restriction_idx: u8 = u8::MAX;
            let mut destonly_restriction_mask: u8 = 0;
            let (Some(directed_edge), Some(start_tile)) = (directed_edge, start_tile) else {
                continue;
            };
            if !is_edge_allowed(
                &directed_edge,
                origin_id,
                self.costing,
                &label,
                &start_tile,
                &mut restriction_idx,
                &mut destonly_restriction_mask,
            ) {
                continue;
            }

            if !allows_immediate_uturn
                && label.edgeid().is_valid()
                && label.edgeid().value != origin_edge.graph_id
                && label.opp_local_idx() == directed_edge.localedgeidx()
            {
                continue;
            }

            let turn_cost = label.turn_cost();
            // C++ `edge_dests[id]` inserts an empty set when the edge has no destinations
            let other_dests: Vec<u16> = self
                .edge_dests
                .entry(origin_id)
                .or_default()
                .iter()
                .copied()
                .collect();
            for other_dest in other_dests {
                for destination_edge in edges(self.destinations[other_dest as usize]) {
                    if origin_edge.graph_id == destination_edge.graph_id
                        && origin_edge.percent_along <= destination_edge.percent_along
                    {
                        let segment_percentage =
                            (destination_edge.percent_along - origin_edge.percent_along) as f32;
                        let secs = self
                            .costing
                            .edge_cost(&directed_edge, origin_id, &start_tile)
                            .secs;
                        let cost = Cost::new(
                            label.cost().cost + directed_edge.length() as f32 * segment_percentage,
                            label.cost().secs + secs * segment_percentage,
                        );
                        if self.within_limits(cost) {
                            self.labelset.put_dest(
                                other_dest,
                                origin_id,
                                origin_edge.percent_along as f32,
                                destination_edge.percent_along as f32,
                                cost,
                                turn_cost,
                                cost.cost,
                                label_idx,
                                &directed_edge,
                                self.travelmode,
                                restriction_idx,
                            )?;
                        }
                    }
                }
            }

            let f = (1.0 - origin_edge.percent_along) as f32;
            let secs = self
                .costing
                .edge_cost(&directed_edge, origin_id, &start_tile)
                .secs;
            let cost = Cost::new(
                label.cost().cost + directed_edge.length() as f32 * f,
                label.cost().secs + secs * f,
            );
            if self.within_limits(cost) {
                let Some(endtile) = self.reader.get_graph_tile(directed_edge.endnode()) else {
                    continue;
                };
                let end_ll = endtile.node_ll(directed_edge.endnode()).unwrap_or_default();
                let sortcost = cost.cost + self.heuristic(&end_ll);
                self.labelset.put_node(
                    directed_edge.endnode(),
                    origin_id,
                    origin_edge.percent_along as f32,
                    1.0,
                    cost,
                    turn_cost,
                    sortcost,
                    label_idx,
                    &directed_edge,
                    self.travelmode,
                    restriction_idx,
                )?;
            }
        }
        Ok(())
    }
}

/// `find_shortest_path`: paths from `destinations[origin_idx]` to every other location (the
/// origin included) within `max_dist` meters and, when `max_time >= 0`, `max_time` seconds.
/// Returns the label index reaching each destination index found.
///
/// # Errors
/// Invalid labels or a broken label set invariant (C++ exceptions).
pub fn find_shortest_path(
    reader: &GraphReader,
    destinations: &[&Location],
    origin_idx: u16,
    labelset: &mut LabelSet,
    approximator: &DistanceApproximator<f64>,
    search_radius: f32,
    costing: &CostPtr,
    edgelabel: Option<&Label>,
    turn_cost_table: &[f32; 181],
    max_dist: f32,
    max_time: f32,
) -> Result<HashMap<u16, u32>> {
    let travelmode = costing.travel_mode();
    let mut node_dests = Dests::new();
    let mut edge_dests = Dests::new();

    set_origin(
        reader,
        destinations,
        origin_idx,
        labelset,
        travelmode,
        costing,
        edgelabel,
    );
    set_destinations(reader, destinations, &mut node_dests, &mut edge_dests);

    let mut search = Search {
        reader,
        destinations,
        labelset,
        costing,
        travelmode,
        turn_cost_table,
        max_dist,
        max_time,
        approximator,
        search_radius,
        search_rad2: search_radius * search_radius,
        edge_dests,
        node_dests,
        label: Label::default(),
        tiles: TileCursor::default(),
    };

    let mut results: HashMap<u16, u32> = HashMap::new();
    loop {
        let label_idx = search.labelset.pop()?;
        if label_idx == K_INVALID_LABEL {
            tracing::trace!("Exhausted labels without finding all destinations");
            break;
        }
        search.label = *search.labelset.label(label_idx);
        let label = search.label;

        if label.nodeid().is_valid() {
            if let Some(dests) = search.node_dests.remove(&label.nodeid()) {
                for dest in dests {
                    results.insert(dest, label_idx);
                }
            }
            if search.node_dests.is_empty() && search.edge_dests.is_empty() {
                tracing::trace!("The last node destination was found");
                break;
            }
            search.expand(label.nodeid(), label_idx, false)?;
        } else {
            let destination_idx = label.dest();
            results.insert(destination_idx, label_idx);

            for edge in edges(destinations[destination_idx as usize]) {
                let id = GraphId::from_value(edge.graph_id);
                if let Some(set) = search.edge_dests.get_mut(&id) {
                    set.remove(&destination_idx);
                    if set.is_empty() {
                        search.edge_dests.remove(&id);
                    }
                }
            }

            if search.edge_dests.is_empty() && search.node_dests.is_empty() {
                tracing::trace!("The last edge destination was found");
                break;
            }

            if destination_idx != origin_idx {
                continue;
            }
            search.expand_origin(origin_idx, label_idx)?;
        }
    }

    search.labelset.clear_queue();
    search.labelset.clear_status();
    Ok(results)
}

/// `RoutePathIterator`: walks a route backwards from a label through its predecessors.
#[derive(Debug, Clone, Copy)]
pub struct RoutePathIterator<'a> {
    labelset: Option<&'a LabelSet>,
    label_idx: u32,
}

impl PartialEq for RoutePathIterator<'_> {
    fn eq(&self, other: &Self) -> bool {
        let same_set = match (self.labelset, other.labelset) {
            (Some(a), Some(b)) => std::ptr::eq(a, b),
            (None, None) => true,
            _ => false,
        };
        self.label_idx == other.label_idx && same_set
    }
}

impl<'a> RoutePathIterator<'a> {
    /// `RoutePathIterator(labelset, label_idx)`
    pub fn new(labelset: Option<&'a LabelSet>, label_idx: u32) -> Self {
        Self {
            labelset,
            label_idx,
        }
    }

    /// `RoutePathIterator(labelset)`: the end.
    pub fn end(labelset: Option<&'a LabelSet>) -> Self {
        Self::new(labelset, K_INVALID_LABEL)
    }

    pub fn label_idx(&self) -> u32 {
        self.label_idx
    }

    /// `operator*`
    pub fn get(&self) -> &'a Label {
        self.labelset
            .expect("dereferencing a RoutePathIterator without a label set")
            .label(self.label_idx)
    }

    /// `operator++`
    pub fn advance(&mut self) {
        if self.label_idx != K_INVALID_LABEL
            && let Some(ls) = self.labelset
        {
            self.label_idx = ls.label(self.label_idx).predecessor();
        }
    }

    /// `std::next(it, n)`
    #[must_use]
    pub fn advanced(mut self, n: usize) -> Self {
        for _ in 0..n {
            self.advance();
        }
        self
    }
}

impl<'a> Iterator for RoutePathIterator<'a> {
    type Item = &'a Label;

    /// The current label, then step to its predecessor (`*it++`).
    fn next(&mut self) -> Option<&'a Label> {
        if self.label_idx == K_INVALID_LABEL {
            return None;
        }
        let label = self.get();
        self.advance();
        Some(label)
    }
}
