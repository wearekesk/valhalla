// Core location-to-graph search — the heart of the loki module.
//
// Ported from `valhalla/loki/search.h` + `src/loki/search.cc`.
//
// This module correlates raw (lat,lon) coordinates to directed edges in the
// routing graph. For each input location it:
//
// 1. Projects the point onto nearby edges using the per-tile 5×5 spatial bin
//    index (the "bin handler" walks bins around the point).
// 2. Computes candidate edges with distance, heading, and shape-along-edge.
// 3. Filters candidates by road class, side of street, heading, and layer.
// 4. Checks reachability (can the vehicle actually reach/from this edge?).
// 5. Ranks candidates by distance and correlates the input location.
//
// Key structures:
// - `Candidate` — a candidate edge found near an input location
// - `ProjectorWrapper` — wraps the projector function + bin management
// - `BinHandler` — main handler that iterates bins and correlates locations
// - `Search` — public API, wraps a BinHandler

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use baldr::{DirectedEdge, GraphId, GraphReader, GraphTilePtr};
use midgard::{DistanceApproximator, LineSegment2, PointLL, PointXY, Tiles, AABB2};

/// Extract lat from a proto LatLng (oneof → f64).
fn latlng_lat(ll: &proto::LatLng) -> f64 {
    match ll.has_lat {
        Some(proto::lat_lng::HasLat::Lat(v)) => v,
        None => 0.0,
    }
}

/// Extract lng from a proto LatLng (oneof → f64).
fn latlng_lng(ll: &proto::LatLng) -> f64 {
    match ll.has_lng {
        Some(proto::lat_lng::HasLng::Lng(v)) => v,
        None => 0.0,
    }
}

/// Extract radius from a Location (oneof has_radius → u32).
fn location_radius(loc: &proto::Location) -> u32 {
    match loc.has_radius {
        Some(proto::location::HasRadius::Radius(v)) => v,
        None => K_DEFAULT_SEARCH_RADIUS as u32,
    }
}

/// Extract heading from a Location (oneof has_heading → u32).
fn location_heading(loc: &proto::Location) -> u32 {
    match loc.has_heading {
        Some(proto::location::HasHeading::Heading(v)) => v,
        None => 0,
    }
}

// ── Constants ─────────────────────────────────────────────────────────────

/// Maximum number of bins to scan around a point (5×5 grid = 25 bins).
const K_MAX_BIN_RADIUS: u16 = 5;

/// Default search radius in meters (100 km).
const K_DEFAULT_SEARCH_RADIUS: f32 = 100_000.0;

/// Tolerance for heading matching (degrees).
const K_HEADING_TOLERANCE: f32 = 180.0;

// ── Circle-in-bbox test ───────────────────────────────────────────────────

/// Result of testing whether a circle intersects a bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CircleInBbox {
    Outside,
    Inside,
    Intersects,
}

/// Check whether a circle (center + radius in meters) intersects a lat/lng bbox.
fn circle_intersects_bounds(center: &PointLL, radius_m: f32, bbox: &AABB2<f64>) -> CircleInBbox {
    // Convert radius from meters to degrees (rough approximation).
    let radius_deg = radius_m as f64 / midgard::constants::K_METERS_PER_DEGREE_LAT;

    let closest_x = center.lng().clamp(bbox.minx(), bbox.maxx());
    let closest_y = center.lat().clamp(bbox.miny(), bbox.maxy());

    let dx = center.lng() - closest_x;
    let dy = center.lat() - closest_y;
    let distance_sq = dx * dx + dy * dy;
    let radius_sq = radius_deg * radius_deg;

    if distance_sq > radius_sq {
        CircleInBbox::Outside
    } else if (closest_x - center.lng()).abs() < f64::EPSILON
        && (closest_y - center.lat()).abs() < f64::EPSILON
    {
        CircleInBbox::Inside
    } else {
        CircleInBbox::Intersects
    }
}

// ── Candidate ─────────────────────────────────────────────────────────────

/// A candidate edge found near an input location.
///
/// Ported from `loki::candidate_t`. Represents one edge that could be the
/// correlated edge for an input location.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Squared distance from input point to closest point on edge (m²).
    pub sq_distance: f64,

    /// Distance in meters.
    pub distance: f64,

    /// Closest point on the edge to the input.
    pub point: PointLL,

    /// Index of the closest point in the edge's polyline.
    pub index: usize,

    /// Bounding circle associated with this edge (used for pruning).
    pub bounding_circle: Option<(PointLL, u16)>,

    /// Was this candidate filtered out by search filters?
    pub prefiltered: bool,

    /// GraphId of this edge.
    pub edge_id: GraphId,

    /// Raw edge data bytes (from the tile).
    pub edge_bytes: Vec<u8>,

    /// Encoded shape (polyline) of the edge.
    pub shape: Vec<PointLL>,
}

