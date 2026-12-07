//! Port of `src/thor/trace_route_action.cc`: turns a GPS trace into trip legs, by edge walking
//! (`edge_walk`), map matching (`map_snap`) or edge walking with a map matching fallback.
//!
//! Map matching itself is meili's: `parse_measurements` creates the request's matcher from the
//! worker's `MapMatcherFactory` and collects the trace measurements.

use std::collections::HashMap;
use std::time::Instant;

use baldr::GraphId;
use errors::ValhallaError;
use graph_reader::GraphTilePtr;
use midgard::PointLL;
use proto::options::{Action, Format, HasAlternates};
use proto::{Api, Location, Options, PathEdge, ShapeMatch, TripLeg, TripRoute};

use meili::{EdgeSegment, MatchResult, MatchResults, Measurement};

use loki::pbf::LocationExt;

use crate::map_matcher::{MapMatcher, MatchedPath};
use crate::pathalgorithm::{PathInfo, correlation_mut, std_exception};
use crate::route_matcher::RouteMatcher;
use crate::triplegbuilder::{EdgeTrimmingInfo, TripLegBuilder};
use crate::worker::{ThorWorker, attributes_controller};

type EdgeTrimming = HashMap<usize, (EdgeTrimmingInfo, EdgeTrimmingInfo)>;

/// `(normalized score, raw score, match results)` of each top-k map match.
pub type MapMatchResult = (f32, f32, Vec<MatchResult>);

/// The raw score position in [`MapMatchResult`] (`kRawScoreIndex`).
const K_RAW_SCORE_INDEX: usize = 1;

/// `add_path_edge`: makes `edge_id` the only candidate of the location.
fn add_path_edge(
    l: &mut Location,
    edge_id: GraphId,
    percent_along: f64,
    ll: PointLL,
    distance: f64,
) {
    let c = correlation_mut(l);
    c.edges.clear();
    c.edges.push(PathEdge {
        graph_id: edge_id.value,
        percent_along: f64::from(percent_along as f32),
        ll: Some(proto::LatLng {
            has_lat: Some(proto::lat_lng::HasLat::Lat(ll.lat())),
            has_lng: Some(proto::lat_lng::HasLng::Lng(ll.lng())),
        }),
        distance: f64::from(distance as f32),
        ..Default::default()
    });
}

/// Builds a leg between shape points `o` and `d` (which may be the same point).
#[allow(clippy::too_many_arguments)]
fn build_leg(
    worker: &ThorWorker,
    options: &mut Options,
    path: &[PathInfo],
    o: usize,
    d: usize,
    leg: &mut TripLeg,
    algorithm: &str,
    edge_trimming: &EdgeTrimming,
) -> Result<(), ValhallaError> {
    let opts = options.clone();
    let algorithms = [algorithm.to_string()];
    if o == d {
        // the C++ passes the same location as origin and destination
        let mut dest = options.shape[d].clone();
        let mut origin = options.shape[o].clone();
        TripLegBuilder::build(
            &opts,
            &worker.controller,
            &worker.reader,
            &worker.mode_costing,
            path,
            &mut origin,
            &mut dest,
            leg,
            &algorithms,
            worker.interrupt.as_ref(),
            edge_trimming,
            &[],
        )?;
        options.shape[o] = dest;
        return Ok(());
    }
    let (lo, hi) = options.shape.split_at_mut(o.max(d));
    let (origin, dest) = if o < d {
        (&mut lo[o], &mut hi[0])
    } else {
        (&mut hi[0], &mut lo[d])
    };
    TripLegBuilder::build(
        &opts,
        &worker.controller,
        &worker.reader,
        &worker.mode_costing,
        path,
        origin,
        dest,
        leg,
        &algorithms,
        worker.interrupt.as_ref(),
        edge_trimming,
        &[],
    )
}

impl ThorWorker {
    /// `trace_route`: the trip legs of a trace.
    ///
    /// # Errors
    /// `443` when edge walking fails, `442` when map matching fails, `400` for an invalid
    /// `shape_match`.
    pub fn trace_route(&mut self, request: &mut Api) -> Result<(), ValhallaError> {
        let start = Instant::now();
        let r = self.trace_route_impl(request);
        Self::record_latency(request, start);
        r
    }

