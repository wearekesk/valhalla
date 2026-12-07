//! Port of `valhalla/loki/polygon_search.h` and `src/loki/polygon_search.cc`: the edges
//! excluded by `exclude_polygons`.

use std::collections::{HashMap, HashSet, VecDeque};

use baldr::GraphId;
use errors::ValhallaError;
use proto::{Options, Ring};
use sif::CostPtr;
use static_aabb2d_index::{StaticAABB2DIndex, StaticAABB2DIndexBuilder};

use crate::pbf::LatLngExt;
use graph_reader::GraphReader;
use midgard::util::{point_in_poly, polygon_area};
use midgard::{AABB2, DistanceApproximator, LineSegment2, PointLL};

const K_BINS_DIM: u16 = 5;

/// Can't deal with segments that cross the antimeridian.
fn crosses_antimeridian(lon1: f64, lon2: f64) -> bool {
    (lon2 - lon1).abs() > 180.0
}

/// Whether the closest point of the box to the circle center is outside the circle.
fn circle_outside_bounds(center: &PointLL, radius_sq: f32, b: &AABB2<PointLL>) -> bool {
    let closest = PointLL::new(
        center.lng().clamp(b.minx(), b.maxx()),
        center.lat().clamp(b.miny(), b.maxy()),
    );
    center.distance_squared(&closest) > f64::from(radius_sq)
}

/// `flatbush::Flatbush<double>` over the ring's segments; `None` for a ring without segments.
struct RTree(Option<StaticAABB2DIndex<f64>>);

impl RTree {
    fn search(&self, b: &AABB2<PointLL>) -> Vec<usize> {
        self.0.as_ref().map_or_else(Vec::new, |t| {
            t.query(b.minx(), b.miny(), b.maxx(), b.maxy())
        })
    }
}

