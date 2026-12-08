//! Port of test/pointll.cc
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
mod common;

use common::expect_near;
use midgard::Coord;
use midgard::PointLL;
use midgard::constants::{K_PI_D, K_RAD_EARTH_METERS_D};

fn ll(x: f64, y: f64) -> PointLL {
    PointLL::new(x, y)
}

#[track_caller]
fn assert_pointll_equal(a: PointLL, b: PointLL) {
    const K_PRECISION: f64 = 1e-7;
    expect_near(a.first, b.first, K_PRECISION);
    expect_near(a.second, b.second, K_PRECISION);
}

#[test]
fn point_ll_test_invalid() {
    let mut p = PointLL::default();
    assert!(
        !p.is_valid(),
        "PointLL default initialization should not be valid"
    );
    p.set(0.0, 0.0);
    assert!(p.is_valid(), "0,0 is a valid coordinate");
    p.invalidate();
    assert!(!p.is_valid(), "Invalidation produced valid coordinates");
}

#[test]
fn point_ll_test_constructor() {
    let p = ll(1.0, 2.0);
    assert_eq!(p.x(), 1.0);
    assert_eq!(p.y(), 2.0);
}

#[track_caller]
fn test_along(l: &[PointLL], d: f64, a: f64) {
    let r = PointLL::heading_along_polyline(l, d);
    expect_near(r, a, 1.);
}

#[track_caller]
fn test_end(l: &[PointLL], d: f64, a: f64) {
    let r = PointLL::heading_at_end_of_polyline(l, d);
    expect_near(r, a, 1.);
}

fn pts(v: &[(f64, f64)]) -> Vec<PointLL> {
    v.iter().map(|&(x, y)| ll(x, y)).collect()
}

#[test]
fn point_ll_test_heading_along_polyline() {
    let empty: Vec<PointLL> = Vec::new();
    expect_near(PointLL::heading_along_polyline(&empty, 30.0), 0.0, 1.0);

    let with_one_point = vec![ll(-70.0, 30.0)];
    expect_near(
        PointLL::heading_along_polyline(&with_one_point, 30.0),
        0.0,
        1.0,
    );

    test_along(
        &pts(&[(-73.986392, 40.755800), (-73.986438, 40.755819)]),
        30.0,
        299.0,
    );
    test_along(
        &pts(&[(-73.986438, 40.755819), (-73.986484, 40.755681)]),
        30.0,
        194.0,
    );
    test_along(
        &pts(&[
            (-73.985777, 40.755539),
            (-73.986440, 40.755820),
            (-73.986617, 40.755254),
        ]),
        30.0,
        299.0,
    );

    // Partial roundabout
    test_along(
        &pts(&[
            (-76.316360, 39.494102),
            (-76.316360, 39.494129),
            (-76.316376, 39.494152),
            (-76.316391, 39.494175),
            (-76.316422, 39.494194),
            (-76.316444, 39.494209),
            (-76.316483, 39.494221),
            (-76.316521, 39.494228),
        ]),
        30.0,
        315.0,
    );

    // north (0)
    test_along(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612681, 39.294897),
            (-76.612708, 39.295208),
        ]),
        30.0,
        0.0,
    );

    // east (90)
    test_along(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612508, 39.294535),
            (-76.612359, 39.294541),
            (-76.612151, 39.294545),
        ]),
        30.0,
        90.0,
    );

    // south (176)
    test_along(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612670, 39.294447),
            (-76.612666, 39.294378),
            (-76.612659, 39.294280),
        ]),
        30.0,
        176.0,
    );

    // west (266)
    test_along(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612789, 39.294527),
            (-76.612898, 39.294525),
            (-76.613033, 39.294523),
        ]),
        30.0,
        266.0,
    );
}

#[test]
fn point_ll_test_heading_at_end_of_polyline() {
    let empty: Vec<PointLL> = Vec::new();
    expect_near(PointLL::heading_at_end_of_polyline(&empty, 30.0), 0.0, 1.0);

    let with_one_point = vec![ll(-70.0, 30.0)];
    expect_near(
        PointLL::heading_at_end_of_polyline(&with_one_point, 30.0),
        0.0,
        1.0,
    );

    test_end(
        &pts(&[(-73.986392, 40.755800), (-73.986438, 40.755819)]),
        30.0,
        299.0,
    );
    test_end(
        &pts(&[(-73.986438, 40.755819), (-73.986484, 40.755681)]),
        30.0,
        194.0,
    );
    test_end(
        &pts(&[
            (-73.985777, 40.755539),
            (-73.986440, 40.755820),
            (-73.986617, 40.755254),
        ]),
        30.0,
        194.0,
    );

    // Partial roundabout
    test_end(
        &pts(&[
            (-76.316360, 39.494102),
            (-76.316360, 39.494129),
            (-76.316376, 39.494152),
            (-76.316391, 39.494175),
            (-76.316422, 39.494194),
            (-76.316444, 39.494209),
            (-76.316483, 39.494221),
            (-76.316521, 39.494228),
        ]),
        30.0,
        315.0,
    );

    // north (356)
    test_end(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612681, 39.294897),
            (-76.612708, 39.295208),
        ]),
        30.0,
        356.0,
    );

    // east (88)
    test_end(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612508, 39.294535),
            (-76.612359, 39.294541),
            (-76.612151, 39.294545),
        ]),
        30.0,
        88.0,
    );

    // south (176)
    test_end(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612670, 39.294447),
            (-76.612666, 39.294378),
            (-76.612659, 39.294280),
        ]),
        30.0,
        176.0,
    );

    // west (266)
    test_end(
        &pts(&[
            (-76.612682, 39.294540),
            (-76.612789, 39.294527),
            (-76.612898, 39.294525),
            (-76.613033, 39.294523),
        ]),
        30.0,
        266.0,
    );
}