    fn trace_route_impl(&mut self, request: &mut Api) -> Result<(), ValhallaError> {
        Self::adjust_locations(request);
        self.parse_costing(request)?;
        self.parse_measurements(request)?;
        // a copy of the options as a backup for a fallback
        let options = request.options.clone().unwrap_or_default();
        self.controller = attributes_controller(&options);

        let shape_match_name = ShapeMatch::try_from(options.shape_match)
            .map_or_else(|_| String::new(), |s| s.as_str_name().to_string());
        match ShapeMatch::try_from(options.shape_match) {
            Ok(ShapeMatch::EdgeWalk) => {
                if self.route_match(request).is_err() {
                    return Err(ValhallaError::new(
                        443,
                        &format!(
                            "{shape_match_name} algorithm failed to find exact route match.  Try \
                             using shape_match:'walk_or_snap' to fallback to map-matching \
                             algorithm"
                        ),
                    ));
                }
            }
            Ok(ShapeMatch::MapSnap) => match self.map_match(request) {
                Ok(_) => {}
                Err(e) if e.code != 499 => return Err(e),
                Err(_) => return Err(ValhallaError::from_code(442)),
            },
            Ok(ShapeMatch::WalkOrSnap) => {
                if self.route_match(request).is_err() {
                    tracing::warn!(
                        "{shape_match_name} algorithm failed to find exact route match; Falling \
                         back to map_match..."
                    );
                    *request = Api::default();
                    request.options = Some(options);
                    match self.map_match(request) {
                        Ok(_) => {}
                        Err(e) if e.code != 499 => return Err(e),
                        Err(_) => return Err(ValhallaError::from_code(442)),
                    }
                }
            }
            Err(_) => return Err(ValhallaError::new(400, "Invalid shape_match value")),
        }
        Ok(())
    }

    /// `parse_measurements`: creates the request's map matcher and appends the shape points to
    /// the trace as measurements.
    ///
    /// # Errors
    /// The factory's errors (C++ rethrows `std::invalid_argument` as `std::runtime_error`, both
    /// 499 here); `424` for a measurement with a negative accuracy or radius.
    pub fn parse_measurements(&mut self, request: &Api) -> Result<(), ValhallaError> {
        let options = request.options.clone().unwrap_or_default();
        let matcher = self.matcher_factory.create(&options)?;
        let gps_accuracy = matcher.config().emission_cost.gps_accuracy_meters;
        let search_radius = matcher.config().candidate_search.search_radius_meters;
        self.matcher = Some(matcher);
        for pt in &options.shape {
            let measurement = Measurement::new(
                loki::pbf::to_ll(pt),
                if pt.has_accuracy_case() {
                    pt.accuracy() as f32
                } else {
                    gps_accuracy
                },
                if pt.has_radius_case() {
                    pt.radius() as f32
                } else {
                    search_radius
                },
                pt.time(),
                meili::pbf::location_type(pt),
            )
            .map_err(|_| ValhallaError::from_code(424))?;
            self.trace.push(measurement);
        }
        Ok(())
    }

    /// `route_match`: trip legs by "edge walking" the shape of a prior Valhalla route.
    ///
    /// # Errors
    /// When the walk fails (the C++ throws `std::exception{}`), and trip leg building errors.
    pub fn route_match(&mut self, request: &mut Api) -> Result<(), ValhallaError> {
        let mut options = request.options.take().unwrap_or_default();
        let mut legs: Vec<Vec<PathInfo>> = Vec::new();
        let use_timestamps = options.use_timestamps;
        let walked = RouteMatcher::form_path(
            &self.mode_costing,
            self.mode,
            &*self.reader,
            &mut options,
            use_timestamps,
            false,
            &mut legs,
        );
        let r = match walked {
            Ok(true) => self.route_match_legs(request, &mut options, &legs),
            Ok(false) => Err(std_exception("std::exception")),
            Err(e) => Err(e),
        };
        request.options = Some(options);
        r
    }

