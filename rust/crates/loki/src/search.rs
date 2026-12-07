//! Port of `valhalla/loki/search.h` and `src/loki/search.cc`: correlating input locations to
//! graph edges by searching the edge bins of the local level closest first.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use baldr::{
    DirectedEdge, GraphId, GraphTile, K_CURRENT_FLOW_MASK, K_MAX_LEVEL, Use, get_offset_for_heading,
};
use proto::location::{PreferredSide, SideOfStreet, Type as LocationType};
use proto::path_edge::BoundingCircle;
use proto::{Location, PathEdge, SearchFilter};
use sif::CostPtr;
use sif::dynamic_cost::K_DISALLOW_SHORTCUT;

use crate::pbf::{
    LocationExt, SearchFilterExt, latlng, loc_ll, point_ll, search_filter as loc_search_filter,
};
use crate::reach::{DirectedReach, K_INBOUND, K_OUTBOUND, Reach};
use crate::street_name;
use graph_reader::{GraphReader, GraphTilePtr};
use midgard::constants::{K_METERS_PER_DEGREE_LAT, K_RAD_PER_DEG};
use midgard::tiles::ClosestFirstGenerator;
use midgard::util::{Projector, sqr, tangent_angle};
use midgard::{AABB2, DistanceApproximator, PointLL, Tiles};

const K_BINS_DIM: u16 = 5;

/// An edge info view: the tile and edge it is read from (`std::optional<EdgeInfo>`).
#[derive(Clone)]
struct EdgeInfoRef {
    tile: GraphTilePtr,
    edge: DirectedEdge,
}

impl EdgeInfoRef {
    fn shape(&self) -> Vec<PointLL> {
        self.tile
            .edgeinfo(&self.edge)
            .ok()
            .and_then(|ei| ei.shape().ok())
            .unwrap_or_default()
    }

    fn layer(&self) -> i8 {
        self.tile
            .edgeinfo(&self.edge)
            .ok()
            .and_then(|ei| ei.layer().ok())
            .unwrap_or(0)
    }

    fn names(&self) -> street_name::Names {
        self.tile
            .edgeinfo(&self.edge)
            .ok()
            .and_then(|ei| ei.get_names_with_tagged(false).ok())
            .unwrap_or_default()
    }
}

fn includes_level(tile: &GraphTile, edge: &DirectedEdge, level: f32) -> bool {
    tile.edgeinfo(edge)
        .ok()
        .and_then(|ei| ei.includes_level(level).ok())
        .unwrap_or(false)
}

