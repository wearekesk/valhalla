//! Port of `valhalla/thor/multimodal_transit.h` and `src/thor/multimodal_transit.cc`:
//! `MultiModalPathAlgorithm`, the pedestrian + public transit search ("Multimodal").
//!
//! C++ mutates two shared costings during the search: the pedestrian costing is told to allow
//! transit connections and the transit costing collects its exclude lists tile by tile
//! (`AddToExcludeList`). [`MultiModalPathAlgorithm::get_best_path_mut`] does both through
//! uniquely owned costings. The [`PathAlgorithm::get_best_path`] entry point only gets shared
//! costings: it expects the pedestrian costing to already allow transit connections and
//! cannot grow the transit exclude lists, so stop/route/operator filters are not applied.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use baldr::datetime;
use baldr::transit::{K_FIXED_SCHEDULE, K_FREQUENCY_SCHEDULE};
use baldr::{
    DoubleBucketQueue, GraphId, GraphTile, K_INVALID_LABEL, K_INVALID_RESTRICTION, NodeInfo,
    NodeType, TimeInfo, TransitDeparture, Use,
};
use errors::ValhallaError;
use graph_reader::GraphReader;
use midgard::PointLL;
use proto::costing::Type as CostingType;
use proto::{Location, Options};
use sif::edge_label::K_INITIAL_EDGE_LABEL_COUNT_ASTAR;
use sif::{
    Cost, CostPtr, CostingExt, DynamicCost, EdgeLabel, InternalTurn, MMEdgeLabel, ModeCosting,
    OptionsExt, TravelMode,
};

use crate::astarheuristic::AStarHeuristic;
use crate::edgestatus::{EdgeSet, EdgeStatus, EdgeStatusInfo};
use crate::multimodal_astar::mode_cost;
use crate::pathalgorithm::{
    K_BUCKET_COUNT, K_INTERRUPT_ITERATIONS_INTERVAL, PathAlgorithm, PathAlgorithmBase, PathInfo,
    QueueLabel, correlated_edges, is_trivial, make_time_info, path_edge_ll, std_exception,
};

/// The transit costing: shared (exclude lists cannot grow) or uniquely owned.
enum TransitCosting<'a> {
    Shared(&'a dyn DynamicCost),
    Unique(&'a mut dyn DynamicCost),
}

impl TransitCosting<'_> {
    fn get(&self) -> &dyn DynamicCost {
        match self {
            Self::Shared(c) => *c,
            Self::Unique(c) => &**c,
        }
    }

    fn add_to_exclude_list(&mut self, tile: &GraphTile) {
        if let Self::Unique(c) = self {
            c.add_to_exclude_list(tile);
        }
    }
}

/// `GraphTile::GetTransitSchedule(idx)->IsValid(...)`. C++ dereferences a null schedule when
/// the tile has none; a missing schedule is treated as not valid.
fn schedule_valid(tile: &GraphTile, idx: u32, day: u32, dow: u32, date_before_tile: bool) -> bool {
    tile.transit_schedules()
        .get(idx as usize)
        .is_some_and(|s| s.is_valid(day, dow, date_before_tile))
}