    fn route_match_legs(
        &mut self,
        request: &mut Api,
        options: &mut Options,
        legs: &[Vec<PathInfo>],
    ) -> Result<(), ValhallaError> {
        let mut origin = 0usize;
        let last = options.shape.len().saturating_sub(1);
        for pleg in legs {
            let dest = (origin + 1..options.shape.len())
                .find(|&i| {
                    let l = &options.shape[i];
                    l.r#type == proto::location::Type::KBreak as i32
                        || l.r#type == proto::location::Type::KBreakThrough as i32
                        || i == last
                })
                .ok_or_else(|| std_exception("No destination for the edge walk leg"))?;
            let trip = request.trip.get_or_insert_with(Default::default);
            trip.routes.push(TripRoute::default());
            let route = trip.routes.last_mut().expect("route was just added");
            route.legs.push(TripLeg::default());
            let leg = route.legs.last_mut().expect("leg was just added");
            build_leg(
                self,
                options,
                pleg,
                origin,
                dest,
                leg,
                "edge_walk",
                &HashMap::new(),
            )?;
            origin = dest;
        }
        Ok(())
    }

    /// `map_match`: the top-k map matches of the trace, with their trip legs (trace_route) or
    /// trace (trace_attributes).
    ///
    /// # Errors
    /// Matching and leg building errors; a match without segments is a runtime error.
    pub fn map_match(&mut self, request: &mut Api) -> Result<Vec<MapMatchResult>, ValhallaError> {
        let interrupt = self.reader_interrupt();
        let Some(matcher) = self.matcher.as_mut() else {
            return Err(std_exception("No map matcher for the request"));
        };
        matcher.set_interrupt(interrupt);
        if self.trace.is_empty() {
            return Ok(Vec::new());
        }

        let mut options = request.options.take().unwrap_or_default();
        let alternates = match options.has_alternates {
            Some(HasAlternates::Alternates(a)) => a,
            None => 0,
        };
        let topk = if options.action == Action::TraceAttributes as i32 {
            alternates + 1
        } else {
            1
        };
        let topk_match_results = match matcher.offline_match(&self.trace, topk) {
            Ok(r) => r,
            Err(e) => {
                request.options = Some(options);
                return Err(self.meili_error(e));
            }
        };

        let r = self.map_match_results(request, &mut options, topk_match_results);
        request.options = Some(options);
        r
    }

    fn map_match_results(
        &mut self,
        request: &mut Api,
        options: &mut Options,
        topk_match_results: Vec<MatchResults>,
    ) -> Result<Vec<MapMatchResult>, ValhallaError> {
        let mut map_match_results: Vec<MapMatchResult> = Vec::new();
        for mut result in topk_match_results {
            if result.segments.is_empty() {
                return Err(std_exception("std::exception"));
            }

            let paths = MapMatcher::form_path(
                &self.reader,
                &result.results,
                &result.segments,
                &self.mode_costing,
                self.mode,
                options,
            )?;

            if options.action == Action::TraceRoute as i32 && options.format == Format::Osrm as i32
            {
                let mut tile: Option<GraphTilePtr> = None;
                for (i, m) in result.results.iter().enumerate() {
                    if !m.edgeid.is_valid() {
                        continue;
                    }
                    self.reader.get_graph_tile_reuse(m.edgeid, &mut tile);
                    let names = self.reader.edgeinfo_names(m.edgeid).unwrap_or_default();
                    let c = correlation_mut(&mut options.shape[i]);
                    c.edges.push(PathEdge {
                        ll: Some(proto::LatLng {
                            has_lat: Some(proto::lat_lng::HasLat::Lat(m.lnglat.lat())),
                            has_lng: Some(proto::lat_lng::HasLng::Lng(m.lnglat.lng())),
                        }),
                        names,
                        ..Default::default()
                    });

                    if !m.has_state() {
                        continue;
                    }
                    let count = self.matcher.as_ref().map_or(0, |matcher| {
                        matcher
                            .state_container()
                            .state(m.stateid)
                            .candidate()
                            .correlation
                            .as_ref()
                            .map_or(0, |c| c.edges.len())
                    });
                    for _ in 1..count {
                        c.edges.push(PathEdge::default());
                    }
                }
            }

            if options.action == Action::TraceAttributes as i32 {
                self.build_trace(
                    &paths,
                    &result.segments,
                    &mut result.results,
                    options,
                    request,
                )?;
            } else {
                // trace_route can return multiple trip paths
                self.build_route(&paths, &result.segments, &result.results, options, request)?;
            }

            let normalized = if map_match_results.is_empty() {
                1.0
            } else {
                let front = &map_match_results[0];
                debug_assert_eq!(K_RAW_SCORE_INDEX, 1);
                front.1 / result.score
            };
            map_match_results.push((normalized, result.score, result.results));
        }
        Ok(map_match_results)
    }

