//! Port of test/geometry.cc (not registered in the upstream CMake, so ignored here too).
//!
//! It exercises `meili::helpers::Project`; meili is not part of the workspace yet, so a
//! verbatim port of that helper (src/meili/geometry_helpers.cc) lives below.
#![allow(
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::needless_raw_string_hashes,
    clippy::manual_assert,
    clippy::manual_midpoint,
    clippy::doc_markdown,
    clippy::items_after_statements,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::explicit_counter_loop,
    clippy::uninlined_format_args,
    clippy::const_is_empty,
    clippy::bool_assert_comparison,
    clippy::assert_is_empty
)]

use midgard::PointLL;
use midgard::encoded::{DECODE_PRECISION, Shape7Decoder, decode7, encode7_default};
use midgard::util::{Projector, length};

/// `meili::helpers::Project`: snapped point, squared distance, segment index, offset.
fn project(
    p: &Projector,
    shape: &mut Shape7Decoder<'_, PointLL>,
    snap_distance: f64,
) -> (PointLL, f64, usize, f64) {
    let first_point = shape.pop().expect("shape");
    let mut closest_point = first_point;
    let mut closest_segment_point = first_point;
    let mut closest_distance = f64::MAX;
    let mut closest_segment = 0usize;
    let mut closest_partial_length = 0.0;
    let mut total_length = 0.0;

    let mut u = first_point;
    let mut i = 0usize;
    while !shape.empty() {
        let v = shape.pop().expect("shape");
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

    // values within double precision of 0 or 1 snap to them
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

#[test]
#[ignore = "not registered in upstream CMake"]
fn geometry_fwd_rev_projection_tols() {
    // real world encoded shape data (C++ `char` values)
    let fwd_bytes: [i8; 280] = [
        -24, -109, -78, 36, -90, -4, -46, 12, 33, 118, 71, 16, 117, 47, 41, 91, 113, 44, 45, 112,
        -125, 1, 80, -67, 1, 54, -1, 1, 117, -31, 2, -43, 1, -33, 1, 21, -93, 2, 15, -25, 1, 47,
        -97, 1, 86, -123, 1, -64, 1, 51, -110, 2, 48, -90, 1, 29, -84, 1, 67, -94, 2, 84, -10, 1,
        -86, 1, 82, -106, 2, 70, -32, 1, 64, -96, 3, -20, 1, -126, 2, 112, -56, 3, 26, -104, 3, 15,
        -30, 3, 101, -48, 3, -87, 1, -28, 3, -107, 1, -62, 1, 113, 118, -81, 1, 110, 27, 56, -106,
        1, 71, -78, 1, -67, 1, -122, 2, -7, 1, -40, 1, -81, 1, -86, 1, 17, 108, 26, -84, 1, -100,
        1, 54, -62, 1, -111, 2, -120, 3, -127, 2, -16, 1, 127, -62, 1, -43, 1, -32, 1, -67, 2, 38,
        -49, 1, -100, 1, 64, 14, -74, 1, 105, -100, 2, -125, 1, -44, 3, -81, 1, -126, 3, -93, 1,
        -64, 1, -67, 2, -82, 3, -85, 1, -36, 1, -75, 1, 48, -67, 1, -128, 1, -111, 1, -72, 2, -59,
        2, -8, 3, -113, 3, -40, 3, -85, 2, -126, 2, -43, 2, -68, 2, -17, 1, -46, 1, -35, 2, -4, 2,
        42, -106, 1, -96, 1, 48, -82, 7, -38, 4, -102, 2, -90, 1, -74, 3, -36, 1, -16, 1, 47, -38,
        2, -105, 2, -70, 1, -37, 1, -34, 2, -85, 2, -44, 1, 117, -106, 2, 91, -42, 2, -68, 1, -18,
        2, -126, 1, -62, 7, -62, 2, -4, 2, -106, 1, -2, 3, -118, 1, -78, 1, -118, 1,
    ];
    let fwd_enc_shape: Vec<u8> = fwd_bytes.iter().map(|&b| b as u8).collect();

    let fwd_shape_points: Vec<PointLL> =
        decode7(&fwd_enc_shape, DECODE_PRECISION).expect("decode7");
    let mut rev_shape_points = fwd_shape_points.clone();
    rev_shape_points.reverse();
    let rev_enc_shape = encode7_default(&rev_shape_points);

    // the length must not depend on direction
    let fwd_shape_length = length(&fwd_shape_points);
    let rev_shape_length = length(&rev_shape_points);
    assert!((fwd_shape_length - rev_shape_length).abs() < 1e-5);

    let gps_points = [
        PointLL::new(13.262609100000001, 38.159699600000003),
        PointLL::new(13.262637200000002, 38.159659599999998),
        PointLL::new(13.262741800000005, 38.159575799999997),
        PointLL::new(13.262665099999999, 38.159486100000001),
        PointLL::new(13.262594400000001, 38.159471100000003),
        PointLL::new(13.262595700000003, 38.159450400000005),
    ];

    for (i, gps_point) in gps_points.iter().enumerate() {
        let projector = Projector::new(gps_point);

        let mut fwd_shape = Shape7Decoder::<PointLL>::new(&fwd_enc_shape);
        let (fwd_proj_point, _, _, fwd_percentage_along) = project(&projector, &mut fwd_shape, 0.0);
        if fwd_percentage_along > 0.0 {
            assert_ne!(1.0 - fwd_percentage_along, 1.0);
        }

        let mut rev_shape = Shape7Decoder::<PointLL>::new(&rev_enc_shape);
        let (rev_proj_point, _, _, rev_percentage_along) = project(&projector, &mut rev_shape, 0.0);
        if rev_percentage_along > 0.0 {
            assert_ne!(1.0 - rev_percentage_along, 1.0);
        }

        // the first gps point projects ~1e-9 along without the snap to 0
        if i == 0 {
            assert_eq!(fwd_percentage_along, 0.0);
            assert_eq!(rev_percentage_along, 1.0);
        }

        // 6 decimal digits is roughly 0.1 m
        let tenth_of_meter_in_deg = 0.000001;
        assert!((fwd_proj_point.lat() - rev_proj_point.lat()).abs() < tenth_of_meter_in_deg);
        assert!((fwd_proj_point.lng() - rev_proj_point.lng()).abs() < tenth_of_meter_in_deg);

        let total_percent = fwd_percentage_along + rev_percentage_along;
        assert!((total_percent - 1.0).abs() < 0.0001);
    }
}