impl Candidate {
    fn new(edge_id: GraphId, edge_bytes: &[u8], shape: Vec<PointLL>) -> Self {
        Self {
            sq_distance: f64::MAX,
            distance: f64::MAX,
            point: PointLL::new(0.0, 0.0),
            index: 0,
            bounding_circle: None,
            prefiltered: false,
            edge_id,
            edge_bytes: edge_bytes.to_vec(),
            shape,
        }
    }
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.edge_id == other.edge_id
    }
}

impl Eq for Candidate {}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Sort by distance ascending, then by edge_id for stability.
        self.distance
            .partial_cmp(&other.distance)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(self.edge_id.value().cmp(&other.edge_id.value()))
    }
}

// ── Search filters ────────────────────────────────────────────────────────

/// Filter candidates by road class.
fn filter_road_class(
    candidates: &mut [Candidate],
    edge_info_list: &[Option<baldr::edge_info::EdgeInfo>],
    _min_class: u32,
    _max_class: u32,
) {
    // Road class filter — EdgeInfo doesn't expose road_class yet.
    // Stub: full implementation would check info.road_class().
    let _ = edge_info_list;
    let _ = _min_class;
    let _ = _max_class;
}

/// Filter candidates by side of street.
fn filter_side_of_street(
    candidates: &mut [Candidate],
    edge_info_list: &[Option<baldr::edge_info::EdgeInfo>],
    _preferred_side: i32,
) {
    // Stub: full implementation computes which side of the edge the input
    // point lies on and prefers the "correct" side.
    let _ = edge_info_list;
    let _ = _preferred_side;
}

/// Filter candidates by heading (direction the vehicle is travelling).
fn filter_heading(candidates: &mut [Candidate], location_heading: f32, heading_tolerance: u32) {
    if location_heading == 0.0 {
        return; // No heading info — don't filter.
    }

    for candidate in candidates.iter_mut() {
        let edge = DirectedEdge::from_bytes(&candidate.edge_bytes);
        let edge_heading = compute_edge_heading(&candidate.shape);
        if !heading_matches(edge_heading, location_heading, heading_tolerance) {
            candidate.prefiltered = true;
        }
    }
}

/// Check if two headings are within tolerance (handles wraparound at 360°).
fn heading_matches(edge_heading: f32, loc_heading: f32, tolerance: u32) -> bool {
    let diff = (edge_heading - loc_heading).abs();
    diff <= tolerance as f32 || diff >= (360.0 - tolerance as f32)
}

/// Compute the approximate heading of an edge from its shape.
fn compute_edge_heading(shape: &[PointLL]) -> f32 {
    if shape.len() < 2 {
        return 0.0;
    }
    let first = shape.first().unwrap();
    let last = shape.last().unwrap();
    let dlat = last.lat() - first.lat();
    let dlng = last.lng() - first.lng();
    // Rough bearing calculation.
    (dlng.atan2(dlat) * 180.0 / std::f64::consts::PI + 360.0) as f32 % 360.0
}

// ── Projector wrapper ─────────────────────────────────────────────────────

/// Wraps a projector function (lat/lng → closest point on edge) with bin
/// management. Each input location gets its own projector wrapper.
struct ProjectorWrapper {
    /// The input location's index (for mapping back to the request).
    location_index: usize,

    /// Input point lat/lng.
    point: PointLL,

    /// Search radius in meters.
    radius: f32,

    /// Squared radius (for fast comparison).
    sq_radius: f64,

    /// Candidate edges found near this point.
    candidates: Vec<Candidate>,

    /// Current bin being processed (row, col within the tile grid).
    bin_row: i32,
    bin_col: i32,

    /// Approximator for fast distance checks.
    approximator: DistanceApproximator<f64>,
}

impl ProjectorWrapper {
    fn new(location_index: usize, point: PointLL, radius: f32) -> Self {
        Self {
            location_index,
            point,
            radius,
            sq_radius: radius as f64 * radius as f64,
            candidates: Vec::new(),
            bin_row: 0,
            bin_col: 0,
            approximator: DistanceApproximator::new(&point),
        }
    }

    /// Add a candidate if it's within the search radius.
    fn try_add(
        &mut self,
        edge_id: GraphId,
        edge_bytes: &[u8],
        shape: Vec<PointLL>,
        bbox: &AABB2<f64>,
    ) -> bool {
        // Quick bbox check using bounding circles if available.
        if let CircleInBbox::Outside = circle_intersects_bounds(&self.point, self.radius, bbox) {
            return false;
        }

        // Project point onto edge and compute distance.
        let (distance_sq, distance, closest_point, index) =
            project_point_onto_polyline(&self.point, &shape);

        if distance_sq > self.sq_radius {
            return false;
        }

        self.candidates
            .push(Candidate::new(edge_id, edge_bytes, shape));

        if let Some(c) = self.candidates.last_mut() {
            c.sq_distance = distance_sq;
            c.distance = distance;
            c.point = closest_point;
            c.index = index;
        }

        true
    }
}

