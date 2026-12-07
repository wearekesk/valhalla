//! Port of `src/thor/route_action.cc`: algorithm selection, multi-pass searches and stitching of
//! the legs between through/via/break locations into trip legs.

use std::collections::HashMap;
use std::time::Instant;

use baldr::GraphId;
use baldr::datetime::offset_date;
use errors::ValhallaError;
use graph_reader::GraphTilePtr;
use midgard::PointLL;
use proto::location::Type as LocationType;
use proto::options::{DateTimeType, HasAlternates};
use proto::{Api, Location, PathEdge, Trip, TripLeg, TripRoute};

use crate::pathalgorithm::{
    ExpansionType, PathInfo, correlated_edges, correlation_mut, latlng_lat, latlng_lng,
    std_exception,
};
use crate::triplegbuilder::{EdgeTrimmingInfo, TripLegBuilder};
use crate::worker::{
    PathAlgorithmKind, ThorWorker, add_warning, attributes_controller, check_hierarchy_limits,
    costing_mut, minimum_reachability, request_costing_options,
};

/// Threshold (meters) for running a second pass pedestrian route with adjusted A*: the second
/// pass can take excessive time for longer paths.
const K_PEDESTRIAN_MULTIPASS_THRESHOLD: f32 = 50000.0;

type EdgeTrimming = HashMap<usize, (EdgeTrimmingInfo, EdgeTrimmingInfo)>;

/// `intermediate_loc_edge_trimming`: if the paths meet at a location along an edge (not at a
/// node), tells the trip leg builder how to cut the two edges there. Returns whether the
/// location is at a node.
fn intermediate_loc_edge_trimming(
    loc: &mut Location,
    in_edge: GraphId,
    out_edge: GraphId,
    edge_trimming: &mut EdgeTrimming,
    path_index: usize,
    arrive_by: bool,
) -> bool {
    let edges = correlated_edges(loc);
    let in_pe = edges.iter().find(|e| e.graph_id == in_edge.value).cloned();
    let out_pe = edges.iter().find(|e| e.graph_id == out_edge.value).cloned();

    let (Some(in_pe), Some(out_pe)) = (in_pe, out_pe) else {
        tracing::warn!("Could not find connecting edges within the intermediate loc edge trimming");
        return false;
    };

    // Just set the edge index on the location for now then in triplegbuilder set to the shape
    // index
    correlation_mut(loc).leg_shape_index = (path_index + usize::from(arrive_by)) as u32;
    // If the intermediate point is at a node we dont need to trim the edge
    if in_pe.begin_node || in_pe.end_node || out_pe.begin_node || out_pe.end_node {
        // In this case we won't add a duplicate edge so we cant increment for arrive by
        correlation_mut(loc).leg_shape_index = path_index as u32;
        return true;
    }

    // Both edges meeting at the location are cut there (with the location's lat/lon); the
    // distance along tells the trip leg builder where.
    let ll = in_pe.ll.unwrap_or_default();
    let snap_ll = PointLL::new(latlng_lng(&ll), latlng_lat(&ll));
    let dist_along = in_pe.percent_along;

    // Cut the first edges end off back to where the location lands along it
    let key = path_index + usize::from(arrive_by);
    let second = EdgeTrimmingInfo {
        trim: true,
        vertex: snap_ll,
        distance_along: dist_along,
    };
    edge_trimming
        .entry(key)
        .and_modify(|v| v.1 = second)
        .or_insert_with(|| {
            (
                EdgeTrimmingInfo {
                    trim: false,
                    vertex: PointLL::default(),
                    distance_along: 0.0,
                },
                second,
            )
        });

    // Use the distance along of the edge exiting the location: for a u-turn at a via onto the
    // opposing edge the distance along is inverted.
    let dist_along = out_pe.percent_along;

    // Cut the second edges beginning off up to where the location lands along it
    let key = path_index + usize::from(!arrive_by);
    let first = EdgeTrimmingInfo {
        trim: true,
        vertex: snap_ll,
        distance_along: dist_along,
    };
    edge_trimming
        .entry(key)
        .and_modify(|v| v.0 = first)
        .or_insert_with(|| {
            (
                first,
                EdgeTrimmingInfo {
                    trim: false,
                    vertex: PointLL::default(),
                    distance_along: 1.0,
                },
            )
        });

    false
}

fn is_through_point(l: &Location) -> bool {
    l.r#type == LocationType::KThrough as i32 || l.r#type == LocationType::KBreakThrough as i32
}