    /// `build_trace`: one trip leg over all the matched paths (trace_attributes).
    ///
    /// # Errors
    /// `442` without paths; leg building errors.
    pub fn build_trace(
        &self,
        paths: &[MatchedPath],
        segments: &[EdgeSegment],
        match_results: &mut [MatchResult],
        options: &mut Options,
        request: &mut Api,
    ) -> Result<(), ValhallaError> {
        if paths.is_empty() || paths[0].1.is_empty() {
            return Err(ValhallaError::from_code(442));
        }

        let mut edge_trimming: EdgeTrimming = HashMap::new();
        let mut last_id = GraphId::default();
        let mut edge_index = usize::MAX;
        let mut prev_path_had_discontinuity = false;
        for path in paths {
            let last_segment = &segments[*path.1.last().expect("checked non empty")];
            let mut path_starts = true;
            for &si in &path.1 {
                let segment = &segments[si];
                if last_id != segment.edgeid || (path_starts && prev_path_had_discontinuity) {
                    edge_index = edge_index.wrapping_add(1);
                }
                let mut low = if segment.first_match_idx >= 0 {
                    segment.first_match_idx
                } else {
                    segment.last_match_idx
                };
                let high = if segment.last_match_idx >= 0 {
                    segment.last_match_idx
                } else {
                    segment.first_match_idx
                };
                while low >= 0 && low <= high {
                    if match_results[low as usize].edgeid == segment.edgeid {
                        match_results[low as usize].edge_index = edge_index;
                    }
                    low += 1;
                }
                last_id = segment.edgeid;
                path_starts = false;
            }

            let first_segment = &segments[path.1[0]];
            let first_match = &match_results[first_segment.first_match_idx as usize];
            if first_match.ends_discontinuity || prev_path_had_discontinuity {
                edge_trimming.insert(
                    first_match.edge_index,
                    (
                        EdgeTrimmingInfo {
                            trim: true,
                            vertex: first_match.lnglat,
                            distance_along: f64::from(first_match.distance_along as f32),
                        },
                        EdgeTrimmingInfo {
                            trim: false,
                            vertex: PointLL::default(),
                            distance_along: 1.0,
                        },
                    ),
                );
            }

            let last_match = &match_results[last_segment.last_match_idx as usize];
            if last_match.begins_discontinuity || last_segment.discontinuity {
                edge_trimming.entry(last_match.edge_index).or_default().1 = EdgeTrimmingInfo {
                    trim: true,
                    vertex: last_match.lnglat,
                    distance_along: f64::from(last_match.distance_along as f32),
                };
            }

            prev_path_had_discontinuity = last_segment.discontinuity;
        }

        let mut path_edges: Vec<PathInfo> = Vec::with_capacity(edge_index.wrapping_add(1));
        prev_path_had_discontinuity = false;
        for path in paths {
            let merge_last_edge = !path_edges.is_empty()
                && path_edges[path_edges.len() - 1].edgeid == path.0[0].edgeid
                && !prev_path_had_discontinuity;
            let first_inserted_idx = path_edges.len();
            path_edges.extend_from_slice(&path.0[usize::from(merge_last_edge)..]);
            if prev_path_had_discontinuity && !merge_last_edge {
                path_edges[first_inserted_idx].is_disconnected = true;
            }
            prev_path_had_discontinuity =
                segments[*path.1.last().expect("checked non empty")].discontinuity;
        }

        let origin_segment = &segments[paths[0].1[0]];
        let origin_idx = origin_segment.first_match_idx as usize;
        let last_path = &paths[paths.len() - 1];
        let dest_segment = &segments[*last_path.1.last().expect("checked non empty")];
        let dest_idx = dest_segment.last_match_idx as usize;
        let origin_match = match_results[origin_idx];
        let dest_match = match_results[dest_idx];

        add_path_edge(
            &mut options.shape[origin_idx],
            origin_segment.edgeid,
            origin_segment.source,
            origin_match.lnglat,
            origin_match.distance_from,
        );
        add_path_edge(
            &mut options.shape[dest_idx],
            dest_segment.edgeid,
            dest_segment.target,
            dest_match.lnglat,
            dest_match.distance_from,
        );

        let trip = request.trip.get_or_insert_with(Default::default);
        trip.routes.push(TripRoute::default());
        let route = trip.routes.last_mut().expect("route was just added");
        route.legs.push(TripLeg::default());
        let leg = route.legs.last_mut().expect("leg was just added");
        build_leg(
            self,
            options,
            &path_edges,
            origin_idx,
            dest_idx,
            leg,
            "map_snap",
            &edge_trimming,
        )
    }

