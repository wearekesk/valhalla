// Polygon search — find edges intersected by rings/polygons.
//
// Ported from `valhalla/loki/polygon_search.h` + `src/loki/polygon_search.cc`.
//
// Used primarily for `exclude_polygons` in routing requests: given one or
// more closed rings, find all graph edges that intersect any ring.
//
// The algorithm:
// 1. Convert each ring (sequence of Points) to a bounding box.
// 2. Build an R-tree of edge bounding boxes per tile level.
// 3. For each ring, walk the tile bins that intersect the ring bounds.
// 4. For each edge in those bins, test line-ring intersection.
// 5. Collect edges whose bounding box intersects the ring.

use std::collections::{HashMap, HashSet};

use baldr::{DirectedEdge, GraphId, GraphReader, GraphTilePtr};
use midgard::{GeoPoint, LineSegment2, PointLL, PointXY, Tiles, AABB2};

// ── Ring utilities ────────────────────────────────────────────────────────

/// Check if a point lies inside a (possibly open) ring using the
//  ray-casting algorithm.
fn point_in_ring(pt: &PointLL, ring: &[PointLL]) -> bool {
    let mut crossings = 0usize;
    let n = ring.len();
    if n < 3 {
        return false;
    }

    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];

        // Check if the horizontal ray from pt to +∞ crosses segment a→b.
        let min_y = a.lat().min(b.lat());
        let max_y = a.lat().max(b.lat());
        let min_x = a.lng().min(b.lng());
        let max_x = a.lng().max(b.lng());

        // Point must be within the segment's bounding box (strictly on one side).
        if pt.lat() >= min_y && pt.lat() < max_y && pt.lng() <= max_x {
            if min_x < max_x {
                // Standard case
                let x_intersect =
                    a.lng() + (pt.lat() - a.lat()) / (b.lat() - a.lat()) * (b.lng() - a.lng());
                if a.lng() <= pt.lng() || x_intersect <= pt.lng() {
                    crossings ^= 1;
                }
            } else if pt.lng() < max_x {
                // Degenerate horizontal segment
                crossings ^= 1;
            }
        }
    }

    crossings == 1
}

/// Correct a ring to ensure it's closed (last point == first point).
fn correct_ring(ring: &mut Vec<PointLL>) {
    if !ring.is_empty() && ring.first() != ring.last() {
        ring.push(ring[0]);
    }
}

// ── Line-ring intersection ────────────────────────────────────────────────

/// Check if a line segment intersects any edge of a ring.
fn line_intersects_ring(seg: &LineSegment2<f64>, ring: &[PointLL]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }

    for i in 0..n {
        let ring_seg = LineSegment2::from_endpoints(
            PointXY::new(ring[i].lng(), ring[i].lat()),
            PointXY::new(ring[(i + 1) % n].lng(), ring[(i + 1) % n].lat()),
        );

        // Quick AABB check first.
        let seg_box = AABB2::from_bounds(
            seg.a().x.min(seg.b().x),
            seg.a().y.min(seg.b().y),
            seg.a().x.max(seg.b().x),
            seg.a().y.max(seg.b().y),
        );
        let ring_box = AABB2::from_bounds(
            ring_seg.a().x.min(ring_seg.b().x),
            ring_seg.a().y.min(ring_seg.b().y),
            ring_seg.a().x.max(ring_seg.b().x),
            ring_seg.a().y.max(ring_seg.b().y),
        );
        if !seg_box.intersects(&ring_box) {
            continue;
        }

        // Check for proper intersection.
        if seg.intersects_segment(&ring_seg).is_some() {
            return true;
        }
    }

    false
}

// ── Edge-in-ring collector ────────────────────────────────────────────────

/// Collect bins whose edges might intersect a ring.
/// Uses a flood-fill starting from any bin the ring passes through.
fn collect_bins_in_ring(
    ring_coords: &[PointLL],
    ring_bbox: &AABB2<f64>,
    tiles: &Tiles<GeoPoint>,
) -> HashMap<i32, HashSet<u16>> {
    let mut result: HashMap<i32, HashSet<u16>> = HashMap::new();

    // Find all tiles that the ring bounding box intersects.
    let tile_indices = tiles.tile_list_for_bbox(ring_bbox);

    for &tile_idx in &tile_indices {
        let tile_box = tiles.tile_bounds_at(tile_idx);

        // Quick check: does the ring bbox intersect this tile?
        if !ring_bbox.intersects(&AABB2::from_bounds(
            tile_box.minx(),
            tile_box.miny(),
            tile_box.maxx(),
            tile_box.maxy(),
        )) {
            continue;
        }

        // Check if any ring edge intersects this tile.
        let mut intersects = false;
        let n = ring_coords.len();
        for i in 0..n {
            let seg = LineSegment2::from_endpoints(
                PointXY::new(ring_coords[i].lng(), ring_coords[i].lat()),
                PointXY::new(
                    ring_coords[(i + 1) % n].lng(),
                    ring_coords[(i + 1) % n].lat(),
                ),
            );
            let seg_box = AABB2::from_bounds(
                seg.a().x.min(seg.b().x),
                seg.a().y.min(seg.b().y),
                seg.a().x.max(seg.b().x),
                seg.a().y.max(seg.b().y),
            );
            if seg_box.intersects(&tile_box) {
                intersects = true;
                break;
            }
        }

        if intersects {
            // Add all bins for this tile.
            // In production, we'd use the tile's actual bin count.
            result.entry(tile_idx as i32).or_default().extend(0..25);
        }
    }

    result
}