fn is_break_point(l: &Location) -> bool {
    l.r#type == LocationType::KBreak as i32 || l.r#type == LocationType::KBreakThrough as i32
}

fn is_highly_reachable(loc: &Location, edge: &PathEdge) -> bool {
    let (inbound, outbound) = minimum_reachability(loc);
    edge.inbound_reach as u32 >= inbound && edge.outbound_reach as u32 >= outbound
}

/// `remove_path_edges`: drops the candidates (regular and filtered) matching `pred`, keeping
/// the order of the rest (`std::remove_if`).
fn remove_path_edges(loc: &mut Location, pred: impl Fn(&PathEdge) -> bool) {
    let c = correlation_mut(loc);
    c.edges.retain(|e| !pred(e));
    c.filtered_edges.retain(|e| !pred(e));
}

fn options_alternates(options: &proto::Options) -> u32 {
    match options.has_alternates {
        Some(HasAlternates::Alternates(a)) => a,
        None => 0,
    }
}

fn location_ll(l: &Location) -> PointLL {
    let ll = l.ll.unwrap_or_default();
    PointLL::new(latlng_lng(&ll), latlng_lat(&ll))
}

impl ThorWorker {
    /// `centroid`: one route from each location to the point where their expansions meet.
    ///
    /// # Errors
    /// Costing errors and the errors of the expansion and of trip leg building.
    pub fn centroid(&mut self, request: &mut Api) -> Result<(), ValhallaError> {
        let start = Instant::now();
        let r = self.centroid_impl(request);
        Self::record_latency(request, start);
        r
    }

    fn centroid_impl(&mut self, request: &mut Api) -> Result<(), ValhallaError> {
        Self::adjust_locations(request);
        self.controller = attributes_controller(&request.options.clone().unwrap_or_default());
        self.parse_costing(request)?;
        let mut destination = Location::default();

        // get all the routes
        let paths = self.centroid_gen.expand(
            ExpansionType::Forward,
            request,
            &self.reader,
            &mut self.mode_costing,
            self.mode,
            &mut destination,
        )?;

        // serialize path information of each route into protobuf route objects
        let options = request.options.clone().unwrap_or_default();
        let algorithms = ["centroid".to_string()];
        for (i, path) in paths.iter().enumerate() {
            // the centroid could be either direction of the edge so here we set which it was by id
            let mut dest = destination.clone();
            let last = path
                .last()
                .ok_or_else(|| std_exception("Empty centroid path"))?;
            correlation_mut(&mut dest).edges[0].graph_id = last.edgeid.value;

            // actually build the route object
            let trip = request.trip.get_or_insert_with(Trip::default);
            trip.routes.push(TripRoute {
                legs: vec![TripLeg::default()],
                ..Default::default()
            });
            let leg = &mut trip.routes.last_mut().expect("route was just added").legs[0];
            let origin = &mut request
                .options
                .get_or_insert_with(Default::default)
                .locations[i];
            TripLegBuilder::build(
                &options,
                &self.controller,
                &self.reader,
                &self.mode_costing,
                path,
                origin,
                &mut dest,
                leg,
                &algorithms,
                self.interrupt.as_ref(),
                &HashMap::new(),
                &[],
            )?;
        }
        Ok(())
    }

    /// `route`: the trip legs between the request locations.
    ///
    /// # Errors
    /// `442` when no route is found, and the errors of the path algorithms.
    pub fn route(&mut self, request: &mut Api) -> Result<(), ValhallaError> {
        let start = Instant::now();
        let r = self.route_impl(request);
        Self::record_latency(request, start);
        r
    }

    fn route_impl(&mut self, request: &mut Api) -> Result<(), ValhallaError> {
        Self::adjust_locations(request);
        let options = request.options.clone().unwrap_or_default();
        self.controller = attributes_controller(&options);

        let costing = self.parse_costing(request)?;

        // get all the legs
        if options.date_time_type == DateTimeType::ArriveBy as i32 {
            self.path_arrive_by(request, &costing)
        } else {
            self.path_depart_at(request, &costing)
        }
    }

