//! Port of test/point2.cc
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

use std::collections::HashMap;

use common::expect_near;
use midgard::constants::K_EPSILON;
use midgard::{Point2, Vector2};

fn p(x: f32, y: f32) -> Point2 {
    Point2::new(x, y)
}

const EPS: f64 = K_EPSILON as f64;

#[test]
fn point2_test_point_subtraction() {
    let (a, b, res) = (p(4.0, 4.0), p(8.0, 8.0), Vector2::new(4.0, 4.0));
    let v = b - a;
    assert_eq!(v.x(), res.x());
    assert_eq!(v.y(), res.y());
}

#[test]
fn point2_test_point_minus_vector() {
    let c = p(8.0, 8.0) - Vector2::new(4.0, 4.0);
    let res = p(4.0, 4.0);
    assert_eq!(c.x(), res.x());
    assert_eq!(c.y(), res.y());
}

#[test]
fn point2_test_point_plus_vector() {
    let c = p(4.0, 4.0) + Vector2::new(4.0, 4.0);
    let res = p(8.0, 8.0);
    assert_eq!(c.x(), res.x());
    assert_eq!(c.y(), res.y());
}

#[test]
fn point2_test_midpoint() {
    let t = |a: Point2, b: Point2, res: Point2, mp: f32| {
        let m = a.point_along_segment(&b, mp);
        assert_eq!(m.x(), res.x());
        assert_eq!(m.y(), res.y());
    };
    t(p(4.0, 4.0), p(8.0, 8.0), p(6.0, 6.0), 0.5);
    t(p(4.0, 4.0), p(8.0, 8.0), p(7.0, 7.0), 0.75);
}

#[test]
fn point2_test_distance() {
    let d = p(4.0, 4.0).distance(&p(7.0, 8.0));
    expect_near(f64::from(d), 5.0, EPS);
}

#[test]
fn point2_test_distance_squared() {
    let d = p(4.0, 4.0).distance_squared(&p(8.0, 8.0));
    expect_near(f64::from(d), 32.0, EPS);
}

fn try_closest_point(pts: &[Point2], pt: Point2, c: Point2, idx: i32, res: f32) {
    let result = pt.closest_point(pts);
    expect_near(f64::from(result.1), f64::from(res), EPS);
    assert_eq!(
        idx, result.2,
        "ClosestPoint test failed -index of closest segment is wrong"
    );
    expect_near(f64::from(c.x()), f64::from(result.0.x()), EPS);
    expect_near(f64::from(c.y()), f64::from(result.0.y()), EPS);
}

#[test]
fn point2_test_closest_point() {
    // duplicate a point to make sure it is properly skipped
    let pts = vec![
        p(0.0, 0.0),
        p(2.0, 2.0),
        p(4.0, 2.0),
        p(4.0, 0.0),
        p(4.0, 0.0),
        p(12.0, 0.0),
    ];

    // Closest to the first point
    try_closest_point(&pts, p(-4.0, 0.0), p(0.0, 0.0), 0, 4.0);

    // Closest along the last segment
    try_closest_point(&pts, p(10.0, -4.0), p(10.0, 0.0), 4, 4.0);

    // Closest to the last point
    try_closest_point(&pts, p(15.0, 4.0), p(12.0, 0.0), 4, 5.0);

    // Test ClosestPoint with empty vector
    try_closest_point(&[], p(5.0, 0.0), p(0.0, 0.0), 0, f32::MAX);

    // Test ClosestPoint with only 1 point in the list
    try_closest_point(&[p(1.0, 0.0)], p(5.0, 0.0), p(1.0, 0.0), 0, 4.0);
}

#[test]
fn point2_test_within_convex_polygon() {
    let pts = vec![
        p(2.0, 2.0),
        p(0.0, 4.0),
        p(-10.0, 0.0),
        p(0.0, -4.0),
        p(2.0, -2.0),
    ];

    // Inside
    assert!(p(0.0, 0.0).within_polygon(&pts));

    // Check a vertex - should be inside
    assert!(p(0.0, -3.99).within_polygon(&pts));
    assert!(p(1.99, -2.0).within_polygon(&pts));

    // Outside
    assert!(!p(15.0, 4.0).within_polygon(&pts));
    assert!(!p(2.5, 0.0).within_polygon(&pts));
    assert!(!p(-3.0, 3.0).within_polygon(&pts));
    assert!(!p(1.0, -3.5).within_polygon(&pts));

    // std::list variant
    let ptslist: std::collections::LinkedList<Point2> = pts.iter().copied().collect();
    let as_vec: Vec<Point2> = ptslist.into_iter().collect();
    assert!(p(0.0, 0.0).within_polygon(&as_vec));
}

#[test]
fn point2_test_hash() {
    let a = p(10.5, -100.0);
    let mut m: HashMap<Point2, i32> = HashMap::from([(a, 1)]);
    assert!(m.contains_key(&a), "Should have found a");

    let b = p(1.5, 1.0);
    assert!(m.insert(b, 2).is_none(), "Should not have found b");
    assert!(m.contains_key(&b), "Should have found b");
}