fn box_from_shape(shape: &[PointLL]) -> AABB2<PointLL> {
    let (mut minx, mut miny, mut maxx, mut maxy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in shape {
        minx = minx.min(p.lng());
        maxx = maxx.max(p.lng());
        miny = miny.min(p.lat());
        maxy = maxy.max(p.lat());
    }
    AABB2::new(minx, miny, maxx, maxy)
}

/// Ray casting supported by the r-tree on the ring segments.
fn point_in_ring(pt: &PointLL, ring: &[PointLL], rtree: &RTree) -> bool {
    // cast a ray rightward from pt, count crossings
    let mut crossings = 0;
    for idx in rtree.search(&AABB2::new(pt.lng(), pt.lat(), f64::MAX, pt.lat())) {
        let a = &ring[idx];
        let b = &ring[idx + 1];
        // skip if the ray does not intersect with the segment (half open to avoid double counting
        // at vertices)
        if !((a.lat() <= pt.lat() && b.lat() > pt.lat())
            || (b.lat() <= pt.lat() && a.lat() > pt.lat()))
        {
            continue;
        }
        // x coordinate of the intersection of segment ab with the horizontal ray
        let x_intersect =
            a.lng() + (pt.lat() - a.lat()) * (b.lng() - a.lng()) / (b.lat() - a.lat());
        if pt.lng() < x_intersect {
            crossings += 1;
        }
    }
    crossings % 2 == 1
}

/// Whether any segment of the line intersects the ring, or the line is inside it.
fn line_intersects_ring(shape: &[PointLL], ring: &[PointLL], rtree: &RTree) -> bool {
    for seg in shape.windows(2) {
        let b = box_from_shape(seg);
        for idx in rtree.search(&b) {
            if LineSegment2::new(seg[0], seg[1])
                .intersect(&LineSegment2::new(ring[idx], ring[idx + 1]))
                .is_some()
            {
                return true;
            }
        }
    }
    // no ring segment intersected any shape segment, the shape could still be fully inside
    shape.first().is_some_and(|p| point_in_ring(p, ring, rtree))
}

fn to_value(tileid: u32, bin: u16) -> u64 {
    u64::from(tileid) | (u64::from(bin) << 32)
}

/// tile -> bin -> ring indices
type BinsCollector = HashMap<u32, HashMap<u16, Vec<usize>>>;

/// Closes open rings and makes them clockwise.
fn correct_ring(ring: &mut Vec<PointLL>) {
    let (Some(first), Some(last)) = (ring.first().copied(), ring.last().copied()) else {
        return;
    };
    if first.lat() != last.lat() || first.lng() != last.lng() {
        ring.push(first);
    }
    if polygon_area(ring) > 0.0 {
        ring.reverse();
    }
}

fn pbf_to_ring(ring_pbf: &Ring) -> Vec<PointLL> {
    let mut ring: Vec<PointLL> = ring_pbf
        .coords
        .iter()
        .map(|c| PointLL::new(c.lng(), c.lat()))
        .collect();
    correct_ring(&mut ring);
    ring
}

/// `edges_in_rings`: the edges (and their opposing edges) intersecting or inside any of the
/// request's `exclude_polygons`.
pub fn edges_in_rings(
    options: &Options,
    reader: &GraphReader,
    costing: &CostPtr,
    max_length: f32,
    max_vertices: usize,
) -> Result<HashSet<GraphId>, ValhallaError> {
    // protect for bogus input
    let rings_pbf = &options.exclude_polygons;
    let first_ok = rings_pbf
        .first()
        .and_then(|r| r.coords.first())
        .is_some_and(|c| c.has_lat_case() && c.has_lng_case());
    if !first_ok {
        return Ok(HashSet::new());
    }

    // keep a lookup for the excluded levels per ring/feature
    let mut exclude_levels: Vec<HashSet<u32>> = vec![HashSet::new(); rings_pbf.len()];
    for (i, levels) in options
        .exclude_levels
        .iter()
        .enumerate()
        .take(rings_pbf.len())
    {
        for &l in &levels.levels {
            exclude_levels[i].insert(l.to_bits());
        }
    }

    // convert to vector and check length restriction
    let mut rings_length = 0.0f64;
    let mut vertex_count = 0usize;
    let mut rings: Vec<(Vec<PointLL>, AABB2<PointLL>)> = Vec::with_capacity(rings_pbf.len());
    for ring_pbf in rings_pbf {
        let coords = pbf_to_ring(ring_pbf);
        let b = AABB2::from_pts(&coords);
        for w in coords.windows(2) {
            rings_length += w[0].distance(&w[1]);
            // can't deal with polygons that cross the AM
            if crosses_antimeridian(w[0].lng(), w[1].lng()) {
                return Err(ValhallaError::from_code(177));
            }
        }
        vertex_count += coords.len();
        rings.push((coords, b));
    }

    if rings_length > f64::from(max_length) {
        return Err(ValhallaError::new(
            167,
            &format!("{} meters", max_length as usize),
        ));
    }
    if vertex_count > max_vertices {
        return Err(ValhallaError::new(176, &max_vertices.to_string()));
    }

    // one r-tree per ring indexing its segments
    let rtrees: Vec<RTree> = rings
        .iter()
        .map(|(ring, _)| {
            if ring.len() < 2 {
                return RTree(None);
            }
            let mut builder = StaticAABB2DIndexBuilder::new(ring.len() - 1);
            for seg in ring.windows(2) {
                let b = box_from_shape(seg);
                builder.add(b.minx(), b.miny(), b.maxx(), b.maxy());
            }
            RTree(builder.build().ok())
        })
        .collect();

    // the lowest level and its tiles
    let tiles = &crate::local_level().tiles;
    let bin_level = u32::from(crate::local_level().level);

    // keep track which tile's bins intersect which rings
    let mut avoid_edge_ids: HashSet<GraphId> = HashSet::new();
    let mut contained_bins: BinsCollector = HashMap::with_capacity(200);
    let mut bins_intersected: BinsCollector = HashMap::new();

    // first pull out all *unique* bins which intersect the boundaries
    for (ring_idx, ring) in rings.iter().enumerate() {
        let line_intersection = tiles.intersect(&ring.0);
        for (tile, bins) in &line_intersection {
            for &b in bins {
                bins_intersected
                    .entry(*tile as u32)
                    .or_default()
                    .entry(b)
                    .or_default()
                    .push(ring_idx);
            }
        }
        let on_boundary = |t: u32, b: u16| {
            line_intersection
                .get(&(t as i32))
                .is_some_and(|s| s.contains(&b))
        };

        // flood fill to find all bins completely inside the ring, starting from a bin next to the
        // boundary whose center is inside the ring. only the first area found is filled, so very
        // large and oddly concave polygons might not work
        let mut start_bin: Option<(u32, u16)> = None;
        'outer: for (tile_id, bin_map) in &line_intersection {
            for &bin_id in bin_map {
                for neighbor in tiles.get_neighboring_bins(*tile_id as u32, bin_id as i16, false) {
                    // skip neighbors that are themselves on the boundary
                    if on_boundary(neighbor.0, neighbor.1) {
                        continue;
                    }
                    let bbox = tiles.bin_bbox(neighbor.0 as i32, neighbor.1);
                    let center = PointLL::new(
                        (bbox.minx() + bbox.maxx()) * 0.5,
                        (bbox.miny() + bbox.maxy()) * 0.5,
                    );
                    if point_in_poly(&center, &ring.0) {
                        start_bin = Some(neighbor);
                        break 'outer;
                    }
                }
            }
        }

        if let Some(start) = start_bin {
            let mut processed_bins: HashSet<u64> = HashSet::new();
            let mut bin_queue = VecDeque::from([start]);
            processed_bins.insert(to_value(start.0, start.1));
            let mut n = 0usize;
            while let Some(bin) = bin_queue.pop_front() {
                if n >= 1_000_000 {
                    break;
                }
                n += 1;
                // settle this bin and add its neighbors
                contained_bins
                    .entry(bin.0)
                    .or_default()
                    .entry(bin.1)
                    .or_default()
                    .push(ring_idx);
                // skip diagonal neighbors, the Bresenham bins don't move diagonally either
                for neighbor in tiles.get_neighboring_bins(bin.0, bin.1 as i16, true) {
                    if !processed_bins.insert(to_value(neighbor.0, neighbor.1)) {
                        continue;
                    }
                    if on_boundary(neighbor.0, neighbor.1) {
                        continue;
                    }
                    bin_queue.push_back(neighbor);
                }
            }
        }
    }

    let mut check_bins = |tileid: u32, bin: u16, ring_locs: &[usize], intersect: bool| {
        let Some(bin_tile) = reader.get_graph_tile(GraphId::new(tileid, bin_level, 0)) else {
            return;
        };
        let has_bounding_circles = bin_tile.header().has_bounding_circles();
        let edges = bin_tile
            .get_bin(bin as usize)
            .map_or_default(<[GraphId]>::to_vec);
        let circles = bin_tile
            .get_bounding_circles(bin as usize)
            .map_or_default(<[_]>::to_vec);
        let bounds = tiles.tile_bounds_id(tileid as i32);
        let mut tile = Some(bin_tile.clone());
        for (edge_index, &edge_id) in edges.iter().enumerate() {
            if avoid_edge_ids.contains(&edge_id) {
                continue;
            }
            let mut radius = 0.0f64;
            let mut radius_sq = 0.0f32;
            let mut circle: (PointLL, f64) = (PointLL::new(0.0, 0.0), 0.0);
            // if we need to check each bin edge individually, prepare its bounding circle
            if intersect {
                let ss = tiles.subdivision_size();
                let lat_offset = f32::from(bin / K_BINS_DIM) * ss + ss / 2.0;
                let lng_offset = f32::from(bin % K_BINS_DIM) * ss + ss / 2.0;
                let bin_center = PointLL::new(
                    bounds.minx() + f64::from(lng_offset),
                    bounds.miny() + f64::from(lat_offset),
                );
                let approx = DistanceApproximator::new(&bin_center);
                if has_bounding_circles
                    && circles
                        .get(edge_index)
                        .is_some_and(baldr::DiscretizedBoundingCircle::is_valid)
                {
                    circle =
                        circles[edge_index].get(approx.get_meters_per_lng_degree(), bin_center);
                }
                radius = circle.1;
                radius_sq = (radius * radius) as f32;
            }

            if edge_id.tile_base()
                != tile
                    .as_ref()
                    .map_or(GraphId::INVALID, |t| t.header().graphid().tile_base())
                && !reader.get_graph_tile_reuse(edge_id, &mut tile)
            {
                continue;
            }
            let Some(t) = tile.clone() else {
                continue;
            };
            let Ok(edge) = t.directededge(edge_id.id() as usize).copied() else {
                continue;
            };
            let mut opp_tile = tile.clone();
            let mut opp_id = GraphId::INVALID;

            // bail if we wouldnt be allowed on this edge anyway, nor its opposing
            if !costing.allowed_edge(&edge, &t, edge_id, 0) {
                let (id, opp_edge) = reader.get_opposing_edge_with(edge_id, &mut opp_tile);
                opp_id = id;
                let allowed = match (opp_edge, &opp_tile) {
                    (Some(oe), Some(ot)) if id.is_valid() => costing.allowed_edge(&oe, ot, id, 0),
                    _ => false,
                };
                if !allowed {
                    continue;
                }
            }

            let mut exclude = false;
            let mut shape: Option<Vec<PointLL>> = None;
            let edgeinfo = || t.edgeinfo(&edge).ok();
            for &ring_loc in ring_locs {
                // if intersect is false, the bin is entirely within the ring
                let mut intersects = !intersect;
                let ring = &rings[ring_loc];
                let rtree = &rtrees[ring_loc];

                // check edges individually when there is no bounding circle, or there is one and
                // it touches the ring's bounding box
                if intersect
                    && (radius == 0.0 || !circle_outside_bounds(&circle.0, radius_sq, &ring.1))
                    && !intersects
                {
                    let s = shape.get_or_insert_with(|| {
                        edgeinfo().and_then(|e| e.shape().ok()).unwrap_or_default()
                    });
                    intersects = line_intersects_ring(s, &ring.0, rtree);
                }

                // if the edge shape intersects the ring, check if the user passed levels
                if intersects {
                    if exclude_levels[ring_loc].is_empty() {
                        exclude = true;
                        break;
                    }
                    // only exclude the edges which run on (not across) that level
                    let levels = edgeinfo()
                        .and_then(|e| e.levels().ok())
                        .map_or_default(|l| l.0);
                    if levels.len() == 1
                        && levels[0].0 == levels[0].1
                        && exclude_levels[ring_loc].contains(&levels[0].0.to_bits())
                    {
                        exclude = true;
                        break;
                    }
                }
            }
            if exclude {
                avoid_edge_ids.insert(edge_id);
                let opp = if opp_id.is_valid() {
                    opp_id
                } else {
                    reader.get_opposing_edge_id(edge_id, &mut opp_tile)
                };
                avoid_edge_ids.insert(opp);
            }
        }
    };

    for (tileid, bins) in &contained_bins {
        for (bin, ring_locs) in bins {
            check_bins(*tileid, *bin, ring_locs, false);
        }
    }
    for (tileid, bins) in &bins_intersected {
        for (bin, ring_locs) in bins {
            check_bins(*tileid, *bin, ring_locs, true);
        }
    }
    Ok(avoid_edge_ids)
}
