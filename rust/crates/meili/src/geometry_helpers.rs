//! `valhalla/meili/geometry_helpers.h`, `src/meili/geometry_helpers.cc`.

use midgard::PointLL;
use midgard::encoded::Shape7Decoder;
use midgard::util::Projector;

/// `helpers::Project(p, shape, snap_distance)`: the closest point of a lazily decoded shape to
/// the projector's point, as `(point, squared distance, segment index, percent along)`. Points
/// within `snap_distance` meters of either end snap to it. A shape that fails to decode is
/// treated as ending at the last good point (C++ would throw on the bad varint).
pub fn project(
    p: &Projector,
    shape: &mut Shape7Decoder<'_, PointLL>,
    snap_distance: f64,
) -> (PointLL, f64, usize, f64) {
    let first_point = shape.pop().unwrap_or_default();
    let mut closest_point = first_point;
    let mut closest_segment_point = first_point;
    let mut closest_distance = f64::MAX;
    let mut closest_segment = 0usize;
    let mut closest_partial_length = 0.0f64;
    let mut total_length = 0.0f64;

    let mut u = first_point;
    let mut i = 0usize;
    while !shape.empty() {
        let Ok(v) = shape.pop() else {
            break;
        };
        let projection = p.project(&u, &v);
        let distance = p.approx.distance_squared(&projection);
        if distance < closest_distance {
            closest_point = projection;
            closest_distance = distance;
            closest_segment = i;
            closest_partial_length = total_length;
            closest_segment_point = u;
        }
        total_length += u.distance(&v);
        u = v;
        i += 1;
    }

    closest_partial_length += closest_segment_point.distance(&closest_point);
    let mut percent_along = if total_length > 0.0 {
        closest_partial_length / total_length
    } else {
        0.0
    };

    const DOUBLE_PRECISION_AT_ONE: f64 = 1e-15;
    const VERY_CLOSE_TO_ONE: f64 = 1.0 - DOUBLE_PRECISION_AT_ONE;
    if percent_along < DOUBLE_PRECISION_AT_ONE {
        percent_along = 0.0;
    } else if percent_along > VERY_CLOSE_TO_ONE {
        percent_along = 1.0;
    }

    if total_length * percent_along <= snap_distance {
        closest_point = first_point;
        closest_distance = p.approx.distance_squared(&closest_point);
        closest_segment = 0;
        percent_along = 0.0;
    } else if total_length * (1.0 - percent_along) <= snap_distance {
        closest_point = u;
        closest_distance = p.approx.distance_squared(&closest_point);
        closest_segment = i.wrapping_sub(1);
        percent_along = 1.0;
    }

    (
        closest_point,
        closest_distance,
        closest_segment,
        percent_along,
    )
}

/// [`project`] over a shape given as points (the C++ test helper encodes then decodes).
pub fn project_points(
    p: &Projector,
    shape: &[PointLL],
    snap_distance: f64,
) -> (PointLL, f64, usize, f64) {
    let encoded = midgard::encoded::encode7_default(shape);
    let mut decoder = Shape7Decoder::new(&encoded);
    project(p, &mut decoder, snap_distance)
}