    /// `get_path_algorithm`: the algorithm for one pair of locations.
    pub fn get_path_algorithm(
        &mut self,
        routetype: &str,
        origin: &Location,
        destination: &Location,
        request: &mut Api,
    ) -> PathAlgorithmKind {
        // make sure they are all cancelable
        let interrupt = self.interrupt.clone();
        for kind in [
            PathAlgorithmKind::MultiModalTransit,
            PathAlgorithmKind::TimeDepForward,
            PathAlgorithmKind::TimeDepReverse,
            PathAlgorithmKind::BidirectionalAStar,
            PathAlgorithmKind::MultimodalAStar,
        ] {
            self.algorithm_mut(kind).set_interrupt(interrupt.clone());
        }

        // Have to use multimodal for transit based routing
        if routetype == "multimodal" || routetype == "transit" {
            return PathAlgorithmKind::MultiModalTransit;
        }

        if routetype == "auto_pedestrian" {
            return PathAlgorithmKind::MultimodalAStar;
        }

        // Have to use bike share station algorithm
        if routetype == "bikeshare" {
            return PathAlgorithmKind::MultimodalAStar;
        }

        let (date_time_type, prioritize_bidirectional) =
            request.options.as_ref().map_or((0, false), |o| {
                (o.date_time_type, o.prioritize_bidirectional)
            });
        let invariant = date_time_type == DateTimeType::Invariant as i32;

        // If the origin has date_time set use timedep_forward method if the distance between
        // location is below some maximum distance.
        if !origin.date_time.is_empty() && !invariant && !prioritize_bidirectional {
            let ll1 = location_ll(origin);
            let ll2 = location_ll(destination);
            if (ll1.distance(&ll2) as f32) < self.max_timedep_distance {
                return PathAlgorithmKind::TimeDepForward;
            }
            add_warning(request, 402);
        }

        // If the destination has date_time set use timedep_reverse method if the distance
        // between location is below some maximum distance.
        if !destination.date_time.is_empty() && !invariant {
            let ll1 = location_ll(origin);
            let ll2 = location_ll(destination);
            if (ll1.distance(&ll2) as f32) < self.max_timedep_distance {
                return PathAlgorithmKind::TimeDepReverse;
            }
            add_warning(request, 214);
        }

        // Use A* if any origin and destination edges are the same or are connected - otherwise
        // use bidirectional A*. Bidirectional A* does not handle trivial cases with oneways and
        // has issues when cost of origin or destination edge is high.
        for edge1 in correlated_edges(origin) {
            for edge2 in correlated_edges(destination) {
                let same_graph_id = edge1.graph_id == edge2.graph_id;
                let are_connected = self.reader.are_edges_connected(
                    GraphId::from_value(edge1.graph_id),
                    GraphId::from_value(edge2.graph_id),
                );
                if same_graph_id || are_connected {
                    return PathAlgorithmKind::TimeDepForward;
                }
            }
        }

        // No other special cases we land on bidirectional a*
        PathAlgorithmKind::BidirectionalAStar
    }

    /// `get_path`: runs the algorithm, and a second pass with relaxed limits (and the
    /// candidates filtered on the first pass) when it fails or a pedestrian path has a ferry.
    pub fn get_path(
        &mut self,
        kind: PathAlgorithmKind,
        origin: &mut Location,
        destination: &mut Location,
        costing: &str,
        request: &mut Api,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let options = request.options.clone().unwrap_or_default();
        let is_bidir = kind == PathAlgorithmKind::BidirectionalAStar;

        // If bidirectional A* disable use of destination-only edges on the first pass. If there
        // is a failure, we allow them on the second pass. Other path algorithms can use
        // destination-only edges on the first pass.
        {
            let cost = self.costing_mut()?;
            cost.set_allow_destination_only(!is_bidir);
            cost.set_pass(0);
        }
        let reader = std::sync::Arc::clone(&self.reader);
        let paths = self.run_algorithm(kind, origin, destination, &reader, &options)?;

        // Check if we should run a second pass pedestrian route with different A* (to look for
        // better routes where a ferry is taken)
        let mut ped_second_pass = false;
        if !paths.is_empty() && costing == "pedestrian" && self.algorithm_mut(kind).has_ferry() {
            // DO NOT run a second pass on long routes due to performance issues
            let d = location_ll(origin).distance(&location_ll(destination)) as f32;
            if d < K_PEDESTRIAN_MULTIPASS_THRESHOLD {
                ped_second_pass = true;
            }
        }

        // If path is not found try again with relaxed limits (if allowed). Use less aggressive
        // hierarchy transition limits, and retry with more candidate edges (add those filtered
        // by heading on first pass).
        let allow_multi_pass = self.costing_mut()?.allow_multi_pass();
        if (paths.is_empty() || ped_second_pass) && allow_multi_pass {
            add_warning(request, 401);
            // add filtered edges to candidate edges for origin and destination
            for loc in [&mut *origin, &mut *destination] {
                let c = correlation_mut(loc);
                let filtered = c.filtered_edges.clone();
                c.edges.extend(filtered);
            }

            self.algorithm_mut(kind).clear();
            {
                let cost = self.costing_mut()?;
                cost.set_pass(1);
                cost.base_mut().relax_hierarchy_limits(is_bidir);
                cost.set_allow_destination_only(true);
            }
            self.algorithm_mut(kind).set_not_thru_pruning(false);
            // Get the best path. Return if not empty (else return the original path)
            let relaxed_paths = self.run_algorithm(kind, origin, destination, &reader, &options)?;
            if !relaxed_paths.is_empty() {
                return Ok(relaxed_paths);
            }
        }

        Ok(paths)
    }

