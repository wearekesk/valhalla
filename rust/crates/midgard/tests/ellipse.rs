//! Port of test/ellipse.cc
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
use midgard::{AABB2, Ellipse, IntersectCase, LineSegment2, Point2};

fn p(x: f32, y: f32) -> Point2 {
    Point2::new(x, y)
}

fn ellipse(angle: f32) -> Ellipse<Point2> {
    Ellipse::new(&p(1.0, 1.0), &p(5.0, -1.0), angle)
}

#[test]
fn ellipse_test_line_intersection() {
    let e = ellipse(45.0);
    let t = |line: LineSegment2<Point2>, expected: usize| {
        assert_eq!(
            e.intersect(&line).len(),
            expected,
            "Ellipse: LineSegment intersect test failed: expected: {expected}"
        );
    };
    t(LineSegment2::new(p(-5.0, 5.0), p(5.0, 5.0)), 0);
    t(LineSegment2::new(p(-5.0, 0.0), p(5.0, 0.0)), 2);
    t(LineSegment2::new(p(3.0, 0.0), p(3.0, 5.0)), 1);
}

#[test]
fn ellipse_test_aabb_intersection() {
    let e = ellipse(45.0);
    let t = |b: AABB2<Point2>, expected: IntersectCase| {
        assert_eq!(
            e.does_intersect(&b),
            expected,
            "Ellipse AABB2 does intersect test failed: expected: {expected:?}"
        );
    };
    // ellipse containing rectangle
    t(
        AABB2::from_points(&p(2.5, -0.5), &p(3.5, 0.5)),
        IntersectCase::Contains,
    );
    // ellipse within rectangle
    t(
        AABB2::from_points(&p(-2.0, -2.0), &p(6.0, 3.0)),
        IntersectCase::Within,
    );
    // rectangle outside ellipse
    t(
        AABB2::from_points(&p(-2.0, -2.0), &p(0.0, 3.0)),
        IntersectCase::Outside,
    );
    // rectangle intersecting ellipse
    t(
        AABB2::from_points(&p(1.0, 0.0), &p(3.0, 1.0)),
        IntersectCase::Intersects,
    );
}

#[test]
fn ellipse_test_contains() {
    let e = ellipse(45.0);
    assert!(e.contains(&p(3.0, 0.0)));
    assert!(!e.contains(&p(1.0, 0.0)));
    assert!(!e.contains(&p(5.0, 0.0)));
    assert!(e.contains(&p(3.0, 1.0)));
    assert!(e.contains(&p(3.0, -1.0)));
}

#[test]
fn ellipse_test_center() {
    let center = p(3.0, 0.0);
    assert_eq!(ellipse(0.0).center(), center);
    assert_eq!(ellipse(145.0).center(), center);
}