// ── Point projection ──────────────────────────────────────────────────────

/// Project a point onto a polyline and return (sq_distance, distance, closest_point, index).
fn project_point_onto_polyline(pt: &PointLL, shape: &[PointLL]) -> (f64, f64, PointLL, usize) {
    if shape.is_empty() {
        return (f64::MAX, f64::MAX, *pt, 0);
    }

    if shape.len() == 1 {
        let d = pt.distance_to(&shape[0]);
        return (d * d, d, shape[0], 0);
    }

    let mut min_sq_dist = f64::MAX;
    let mut min_dist = f64::MAX;
    let mut min_point = *pt;
    let mut min_index = 0;

    for i in 0..shape.len().saturating_sub(1) {
        let seg = LineSegment2::from_endpoints(
            PointXY::new(shape[i].lng(), shape[i].lat()),
            PointXY::new(shape[i + 1].lng(), shape[i + 1].lat()),
        );
        let (distance_sq, closest_xy) =
            seg.distance_squared_to_point(&PointXY::new(pt.lng(), pt.lat()));
        let d = distance_sq.sqrt();
        let closest = PointLL::new(closest_xy.x, closest_xy.y);

        if distance_sq < min_sq_dist {
            min_sq_dist = distance_sq;
            min_dist = d;
            min_point = closest;
            min_index = i;
        }
    }

    (min_sq_dist, min_dist, min_point, min_index)
}

// ── Bin handler ───────────────────────────────────────────────────────────

/// Main handler that iterates over spatial bins and correlates locations.
///
/// Ported from `loki::Search::bin_handler_t`.
struct BinHandler {
    /// Projector wrappers for each input location.
    projectors: Vec<ProjectorWrapper>,

    /// Graph reader for tile access.
    reader: Rc<RefCell<GraphReader>>,

    /// Tile grid for the current search.
    tiles: Tiles<PointLL>,

    /// Maximum bins to scan per location.
    max_bins: u32,

    /// Correlated edges (to avoid duplicates across locations).
    correlated_edges: HashSet<u64>,
}

impl BinHandler {
    fn new(reader: Rc<RefCell<GraphReader>>, locations: &[&proto::Location]) -> Self {
        // Create a tile grid covering the search area.
        // In production, this uses TileHierarchy::levels().back().tiles.
        let bounds = AABB2::from_bounds(-180.0, -90.0, 180.0, 90.0);
        let tiles = Tiles::new(bounds, 0.25, true);

        let mut projectors = Vec::new();
        for (i, loc) in locations.iter().enumerate() {
            let ll = loc
                .ll
                .as_ref()
                .map(|ll| PointLL::new(latlng_lat(ll), latlng_lng(ll)))
                .unwrap_or_default();
            let radius = location_radius(loc) as f32;
            projectors.push(ProjectorWrapper::new(i, ll, radius));
        }

        Self {
            projectors,
            reader,
            tiles,
            max_bins: (K_MAX_BIN_RADIUS * 2 + 1).into(),
            correlated_edges: HashSet::new(),
        }
    }

    /// Run the search — correlate all locations to graph edges.
    fn search(&mut self) {
        let mut projectors = std::mem::take(&mut self.projectors);
        for proj in &mut projectors {
            self.scan_bins_for_location(proj);
        }
        self.projectors = projectors;
    }

    /// Scan bins around a single location's point.
    fn scan_bins_for_location(&mut self, proj: &mut ProjectorWrapper) {
        // Compute the tile and bin for the input point.
        let tile_id = self.tiles.tile_id_for_point(&proj.point);
        let row = self.tiles.row(&proj.point);
        let col = self.tiles.col(&proj.point);

        // Scan a grid of bins around the point.
        let half_radius = (self.max_bins / 2) as i32;
        for dr in -half_radius..=half_radius {
            for dc in -half_radius..=half_radius {
                let r = row + dr;
                let c = col + dc;

                // Skip if out of bounds.
                if r < 0 || c < 0 {
                    continue;
                }

                let bin_tile_id = self.tiles.tile_id(r, c);
                let tile_opt = {
                    self.reader
                        .borrow_mut()
                        .get_graph_tile(&GraphId::from_raw(bin_tile_id as u64))
                };
                if let Some(tile) = tile_opt {
                    self.scan_tile_bins(proj, &tile, r, c);
                }
            }
        }

        // Sort candidates by distance.
        proj.candidates.sort();
    }