    /// `path_algorithm->GetBestPath(...)`. The transit search modifies the costings while it
    /// runs, so it gets them mutably.
    fn run_algorithm(
        &mut self,
        kind: PathAlgorithmKind,
        origin: &mut Location,
        destination: &mut Location,
        reader: &graph_reader::GraphReader,
        options: &proto::Options,
    ) -> Result<Vec<Vec<PathInfo>>, ValhallaError> {
        let mode = self.mode;
        if kind == PathAlgorithmKind::MultiModalTransit {
            return self.multi_modal_transit.get_best_path_mut(
                origin,
                destination,
                reader,
                &mut self.mode_costing,
                mode,
                options,
            );
        }
        let mode_costing = &self.mode_costing;
        let alg: &mut dyn crate::pathalgorithm::PathAlgorithm = match kind {
            PathAlgorithmKind::MultiModalTransit => &mut self.multi_modal_transit,
            PathAlgorithmKind::TimeDepForward => &mut self.timedep_forward,
            PathAlgorithmKind::TimeDepReverse => &mut self.timedep_reverse,
            PathAlgorithmKind::BidirectionalAStar => &mut self.bidir_astar,
            PathAlgorithmKind::MultimodalAStar => &mut self.multimodal_astar,
        };
        alg.get_best_path(origin, destination, reader, mode_costing, mode, options)
    }

    /// Selects the algorithm for a pair of locations and checks/sets its hierarchy limits.
    #[allow(clippy::fn_params_excessive_bools)]
    fn prepare_algorithm(
        &mut self,
        costing: &str,
        origin: &Location,
        destination: &Location,
        api: &mut Api,
        hierarchy_limits_bidir: &mut [proto::HierarchyLimits],
        hierarchy_limits_unidir: &mut [proto::HierarchyLimits],
        used: &mut (bool, bool),
        add_hierarchy_limits_warning: &mut bool,
        costing_options: &proto::costing::Options,
    ) -> Result<PathAlgorithmKind, ValhallaError> {
        let kind = self.get_path_algorithm(costing, origin, destination, api);
        self.algorithm_mut(kind).clear();

        // once we know which algorithm will be used, set the hierarchy limits accordingly
        let is_bidir = kind == PathAlgorithmKind::BidirectionalAStar;
        let hierarchy_limits = if is_bidir {
            hierarchy_limits_bidir
        } else {
            hierarchy_limits_unidir
        };

        // only check hierarchy limits if not already done for the current algorithm
        let already = if is_bidir { used.0 } else { used.1 };
        let config = if is_bidir {
            self.hierarchy_limits_config_bidirectional_astar.clone()
        } else {
            self.hierarchy_limits_config_astar.clone()
        };
        let allow = self.allow_hierarchy_limits_modifications;
        let warn = if already {
            false
        } else {
            let cost = costing_mut(&mut self.mode_costing, self.mode)?;
            let use_limits = cost.base().use_hierarchy_limits();
            check_hierarchy_limits(
                hierarchy_limits,
                cost,
                costing_options,
                &config,
                allow,
                use_limits,
            )
        };
        *add_hierarchy_limits_warning = warn || *add_hierarchy_limits_warning;

        // ..and mark hierarchy limits for this algorithm as checked
        if is_bidir {
            used.0 = true;
        } else {
            used.1 = true;
        }
        self.costing_mut()?
            .base_mut()
            .set_hierarchy_limits(hierarchy_limits.to_vec());
        Ok(kind)
    }