/// `GraphTile::GetNextDeparture`: the next departure along `lineid` at or after `current_time`
/// (seconds from midnight) valid on the day. A frequency based departure is returned with its
/// departure time advanced to the first run at or after `current_time`.
#[allow(clippy::too_many_arguments, clippy::manual_midpoint)]
pub(crate) fn get_next_departure(
    tile: &GraphTile,
    lineid: u32,
    current_time: u32,
    day: u32,
    dow: u32,
    date_before_tile: bool,
    wheelchair: bool,
    bicycle: bool,
) -> Option<TransitDeparture> {
    let departures = tile.transit_departures();
    let count = tile.header().departurecount();
    if count == 0 {
        return None;
    }

    // departures are sorted by line id then departure time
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
            found = mid as u32;
            high = mid - 1;
        } else if lineid < dep.lineid() {
            high = mid - 1;
        } else {
            low = mid + 1;
        }
    }

    while found < count && departures[found as usize].lineid() == lineid {
        let d = &departures[found as usize];
        found += 1;
        if (wheelchair && !d.wheelchair_accessible())
            || (bicycle && !d.bicycle_accessible())
            || !schedule_valid(tile, d.schedule_index(), day, dow, date_before_tile)
        {
            continue;
        }

        if d.departure_type() == K_FIXED_SCHEDULE {
            return Some(*d);
        }
        // only frequencies.txt exact_times=true is respected
        let mut departure_time = d.departure_time();
        let end_time = d.end_time();
        let frequency = d.frequency();
        while departure_time < current_time && departure_time < end_time {
            departure_time += frequency;
        }
        if departure_time >= end_time {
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

    tracing::debug!("No more departures found for lineid = {lineid} current_time = {current_time}");
    None
}

/// `GraphTile::GetTransitOperatorId`: a request-local id per operator onestop id (1, 2, ...
/// in order of first use), 0 when the route has none.
pub(crate) fn get_transit_operator_id(
    tile: &GraphTile,
    routeid: u32,
    operators: &mut HashMap<String, u32>,
) -> u32 {
    let Some(transit_route) = tile.transit_routes().get(routeid as usize) else {
        return 0;
    };
    if transit_route.op_by_onestop_id_offset() == 0 {
        return 0;
    }
    let operator_name = tile
        .get_name(transit_route.op_by_onestop_id_offset())
        .unwrap_or_default();
    if let Some(&id) = operators.get(&operator_name) {
        return id;
    }
    let id = operators.len() as u32 + 1;
    operators.insert(operator_name, id);
    id
}

/// `thor::MultiModalPathAlgorithm`.
pub struct MultiModalPathAlgorithm {
    base: PathAlgorithmBase,
    max_walking_dist: u32,
    /// Current travel mode
    mode: TravelMode,
    travel_type: u8,
    date_set: bool,
    date_before_tile: bool,
    disable_transit: bool,
    date: u32,
    dow: u32,
    day: u32,
    start_time: u32,
    max_transfer_distance: u32,
    origin_date_time: String,
    operators: HashMap<String, u32>,
    processed_tiles: HashSet<u32>,
    astarheuristic: AStarHeuristic,
    edgelabels: Vec<QueueLabel<MMEdgeLabel>>,
    adjacencylist: DoubleBucketQueue,
    edgestatus: EdgeStatus,
    destinations: BTreeMap<u64, Cost>,
}

impl std::fmt::Debug for MultiModalPathAlgorithm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MultiModalPathAlgorithm")
            .field("base", &self.base)
            .field("mode", &self.mode)
            .field("travel_type", &self.travel_type)
            .field("start_time", &self.start_time)
            .finish_non_exhaustive()
    }
}

impl Default for MultiModalPathAlgorithm {
    fn default() -> Self {
        Self::new(&config::Config::default())
    }
}