    /// `build_route`: trip legs of the matched paths, a new route after each discontinuity
    /// (trace_route).
    ///
    /// # Errors
    /// Leg building errors.
    pub fn build_route(
        &self,
        paths: &[MatchedPath],
        segments: &[EdgeSegment],
        match_results: &[MatchResult],
        options: &mut Options,
        request: &mut Api,
    ) -> Result<(), ValhallaError> {
        let mut way_point_index: u32 = 0;
        let mut route: Option<usize> = None;
        let mut route_index: u32 = 0;
        let mut edge_trimming: EdgeTrimming = HashMap::new();
        let trip = request.trip.get_or_insert_with(Default::default);
        for path in paths {
            let r = if let Some(r) = route {
                r
            } else {
                trip.routes.push(TripRoute::default());
                way_point_index = 0;
                let r = trip.routes.len() - 1;
                route = Some(r);
                r
            };

            let origin_segment = &segments[path.1[0]];
            let origin_match_idx = origin_segment.first_match_idx;
            let dest_segment = &segments[*path.1.last().expect("paths have segments")];
            let dest_match_idx = dest_segment.last_match_idx;

            let mut i = origin_match_idx;
            while i <= dest_match_idx {
                let c = correlation_mut(&mut options.shape[i as usize]);
                c.route_index = route_index;
                c.waypoint_index = u32::MAX;
                i += 1;
            }

            correlation_mut(&mut options.shape[origin_match_idx as usize]).waypoint_index =
                way_point_index;
            way_point_index += 1;
            correlation_mut(&mut options.shape[dest_match_idx as usize]).waypoint_index =
                way_point_index;

            let origin_match = &match_results[origin_match_idx as usize];
            let dest_match = &match_results[dest_match_idx as usize];
            add_path_edge(
                &mut options.shape[origin_match_idx as usize],
                origin_segment.edgeid,
                origin_segment.source,
                origin_match.lnglat,
                origin_match.distance_from,
            );
            add_path_edge(
                &mut options.shape[dest_match_idx as usize],
                dest_segment.edgeid,
                dest_segment.target,
                dest_match.lnglat,
                dest_match.distance_from,
            );

            edge_trimming.clear();
            let n = path.1.len();
            for k in 0..n {
                let prev_segment = if k > 0 {
                    Some(&segments[path.1[k - 1]])
                } else {
                    None
                };
                let segment = &segments[path.1[k]];
                let next_segment = if k + 1 < n {
                    Some(&segments[path.1[k + 1]])
                } else {
                    None
                };

                if let Some(prev) = prev_segment
                    && prev.edgeid != segment.edgeid
                    && (prev.target as f32) < 1.0
                    && segment.first_match_idx > -1
                    && (segment.first_match_idx as usize) < match_results.len()
                {
                    edge_trimming.entry(k).or_default().0 = EdgeTrimmingInfo {
                        trim: true,
                        vertex: match_results[segment.first_match_idx as usize].lnglat,
                        distance_along: segment.source,
                    };
                }
                if let Some(next) = next_segment
                    && segment.edgeid != next.edgeid
                    && (segment.target as f32) < 1.0
                    && segment.last_match_idx > -1
                    && (segment.last_match_idx as usize) < match_results.len()
                {
                    edge_trimming.entry(k).or_default().1 = EdgeTrimmingInfo {
                        trim: true,
                        vertex: match_results[segment.last_match_idx as usize].lnglat,
                        distance_along: segment.target,
                    };
                }
            }

            trip.routes[r].legs.push(TripLeg::default());
            let leg = trip.routes[r].legs.last_mut().expect("leg was just added");
            build_leg(
                self,
                options,
                &path.0,
                origin_match_idx as usize,
                dest_match_idx as usize,
                leg,
                "map_snap",
                &edge_trimming,
            )?;

            if dest_segment.discontinuity {
                route_index += 1;
                route = None;
            }
        }
        Ok(())
    }
}