    /// `path_arrive_by`: routes the location pairs from the last to the first.
    pub fn path_arrive_by(&mut self, api: &mut Api, costing: &str) -> Result<(), ValhallaError> {
        let options = api.options.clone().unwrap_or_default();
        let costing_options = request_costing_options(&options);
        let alternates = options_alternates(&options);
        let mut route: Option<usize> = None;
        let mut first_edge = GraphId::default();
        let mut edge_trimming: EdgeTrimming = HashMap::new();
        let mut path: Vec<PathInfo> = Vec::new();
        let mut algorithms: Vec<String> = Vec::new();
        let mut trip = api.trip.take().unwrap_or_default();
        trip.routes.reserve(alternates as usize + 1);

        let mut tile: Option<GraphTilePtr> = None;

        // the user provided hierarchy limits, one for each path algorithm because we may use
        // them interchangeably
        let base_limits = self.costing_mut()?.base().hierarchy_limits().to_vec();
        let mut hierarchy_limits_bidir = base_limits.clone();
        let mut hierarchy_limits_unidir = base_limits;
        let mut used = (false, false);
        let mut add_hierarchy_limits_warning = false;

        let mut correlated = options.locations.clone();
        let mut allow_retry = true;
        let n = correlated.len();
        let last_index = n.saturating_sub(1) as u32;

        // For each pair of locations, from the end (origin index runs n-2 .. 0)
        let mut origin_idx = n.wrapping_sub(2);
        while origin_idx < n {
            let mut destination_idx = origin_idx + 1;
            let ok = 'leg: {
                let kind = self.prepare_algorithm(
                    costing,
                    &correlated[origin_idx],
                    &correlated[destination_idx],
                    api,
                    &mut hierarchy_limits_bidir,
                    &mut hierarchy_limits_unidir,
                    &mut used,
                    &mut add_hierarchy_limits_warning,
                    &costing_options,
                )?;
                let name = self.algorithm_mut(kind).name().to_string();
                tracing::info!("algorithm::{name}");
                algorithms.push(name);

                // If we are continuing through a location we need to make sure we only allow
                // the edge that was used previously (avoid u-turns)
                if is_through_point(&correlated[destination_idx]) && first_edge.is_valid() {
                    let fe = first_edge.value;
                    remove_path_edges(&mut correlated[destination_idx], |e| e.graph_id != fe);
                }

                // Get best path and keep it
                let (lo, hi) = correlated.split_at_mut(destination_idx);
                let origin = &mut lo[origin_idx];
                let destination = &mut hi[0];
                let temp_paths = self.get_path(kind, origin, destination, costing, api)?;
                if temp_paths.is_empty() {
                    break 'leg false;
                }
                for mut temp_path in temp_paths {
                    let out_tz = self
                        .reader
                        .get_timezone_from_edge(temp_path[temp_path.len() - 1].edgeid, &mut tile);
                    let in_tz = self
                        .reader
                        .get_timezone_from_edge(temp_path[0].edgeid, &mut tile);

                    {
                        let (lo, hi) = correlated.split_at_mut(destination_idx);
                        let origin = &mut lo[origin_idx];
                        let destination = &mut hi[0];
                        // add the timezone info if destination is the last location, and add
                        // the waiting_secs of the final destination's datetime, so we output the
                        // departing time at intermediate locations, not the arrival time
                        if crate::pathalgorithm::correlation(destination).original_index
                            == last_index
                            && (in_tz != 0 || out_tz != 0)
                        {
                            let destination_dt = offset_date(
                                &destination.date_time,
                                out_tz,
                                out_tz,
                                destination.waiting_secs,
                            );
                            destination.date_time = destination_dt.date_time;
                            destination.time_zone_offset = destination_dt.time_zone_offset;
                            destination.time_zone_name = destination_dt.time_zone_name;
                        }

                        // back propagate time information
                        if !destination.date_time.is_empty() {
                            let origin_dt = offset_date(
                                &destination.date_time,
                                out_tz,
                                in_tz,
                                -temp_path[temp_path.len() - 1].elapsed_cost.secs,
                            );
                            origin.date_time = origin_dt.date_time;
                            origin.time_zone_offset = origin_dt.time_zone_offset;
                            origin.time_zone_name = origin_dt.time_zone_name;
                        }
                    }

                    first_edge = temp_path[0].edgeid;
                    std::mem::swap(&mut temp_path, &mut path); // so we can append to path

                    // Merge through legs by updating the time and splicing the lists
                    if !temp_path.is_empty() {
                        let offset = path[path.len() - 1].elapsed_cost;
                        let distance_offset = path[path.len() - 1].path_distance;
                        // path_distance is not correct across the board after this
                        for i in &mut temp_path {
                            i.elapsed_cost += offset;
                            i.path_distance += distance_offset;
                        }

                        // store where along the edge the legs were stitched so the trip leg
                        // builder can cut the shape there
                        let at_node = intermediate_loc_edge_trimming(
                            &mut correlated[destination_idx],
                            path[path.len() - 1].edgeid,
                            temp_path[0].edgeid,
                            &mut edge_trimming,
                            temp_path.len(),
                            true,
                        );

                        // Connects via the same edge so we only need it once
                        if path[path.len() - 1].edgeid == temp_path[0].edgeid && at_node {
                            path.pop();
                        }

                        path.extend_from_slice(&temp_path);
                    }

                    // Build trip path for this leg and add to the result if this location is a
                    // BREAK or if this is the last location
                    if is_break_point(&correlated[origin_idx]) {
                        // Move destination back to the last break
                        let mut intermediates: Vec<Location> = Vec::new();
                        while !is_break_point(&correlated[destination_idx]) {
                            let d = &mut correlated[destination_idx];
                            let lsi = crate::pathalgorithm::correlation(d).leg_shape_index;
                            correlation_mut(d).leg_shape_index =
                                (path.len() as u32).wrapping_sub(lsi);
                            intermediates.push(d.clone());
                            destination_idx += 1;
                        }

                        // flip the intermediate loc indices because we built them backwards
                        let path_len = path.len();
                        edge_trimming = edge_trimming
                            .drain()
                            .map(|(k, v)| (path_len.wrapping_sub(k), v))
                            .collect();

                        // Form output information based on path edges
                        if trip.routes.is_empty() || alternates > 0 {
                            trip.routes.push(TripRoute::default());
                            route = Some(trip.routes.len() - 1);
                        }
                        let r = route.expect("a route was added");
                        trip.routes[r].legs.push(proto::TripLeg::default());
                        let leg_idx = trip.routes[r].legs.len() - 1;
                        let (lo, hi) = correlated.split_at_mut(destination_idx);
                        let origin = &mut lo[origin_idx];
                        let destination = &mut hi[0];
                        TripLegBuilder::build(
                            &options,
                            &self.controller,
                            &self.reader,
                            &self.mode_costing,
                            &path,
                            origin,
                            destination,
                            &mut trip.routes[r].legs[leg_idx],
                            &algorithms,
                            self.interrupt.as_ref(),
                            &edge_trimming,
                            &intermediates,
                        )?;

                        // advance the time for the next destination (i.e. algo origin) by the
                        // waiting_secs of this origin (i.e. algo destination)
                        if origin.waiting_secs != 0.0 && !origin.date_time.is_empty() {
                            let origin_dt =
                                offset_date(&origin.date_time, in_tz, in_tz, -origin.waiting_secs);
                            origin.date_time = origin_dt.date_time;
                            origin.time_zone_offset = origin_dt.time_zone_offset;
                            origin.time_zone_name = origin_dt.time_zone_name;
                        }
                        path.clear();
                        edge_trimming.clear();
                    }
                }

                // if we just made a leg that means we are done recording which algorithms were
                // used
                if path.is_empty() {
                    algorithms.clear();
                }
                true
            };

            if !ok {
                let destination_idx = origin_idx + 1;
                // if routing failed because an intermediate waypoint was snapped to a low
                // reachability road we leave only high reachability candidates and retry
                if allow_retry
                    && destination_idx != n - 1
                    && is_through_point(&correlated[destination_idx])
                    && !correlated_edges(&correlated[destination_idx]).is_empty()
                    && !is_highly_reachable(
                        &correlated[destination_idx],
                        &correlated_edges(&correlated[destination_idx])[0],
                    )
                {
                    allow_retry = false;
                    correlated.clone_from(&options.locations);
                    Self::keep_highly_reachable(&mut correlated)?;
                    // reset the state of all the legs and start over
                    route = None;
                    first_edge = GraphId::default();
                    edge_trimming.clear();
                    path.clear();
                    algorithms.clear();
                    trip.routes.clear();
                    origin_idx = n.wrapping_sub(2);
                    continue;
                }
                api.trip = Some(trip);
                return Err(ValhallaError::from_code(442));
            }
            origin_idx = origin_idx.wrapping_sub(1);
        }