fn is_closed(tile: &GraphTile, edge_id: GraphId) -> bool {
    tile.directededge(edge_id.id() as usize)
        .ok()
        .and_then(|e| tile.is_closed(e).ok())
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CircleInBbox {
    Outside,
    Inside,
    Intersects,
}

fn circle_intersects_bounds(center: &PointLL, radius_deg: f32, b: &AABB2<PointLL>) -> CircleInBbox {
    let r = f64::from(radius_deg);
    if center.lng() - r >= b.minx()
        && center.lng() + r <= b.maxx()
        && center.lat() - r >= b.miny()
        && center.lat() + r <= b.maxy()
    {
        return CircleInBbox::Inside;
    }
    let closest_x = b.minx().max(center.lng().min(b.maxx())) as f32;
    let closest_y = b.miny().max(center.lat().min(b.maxy())) as f32;
    let dx = (f64::from(closest_x) - center.lng()) as f32;
    let dy = (f64::from(closest_y) - center.lat()) as f32;
    let distance_squared = dx * dx + dy * dy;
    if distance_squared <= radius_deg * radius_deg {
        CircleInBbox::Intersects
    } else {
        CircleInBbox::Outside
    }
}

/// `search_filter`: whether the edge is excluded by the location's filter.
fn search_filter(
    edge: &DirectedEdge,
    edge_id: GraphId,
    costing: &CostPtr,
    tile: &GraphTile,
    filter: &SearchFilter,
) -> bool {
    // check if this edge matches any of the exclusion filters
    let road_class = u32::from(edge.classification().0);
    let min_road_class = filter.min_road_class() as u32;
    let max_road_class = filter.max_road_class() as u32;

    // min_ and max_road_class are integers where, by default, max_road_class is 0 and
    // min_road_class is 7. Roads outside of that range are rejected.
    (road_class > min_road_class || road_class < max_road_class)
        || (filter.exclude_tunnel && edge.tunnel())
        || (filter.exclude_bridge && edge.bridge())
        || (filter.exclude_toll && edge.toll())
        || (filter.exclude_ramp && (edge.use_type() == Use::Ramp))
        || (filter.exclude_ferry
            && (edge.use_type() == Use::Ferry || edge.use_type() == Use::RailFerry))
        || (filter.exclude_steps() && edge.use_type() == Use::Steps)
        || (filter.exclude_closures()
            && (costing.base().flow_mask & K_CURRENT_FLOW_MASK) != 0
            && is_closed(tile, edge_id))
        || (filter.level() != K_MAX_LEVEL && !includes_level(tile, edge, filter.level()))
        || (filter.exclude_restricted && !costing.meets_access_restrictions(edge, tile, edge_id))
}

fn side_filter(edge: &PathEdge, location: &Location, reader: &GraphReader) -> bool {
    // nothing to filter if you dont want to filter or if there is no side of street
    if edge.side_of_street == SideOfStreet::KNone as i32
        || location.preferred_side == PreferredSide::Either as i32
    {
        return false;
    }
    // need this for further checking of driving side and road class
    let mut tile = None;
    let Some(opp) = reader.get_opposing_edge(GraphId::from_value(edge.graph_id), &mut tile) else {
        return false;
    };
    // nothing to filter if it is a minor road
    let road_class = u32::from(opp.classification().0);
    if road_class > location.street_side_cutoff() as u32 {
        return false;
    }
    // need the driving side for this edge
    let Some(node) = reader.get_end_node(&opp, &mut tile) else {
        return false;
    };
    // the side you drive on
    let same = node.drive_on_right() == (edge.side_of_street == SideOfStreet::KRight as i32);
    same != (location.preferred_side == PreferredSide::Same as i32)
}

fn heading_filter(location: &Location, angle: f32) -> bool {
    // no heading means we filter nothing
    if !location.has_heading_case() {
        return false;
    }
    let h = location.heading() as f32;
    let tolerance = location.heading_tolerance() as f32;
    // the closest distance between two angles can be across 0 or between the two
    if h > angle {
        return (h - angle).min((360.0 - h) + angle) > tolerance;
    }
    (angle - h).min((360.0 - angle) + h) > tolerance
}

fn layer_filter(location: &Location, layer: i8) -> bool {
    // no layer - we do not filter
    if !location.has_preferred_layer_case() {
        return false;
    }
    location.preferred_layer() != i32::from(layer)
}

fn flip_side(side: i32) -> i32 {
    if side != SideOfStreet::KNone as i32 {
        return if side == SideOfStreet::KLeft as i32 {
            SideOfStreet::KRight as i32
        } else {
            SideOfStreet::KLeft as i32
        };
    }
    side
}

fn bounding_circle(circle: &(PointLL, u16)) -> BoundingCircle {
    BoundingCircle {
        radius: u32::from(circle.1),
        latlng: Some(latlng(&circle.0)),
    }
}

fn heading_offset(edge: &DirectedEdge) -> f32 {
    get_offset_for_heading(edge.classification(), edge.use_type())
}

/// `candidate_t`: the best point of an edge for a location.
#[derive(Clone)]
struct Candidate {
    sq_distance: f64,
    distance: f64,
    point: PointLL,
    index: usize,
    /// `std::pair<PointLL, uint16_t>`: the radius is truncated on assignment
    bounding_circle: (PointLL, u16),
    prefiltered: bool,
    edge_id: GraphId,
    edge: Option<DirectedEdge>,
    edge_info: Option<EdgeInfoRef>,
    tile: Option<GraphTilePtr>,
}

impl Default for Candidate {
    fn default() -> Self {
        Self {
            sq_distance: 0.0,
            distance: 0.0,
            point: PointLL::default(),
            index: 0,
            bounding_circle: (PointLL::default(), 0),
            prefiltered: false,
            edge_id: GraphId::INVALID,
            edge: None,
            edge_info: None,
            tile: None,
        }
    }
}

impl Candidate {
    fn get_side(
        &self,
        original: &PointLL,
        tang_angle: f32,
        sq_distance: f64,
        sq_tolerance: f64,
        sq_max_distance: f64,
    ) -> i32 {
        // point is so close to the edge that its basically on the edge, or its too far from the
        // edge that we shouldn't use it to determine side of street
        if sq_distance < sq_tolerance || sq_distance > sq_max_distance {
            return SideOfStreet::KNone as i32;
        }
        // get the absolute angle between the snap point and the provided point
        let angle_to_point = self.point.heading(original);
        // add 360 degrees if angle becomes negative
        let mut angle_diff = angle_to_point - f64::from(tang_angle);
        if angle_diff < 0.0 {
            angle_diff += 360.0;
        }
        // 10 degrees on either side is considered to be straight ahead
        let angle_tolerance = 10.0f64;
        if angle_diff > angle_tolerance && angle_diff < (180.0 - angle_tolerance) {
            SideOfStreet::KRight as i32
        } else if angle_diff > (180.0 + angle_tolerance) && angle_diff < (360.0 - angle_tolerance) {
            SideOfStreet::KLeft as i32
        } else {
            SideOfStreet::KNone as i32
        }
    }
}

fn bin_center_of(tiles: &Tiles<PointLL>, tile_index: i32, bin_index: u16) -> PointLL {
    let bounds = tiles.tile_bounds_id(tile_index);
    let ss = tiles.subdivision_size();
    // size_t * float: computed in float
    let lat_offset = f32::from(bin_index / K_BINS_DIM) * ss + ss / 2.0;
    let lng_offset = f32::from(bin_index % K_BINS_DIM) * ss + ss / 2.0;
    PointLL::new(
        bounds.minx() + f64::from(lng_offset),
        bounds.miny() + f64::from(lat_offset),
    )
}

/// `projector_wrapper`: the projection state of one location.
struct ProjectorWrapper {
    binner: ClosestFirstGenerator<PointLL>,
    cur_tile: Option<GraphTilePtr>,
    location: usize,
    bin_index: u16,
    bin_center: PointLL,
    bin_center_approximator: DistanceApproximator,
    sq_radius: f64,
    unreachable: Vec<Candidate>,
    reachable: Vec<Candidate>,
    closest_external_reachable: f64,
    hint_radius: f64,
    // every candidate within the hint radius, regardless of what the radius rules keep
    hint_pool: Vec<Candidate>,
    project: Projector,
}

impl ProjectorWrapper {
    fn new(location: &Location, index: usize, reader: &GraphReader) -> Self {
        let p = point_ll(&loc_ll(location));
        let bin_center = PointLL::new(0.0, 0.0);
        let mut pw = Self {
            binner: crate::local_level().tiles.closest_first(&p),
            cur_tile: None,
            location: index,
            bin_index: 0,
            bin_center,
            bin_center_approximator: DistanceApproximator::new(&bin_center),
            sq_radius: sqr(f64::from(location.radius())),
            unreachable: Vec::with_capacity(64),
            reachable: Vec::with_capacity(64),
            closest_external_reachable: f64::MAX,
            hint_radius: if location.street.is_empty() {
                0.0
            } else {
                f64::from(location.street_radius)
            },
            hint_pool: Vec::new(),
            project: Projector::new(&p),
        };
        pw.next_bin(location, reader);
        pw
    }

    fn has_bin(&self) -> bool {
        self.cur_tile.is_some()
    }

    fn tile_key(&self) -> u64 {
        self.cur_tile
            .as_ref()
            .map_or(0, |t| t.id().value.wrapping_add(1))
    }

    fn has_same_bin(&self, other: &Self) -> bool {
        self.tile_key() == other.tile_key() && self.bin_index == other.bin_index
    }

    /// Advance to the next bin. Must not be called if `has_bin()` is false.
    fn next_bin(&mut self, location: &Location, reader: &GraphReader) {
        loop {
            // give up if the next bin is outside the overall cut off OR we have something AND
            // cant find more in the search radius AND cant find anything better in general
            let Some((tile_index, bin_index, distance)) = self.binner.next().ok() else {
                self.cur_tile = None;
                break;
            };
            self.bin_index = bin_index;
            if distance > f64::from(location.search_cutoff())
                || (!self.reachable.is_empty()
                    && distance > f64::from(location.radius())
                    && distance > self.hint_radius
                    && distance > self.reachable.last().map_or(0.0, |c| c.sq_distance.sqrt()))
            {
                self.cur_tile = None;
                break;
            }
            // grab the tile the lat, lon is in
            let tile = GraphId::new(tile_index as u32, u32::from(crate::local_level().level), 0);
            // get the center of the current bin
            self.bin_center = bin_center_of(&crate::local_level().tiles, tile_index, bin_index);
            self.bin_center_approximator = DistanceApproximator::new(&self.bin_center);
            reader.get_graph_tile_reuse(tile, &mut self.cur_tile);
            if self.cur_tile.is_some() {
                break;
            }
        }
    }
}

/// `bin_handler_t`.
struct BinHandler {
    pps: Vec<ProjectorWrapper>,
    costing: Option<CostPtr>,
    max_reach_limit: u32,
    bin_candidates: Vec<Candidate>,
    correlated_edges: HashSet<u64>,
    reach_finder: Reach,
    // keep track of edges whose reachability we've already computed
    directed_reaches: HashMap<u64, DirectedReach>,
}

impl BinHandler {
    fn new() -> Self {
        Self {
            pps: Vec::new(),
            costing: None,
            max_reach_limit: 0,
            bin_candidates: Vec::new(),
            correlated_edges: HashSet::new(),
            reach_finder: Reach::new(),
            directed_reaches: HashMap::new(),
        }
    }

    fn clear(&mut self) {
        self.pps.clear();
        self.max_reach_limit = 0;
        self.bin_candidates.clear();
        self.correlated_edges.clear();
        self.directed_reaches.clear();
    }

    fn costing(&self) -> CostPtr {
        self.costing
            .clone()
            .expect("costing is set before searching")
    }

    fn correlate_node(
        &mut self,
        reader: &GraphReader,
        location: &mut Location,
        found_node: GraphId,
        candidate: &Candidate,
    ) {
        // the search cutoff is a hard filter so skip any outside of that
        let pt = point_ll(&loc_ll(location));
        if candidate.point.distance(&pt) > f64::from(location.search_cutoff()) {
            return;
        }
        // we need this because we might need to go to different levels
        let mut dist = f64::MIN;
        self.crawl(
            reader, location, found_node, true, candidate, &pt, &mut dist,
        );
    }

    fn crawl(
        &mut self,
        reader: &GraphReader,
        location: &mut Location,
        node_id: GraphId,
        follow_transitions: bool,
        candidate: &Candidate,
        pt: &PointLL,
        dist: &mut f64,
    ) {
        let costing = self.costing();
        // now that we have a node we can pass back all the edges leaving and entering it
        let Some(tile) = reader.get_graph_tile(node_id) else {
            return;
        };
        let Ok(node) = tile.node(node_id.id() as usize).copied() else {
            return;
        };
        let node_ll = node.latlng(tile.header().base_ll());
        // cache the distance
        if *dist == f64::MIN {
            *dist = node_ll.distance(pt);
        }
        let filter = loc_search_filter(location);
        // add edges entering/leaving this node
        for i in 0..node.edge_count() {
            let Ok(edge) = tile.directededge((node.edge_index() + i) as usize).copied() else {
                continue;
            };
            // get some info about this edge and the opposing
            let mut id = tile.id();
            id.set_id(node.edge_index() + i);
            let info = EdgeInfoRef {
                tile: tile.clone(),
                edge,
            };
            let shape = info.shape();
            if shape.len() < 2 {
                continue;
            }

            // calculate the heading of the snapped point to the shape for use in heading filter
            let index = if edge.forward() { 0 } else { shape.len() - 2 };
            let angle = tangent_angle(
                index,
                &candidate.point,
                &shape,
                heading_offset(&edge),
                edge.forward(),
                0,
                usize::MAX,
            );
            let layer = info.layer();
            // do we want this edge, note we have to re-evaluate the filter check because we may be
            // seeing these edges a second time (filtered out before)
            if costing.allowed_edge(&edge, &tile, id, K_DISALLOW_SHORTCUT)
                && !search_filter(&edge, id, &costing, &tile, &filter)
            {
                let reach = self.get_reach(reader, id, &edge);
                let path_edge = PathEdge {
                    graph_id: id.value,
                    percent_along: 0.0,
                    ll: Some(latlng(&node_ll)),
                    distance: *dist,
                    inbound_reach: i32::from(reach.inbound),
                    outbound_reach: i32::from(reach.outbound),
                    begin_node: true,
                    heading: angle,
                    side_of_street: SideOfStreet::KNone as i32,
                    bounding_circle: Some(bounding_circle(&candidate.bounding_circle)),
                    ..Default::default()
                };
                if (heading_filter(location, angle) || layer_filter(location, layer))
                    && self.correlated_edges.insert(id.value)
                {
                    location
                        .correlation
                        .get_or_insert_with(Default::default)
                        .filtered_edges
                        .push(path_edge);
                } else if self.correlated_edges.insert(id.value) {
                    location
                        .correlation
                        .get_or_insert_with(Default::default)
                        .edges
                        .push(path_edge);
                }
            }

            // do we want the evil twin
            let mut other_tile = None;
            let (other_id, other_edge) = reader.get_opposing_edge_with(id, &mut other_tile);
            let (Some(other_edge), Some(other_tile)) = (other_edge, other_tile) else {
                continue;
            };
            if costing.allowed_edge(&other_edge, &other_tile, other_id, K_DISALLOW_SHORTCUT)
                && !search_filter(&other_edge, other_id, &costing, &other_tile, &filter)
            {
                let opp_angle = (angle + 180.0) % 360.0;
                let reach = self.get_reach(reader, other_id, &other_edge);
                let path_edge = PathEdge {
                    graph_id: other_id.value,
                    percent_along: 1.0,
                    ll: Some(latlng(&node_ll)),
                    distance: *dist,
                    inbound_reach: i32::from(reach.inbound),
                    outbound_reach: i32::from(reach.outbound),
                    end_node: true,
                    heading: opp_angle,
                    side_of_street: SideOfStreet::KNone as i32,
                    bounding_circle: Some(bounding_circle(&candidate.bounding_circle)),
                    ..Default::default()
                };
                // angle is 180 degrees opposite direction of the one above
                if (heading_filter(location, opp_angle) || layer_filter(location, layer))
                    && self.correlated_edges.insert(other_id.value)
                {
                    location
                        .correlation
                        .get_or_insert_with(Default::default)
                        .filtered_edges
                        .push(path_edge);
                } else if self.correlated_edges.insert(other_id.value) {
                    location
                        .correlation
                        .get_or_insert_with(Default::default)
                        .edges
                        .push(path_edge);
                }
            }
        }

        // Follow transition to other hierarchy levels
        if follow_transitions
            && node.transition_count() > 0
            && let Ok(transitions) = tile.node_transitions(&node)
        {
            for trans in transitions {
                self.crawl(
                    reader,
                    location,
                    trans.endnode(),
                    false,
                    candidate,
                    pt,
                    dist,
                );
            }
        }
    }

    fn correlate_edge(
        &mut self,
        reader: &GraphReader,
        location: &mut Location,
        candidate: &Candidate,
    ) {
        let pt = point_ll(&loc_ll(location));
        // get the distance between the result
        let dist = candidate.point.distance(&pt);
        // the search cutoff is a hard filter so skip any outside of that
        if dist > f64::from(location.search_cutoff()) {
            return;
        }
        let (Some(edge), Some(edge_info)) = (candidate.edge, candidate.edge_info.as_ref()) else {
            return;
        };
        let Some(tile) = candidate.tile.clone() else {
            return;
        };
        let costing = self.costing();
        let shape = edge_info.shape();
        if candidate.index + 1 >= shape.len() {
            return;
        }
        // we need the ratio in the direction of the edge we are correlated to
        let mut partial_length = 0.0;
        for i in 0..candidate.index {
            partial_length += shape[i].distance(&shape[i + 1]);
        }
        partial_length += shape[candidate.index].distance(&candidate.point);
        partial_length = partial_length.min(f64::from(edge.length()));
        let mut length_ratio = partial_length / f64::from(edge.length());
        if !edge.forward() {
            length_ratio = f64::from(1.0f32) - length_ratio;
        }
        // calculate the heading of the snapped point to the shape for use in heading filter and
        // side of street calculation
        let angle = tangent_angle(
            candidate.index,
            &candidate.point,
            &shape,
            heading_offset(&edge),
            edge.forward(),
            0,
            usize::MAX,
        );
        let layer = edge_info.layer();
        let sq_tolerance = sqr(f64::from(location.street_side_tolerance()));
        let sq_max_distance = sqr(f64::from(location.street_side_max_distance()));
        let display_pt = point_ll(&location.display_ll.unwrap_or_default());
        let has_display_ll = location.display_ll.is_some();
        let side = candidate.get_side(
            if has_display_ll { &display_pt } else { &pt },
            angle,
            if has_display_ll {
                display_pt.distance_squared(&candidate.point)
            } else {
                candidate.sq_distance
            },
            sq_tolerance,
            sq_max_distance,
        );
        let mut reach = self.get_reach(reader, candidate.edge_id, &edge);

        let path_edge = PathEdge {
            graph_id: candidate.edge_id.value,
            percent_along: length_ratio,
            ll: Some(latlng(&candidate.point)),
            distance: dist,
            inbound_reach: i32::from(reach.inbound),
            outbound_reach: i32::from(reach.outbound),
            heading: angle,
            side_of_street: side,
            bounding_circle: Some(bounding_circle(&candidate.bounding_circle)),
            ..Default::default()
        };

        // correlate the edge we found if its not filtered out
        let filter = loc_search_filter(location);
        let hard_filtered = search_filter(&edge, candidate.edge_id, &costing, &tile, &filter);
        if !hard_filtered
            && (side_filter(&path_edge, location, reader)
                || heading_filter(location, angle)
                || layer_filter(location, layer))
        {
            location
                .correlation
                .get_or_insert_with(Default::default)
                .filtered_edges
                .push(path_edge);
        } else if !hard_filtered && self.correlated_edges.insert(candidate.edge_id.value) {
            location
                .correlation
                .get_or_insert_with(Default::default)
                .edges
                .push(path_edge);
        }

        // correlate its evil twin
        let mut other_tile = None;
        let (opposing_edge_id, other_edge) =
            reader.get_opposing_edge_with(candidate.edge_id, &mut other_tile);
        if let (Some(other_edge), Some(other_tile)) = (other_edge, other_tile)
            && costing.allowed_edge(
                &other_edge,
                &other_tile,
                opposing_edge_id,
                K_DISALLOW_SHORTCUT,
            )
            && !search_filter(
                &other_edge,
                opposing_edge_id,
                &costing,
                &other_tile,
                &filter,
            )
        {
            let opp_angle = (angle + 180.0) % 360.0;
            reach = self.get_reach(reader, opposing_edge_id, &other_edge);
            let other_path_edge = PathEdge {
                graph_id: opposing_edge_id.value,
                percent_along: 1.0 - length_ratio,
                ll: Some(latlng(&candidate.point)),
                distance: dist,
                inbound_reach: i32::from(reach.inbound),
                outbound_reach: i32::from(reach.outbound),
                heading: opp_angle,
                side_of_street: flip_side(side),
                bounding_circle: Some(bounding_circle(&candidate.bounding_circle)),
                ..Default::default()
            };
            // angle is 180 degrees opposite of the one above
            if side_filter(&other_path_edge, location, reader)
                || heading_filter(location, opp_angle)
                || layer_filter(location, layer)
            {
                location
                    .correlation
                    .get_or_insert_with(Default::default)
                    .filtered_edges
                    .push(other_path_edge);
            } else if self.correlated_edges.insert(opposing_edge_id.value) {
                location
                    .correlation
                    .get_or_insert_with(Default::default)
                    .edges
                    .push(other_path_edge);
            }
        }
    }

    fn get_reach(
        &mut self,
        reader: &GraphReader,
        edge_id: GraphId,
        edge: &DirectedEdge,
    ) -> DirectedReach {
        // if its in cache return it
        if let Some(r) = self.directed_reaches.get(&edge_id.value) {
            return *r;
        }
        // we do both directions here because in the end we use this reach for all input locations
        let costing = self.costing();
        let reach = self.reach_finder.reach(
            edge,
            edge_id,
            self.max_reach_limit,
            reader,
            &costing,
            K_INBOUND | K_OUTBOUND,
        );
        self.directed_reaches.insert(edge_id.value, reach);
        reach
    }

    /// do a mini network expansion or maybe not
    fn check_reachability(
        &mut self,
        reader: &GraphReader,
        begin: usize,
        end: usize,
        tile: Option<GraphTilePtr>,
        edge: &DirectedEdge,
        edge_id: GraphId,
    ) -> DirectedReach {
        // no need when set to 0
        if self.max_reach_limit == 0 {
            return DirectedReach::default();
        }
        // do we already know about this one?
        if let Some(r) = self.directed_reaches.get(&edge_id.value) {
            return *r;
        }
        // we only want to waste time checking if this could become the best reachable option for
        // a given location
        let mut check = false;
        for (k, p) in (begin..end).enumerate() {
            let pp = &self.pps[p];
            check = check
                || pp.reachable.is_empty()
                || self.bin_candidates[k].sq_distance
                    < pp.reachable.last().map_or(f64::MAX, |c| c.sq_distance);
        }
        // assume its reachable
        if !check {
            return DirectedReach::new(self.max_reach_limit, self.max_reach_limit);
        }
        let costing = self.costing();
        let reach = self.reach_finder.reach(
            edge,
            edge_id,
            self.max_reach_limit,
            reader,
            &costing,
            K_INBOUND | K_OUTBOUND,
        );
        self.directed_reaches.insert(edge_id.value, reach);

        // if the inbound reach is not 0 and the outbound reach is not 0 and the opposing edge is
        // not filtered then the reaches of both edges are the same
        if reach.outbound > 0 && reach.inbound > 0 {
            let mut t = tile;
            let (opp_edge_id, opp_edge) = reader.get_opposing_edge_with(edge_id, &mut t);
            if let (true, Some(opp_edge), Some(t)) = (opp_edge_id.is_valid(), opp_edge, t)
                && costing.allowed_edge(&opp_edge, &t, opp_edge_id, K_DISALLOW_SHORTCUT)
            {
                self.directed_reaches.insert(opp_edge_id.value, reach);
            }
        }
        reach
    }

    /// handle a bin for the range of candidates that share it
    fn handle_bin(
        &mut self,
        reader: &GraphReader,
        locations: &[Location],
        begin: usize,
        end: usize,
    ) {
        let costing = self.costing();
        let Some(bin_tile) = self.pps[begin].cur_tile.clone() else {
            return;
        };
        let mut tile: Option<GraphTilePtr> = Some(bin_tile.clone());
        let has_bounding_circles = bin_tile.header().has_bounding_circles();
        let bin_index = self.pps[begin].bin_index as usize;
        let edges: Vec<GraphId> = bin_tile
            .get_bin(bin_index)
            .map_or_default(<[GraphId]>::to_vec);
        let bounding_circles = bin_tile
            .get_bounding_circles(bin_index)
            .map_or_default(<[_]>::to_vec);
        let bin_center = self.pps[begin].bin_center;
        let bin_center_meters_per_lng = self.pps[begin]
            .bin_center_approximator
            .get_meters_per_lng_degree();
        let n = end - begin;

        for (edge_index, &bin_edge_id) in edges.iter().enumerate() {
            let mut edge_id = bin_edge_id;
            let mut all_prefiltered = true;
            let mut circle: (PointLL, f64) = (PointLL::new(0.0, 0.0), 0.0);
            if has_bounding_circles
                && bounding_circles
                    .get(edge_index)
                    .is_some_and(baldr::DiscretizedBoundingCircle::is_valid)
            {
                circle = bounding_circles[edge_index].get(bin_center_meters_per_lng, bin_center);
            }
            let radius = circle.1;

            // reset the prefiltered flag, in order to not carry over information from the
            // previous edge, because we might bail the first pre-filtered check early
            for c in &mut self.bin_candidates[..n] {
                c.prefiltered = false;
            }

            // 0 radius means no circle
            if circle.1 != 0.0 {
                // go through all of the candidates relevant to this bin
                for k in 0..n {
                    let pp = &self.pps[begin + k];
                    let loc = &locations[pp.location];
                    let c = &mut self.bin_candidates[k];
                    let dsqr = pp.project.approx.distance_squared(&circle.0);

                    if dsqr > sqr(f64::from(loc.search_cutoff()) + radius) {
                        c.prefiltered = true;
                        continue;
                    }
                    // if we don't have any reachable candidates yet, we can't reject any edge
                    // within the cutoff distance, nor any within the hint radius
                    if pp.reachable.is_empty()
                        || (pp.hint_radius > 0.0 && dsqr <= sqr(pp.hint_radius + radius))
                    {
                        all_prefiltered = false;
                        break;
                    }
                    let back = pp.reachable.last().map_or(f64::MAX, |r| r.sq_distance);
                    // we can also ignore this edge if we have something in radius but this edge
                    // is entirely out of radius
                    if back < pp.sq_radius && dsqr > sqr(f64::from(loc.radius()) + radius) {
                        c.prefiltered = true;
                    } else {
                        // we have at least one in-radius candidate and the best candidate we can
                        // get from this edge will also be in-radius, so compare the worst
                        // distance we can get from this edge to the current best in radius
                        c.distance = pp.reachable.last().map_or(f64::MAX, |r| r.distance);
                        let d = dsqr.sqrt();
                        let min_distance = d - radius;
                        c.prefiltered = min_distance >= f64::from(loc.search_cutoff())
                            || (min_distance >= f64::from(loc.radius())
                                && min_distance >= c.distance);
                    }
                    if !c.prefiltered {
                        all_prefiltered = false;
                        break;
                    }
                }
                if all_prefiltered {
                    continue;
                }
            }
            // reset for search filter further down
            all_prefiltered = true;
            // get the tile and edge
            if !reader.get_graph_tile_reuse(edge_id, &mut tile) {
                continue;
            }

            // lots of places below where we might like to know about the opp edge
            // (the opposing edge and its id are always looked up again before being read)
            let mut opp_edge: Option<DirectedEdge>;
            let mut opp_tile: Option<GraphTilePtr> = tile.clone();
            let mut opp_edgeid: GraphId;

            // if this edge is filtered
            let Some(cur_tile) = tile.clone() else {
                continue;
            };
            let Ok(mut edge) = cur_tile.directededge(edge_id.id() as usize).copied() else {
                continue;
            };
            if !costing.allowed_edge(&edge, &cur_tile, edge_id, K_DISALLOW_SHORTCUT) {
                // but if we couldnt get it or its filtered too then we move on
                let (id, e) = reader.get_opposing_edge_with(edge_id, &mut opp_tile);
                opp_edgeid = id;
                opp_edge = e;
                let allowed = match (&opp_edge, &opp_tile) {
                    (Some(oe), Some(ot)) if opp_edgeid.is_valid() => {
                        costing.allowed_edge(oe, ot, opp_edgeid, K_DISALLOW_SHORTCUT)
                    }
                    _ => false,
                };
                if !allowed {
                    continue;
                }
                // if we will continue with the opposing edge lets swap it in
                edge = opp_edge.expect("checked above");
                std::mem::swap(&mut tile, &mut opp_tile);
                std::mem::swap(&mut edge_id, &mut opp_edgeid);
            }
            let Some(mut edge_tile) = tile.clone() else {
                continue;
            };

            // initialize candidates vector:
            // - reset sq_distance to max so we know the best point along the edge
            // - apply prefilters based on user's SearchFilter request options
            for k in 0..n {
                let loc = &locations[self.pps[begin + k].location];
                let filter = loc_search_filter(loc);
                let c = &mut self.bin_candidates[k];
                c.sq_distance = f64::MAX;
                c.distance = f64::MAX;
                // for traffic closures we may have only one direction disabled so we must also
                // check opp before we can be sure that we can completely filter this edge pair
                c.prefiltered = c.prefiltered || {
                    search_filter(&edge, edge_id, &costing, &edge_tile, &filter) && {
                        let (id, e) = reader.get_opposing_edge_with(edge_id, &mut opp_tile);
                        opp_edgeid = id;
                        opp_edge = e;
                        id.is_valid()
                            && match (&opp_edge, &opp_tile) {
                                (Some(oe), Some(ot)) => {
                                    search_filter(oe, opp_edgeid, &costing, ot, &filter)
                                }
                                _ => false,
                            }
                    }
                };
                // set to false if even one candidate was not filtered
                all_prefiltered = all_prefiltered && c.prefiltered;
            }

            // short-circuit if all candidates were prefiltered
            if all_prefiltered {
                continue;
            }

            // get some shape of the edge
            let edge_info = EdgeInfoRef {
                tile: edge_tile.clone(),
                edge,
            };
            let shape = edge_info.shape();

            // iterate along this edges segments projecting each of the points
            for (i, seg) in shape.windows(2).enumerate() {
                let (u, v) = (seg[0], seg[1]);
                // for each input point
                for k in 0..n {
                    let c = &mut self.bin_candidates[k];
                    // skip updating this candidate because it was prefiltered
                    if c.prefiltered {
                        continue;
                    }
                    let pp = &self.pps[begin + k];
                    // how close is the input to this segment
                    let point = pp.project.project(&u, &v);
                    let sq_distance = pp.project.approx.distance_squared(&point);
                    // do we want to keep it
                    if sq_distance < c.sq_distance {
                        c.sq_distance = sq_distance;
                        c.distance = sq_distance.sqrt();
                        c.point = point;
                        c.index = i;
                    }
                }
            }

            // if we already have a better reachable candidate we can just assume this one is
            // reachable
            let mut reach =
                self.check_reachability(reader, begin, end, tile.clone(), &edge, edge_id);

            // keep the best point along this edge if it makes sense
            for k in 0..n {
                // skip updating this candidate because it was prefiltered
                if self.bin_candidates[k].prefiltered {
                    continue;
                }
                let loc = &locations[self.pps[begin + k].location];
                let filter = loc_search_filter(loc);
                // is this edge reachable in the right way
                let mut reachable = u32::from(reach.outbound)
                    >= loc.minimum_outbound_reachability()
                    && u32::from(reach.inbound) >= loc.minimum_inbound_reachability();
                // it's possible that it isnt reachable but the opposing is, switch to that if so
                if !reachable {
                    let (id, e) = reader.get_opposing_edge_with(edge_id, &mut opp_tile);
                    opp_edgeid = id;
                    opp_edge = e;
                    let ok = match (&opp_edge, &opp_tile) {
                        (Some(oe), Some(ot)) if opp_edgeid.is_valid() => {
                            costing.allowed_edge(oe, ot, opp_edgeid, K_DISALLOW_SHORTCUT)
                                && !search_filter(oe, opp_edgeid, &costing, ot, &filter)
                        }
                        _ => false,
                    };
                    if ok {
                        let oe = opp_edge.expect("checked above");
                        let opp_reach = self.check_reachability(
                            reader,
                            begin,
                            end,
                            opp_tile.clone(),
                            &oe,
                            opp_edgeid,
                        );
                        if u32::from(opp_reach.outbound) >= loc.minimum_outbound_reachability()
                            && u32::from(opp_reach.inbound) >= loc.minimum_inbound_reachability()
                        {
                            tile = opp_tile.clone();
                            if let Some(t) = &tile {
                                edge_tile = t.clone();
                            }
                            edge = oe;
                            edge_id = opp_edgeid;
                            reach = opp_reach;
                            reachable = true;
                        }
                    }
                }

                let pp = &mut self.pps[begin + k];
                let c = &mut self.bin_candidates[k];
                let bc = (circle.0, circle.1 as u16);

                // record candidates for matching street name hint
                if c.sq_distance < sqr(pp.hint_radius) {
                    pp.hint_pool.push(Candidate {
                        sq_distance: c.sq_distance,
                        distance: c.distance,
                        point: c.point,
                        index: c.index,
                        bounding_circle: bc,
                        prefiltered: false,
                        edge_id,
                        edge: Some(edge),
                        edge_info: Some(EdgeInfoRef {
                            tile: edge_tile.clone(),
                            edge,
                        }),
                        tile: Some(edge_tile.clone()),
                    });
                }

                // which batch of findings will this go into
                let batch = if reachable {
                    &mut pp.reachable
                } else {
                    &mut pp.unreachable
                };

                // if its empty append
                if batch.is_empty() {
                    c.edge = Some(edge);
                    c.edge_id = edge_id;
                    c.edge_info = Some(edge_info.clone());
                    c.tile = Some(edge_tile.clone());
                    c.bounding_circle = bc;
                    batch.push(c.clone());
                    if reachable && c.sq_distance < pp.closest_external_reachable {
                        pp.closest_external_reachable = c.sq_distance;
                    }
                    continue;
                }

                // get some info about possibilities
                let back_sq = batch.last().map_or(f64::MAX, |b| b.sq_distance);
                let in_radius = c.sq_distance < pp.sq_radius;
                let better = c.sq_distance < back_sq;
                let last_in_radius = back_sq < pp.sq_radius;
                let closer_external_reachable =
                    reachable && c.sq_distance < pp.closest_external_reachable;

                // it has to either be better or in the radius to move on
                if in_radius || better {
                    c.edge = Some(edge);
                    c.edge_id = edge_id;
                    c.edge_info = Some(edge_info.clone());
                    c.tile = Some(edge_tile.clone());
                    c.bounding_circle = bc;
                    // the last one wasnt in the radius so replace it with this one because its
                    // better or is in the radius
                    if !last_in_radius {
                        if closer_external_reachable {
                            pp.closest_external_reachable = back_sq;
                        }
                        let batch = if reachable {
                            &mut pp.reachable
                        } else {
                            &mut pp.unreachable
                        };
                        if let Some(b) = batch.last_mut() {
                            *b = c.clone();
                        }
                    } else if better {
                        // last one is in the radius but this one is better so put it on the end
                        let batch = if reachable {
                            &mut pp.reachable
                        } else {
                            &mut pp.unreachable
                        };
                        batch.push(c.clone());
                    } else {
                        // last one and this one are both in the radius but this one is not as good
                        let batch = if reachable {
                            &mut pp.reachable
                        } else {
                            &mut pp.unreachable
                        };
                        batch.push(c.clone());
                        let len = batch.len();
                        batch.swap(len - 1, len - 2);
                    }
                } else if closer_external_reachable {
                    // not in radius or better and reachable and closer than closest one outside
                    pp.closest_external_reachable = c.sq_distance;
                }
            }
        }

        // bin is finished, advance the candidates to their respective next bins
        for p in begin..end {
            let loc = &locations[self.pps[p].location];
            self.pps[p].next_bin(loc, reader);
        }
    }

    /// The greatest range of non empty equal bins; `pps` is sorted.
    fn find_best_range(&self) -> (usize, usize) {
        let len = self.pps.len();
        let mut best = (0usize, 0usize);
        let mut cur = best;
        while cur.1 != len && self.pps[cur.0].has_bin() {
            cur.0 = cur.1;
            let first = cur.0;
            cur.1 = (first..len)
                .find(|&i| !self.pps[first].has_same_bin(&self.pps[i]))
                .unwrap_or(len);
            if self.pps[cur.0].has_bin() && cur.1 - cur.0 > best.1 - best.0 {
                best = cur;
            }
        }
        best
    }

    /// Unfinished wrappers first, grouped by tile then bin. The C++ orders tiles by pointer
    /// value; the tile id gives the same grouping deterministically.
    fn sort_pps(pps: &mut [ProjectorWrapper]) {
        pps.sort_by(|a, b| {
            b.tile_key()
                .cmp(&a.tile_key())
                .then(a.bin_index.cmp(&b.bin_index))
        });
    }

    fn search(&mut self, reader: &GraphReader, locations: &mut [Location], costing: &CostPtr) {
        self.costing = Some(costing.clone());
        // wrappers of a search that wasn't followed by clear() point at other locations (UB in
        // the C++), they are dropped
        self.pps.clear();

        // get the unique set of input locations and the max reachability of them all
        self.pps.reserve(locations.len());
        self.max_reach_limit = 0;
        for (i, loc) in locations.iter().enumerate() {
            self.pps.push(ProjectorWrapper::new(loc, i, reader));
            self.max_reach_limit = self
                .max_reach_limit
                .max(loc.minimum_outbound_reachability());
            self.max_reach_limit = self.max_reach_limit.max(loc.minimum_inbound_reachability());
        }
        self.bin_candidates = vec![Candidate::default(); self.pps.len()];
        let reservation = self.max_reach_limit.max(1);
        self.directed_reaches.reserve(reservation as usize * 1024);

        Self::sort_pps(&mut self.pps);
        while self.pps.first().is_some_and(ProjectorWrapper::has_bin) {
            let (b, e) = self.find_best_range();
            self.handle_bin(reader, locations, b, e);
            // partition then sort the unfinished ones
            let mut pps = std::mem::take(&mut self.pps);
            let (mut with_bin, without): (Vec<_>, Vec<_>) =
                pps.drain(..).partition(ProjectorWrapper::has_bin);
            Self::sort_pps(&mut with_bin);
            with_bin.extend(without);
            self.pps = with_bin;
        }

        self.finalize(reader, locations);
    }

    /// Correlates the candidates matching the location's street name hint, returns whether any
    /// of them made it into the location's edges.
    fn correlate_hint(
        &mut self,
        reader: &GraphReader,
        pp: &mut ProjectorWrapper,
        location: &mut Location,
    ) -> bool {
        if pp.hint_pool.is_empty() || location.street.is_empty() {
            return false;
        }
        let pool = &mut pp.hint_pool;
        // closest first, so the closest of equally scored candidates wins
        pool.sort_by(|a, b| {
            a.sq_distance
                .partial_cmp(&b.sq_distance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // an edge spanning several bins was projected once per bin with the same point
        let mut seen = HashSet::with_capacity(pool.len());
        pool.retain(|c| seen.insert(c.edge_id.value));

        // record all names first, deduping happens when scoring
        let pool_names: Vec<street_name::Names> = pool
            .iter()
            .map(|c| c.edge_info.as_ref().map_or_default(EdgeInfoRef::names))
            .collect();
        let scores = street_name::score_candidates(&location.street, &pool_names);
        let mut best_hint_score = scores[0];
        for &s in &scores[1..] {
            if s > best_hint_score {
                best_hint_score = s;
            }
        }

        // we keep the best score regardless of the threshold, so it's in the response
        location
            .correlation
            .get_or_insert_with(Default::default)
            .street_score = best_hint_score;
        // nothing in common is never a match
        if best_hint_score == 0.0 || best_hint_score < location.street_threshold {
            return false;
        }

        let costing = self.costing();
        let min_out = location.minimum_outbound_reachability();
        let min_in = location.minimum_inbound_reachability();
        let filter = loc_search_filter(location);
        let is_reachable =
            |r: &DirectedReach| u32::from(r.outbound) >= min_out && u32::from(r.inbound) >= min_in;

        // the closest reachable of the best matches is always taken, the others only within the
        // location's radius, the pool is sorted by distance
        let mut matched = false;
        let candidates = pp.hint_pool.clone();
        for (i, cand) in candidates.into_iter().enumerate() {
            if matched && cand.distance > f64::from(location.radius()) {
                break;
            }
            if scores[i] != best_hint_score {
                continue;
            }
            let mut candidate = cand;
            // it's possible that it isnt reachable but the opposing is, switch to that if so
            let Some(edge) = candidate.edge else {
                continue;
            };
            let r = self.get_reach(reader, candidate.edge_id, &edge);
            if !is_reachable(&r) {
                let mut opp_tile = candidate.tile.clone();
                let (opp_edgeid, opp_edge) =
                    reader.get_opposing_edge_with(candidate.edge_id, &mut opp_tile);
                let (Some(oe), Some(ot)) = (opp_edge, opp_tile) else {
                    continue;
                };
                if !opp_edgeid.is_valid()
                    || !costing.allowed_edge(&oe, &ot, opp_edgeid, K_DISALLOW_SHORTCUT)
                    || search_filter(&oe, opp_edgeid, &costing, &ot, &filter)
                {
                    continue;
                }
                let or = self.get_reach(reader, opp_edgeid, &oe);
                if !is_reachable(&or) {
                    continue;
                }
                candidate.edge_id = opp_edgeid;
                candidate.edge = Some(oe);
                candidate.tile = Some(ot);
            }
            // ignore node correlation (for now)
            let before = location.correlation.as_ref().map_or(0, |c| c.edges.len());
            self.correlate_edge(reader, location, &candidate);
            if location.correlation.as_ref().map_or(0, |c| c.edges.len()) > before {
                matched = true;
            }
        }
        location
            .correlation
            .get_or_insert_with(Default::default)
            .street_matched = matched;
        matched
    }

    /// Creates the correlations of every location from its candidates.
    fn finalize(&mut self, reader: &GraphReader, locations: &mut [Location]) {
        let mut pps = std::mem::take(&mut self.pps);
        for pp in &mut pps {
            let location = &mut locations[pp.location];
            // remove non-sensical island candidates
            let closest = pp.closest_external_reachable;
            pp.unreachable.retain(|c| c.sq_distance <= closest);
            // concatenate and sort
            let mut unreachable = std::mem::take(&mut pp.unreachable);
            pp.reachable.append(&mut unreachable);
            pp.reachable.sort_by(|a, b| {
                a.sq_distance
                    .partial_cmp(&b.sq_distance)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            // keep a look up around so we dont add duplicates with worse scores
            self.correlated_edges.clear();
            self.correlated_edges.reserve(pp.reachable.len());
            // first add the edges of the highest scored hint matches
            let hint_end = if self.correlate_hint(reader, pp, location) {
                location.correlation.as_ref().map_or(0, |c| c.edges.len())
            } else {
                0
            };
            // go through getting all the results for this one
            let pp_pt = point_ll(&loc_ll(location));
            let snap = f64::from(location.node_snap_tolerance());
            for candidate in pp.reachable.clone() {
                let (Some(edge), Some(info)) = (candidate.edge, candidate.edge_info.as_ref())
                else {
                    continue;
                };
                let shape = info.shape();
                let (Some(front_pt), Some(back_pt)) = (shape.first(), shape.last()) else {
                    continue;
                };
                // this may be at a node, either because it was the closest thing or from snap
                // tolerance
                let front = candidate.point == *front_pt || pp_pt.distance(front_pt) < snap;
                let back = candidate.point == *back_pt || pp_pt.distance(back_pt) < snap;
                if (front && edge.forward()) || (back && !edge.forward()) {
                    // it was the begin node
                    let mut other_tile = None;
                    let opposing_edge =
                        reader.get_opposing_edge(candidate.edge_id, &mut other_tile);
                    let (Some(opposing_edge), Some(_)) = (opposing_edge, other_tile) else {
                        continue;
                    };
                    self.correlate_node(reader, location, opposing_edge.endnode(), &candidate);
                } else if (back && edge.forward()) || (front && !edge.forward()) {
                    // it was the end node
                    self.correlate_node(reader, location, edge.endnode(), &candidate);
                } else {
                    // it was along the edge
                    self.correlate_edge(reader, location, &candidate);
                }
            }

            let through = location.r#type == LocationType::KThrough as i32
                || location.r#type == LocationType::KBreakThrough as i32;
            let has_heading = location.has_heading_case();
            let correlation = location.correlation.get_or_insert_with(Default::default);

            // with a matching hint, what would have been correlated without it is only the
            // fallback
            if hint_end > 0 {
                let rest: Vec<PathEdge> = correlation.edges.drain(hint_end..).collect();
                correlation.filtered_edges.extend(rest);
            }

            // a through location with a heading exits the location at the heading, so if it was
            // node snapped we only want the outbound edges
            if through && has_heading {
                let (keep, moved): (Vec<PathEdge>, Vec<PathEdge>) =
                    correlation.edges.drain(..).partition(|e| !e.end_node);
                correlation.edges = keep;
                correlation.filtered_edges.extend(moved);
            }
            for e in correlation
                .edges
                .iter_mut()
                .chain(correlation.filtered_edges.iter_mut())
            {
                if let Ok(names) = reader.edgeinfo_names(GraphId::from_value(e.graph_id)) {
                    e.names.extend(names);
                }
            }
        }
        self.pps = pps;
    }
}

/// `loki::Search`.
pub struct Search {
    reader: Arc<GraphReader>,
    handler: BinHandler,
}

impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search").finish_non_exhaustive()
    }
}

impl Search {
    pub fn new(reader: Arc<GraphReader>) -> Self {
        Self {
            reader,
            handler: BinHandler::new(),
        }
    }

    /// The reach finder, e.g. to install the exact (`thor::Dijkstras`) expansion.
    pub fn reach_mut(&mut self) -> &mut Reach {
        &mut self.handler.reach_finder
    }

    /// `search(locations, costing)`: fills the correlation of each location. Errors (C++ throws
    /// `std::runtime_error`) without a costing.
    pub fn search(
        &mut self,
        locations: &mut [Location],
        costing: Option<&CostPtr>,
    ) -> Result<(), String> {
        // we cannot continue without costing
        let Some(costing) = costing else {
            return Err("No costing was provided for edge candidate search".to_string());
        };
        // trivially finished already
        if locations.is_empty() {
            return Ok(());
        }
        let reader = self.reader.clone();
        self.handler.search(reader.as_ref(), locations, costing);
        Ok(())
    }

    pub fn clear(&mut self) {
        self.handler.clear();
    }

    /// `edges_in_bounds`: every edge in the local level bins of `bounds` whose shape (or bounding
    /// circle) touches it.
    pub fn edges_in_bounds(&self, bounds: &AABB2<PointLL>, edge_container: &mut HashSet<GraphId>) {
        let tiles = &crate::local_level().tiles;
        let level = u32::from(crate::local_level().level);
        let intersection = tiles.intersect_box(bounds);
        let reader = self.reader.as_ref();
        for (tileidx, bins) in &intersection {
            let tileid = GraphId::new(*tileidx as u32, level, 0);
            let Some(bin_tile) = reader.get_graph_tile(tileid) else {
                continue;
            };
            let has_bounding_circles = bin_tile.header().has_bounding_circles();
            for &bin in bins {
                // get the center of the current bin
                let bin_center = bin_center_of(tiles, *tileidx, bin);
                let approx = DistanceApproximator::new(&bin_center);
                let edges = bin_tile
                    .get_bin(bin as usize)
                    .map_or_default(<[GraphId]>::to_vec);
                let circles = bin_tile
                    .get_bounding_circles(bin as usize)
                    .map_or_default(<[_]>::to_vec);
                for (edge_index, &edge_id) in edges.iter().enumerate() {
                    let Some(tile) = reader.get_graph_tile(edge_id) else {
                        continue;
                    };
                    let mut circle: (PointLL, f64) = (PointLL::new(0.0, 0.0), 0.0);
                    if has_bounding_circles
                        && circles
                            .get(edge_index)
                            .is_some_and(baldr::DiscretizedBoundingCircle::is_valid)
                    {
                        circle =
                            circles[edge_index].get(approx.get_meters_per_lng_degree(), bin_center);
                    }
                    let radius = circle.1;
                    let shape_intersects = || {
                        let Ok(edge) = tile.directededge(edge_id.id() as usize) else {
                            return false;
                        };
                        let shape = EdgeInfoRef {
                            tile: tile.clone(),
                            edge: *edge,
                        }
                        .shape();
                        shape
                            .windows(2)
                            .any(|w| bounds.intersects_line(&w[0], &w[1]))
                    };
                    if radius != 0.0 {
                        // we have a circle
                        let denom = (K_METERS_PER_DEGREE_LAT as f32)
                            * ((circle.0.lat() * f64::from(K_RAD_PER_DEG)) as f32).cos();
                        let radius_deg = (radius / f64::from(denom)) as f32;
                        match circle_intersects_bounds(&circle.0, radius_deg, bounds) {
                            CircleInBbox::Outside => {}
                            CircleInBbox::Inside => {
                                edge_container.insert(edge_id);
                            }
                            CircleInBbox::Intersects => {
                                // dig deeper
                                if shape_intersects() {
                                    edge_container.insert(edge_id);
                                }
                            }
                        }
                    } else if shape_intersects() {
                        // no circle, check the shape
                        edge_container.insert(edge_id);
                    }
                }
            }
        }
    }
}
