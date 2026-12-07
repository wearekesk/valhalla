//! Port of test/linesegment2.cc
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
use midgard::constants::K_EPSILON;
use midgard::{LineSegment2, Point2, PointLL};

const EPS: f64 = K_EPSILON as f64;

fn p(x: f32, y: f32) -> Point2 {
    Point2::new(x, y)
}

fn ll(x: f32, y: f32) -> PointLL {
    PointLL::new(f64::from(x), f64::from(y))
}

fn seg(a: Point2, b: Point2) -> LineSegment2<Point2> {
    LineSegment2::new(a, b)
}

#[test]
fn linesegment_test_default_constructor() {
    let l = LineSegment2::<Point2>::default();
    let expected = seg(p(0.0, 0.0), p(0.0, 0.0));
    assert!(l.approximately_equal(&expected));
}

#[track_caller]
fn try_distance(pt: Point2, s: &LineSegment2<Point2>, res: f32, exp: Point2) {
    let (d, closest) = s.distance(&pt);
    expect_near(f64::from(d), f64::from(res), EPS);
    expect_near(f64::from(closest.x()), f64::from(exp.x()), EPS);
    expect_near(f64::from(closest.y()), f64::from(exp.y()), EPS);
}

#[test]
fn linesegment_test_distance() {
    let a = p(-2.0, -2.0);
    let b = p(4.0, 4.0);
    let s1 = seg(a, b);

    // Case 1 - point is "before start" of segment. a is closest
    try_distance(p(-4.0, -2.0), &s1, 2.0, a);
    // Case 2 - point is after end of segment. b is closest
    try_distance(p(6.0, 4.0), &s1, 2.0, b);
    // Case 3 - closest point is along segment
    try_distance(p(0.0, 2.0), &s1, 2.0f32.sqrt(), p(1.0, 1.0));
}

#[track_caller]
fn try_intersect(s1: &LineSegment2<Point2>, s2: &LineSegment2<Point2>, res: bool, exp: Point2) {
    let i = s1.intersect(s2);
    assert_eq!(i.is_some(), res);
    if let Some(i) = i {
        expect_near(f64::from(i.x()), f64::from(exp.x()), EPS);
        expect_near(f64::from(i.y()), f64::from(exp.y()), EPS);
    }
}

#[track_caller]
fn try_intersect_ll(
    s1: &LineSegment2<PointLL>,
    s2: &LineSegment2<PointLL>,
    res: bool,
    exp: PointLL,
) {
    let i = s1.intersect(s2);
    assert_eq!(i.is_some(), res);
    if let Some(i) = i {
        expect_near(i.x(), exp.x(), EPS);
        expect_near(i.y(), exp.y(), EPS);
    }
}

#[test]
fn linesegment_test_intersect() {
    let s1 = seg(p(-2.0, -2.0), p(4.0, 4.0));

    // Case 1 - beyond end of s1
    try_intersect(&s1, &seg(p(8.0, 10.0), p(4.0, 2.0)), false, p(0.0, 0.0));
    // Case 2 - before start of s1
    try_intersect(&s1, &seg(p(-10.0, 5.0), p(-14.0, -5.0)), false, p(0.0, 0.0));
    // Case 3 - s1 beyond end of s4
    try_intersect(&s1, &seg(p(0.0, -5.0), p(-1.0, -2.0)), false, p(0.0, 0.0));
    // Case 4 - s1 before start of s5
    try_intersect(&s1, &seg(p(0.0, 5.0), p(1.0, 3.0)), false, p(0.0, 0.0));
    // Case 3 - intersection
    try_intersect(&s1, &seg(p(-2.0, 2.0), p(2.0, -2.0)), true, p(0.0, 0.0));
    // Case 4 - parallel line segments should not intersect
    try_intersect(&s1, &seg(p(-3.0, -2.0), p(3.0, 4.0)), false, p(0.0, 0.0));

    // Same cases with PointLL
    let lseg = |a: PointLL, b: PointLL| LineSegment2::new(a, b);
    let s1ll = lseg(ll(-2.0, -2.0), ll(4.0, 4.0));
    try_intersect_ll(
        &s1ll,
        &lseg(ll(8.0, 10.0), ll(4.0, 2.0)),
        false,
        ll(0.0, 0.0),
    );
    try_intersect_ll(
        &s1ll,
        &lseg(ll(-10.0, 5.0), ll(-14.0, -5.0)),
        false,
        ll(0.0, 0.0),
    );
    try_intersect_ll(
        &s1ll,
        &lseg(ll(0.0, -5.0), ll(-1.0, -2.0)),
        false,
        ll(0.0, 0.0),
    );
    try_intersect_ll(
        &s1ll,
        &lseg(ll(0.0, 5.0), ll(1.0, 3.0)),
        false,
        ll(0.0, 0.0),
    );
    try_intersect_ll(
        &s1ll,
        &lseg(ll(-2.0, 2.0), ll(2.0, -2.0)),
        true,
        ll(0.0, 0.0),
    );
    try_intersect_ll(
        &s1ll,
        &lseg(ll(-3.0, -2.0), ll(3.0, 4.0)),
        false,
        ll(0.0, 0.0),
    );
}