#[test]
fn point_ll_test_heading_precision() {
    let actual = ll(11.6057196, 48.1032867).heading(&ll(11.6056538, 48.1035118));
    let expected = 348.954542;
    expect_near(actual, expected, 0.000001);
}

#[track_caller]
fn try_closest_point(
    mut points: Vec<PointLL>,
    pt: PointLL,
    expected_pt: PointLL,
    expected_dist: f64,
    mut expected_idx: i32,
    expected_inverse_idx: i32,
    mut begin_idx: i32,
) {
    for reverse in 0..2 {
        let mut forward = f64::INFINITY;
        let mut backward = 0.0;
        if reverse == 1 {
            points.reverse();
            if points.len() > 1 {
                begin_idx = (points.len() as i32 - 1) - begin_idx;
            }
            std::mem::swap(&mut forward, &mut backward);
            expected_idx = expected_inverse_idx;
        }

        let result = pt.closest_point_with(&points, begin_idx, forward, backward);
        let result_pt = result.0;
        assert!(
            result_pt.approximately_equal(&expected_pt),
            "TryClosestPoint point test failed - found: {},{} | expected: {},{}",
            result_pt.lat(),
            result_pt.lng(),
            expected_pt.lat(),
            expected_pt.lng()
        );
        expect_near(result.1, expected_dist, 0.5);
        assert_eq!(result.2, expected_idx);
    }
}

#[track_caller]
fn try_closest_point_no_distance(
    points: &[PointLL],
    pt: PointLL,
    expected_pt: PointLL,
    expected_idx: i32,
) {
    let result = pt.closest_point(points);
    assert!(
        result.0.approximately_equal(&expected_pt),
        "TryClosestPointNoDistance point test failed - found: {},{} | expected: {},{}",
        result.0.lat(),
        result.0.lng(),
        expected_pt.lat(),
        expected_pt.lng()
    );
    assert_eq!(result.2, expected_idx);
}

#[test]
fn point_ll_test_closest_point() {
    // Test no points
    try_closest_point(
        Vec::new(),
        ll(-76.299179, 40.042572),
        PointLL::default(),
        f64::MAX,
        -1,
        -1,
        0,
    );

    // Test one point
    let pts1 = vec![ll(-76.299171, 40.042519)];
    try_closest_point(
        pts1,
        ll(-76.299179, 40.042572),
        ll(-76.299171, 40.042519),
        5.933,
        0,
        0,
        0,
    );

    let points = vec![
        ll(-76.299171, 40.042519),
        ll(-76.298851, 40.042549),
        ll(-76.297806, 40.042671),
        ll(-76.297691, 40.042015),
        ll(-76.296837, 40.042099),
    ];

    // Closest to the 1st point
    try_closest_point(
        points.clone(),
        ll(-76.299189, 40.042572),
        ll(-76.299171, 40.042519),
        5.933,
        0,
        4,
        0,
    );

    // Closest along the 2nd segment
    try_closest_point(
        points.clone(),
        ll(-76.298477, 40.042645),
        ll(-76.298470, 40.042595),
        5.592,
        1,
        2,
        0,
    );

    // Closest to third shape point
    try_closest_point(
        points.clone(),
        ll(-76.297806, 40.042671),
        ll(-76.297806, 40.042671),
        0.,
        2,
        2,
        0,
    );

    // Closest along the 3rd segment
    try_closest_point(
        points.clone(),
        ll(-76.297752, 40.042183),
        ll(-76.297722, 40.042187),
        2.592,
        2,
        1,
        0,
    );

    // Closest along the 3rd segment with begin_index = 2
    try_closest_point(
        points.clone(),
        ll(-76.297752, 40.042183),
        ll(-76.297722, 40.042187),
        2.592,
        2,
        1,
        2,
    );

    // Closest along the 4th segment
    try_closest_point(
        points.clone(),
        ll(-76.297020, 40.042133),
        ll(-76.297012, 40.042084),
        5.491,
        3,
        0,
        0,
    );

    // Closest to the last point
    try_closest_point(
        points.clone(),
        ll(-76.296700, 40.042114),
        ll(-76.296837, 40.042099),
        11.78,
        4,
        0,
        0,
    );

    // Closest to the last point with begin_index = 4 - therefore, special case of one point
    try_closest_point(
        points.clone(),
        ll(-76.296700, 40.042114),
        ll(-76.296837, 40.042099),
        11.78,
        4,
        0,
        4,
    );

    // Invalid begin_index of 5
    try_closest_point(
        points,
        ll(-76.299179, 40.042572),
        PointLL::default(),
        f64::MAX,
        -1,
        -1,
        5,
    );

    // Try at high latitude where we need to properly project the closest point
    let shape = vec![ll(-97.2987, 50.4072), ll(-97.3208, 50.4265)];
    try_closest_point_no_distance(&shape, ll(-97.3014, 50.4212), ll(-97.310097, 50.417156), 0);
}