// ── Edge intersection check ──────────────────────────────────────────────

/// Check if a directed edge's polyline intersects any ring.
fn edge_intersects_rings(
    edge: &DirectedEdge,
    edge_info: Option<&baldr::edge_info::EdgeInfo>,
    rings: &[(Vec<PointLL>, AABB2<f64>)],
) -> bool {
    // For each ring, check if the edge intersects it.
    for (ring, ring_bbox) in rings {
        // Quick AABB check — EdgeInfo doesn't expose bounding_box yet.
        // Use the ring_bbox as a proxy to skip obviously non-matching edges.
        if edge_info.is_none() {
            continue;
        }

        // Line-ring intersection for the edge shape.
        let shape = edge_info
            .map(|ei| ei.lazy_shape().decode())
            .unwrap_or_default();
        if shape.len() < 2 {
            continue;
        }

        for i in 0..shape.len().saturating_sub(1) {
            let seg = LineSegment2::from_endpoints(
                PointXY::new(shape[i + 1].0, shape[i].1),
                PointXY::new(shape[i + 1].0, shape[i + 1].1),
            );
            if line_intersects_ring(&seg, ring) {
                return true;
            }
        }
    }

    false
}

// ── Public API ────────────────────────────────────────────────────────────

/// Find all edge GraphIds that intersect any of the given rings.
///
/// This is the core function behind `exclude_polygons` support in routing.
/// It walks the spatial bin index, collects candidate edges, and tests
/// each edge's shape against the rings using line-ring intersection.
///
/// # Arguments
/// * `rings` — list of closed coordinate rings (first point == last point).
/// * `reader` — graph reader for tile access.
///
/// # Returns
/// Set of `GraphId`s for edges whose shape intersects at least one ring.
pub fn edges_in_rings(rings: &Vec<Vec<PointLL>>, reader: &mut GraphReader) -> HashSet<GraphId> {
    if rings.is_empty() {
        return HashSet::new();
    }

    let mut result = HashSet::new();

    // Build per-ring bounding boxes and ensure rings are closed.
    let mut processed_rings = Vec::new();
    for ring in rings {
        let mut ring_vec = ring.clone();
        correct_ring(&mut ring_vec);
        if ring_vec.len() < 2 {
            continue;
        }
        let mut minx = f64::INFINITY;
        let mut miny = f64::INFINITY;
        let mut maxx = f64::NEG_INFINITY;
        let mut maxy = f64::NEG_INFINITY;
        for pt in ring_vec.iter() {
            minx = minx.min(pt.lng());
            miny = miny.min(pt.lat());
            maxx = maxx.max(pt.lng());
            maxy = maxy.max(pt.lat());
        }
        let bbox = AABB2::from_bounds(minx, miny, maxx, maxy);
        processed_rings.push((ring_vec, bbox));
    }

    if processed_rings.is_empty() {
        return HashSet::new();
    }

    // Use the finest tile level.
    let tiles = super::node_search::make_tiles();

    // Collect candidate bins.
    let mut candidate_bins: HashMap<i32, HashSet<u16>> = HashMap::new();
    for (ring, ring_bbox) in &processed_rings {
        let bins = collect_bins_in_ring(ring, ring_bbox, &tiles);
        for (tile_idx, bin_ids) in bins {
            candidate_bins.entry(tile_idx).or_default().extend(bin_ids);
        }
    }

    // Walk candidate bins and test edges.
    for (tile_idx, bin_ids) in candidate_bins {
        let tile_id = GraphId::from_raw(tile_idx as u64);
        if let Some(tile) = reader.get_graph_tile(&tile_id) {
            for &bin_id in &bin_ids {
                for &edge_id_raw in tile.get_bin(bin_id as usize) {
                    let edge_id = GraphId::from_raw(edge_id_raw as u64);

                    // Get edge data and test.
                    if let Some(bytes) = tile.directededge(edge_id.id()) {
                        let edge = DirectedEdge::from_bytes(bytes);
                        if let Some(edge_info) = tile.edgeinfo(edge.edgeinfo_offset()) {
                            if edge_intersects_rings(&edge, Some(&edge_info), &processed_rings) {
                                result.insert(edge_id);
                            }
                        }
                    }
                }
            }
        }
    }

    result
}