#[track_caller]
fn try_poly_clip(
    s1: &LineSegment2<Point2>,
    poly: &[Point2],
    res: bool,
    clip_res: &LineSegment2<Point2>,
) {
    let clip = s1.clip_to_polygon(poly);
    assert_eq!(
        clip.is_some(),
        res,
        "LineSegment ClipToPolygon intersection test failed"
    );
    let clip_segment = clip.unwrap_or_default();
    assert!(
        clip_res.approximately_equal(&clip_segment),
        "LineSegment ClipToPolygon clipped segment mismatch: should be {:?}",
        clip_segment
    );
}

#[test]
fn linesegment_test_poly_intersect() {
    let poly = vec![
        p(2.0, 2.0),
        p(0.0, 4.0),
        p(-10.0, 0.0),
        p(0.0, -4.0),
        p(2.0, -2.0),
    ];

    // First point inside
    let s1 = seg(p(0.0, 0.0), p(4.0, 12.0));
    assert!(s1.intersect_polygon(&poly));
    try_poly_clip(&s1, &poly, true, &seg(p(0.0, 0.0), p(1.0, 3.0)));

    // Second point inside
    let s2 = seg(p(4.0, 12.0), p(0.0, 0.0));
    assert!(s2.intersect_polygon(&poly));
    try_poly_clip(&s2, &poly, true, &seg(p(1.0, 3.0), p(0.0, 0.0)));

    // Segment parallel to an edge and outside
    let s3 = seg(p(4.0, -5.0), p(4.0, 5.0));
    assert!(!s3.intersect_polygon(&poly));
    try_poly_clip(&s3, &poly, false, &seg(p(0.0, 0.0), p(0.0, 0.0)));

    // Passing through
    let s4 = seg(p(-5.0, -5.0), p(5.0, 5.0));
    assert!(s4.intersect_polygon(&poly));
    try_poly_clip(&s4, &poly, true, &seg(p(-2.857143, -2.857143), p(2.0, 2.0)));

    // No intersect with early out
    let s5 = seg(p(-10.0, 5.0), p(2.0, 5.0));
    assert!(!s5.intersect_polygon(&poly));
    try_poly_clip(&s5, &poly, false, &seg(p(0.0, 0.0), p(0.0, 0.0)));

    // Segment ends along an edge
    let s6 = seg(p(10.0, 5.0), p(2.0, 0.0));
    assert!(s6.intersect_polygon(&poly));
    try_poly_clip(&s6, &poly, true, &seg(p(2.0, 0.0), p(2.0, 0.0)));
}

#[track_caller]
fn try_is_left(pt: Point2, s: &LineSegment2<Point2>, res: i32) {
    let d = s.is_left(&pt);
    match res {
        0 => assert!(d.abs() < K_EPSILON, "should be on the segment -- {res}"),
        -1 => assert!(d <= -K_EPSILON, "should be right of the segment -- {res}"),
        _ => assert!(d >= K_EPSILON, "should be right of the segment -- {res}"),
    }
}

#[test]
fn linesegment_test_is_left() {
    let s = seg(p(-2.0, -2.0), p(4.0, 4.0));
    try_is_left(p(2.0, 2.0), &s, 0);
    try_is_left(p(0.0, 2.0), &s, 1);
    try_is_left(p(2.0, 0.0), &s, -1);
}