impl MultiModalPathAlgorithm {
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
            max_walking_dist: 0,
            mode: TravelMode::Pedestrian,
            travel_type: 0,
            date_set: false,
            date_before_tile: false,
            disable_transit: false,
            date: 0,
            dow: 0,
            day: 0,
            start_time: 0,
            max_transfer_distance: 0,
            origin_date_time: String::new(),
            operators: HashMap::new(),
            processed_tiles: HashSet::new(),
            astarheuristic: AStarHeuristic::new(),
            edgelabels: Vec::new(),
            adjacencylist: DoubleBucketQueue::default(),
            edgestatus: EdgeStatus::new(),
            destinations: BTreeMap::new(),
        }
    }

    /// `GetBestPath` with uniquely owned costings, so the pedestrian costing can be told to
    /// allow transit connections and the transit costing can collect its exclude lists, as in
    /// C++.
    ///
    /// # Errors
    /// The pedestrian or transit costing is missing or shared, and the errors of the search.
    pub fn get_best_path_mut(
        &mut self,
        origin: &mut Location,
        destination: &mut Location,
        reader: &GraphReader,
        mode_costing: &mut ModeCosting,
        mode: TravelMode,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let ped = mode_costing[TravelMode::Pedestrian.0 as usize]
            .as_mut()
            .ok_or_else(|| std_exception("No pedestrian costing for multimodal routing"))?;
        Arc::get_mut(ped)
            .ok_or_else(|| std_exception("The pedestrian costing is shared"))?
            .set_allow_transit_connections(true);

        let pt = TravelMode::PublicTransit.0 as usize;
        let mut tc_arc: CostPtr = mode_costing[pt]
            .take()
            .ok_or_else(|| std_exception("No transit costing for multimodal routing"))?;
        let result = match Arc::get_mut(&mut tc_arc) {
            Some(tc) => self.search(
                origin,
                destination,
                reader,
                mode_costing,
                TransitCosting::Unique(tc),
                mode,
                options,
            ),
            None => Err(std_exception("The transit costing is shared")),
        };
        mode_costing[pt] = Some(tc_arc);
        result
    }

    /// `Init`
    fn init(&mut self, destll: &PointLL, costing: &dyn DynamicCost) -> Result<(), ValhallaError> {
        // A* is disabled for multimodal
        self.astarheuristic.init(destll, 0.0);
        self.edgelabels
            .reserve(self.base.max_reserved_labels_count as usize);
        let bucketsize = costing.unit_size();
        let range = (K_BUCKET_COUNT * bucketsize) as f32;
        self.adjacencylist
            .reuse(0.0, range, bucketsize)
            .map_err(|e| std_exception(e.to_string()))?;
        self.edgestatus.clear();
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn search(
        &mut self,
        origin: &mut Location,
        destination: &mut Location,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mut tc: TransitCosting<'_>,
        mode: TravelMode,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let pc: CostPtr = mode_cost(mode_costing, TravelMode::Pedestrian)?.clone();

        // the maximum walking distance of this request
        self.max_walking_dist = options
            .costings
            .get(&(CostingType::Pedestrian as i32))
            .map_or(0, |c| c.options().transit_start_end_max_distance());
        self.mode = mode;

        self.max_transfer_distance = pc.get_max_transfer_distance_mm();

        // for now the date_time must be set on the origin
        if origin.date_time.is_empty() {
            return Ok(Vec::new());
        }

        let origin_new = correlated_edges(origin)
            .first()
            .map(path_edge_ll)
            .ok_or_else(|| std_exception("origin has no correlated edges"))?;
        let destination_new = correlated_edges(destination)
            .first()
            .map(path_edge_ll)
            .ok_or_else(|| std_exception("destination has no correlated edges"))?;
        self.init(&destination_new, &*pc)?;
        let mut mindist = self.astarheuristic.get_distance(&origin_new);

        // can the destination be reached walking (the only destination mode for now)?
        self.disable_transit = false;
        if !self.can_reach_destination(destination, reader, TravelMode::Pedestrian, &*pc) {
            if mindist > 2000.0 {
                return Err(ValhallaError::from_code(440));
            }
            // route without transit
            self.disable_transit = true;
        }

        let forward_time_info = make_time_info(origin, reader);

        // the destination first in case the origin edge includes a destination edge
        self.set_destination(reader, destination, &*pc);
        self.set_origin(reader, origin, destination, &*pc);

        self.date_before_tile = false;
        self.date_set = false;
        self.origin_date_time.clone_from(&origin.date_time);
        self.start_time = datetime::seconds_from_midnight(&self.origin_date_time).unwrap_or(0);

        self.operators.clear();
        self.processed_tiles.clear();

        let mut nc: u32 = 0;
        let mut total_labels: usize = 0;
        loop {
            let current_labels = self.edgelabels.len();
            if self.base.interrupt.is_some()
                && total_labels / K_INTERRUPT_ITERATIONS_INTERVAL
                    < current_labels / K_INTERRUPT_ITERATIONS_INTERVAL
            {
                self.base.check_interrupt()?;
            }
            total_labels = current_labels;

            let predindex = self.adjacencylist.pop(&self.edgelabels);
            if predindex == K_INVALID_LABEL {
                tracing::error!("Route failed after iterations = {}", self.edgelabels.len());
                return Ok(Vec::new());
            }

            let pred = self.edgelabels[predindex as usize].0;
            if self.destinations.contains_key(&pred.edgeid().value) {
                if pred.predecessor() == K_INVALID_LABEL {
                    if is_trivial(pred.edgeid(), origin, destination) {
                        return Ok(vec![self.form_path(predindex)]);
                    }
                } else {
                    return Ok(vec![self.form_path(predindex)]);
                }
            }

            // origin edges are not made permanent (allows loops around the block)
            if !pred.origin() {
                self.edgestatus
                    .update(pred.edgeid(), EdgeSet::Permanent, 0)
                    .map_err(std_exception)?;
            }

            let dist2dest = pred.distance();
            if dist2dest < mindist {
                mindist = dist2dest;
                nc = 0;
            } else {
                let exceeded = nc > 500_000;
                nc += 1;
                if exceeded {
                    return Ok(Vec::new());
                }
            }

            self.expand_forward(
                reader,
                pred.endnode(),
                &pred,
                predindex,
                false,
                &*pc,
                &mut tc,
                mode_costing,
                &forward_time_info,
            );
        }
    }

    /// The costing of `mode`; public transit is the (possibly taken out) transit costing.
    fn costing_of<'a>(
        mode_costing: &'a ModeCosting,
        tc: &'a TransitCosting<'_>,
        mode: TravelMode,
    ) -> Option<&'a dyn DynamicCost> {
        if mode == TravelMode::PublicTransit {
            Some(tc.get())
        } else {
            mode_costing.get(mode.0 as usize)?.as_deref()
        }
    }

    /// `ExpandForward`
    #[allow(clippy::too_many_arguments)]
    fn expand_forward(
        &mut self,
        reader: &GraphReader,
        node: GraphId,
        pred: &MMEdgeLabel,
        pred_idx: u32,
        from_transition: bool,
        pc: &dyn DynamicCost,
        tc: &mut TransitCosting<'_>,
        mode_costing: &ModeCosting,
        time_info: &TimeInfo,
    ) -> bool {
        let Some(tile) = reader.get_graph_tile(node) else {
            return false;
        };
        let nodeinfo: NodeInfo = tile.nodes()[node.id() as usize];

        if nodeinfo.node_type() == NodeType::MultiUseTransitPlatform
            || nodeinfo.node_type() == NodeType::TransitStation
        {
            if !self.processed_tiles.contains(&tile.id().tileid()) {
                tc.add_to_exclude_list(&tile);
                self.processed_tiles.insert(tile.id().tileid());
            }
            if tc.get().is_excluded_node(&tile, &nodeinfo) {
                return false;
            }
        }

        let offset_time = if from_transition {
            *time_info
        } else {
            time_info.forward(pred.cost().secs, nodeinfo.timezone() as i32, None)
        };

        // default transfer penalty at a stop (if not the same trip and block)
        let mut transfer_cost = tc.get().default_transfer_cost();

        self.mode = pred.mode();
        let mut has_transit = pred.has_transit();
        let mut prior_stop = pred.prior_stopid();
        let mut operator_id = pred.transit_operator();
        if nodeinfo.node_type() == NodeType::MultiUseTransitPlatform {
            // transfer penalty when changing stations
            if self.mode == TravelMode::Pedestrian && prior_stop.is_valid() && has_transit {
                transfer_cost = tc.get().transfer_cost();
            }

            // C++ discards the offset TimeInfo returned here, so the transfer time is never
            // added to the local time
            if self.mode == TravelMode::Pedestrian && !from_transition {
                let _ = offset_time.forward(transfer_cost.secs, nodeinfo.timezone() as i32, None);
            }

            prior_stop = node;

            // the date comes from the transit tiles' creation date
            if !self.date_set {
                self.date = datetime::days_from_pivot_date(datetime::get_formatted_date(
                    &self.origin_date_time,
                ));
                self.dow = datetime::day_of_week_mask(&self.origin_date_time);
                let date_created = tile.header().date_created();
                if self.date < date_created {
                    self.date_before_tile = true;
                } else {
                    self.day = self.date - date_created;
                }
                self.date_set = true;
            }
        }

        // mode changes happen only at transit stops (bike share and parking are disabled)
        let mut mode_change = false;

        let mut edgeid = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        let mut es = self.edgestatus.get_ptr(edgeid, &tile, 0);
        let first = nodeinfo.edge_index() as usize;
        for i in 0..nodeinfo.edge_count() as usize {
            if i > 0 {
                edgeid.increment();
                es.increment();
            }
            let directededge = &tile.directed_edges()[first + i];
            let status = self.edgestatus.at(es);
            // skip shortcuts and permanently labeled edges
            if directededge.is_shortcut() || status.set() == EdgeSet::Permanent {
                continue;
            }

            let mut newcost = *pred.cost();
            let mut walking_distance = pred.walking_distance();
            let path_dist = pred.path_distance() + directededge.length();

            // transit edges are not checked against pedestrian access: having a transit edge
            // means the stop was walked to
            let mut tripid: u32 = 0;
            let mut blockid: u32 = 0;
            let mut restriction_idx: u8 = u8::MAX;
            let mut destonly_restriction_mask: u8 = 0;
            let dest_cost = self.destinations.get(&edgeid.value).copied();
            let is_dest = dest_cost.is_some();
            if directededge.is_transit_line() {
                if !tc.get().allowed(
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
                if tc.get().is_excluded_edge(&tile, directededge) {
                    continue;
                }

                let wheelchair = tc.get().wheelchair();
                let bicycle = tc.get().bicycle();
                let mut departure = get_next_departure(
                    &tile,
                    directededge.lineid(),
                    offset_time.day_seconds(),
                    self.day,
                    self.dow,
                    self.date_before_tile,
                    wheelchair,
                    bicycle,
                );

                let Some(mut dep) = departure else {
                    // no departures along this edge
                    continue;
                };
                mode_change = self.mode == TravelMode::Pedestrian;

                tripid = dep.tripid();
                blockid = dep.blockid();
                has_transit = true;

                // staying on the same trip or block costs nothing extra
                if tripid == pred.tripid() || (blockid != 0 && blockid == pred.blockid()) {
                    operator_id = pred.transit_operator();
                } else {
                    if pred.tripid() > 0 {
                        // an in-station transfer: allow 30 seconds and take a later departure
                        // when this one cannot be made
                        if offset_time.day_seconds() + 30 > dep.departure_time() {
                            departure = get_next_departure(
                                &tile,
                                directededge.lineid(),
                                offset_time.day_seconds() + 30,
                                self.day,
                                self.dow,
                                self.date_before_tile,
                                wheelchair,
                                bicycle,
                            );
                            match departure {
                                Some(d) => dep = d,
                                None => continue,
                            }
                        }
                    }

                    operator_id =
                        get_transit_operator_id(&tile, dep.routeindex(), &mut self.operators);

                    // operator change or transfer penalty
                    if pred.transit_operator() > 0 && pred.transit_operator() != operator_id {
                        newcost.cost += 300.0;
                    } else {
                        newcost.cost += transfer_cost.cost;
                    }
                }

                self.mode = TravelMode::PublicTransit;
                newcost += tc
                    .get()
                    // cannot fail: a departure is given
                    .edge_cost_transit(directededge, Some(&dep), offset_time.day_seconds())
                    .unwrap_or_default();
            } else {
                // off transit only transit connections or transit edges connect
                if self.mode == TravelMode::PublicTransit {
                    // disembark and reset the walking distance
                    self.mode = TravelMode::Pedestrian;
                    walking_distance = 0;
                    mode_change = true;
                } else {
                    walking_distance += directededge.length();

                    // no going from one transit connection straight to another at a stop
                    // (entering a station and leaving without taking transit)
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

            // mode changes cost nothing (the wait is the cost of entering a transit line)
            let mut transition_cost = Cost::default();
            if !mode_change && let Some(costing) = Self::costing_of(mode_costing, tc, self.mode) {
                transition_cost =
                    costing.transition_cost(directededge, &nodeinfo, pred, &tile, reader, false);
            }
            newcost += transition_cost;

            if let Some(dc) = dest_cost {
                newcost -= dc;
            }

            // no transit connections when transit is disabled, nor re-entering the prior
            // station
            if directededge.use_type() == Use::PlatformConnection
                && (self.disable_transit || directededge.endnode() == pred.prior_stopid())
            {
                continue;
            }

            // maximum transfer walking distance
            if directededge.use_type() == Use::PlatformConnection
                && pred.prior_stopid().is_valid()
                && walking_distance > self.max_transfer_distance
            {
                continue;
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
                        path_dist,
                        walking_distance,
                        tripid,
                        blockid,
                        transition_cost,
                        restriction_idx,
                    );
                }
                continue;
            }

            // destination edges have a zero heuristic
            let mut dist = 0.0f32;
            let mut sortcost = newcost.cost;
            if !is_dest {
                let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
                    continue;
                };
                let endnode = &endtile.nodes()[directededge.endnode().id() as usize];
                dist = self
                    .astarheuristic
                    .get_distance(&endnode.latlng(endtile.header().base_ll()));
                sortcost += self.astarheuristic.get_from_distance(dist);
            }

            let idx = self.edgelabels.len() as u32;
            *self.edgestatus.at_mut(es) = EdgeStatusInfo::new(EdgeSet::Temporary, idx);
            self.edgelabels.push(QueueLabel(MMEdgeLabel::new(
                pred_idx,
                edgeid,
                directededge,
                newcost,
                sortcost,
                dist,
                self.mode,
                path_dist,
                walking_distance,
                tripid,
                prior_stop,
                blockid,
                operator_id,
                has_transit,
                transition_cost,
                K_INVALID_RESTRICTION,
                0,
                false,
            )));
            self.adjacencylist.add(&self.edgelabels, idx);
        }

        if !from_transition && nodeinfo.transition_count() > 0 {
            let start = nodeinfo.transition_index() as usize;
            for i in start..start + nodeinfo.transition_count() as usize {
                let trans = tile.transitions()[i];
                self.expand_forward(
                    reader,
                    trans.endnode(),
                    pred,
                    pred_idx,
                    true,
                    pc,
                    tc,
                    mode_costing,
                    &offset_time,
                );
            }
        }
        false
    }

    /// `SetOrigin`
    fn set_origin(
        &mut self,
        reader: &GraphReader,
        origin: &mut Location,
        destination: &Location,
        costing: &dyn DynamicCost,
    ) {
        let has_other_edges = correlated_edges(origin).iter().any(|e| !e.end_node);

        let mut closest_tz: Option<u32> = None;
        let edges = correlated_edges(origin).to_vec();
        for edge in &edges {
            // at a node: skip inbound edges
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
            let directededge = &tile.directed_edges()[edgeid.id() as usize];

            let Some(endtile) = reader.get_graph_tile(directededge.endnode()) else {
                continue;
            };

            let nodeinfo = &endtile.nodes()[directededge.endnode().id() as usize];
            let mut cost = costing.edge_cost(directededge, edgeid, &tile)
                * (1.0f32 - edge.percent_along as f32);
            let mut dist = self
                .astarheuristic
                .get_distance(&nodeinfo.latlng(endtile.header().base_ll()));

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
                        let dest_cost = costing.edge_cost(dest_diredge, edgeid, &tile)
                            * (1.0f32 - destination_edge.percent_along as f32);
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

            let sortcost = cost.cost + self.astarheuristic.get_from_distance(dist);

            // the origin: invalid predecessor, status not set (keeps trivial oneway paths)
            let d = (directededge.length() as f32 * (1.0f32 - edge.percent_along as f32)) as u32;
            let mut edge_label = MMEdgeLabel::new(
                K_INVALID_LABEL,
                edgeid,
                directededge,
                cost,
                sortcost,
                dist,
                self.mode,
                d,
                d,
                0,
                GraphId::default(),
                0,
                0,
                false,
                Cost::default(),
                K_INVALID_RESTRICTION,
                0,
                false,
            );
            edge_label.set_origin();

            let idx = self.edgelabels.len() as u32;
            self.edgelabels.push(QueueLabel(edge_label));
            self.adjacencylist.add(&self.edgelabels, idx);
        }

        if let Some(tz) = closest_tz
            && origin.date_time == "current"
        {
            origin.date_time =
                datetime::iso_date_time(datetime::get_tz_db().from_index(tz as usize));
        }
    }

    /// `SetDestination`: returns the density of the last destination edge's tile.
    fn set_destination(
        &mut self,
        reader: &GraphReader,
        dest: &Location,
        costing: &dyn DynamicCost,
    ) -> u32 {
        let has_other_edges = correlated_edges(dest).iter().any(|e| !e.begin_node);

        let mut density = 0;
        for edge in correlated_edges(dest) {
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

            // the cost of the remainder of the edge, subtracted when the edge is reached,
            // plus the location's score
            let Some(tile) = reader.get_graph_tile(edgeid) else {
                continue;
            };
            let dest_diredge = &tile.directed_edges()[edgeid.id() as usize];
            let mut c = costing.edge_cost(dest_diredge, edgeid, &tile)
                * (1.0f32 - edge.percent_along as f32);
            c.cost += edge.distance as f32;
            self.destinations.insert(edge.graph_id, c);

            density = tile.header().density();
        }
        density
    }

    /// `ExpandFromNode`: the Dijkstra step of [`Self::can_reach_destination`].
    #[allow(clippy::too_many_arguments)]
    fn expand_from_node(
        &self,
        reader: &GraphReader,
        node: GraphId,
        pred: &EdgeLabel,
        pred_idx: u32,
        costing: &dyn DynamicCost,
        edgestatus: &mut EdgeStatus,
        edgelabels: &mut Vec<QueueLabel<EdgeLabel>>,
        adjlist: &mut DoubleBucketQueue,
        from_transition: bool,
    ) -> bool {
        let Some(tile) = reader.get_graph_tile(node) else {
            return false;
        };
        let nodeinfo = &tile.nodes()[node.id() as usize];
        if !costing.allowed_node(nodeinfo) {
            return false;
        }

        // reached a transit stop
        if nodeinfo.node_type() == NodeType::MultiUseTransitPlatform {
            return true;
        }

        let mut edgeid = GraphId::new(node.tileid(), node.level(), nodeinfo.edge_index());
        let mut es = edgestatus.get_ptr(edgeid, &tile, 0);
        let first = nodeinfo.edge_index() as usize;
        for i in 0..nodeinfo.edge_count() as usize {
            if i > 0 {
                edgeid.increment();
                es.increment();
            }
            let directededge = &tile.directed_edges()[first + i];
            let status = edgestatus.at(es);
            let mut restriction_idx: u8 = u8::MAX;
            let mut destonly_restriction_mask: u8 = 0;
            if status.set() == EdgeSet::Permanent
                || !costing.allowed(
                    directededge,
                    pred,
                    &tile,
                    edgeid,
                    0,
                    0,
                    &mut restriction_idx,
                    &mut destonly_restriction_mask,
                    None,
                )
            {
                continue;
            }

            let transition_cost =
                costing.transition_cost(directededge, nodeinfo, pred, &tile, reader, false);
            let newcost =
                *pred.cost() + costing.edge_cost(directededge, edgeid, &tile) + transition_cost;
            let walking_distance = pred.path_distance() + directededge.length();

            if status.set() == EdgeSet::Temporary {
                let idx = status.index();
                if newcost.cost < edgelabels[idx as usize].cost().cost {
                    adjlist.decrease(edgelabels, idx, newcost.cost);
                    edgelabels[idx as usize].update(
                        pred_idx,
                        newcost,
                        newcost.cost,
                        walking_distance,
                        restriction_idx,
                    );
                }
                continue;
            }

            let idx = edgelabels.len() as u32;
            edgelabels.push(QueueLabel(EdgeLabel::new(
                pred_idx,
                edgeid,
                directededge,
                newcost,
                newcost.cost,
                self.mode,
                walking_distance,
                K_INVALID_RESTRICTION,
                false,
                false,
                InternalTurn::NoTurn,
                0,
                false,
                false,
                0,
            )));
            *edgestatus.at_mut(es) = EdgeStatusInfo::new(EdgeSet::Temporary, idx);
            adjlist.add(edgelabels, idx);
        }

        if !from_transition && nodeinfo.transition_count() > 0 {
            let start = nodeinfo.transition_index() as usize;
            for i in start..start + nodeinfo.transition_count() as usize {
                let trans = tile.transitions()[i];
                self.expand_from_node(
                    reader,
                    trans.endnode(),
                    pred,
                    pred_idx,
                    costing,
                    edgestatus,
                    edgelabels,
                    adjlist,
                    true,
                );
            }
        }
        false
    }

    /// `CanReachDestination`: is a transit stop within walking distance of the destination?
    /// Expands forward from the opposing destination edges (pedestrian access is assumed the
    /// same in both directions).
    fn can_reach_destination(
        &mut self,
        destination: &Location,
        reader: &GraphReader,
        dest_mode: TravelMode,
        costing: &dyn DynamicCost,
    ) -> bool {
        self.mode = dest_mode;

        let mut edgestatus = EdgeStatus::new();
        let mut edgelabels: Vec<QueueLabel<EdgeLabel>> = Vec::new();

        let bucketsize = costing.unit_size();
        let Ok(mut adjlist) =
            DoubleBucketQueue::new(0.0, (K_BUCKET_COUNT * bucketsize) as f32, bucketsize)
        else {
            return false;
        };

        let mut label_idx: u32 = 0;
        for edge in correlated_edges(destination) {
            let ratio = 1.0f32 - edge.percent_along as f32;
            let id = GraphId::from_value(edge.graph_id);
            let oppedge = reader.get_opposing_edge_id(id, &mut None);

            let edgeid = GraphId::from_value(edge.graph_id);
            if costing.base().avoid_as_destination_edge(edgeid, ratio) {
                continue;
            }

            let Some(tile) = reader.get_graph_tile(oppedge) else {
                continue;
            };
            let Some(diredge) = tile.directed_edges().get(oppedge.id() as usize) else {
                continue;
            };
            let length = (diredge.length() as f32 * ratio) as u32;
            let cost = costing.edge_cost(diredge, edgeid, &tile) * ratio;
            // the transition cost is set by the update once a path to this label is found
            edgelabels.push(QueueLabel(EdgeLabel::new(
                K_INVALID_LABEL,
                oppedge,
                diredge,
                cost,
                cost.cost,
                self.mode,
                length,
                K_INVALID_RESTRICTION,
                false,
                false,
                InternalTurn::NoTurn,
                0,
                false,
                false,
                0,
            )));
            adjlist.add(&edgelabels, label_idx);
            edgestatus.set(oppedge, EdgeSet::Temporary, label_idx, &tile, 0);
            label_idx += 1;
        }

        // until a transit stop is found or the queue is exhausted
        loop {
            let predindex = adjlist.pop(&edgelabels);
            if predindex == K_INVALID_LABEL {
                return false;
            }
            let pred = edgelabels[predindex as usize].0;
            let _ = edgestatus.update(pred.edgeid(), EdgeSet::Permanent, 0);

            if self.expand_from_node(
                reader,
                pred.endnode(),
                &pred,
                predindex,
                costing,
                &mut edgestatus,
                &mut edgelabels,
                &mut adjlist,
                false,
            ) {
                return true;
            }
        }
    }

    /// `FormPath`
    fn form_path(&mut self, dest: u32) -> Vec<PathInfo> {
        tracing::debug!("path_cost::{}", self.edgelabels[dest as usize].cost().cost);
        tracing::debug!("path_iterations::{}", self.edgelabels.len());

        let mut path = Vec::new();
        let mut edgelabel_index = dest;
        while edgelabel_index != K_INVALID_LABEL {
            let edgelabel = &self.edgelabels[edgelabel_index as usize];
            path.push(PathInfo::with_all(
                edgelabel.mode(),
                *edgelabel.cost(),
                edgelabel.edgeid(),
                edgelabel.tripid(),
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
        path
    }
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;
    use baldr::graph_tile_header::VALHALLA_VERSION;
    use baldr::transit::{TransitRoute, TransitSchedule};
    use baldr::{GraphTileHeader, TransitType};

    /// A tile with only departures, one route (operator "op") and two schedules: 0 valid on
    /// day 0, 1 valid on no day.
    fn transit_tile(departures: &[TransitDeparture]) -> GraphTile {
        let id = GraphId::new(0, 3, 0);
        let mut textlist = vec![0u8];
        textlist.extend_from_slice(b"op\0");
        while !textlist.len().is_multiple_of(8) {
            textlist.push(0);
        }
        let route = TransitRoute::new(TransitType::Bus, 0, 1, 0, 0, 0, 0, 0, 0, 0).unwrap();
        let schedules = [
            TransitSchedule::new(1, 0, 10).unwrap(),
            TransitSchedule::new(0, 0, 10).unwrap(),
        ];
        let mut h = GraphTileHeader::default();
        h.set_graphid(id);
        h.set_version(VALHALLA_VERSION);
        h.set_departurecount(departures.len() as u32).unwrap();
        h.set_routecount(1).unwrap();
        h.set_schedulecount(2).unwrap();
        let body = 272 + departures.len() * 24 + 40 + 2 * 16;
        let b = body as u32;
        h.set_complex_restriction_forward_offset(b);
        h.set_complex_restriction_reverse_offset(b);
        h.set_edgeinfo_offset(b);
        h.set_textlist_offset(b);
        let end = b + textlist.len() as u32;
        h.set_lane_connectivity_offset(end);
        h.set_end_offset(end);
        let mut buf = bytemuck::bytes_of(&h).to_vec();
        buf.extend_from_slice(bytemuck::cast_slice(departures));
        buf.extend_from_slice(bytemuck::bytes_of(&route));
        buf.extend_from_slice(bytemuck::cast_slice(&schedules));
        buf.extend_from_slice(&textlist);
        GraphTile::new(id, bytes::Bytes::from(buf)).unwrap()
    }

    fn fixed(lineid: u32, tripid: u32, time: u32, schedule: u32) -> TransitDeparture {
        TransitDeparture::new_fixed(lineid, tripid, 0, 0, 0, time, 600, schedule, false, false)
            .unwrap()
    }

    #[test]
    fn next_departure_fixed_and_frequency() {
        let freq =
            TransitDeparture::new_frequency(2, 20, 0, 0, 0, 3600, 7200, 900, 300, 0, true, false)
                .unwrap();
        let tile = transit_tile(&[
            fixed(1, 10, 1000, 1),
            fixed(1, 11, 2000, 0),
            fixed(1, 12, 3000, 0),
            freq,
        ]);
        // the first departure at or after the time whose schedule is valid
        let d = get_next_departure(&tile, 1, 900, 0, 0, false, false, false).unwrap();
        assert_eq!((d.tripid(), d.departure_time()), (11, 2000));
        let d = get_next_departure(&tile, 1, 2001, 0, 0, false, false, false).unwrap();
        assert_eq!(d.tripid(), 12);
        assert!(get_next_departure(&tile, 1, 3001, 0, 0, false, false, false).is_none());
        // frequency based: advanced to the next run
        let d = get_next_departure(&tile, 2, 4000, 0, 0, false, false, false).unwrap();
        assert_eq!(d.departure_time(), 4500);
        assert_eq!(d.tripid(), 20);
        assert!(get_next_departure(&tile, 2, 7100, 0, 0, false, false, false).is_none());
        // wheelchair / bicycle requirements
        assert!(get_next_departure(&tile, 1, 900, 0, 0, false, true, false).is_none());
        assert!(get_next_departure(&tile, 2, 4000, 0, 0, false, false, true).is_none());
        // unknown line
        assert!(get_next_departure(&tile, 3, 0, 0, 0, false, false, false).is_none());
    }

    #[test]
    fn transit_operator_ids() {
        let tile = transit_tile(&[fixed(1, 10, 1000, 0)]);
        let mut operators = HashMap::new();
        assert_eq!(get_transit_operator_id(&tile, 0, &mut operators), 1);
        assert_eq!(get_transit_operator_id(&tile, 0, &mut operators), 1);
        assert_eq!(operators.len(), 1);
        // out of range route
        assert_eq!(get_transit_operator_id(&tile, 5, &mut operators), 0);
    }
}

impl PathAlgorithm for MultiModalPathAlgorithm {
    fn base(&self) -> &PathAlgorithmBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut PathAlgorithmBase {
        &mut self.base
    }

    fn name(&self) -> &'static str {
        "Multimodal"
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
        self.base.has_ferry = false;
    }

    /// See the module docs: with shared costings the pedestrian costing must already allow
    /// transit connections and transit filters are not applied; prefer
    /// [`MultiModalPathAlgorithm::get_best_path_mut`].
    fn get_best_path(
        &mut self,
        origin: &mut Location,
        destination: &mut Location,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        mode: TravelMode,
        options: &Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let tc: &dyn DynamicCost = &**mode_cost(mode_costing, TravelMode::PublicTransit)?;
        self.search(
            origin,
            destination,
            reader,
            mode_costing,
            TransitCosting::Shared(tc),
            mode,
            options,
        )
    }
}