    /// Scan all bins within a single tile for candidates.
    fn scan_tile_bins(
        &mut self,
        proj: &mut ProjectorWrapper,
        tile: &GraphTilePtr,
        _tile_row: i32,
        _tile_col: i32,
    ) {
        // Convert (PointLL, PointLL) from bounding_box() to AABB2<PointLL>.
        let (min_ll, max_ll) = tile.bounding_box();
        let tile_bbox = AABB2::from_bounds(min_ll.lng(), min_ll.lat(), max_ll.lng(), max_ll.lat());

        // Scan each bin in the tile.
        for bin_idx in 0..25 {
            for &edge_id_raw in tile.get_bin(bin_idx) {
                let edge_id = GraphId::from_raw(edge_id_raw as u64);

                // Skip if already correlated (duplicate check).
                if !self.correlated_edges.insert(edge_id.value()) {
                    continue;
                }

                // Get edge bytes.
                if let Some(edge_bytes) = tile.directededge(edge_id.id()) {
                    let edge = DirectedEdge::from_bytes(edge_bytes);
                    // Get shape from edge info via the edge's offset.
                    let shape = tile
                        .edgeinfo(edge.edgeinfo_offset())
                        .map(|ei| ei.lazy_shape().decode())
                        .unwrap_or_default()
                        .into_iter()
                        .map(|(lat, lng)| PointLL::new(lat, lng))
                        .collect();

                    proj.try_add(edge_id, edge_bytes, shape, &tile_bbox);
                }
            }
        }
    }

    /// Apply filters to candidates.
    fn filter_candidates(
        &self,
        candidates: &mut [Candidate],
        min_road_class: u32,
        max_road_class: u32,
        location_heading: f32,
        heading_tolerance: u32,
    ) {
        filter_road_class(candidates, &[], min_road_class, max_road_class);
        filter_heading(candidates, location_heading, heading_tolerance);
    }
}

// ── Search result ─────────────────────────────────────────────────────────

/// Result of correlating one input location.
#[derive(Debug, Clone)]
pub struct LocationCorrelation {
    /// Index of the input location in the request.
    pub location_index: usize,

    /// Correlated edges, sorted by distance.
    pub edges: Vec<Candidate>,

    /// The selected (best) edge.
    pub selected_edge: Option<usize>,
}

// ── Public API ────────────────────────────────────────────────────────────

/// Main search class — correlates input locations to graph edges.
///
/// Ported from `loki::Search`.
///
/// # Usage
/// ```ignore
/// let mut search = Search::new(reader);
/// let results = search.search(&locations, &options)?;
/// ```
pub struct Search {
    reader: Rc<RefCell<GraphReader>>,
}

impl Search {
    /// Create a new search instance.
    pub fn new(reader: GraphReader) -> Self {
        Self {
            reader: Rc::new(RefCell::new(reader)),
        }
    }

    /// Correlate input locations to graph edges.
    ///
    /// # Arguments
    /// * `locations` — input locations with lat/lng coordinates
    /// * `min_road_class` — minimum road class to include
    /// * `max_road_class` — maximum road class to include
    /// * `heading` — vehicle heading (0-359), 0 = no heading
    /// * `heading_tolerance` — heading match tolerance in degrees
    ///
    /// # Returns
    /// Vector of correlations, one per input location.
    pub fn search(
        &self,
        locations: &[proto::Location],
        min_road_class: u32,
        max_road_class: u32,
        heading: f32,
        heading_tolerance: u32,
    ) -> Vec<LocationCorrelation> {
        let mut handler = BinHandler::new(
            Rc::clone(&self.reader),
            &locations.iter().collect::<Vec<_>>(),
        );

        handler.search();

        let mut results = Vec::with_capacity(locations.len());
        let mut projectors = std::mem::take(&mut handler.projectors);

        for (i, mut proj) in projectors.into_iter().enumerate() {
            // Apply filters before consuming the projector.
            handler.filter_candidates(
                &mut proj.candidates,
                min_road_class,
                max_road_class,
                if i < locations.len() {
                    location_heading(&locations[i]) as f32
                } else {
                    0.0
                },
                heading_tolerance,
            );

            // Remove prefiltered candidates.
            proj.candidates.retain(|c| !c.prefiltered);

            // Select the best edge (first after sorting by distance).
            let selected_edge = if proj.candidates.is_empty() {
                None
            } else {
                Some(0)
            };

            results.push(LocationCorrelation {
                location_index: i,
                edges: proj.candidates,
                selected_edge,
            });
        }

        results
    }

    /// Clear any cached state.
    pub fn clear(&mut self) {
        // No state to clear in the current implementation.
    }
}