#[test]
fn point_ll_test_within_convex_polygon() {
    let poly = vec![
        ll(2.0, 2.0),
        ll(0.0, 4.0),
        ll(-10.0, 0.0),
        ll(0.0, -4.0),
        ll(2.0, -2.0),
    ];

    // Inside
    assert!(ll(0.0, 0.0).within_polygon(&poly));

    // Check a vertex - should be inside
    assert!(ll(0.0, -3.99).within_polygon(&poly));
    assert!(ll(1.99, -2.0).within_polygon(&poly));

    // Outside
    assert!(!ll(15.0, 4.0).within_polygon(&poly));
    assert!(!ll(2.5, 0.0).within_polygon(&poly));
    assert!(!ll(-3.0, 3.0).within_polygon(&poly));
    assert!(!ll(1.0, -3.5).within_polygon(&poly));
}

#[test]
fn point_ll_test_mid_point() {
    // lines of longitude are geodesics
    let mid = ll(0.0, 90.0).midpoint(&ll(0.0, 0.0));
    assert_pointll_equal(mid, ll(0.0, 45.0));
    let mid = ll(0.0, 90.0).midpoint(&ll(0.0, -66.0));
    assert_pointll_equal(mid, ll(0.0, 12.0));

    // 180 degrees apart along a parallel the geodesic crosses the pole
    let mid = ll(-23.0, 45.0).midpoint(&ll(157.0, 45.0));
    assert_eq!(mid.second, 90.0);

    // northern hemisphere midpoints bulge north
    let mid = ll(-15.0, 45.0).midpoint(&ll(15.0, 45.0));
    assert!(mid.second > 45.1);
    let mid = ll(-80.0, 1.0).midpoint(&ll(80.0, 1.0));
    assert!(mid.second > 1.1);

    // southern hemisphere midpoints bulge south
    let mid = ll(-15.0, -45.0).midpoint(&ll(15.0, -45.0));
    assert!(mid.second < -45.1);
    let mid = ll(-80.0, -1.0).midpoint(&ll(80.0, -1.0));
    assert!(mid.second < -1.1);

    // the equator is a geodesic
    let mid = ll(-15.0, 0.0).midpoint(&ll(15.0, 0.0));
    assert_pointll_equal(mid, ll(0.0, 0.0));
    let mid = ll(-170.0, 0.0).midpoint(&ll(160.0, 0.0));
    assert_pointll_equal(mid, ll(175.0, 0.0));

    // a random geodesic
    let mid = ll(-12.5, 4.0).point_along_segment(&ll(7.123, -18.945), 0.33);
    let mdist = ll(-12.5, 4.0).distance(&mid);
    let dist = ll(-12.5, 4.0).distance(&ll(7.123, -18.945));
    expect_near(mdist, 0.33 * dist, 1e-8);
    let mid = ll(81.2366, -34.54987).point_along_segment(&ll(-176.123, 81.945), 0.66);
    let mdist = ll(81.2366, -34.54987).distance(&mid);
    let dist = ll(81.2366, -34.54987).distance(&ll(-176.123, 81.945));
    expect_near(mdist, 0.66 * dist, 1e-8);
}

#[test]
fn point_ll_test_distance() {
    let d = ll(-90.0, 0.0).distance(&ll(90.0, 0.0));
    assert_eq!(
        d,
        K_PI_D * K_RAD_EARTH_METERS_D,
        "Distance 180 from each other should be PI * earth radius"
    );

    let d = ll(-90.0, 0.0).distance(&ll(-90.0, 0.0));
    assert_eq!(d, 0.0, "Distance between same points should be 0");

    let d = ll(45.0, 45.0).distance(&ll(45.0, 40.0));
    expect_near(d, 556599.5, 1.0);
}