        // maybe warn if we needed to change user provided hierarchy limits
        if add_hierarchy_limits_warning {
            add_warning(
                api,
                if self.allow_hierarchy_limits_modifications {
                    210
                } else {
                    209
                },
            );
        }
        // Reverse the legs because protobuf only has adding to the end
        if let Some(r) = route {
            trip.routes[r].legs.reverse();
        }
        api.trip = Some(trip);
        // assign changed locations
        api.options.get_or_insert_with(Default::default).locations = correlated;
        Ok(())
    }

    /// For each intermediate waypoint removes candidates with low reachability.
    fn keep_highly_reachable(correlated: &mut [Location]) -> Result<(), ValhallaError> {
        let n = correlated.len();
        if n < 2 {
            return Ok(());
        }
        for loc in &mut correlated[1..n - 1] {
            let l = loc.clone();
            remove_path_edges(loc, |e| !is_highly_reachable(&l, e));
            // it doesn't make sense to continue if there are no more path edges
            if correlated_edges(loc).is_empty() {
                return Err(ValhallaError::from_code(442));
            }
        }
        Ok(())
    }

    /// `path_depart_at`: routes the location pairs from the first to the last.
    pub fn path_depart_at(&mut self, api: &mut Api, costing: &str) -> Result<(), ValhallaError> {
        let options = api.options.clone().unwrap_or_default();
        let costing_options = request_costing_options(&options);
        let alternates = options_alternates(&options);
        let mut route: Option<usize> = None;
        let mut last_edge = GraphId::default();
        let mut edge_trimming: EdgeTrimming = HashMap::new();
        let mut path: Vec<PathInfo> = Vec::new();
        let mut algorithms: Vec<String> = Vec::new();
        let mut trip: Trip = api.trip.take().unwrap_or_default();
        trip.routes.reserve(alternates as usize + 1);

        let base_limits = self.costing_mut()?.base().hierarchy_limits().to_vec();
        let mut hierarchy_limits_bidir = base_limits.clone();
        let mut hierarchy_limits_unidir = base_limits;
        let mut used = (false, false);
        let mut add_hierarchy_limits_warning = false;

        let mut tile: Option<GraphTilePtr> = None;
        let mut correlated = options.locations.clone();
        let mut allow_retry = true;
        let n = correlated.len();
        let invariant = options.date_time_type == DateTimeType::Invariant as i32;

        // For each pair of locations
        let mut destination_idx = 1usize;
        while destination_idx < n {
            let mut origin_idx = destination_idx - 1;
            let ok = 'leg: {
                let kind = self.prepare_algorithm(
                    costing,
                    &correlated[origin_idx],
                    &correlated[destination_idx],
                    api,
                    &mut hierarchy_limits_bidir,
                    &mut hierarchy_limits_unidir,
                    &mut used,
                    &mut add_hierarchy_limits_warning,
                    &costing_options,
                )?;
                let name = self.algorithm_mut(kind).name().to_string();
                tracing::info!("algorithm::{name}");
                algorithms.push(name);

                // If we are continuing through a location we need to make sure we only allow
                // the edge that was used previously (avoid u-turns)
                if is_through_point(&correlated[origin_idx]) && last_edge.is_valid() {
                    let le = last_edge.value;
                    remove_path_edges(&mut correlated[origin_idx], |e| e.graph_id != le);
                }

                // Get best path and keep it
                let (lo, hi) = correlated.split_at_mut(destination_idx);
                let temp_paths =
                    self.get_path(kind, &mut lo[origin_idx], &mut hi[0], costing, api)?;
                if temp_paths.is_empty() {
                    break 'leg false;
                }

                for mut temp_path in temp_paths {
                    let in_tz = self
                        .reader
                        .get_timezone_from_edge(temp_path[0].edgeid, &mut tile);
                    let out_tz = self
                        .reader
                        .get_timezone_from_edge(temp_path[temp_path.len() - 1].edgeid, &mut tile);
                    {
                        let (lo, hi) = correlated.split_at_mut(destination_idx);
                        let origin = &mut lo[origin_idx];
                        let destination = &mut hi[0];
                        if crate::pathalgorithm::correlation(origin).original_index == 0
                            && (in_tz != 0 || out_tz != 0)
                        {
                            let origin_dt = offset_date(&origin.date_time, in_tz, in_tz, 0.0);
                            origin.date_time = origin_dt.date_time;
                            origin.time_zone_offset = origin_dt.time_zone_offset;
                            origin.time_zone_name = origin_dt.time_zone_name;
                        }
                        // forward propagate time information
                        if !origin.date_time.is_empty() && (in_tz != 0 || out_tz != 0) {
                            let offset = if invariant {
                                0.0
                            } else {
                                temp_path[temp_path.len() - 1].elapsed_cost.secs
                                    + destination.waiting_secs
                            };
                            let destination_dt =
                                offset_date(&origin.date_time, in_tz, out_tz, offset);
                            destination.date_time = destination_dt.date_time;
                            destination.time_zone_offset = destination_dt.time_zone_offset;
                            destination.time_zone_name = destination_dt.time_zone_name;
                        }
                    }

                    last_edge = temp_path[temp_path.len() - 1].edgeid;

                    // Merge through legs by updating the time and splicing the lists
                    if path.is_empty() {
                        std::mem::swap(&mut path, &mut temp_path);
                    } else {
                        let offset = path[path.len() - 1].elapsed_cost;
                        let distance_offset = path[path.len() - 1].path_distance;
                        for i in &mut temp_path {
                            i.elapsed_cost += offset;
                            i.path_distance += distance_offset;
                        }

                        // store where along the edge the legs were stitched so the trip leg
                        // builder can cut the shape there
                        let at_node = intermediate_loc_edge_trimming(
                            &mut correlated[origin_idx],
                            path[path.len() - 1].edgeid,
                            temp_path[0].edgeid,
                            &mut edge_trimming,
                            path.len() - 1,
                            false,
                        );

                        // Connects via the same edge so we only need it once
                        if path[path.len() - 1].edgeid == temp_path[0].edgeid && at_node {
                            path.pop();
                        }

                        path.extend_from_slice(&temp_path);
                    }

                    // Build trip path for this leg and add to the result if this location is a
                    // BREAK or if this is the last location
                    if is_break_point(&correlated[destination_idx]) {
                        // Move origin back to the last break
                        while !is_break_point(&correlated[origin_idx]) {
                            origin_idx -= 1;
                        }

                        // Form output information based on path edges.
                        if trip.routes.is_empty() || alternates > 0 {
                            trip.routes.push(TripRoute::default());
                            route = Some(trip.routes.len() - 1);
                        }
                        let r = route.expect("a route was added");
                        trip.routes[r].legs.push(proto::TripLeg::default());
                        let leg_idx = trip.routes[r].legs.len() - 1;
                        let intermediates: Vec<Location> =
                            correlated[origin_idx + 1..destination_idx].to_vec();
                        let (lo, hi) = correlated.split_at_mut(destination_idx);
                        TripLegBuilder::build(
                            &options,
                            &self.controller,
                            &self.reader,
                            &self.mode_costing,
                            &path,
                            &mut lo[origin_idx],
                            &mut hi[0],
                            &mut trip.routes[r].legs[leg_idx],
                            &algorithms,
                            self.interrupt.as_ref(),
                            &edge_trimming,
                            &intermediates,
                        )?;

                        path.clear();
                        edge_trimming.clear();
                    }
                }

                // if we just made a leg that means we are done recording which algorithms were
                // used
                if path.is_empty() {
                    algorithms.clear();
                }
                true
            };

            if !ok {
                let origin_idx = destination_idx - 1;
                if allow_retry
                    && origin_idx != 0
                    && is_through_point(&correlated[origin_idx])
                    && !correlated_edges(&correlated[origin_idx]).is_empty()
                    && !is_highly_reachable(
                        &correlated[origin_idx],
                        &correlated_edges(&correlated[origin_idx])[0],
                    )
                {
                    allow_retry = false;
                    correlated.clone_from(&options.locations);
                    Self::keep_highly_reachable(&mut correlated)?;
                    // reset the state of all the legs and start over
                    route = None;
                    last_edge = GraphId::default();
                    edge_trimming.clear();
                    path.clear();
                    algorithms.clear();
                    trip.routes.clear();
                    destination_idx = 1;
                    continue;
                }
                api.trip = Some(trip);
                return Err(ValhallaError::from_code(442));
            }
            destination_idx += 1;
        }
        let _ = route;

        // maybe warn if we needed to change user provided hierarchy limits
        if add_hierarchy_limits_warning {
            add_warning(
                api,
                if self.allow_hierarchy_limits_modifications {
                    210
                } else {
                    209
                },
            );
        }

        api.trip = Some(trip);
        // assign changed locations
        api.options.get_or_insert_with(Default::default).locations = correlated;
        Ok(())
    }
}
