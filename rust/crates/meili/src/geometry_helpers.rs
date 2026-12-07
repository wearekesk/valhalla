// Valhalla meili — Geometry helpers for map matching.
//
// Ported from `valhalla/meili/geometry_helpers.h`.
//
/// Project a point onto a polyline and return the projected point, squared distance, and offset.
///
/// # Arguments
/// * `shape` — The polyline to project onto.
/// * `point` — The point to project.
/// * `snap_distance` — Maximum snap distance (0.0 = no limit).
///
/// # Returns
/// `(projected_point, squared_distance, segment_index, offset_along_segment)`
pub fn project_onto_shape(
    shape: &[midgard::PointLL],
    point: &midgard::PointLL,
    snap_distance: f64,
) -> (midgard::PointLL, f64, usize, f64) {
    if shape.len() < 2 {
        return (point.clone(), 0.0, 0, 0.0);
    }

    let mut best_point = point.clone();
    let mut best_sq_dist = f64::MAX;
    let mut best_seg_idx = 0;
    let mut best_offset = 0.0;

    for i in 0..shape.len() - 1 {
        let (proj, sq_dist, offset) = project_onto_segment(&shape[i], &shape[i + 1], point);
        if sq_dist < best_sq_dist {
            best_sq_dist = sq_dist;
            best_point = proj;
            best_seg_idx = i;
            best_offset = offset;
        }
    }

    (best_point, best_sq_dist, best_seg_idx, best_offset)
}

/// Project a point onto a line segment.
///
/// # Returns
/// `(projected_point, squared_distance, normalized_offset [0..1])`
pub fn project_onto_segment(
    a: &midgard::PointLL,
    b: &midgard::PointLL,
    point: &midgard::PointLL,
) -> (midgard::PointLL, f64, f64) {
    let ab_x = b.lng() - a.lng();
    let ab_y = b.lat() - a.lat();
    let ap_x = point.lng() - a.lng();
    let ap_y = point.lat() - a.lat();

    let ab_sq = ab_x * ab_x + ab_y * ab_y;
    if ab_sq == 0.0 {
        // Segment is a point
        let dist = a.distance(point);
        return (a.clone(), dist as f64 * dist as f64, 0.0);
    }

    // Project point onto line, clamped to segment
    let t = ((ap_x * ab_x + ap_y * ab_y) / ab_sq).clamp(0.0, 1.0);

    let proj_lng = a.lng() + t * ab_x;
    let proj_lat = a.lat() + t * ab_y;
    let proj = midgard::PointLL::from_lng_lat(proj_lng, proj_lat);

    let dist = a.distance(&proj);
    let sq_dist = dist as f64 * dist as f64;

    (proj, sq_dist, t)
}
