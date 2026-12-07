//! Port of test/aabb2.cc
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
use midgard::{AABB2, Point2};

type Box2 = AABB2<Point2>;

fn p(x: f32, y: f32) -> Point2 {
    Point2::new(x, y)
}

fn bx(a: f32, b: f32, c: f32, d: f32) -> Box2 {
    Box2::new(a, b, c, d)
}

#[test]
fn aabb2_test_constructor() {
    let b = Box2::default();
    assert!(
        b.minx() == 0.0 && b.miny() == 0.0 && b.maxx() == 0.0 && b.maxy() == 0.0,
        "Default constructor test failed"
    );
}

#[test]
fn aabb2_test_intersects_bb() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    let b = bx(40.0, -76.4, 40.1, -76.3);
    assert!(a.intersects(&b), "Intersecting BB test failed");
}

#[test]
fn aabb2_test_contains_bb() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    let b = bx(40.0, -76.4, 40.1, -76.3);
    assert!(a.contains_box(&b), "Contains BB test failed");
}

#[test]
fn aabb2_test_intersects_ln() {
    let b = bx(40.0, -76.0, 41.0, -75.0);
    let t = |a: Point2, c: Point2, expected: bool| {
        assert_eq!(
            b.intersects_line(&a, &c),
            expected,
            "Intersects line test failed {a:?} {c:?}"
        );
    };

    // Test with one or both points in the box
    t(p(40.5, -75.5), p(41.5, -75.5), true);
    t(p(38.0, -80.0), p(40.5, -75.5), true);
    t(p(40.5, -75.5), p(40.8, -75.8), true);

    // Quick rejection tests
    t(p(42.5, -76.5), p(41.5, -75.5), false);
    t(p(42.5, -80.5), p(41.5, -85.5), false);
    t(p(42.5, -70.5), p(41.5, -75.5), false);
    t(p(26.5, -80.5), p(39.5, -85.5), false);

    // Endpoint on the boundary
    t(p(40.0, -75.5), p(36.5, -74.0), true);
    t(p(40.0, -75.0), p(36.5, -74.0), true);

    // Through the box (horizontal, vertical, other)
    t(p(40.5, -77.0), p(40.5, -74.0), true);
    t(p(39.5, -75.5), p(41.5, -75.5), true);
    t(p(39.5, -75.9), p(40.5, -74.8), true);

    // Outside the corner
    t(p(39.2, -75.5), p(40.5, -74.5), false);
}

#[test]
fn aabb2_test_contains_pt() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    let b = bx(40.0, -76.4, 40.1, -76.3);
    assert!(a.contains(&b.center()), "Contains point test failed");
}

#[test]
fn aabb2_test_equality() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    let b = bx(40.0, -76.4, 40.1, -76.3);
    assert!(!(a == b), "Equality test failed");
}

#[test]
fn aabb2_test_expand() {
    let mut a = bx(40.0, -76.4, 40.1, -76.3);
    let b = bx(39.8249, -76.8013, 40.2559, -75.8997);
    a.expand(&b);
    assert_eq!(a, b, "Expand test failed");
}

#[test]
fn aabb2_test_expand_point() {
    let mut a = bx(40.0, -76.4, 40.1, -76.3);
    let pt = p(39.8, -76.8);
    a.expand_point(&pt);
    assert_eq!(a.miny(), pt.y());
    assert_eq!(a.minx(), pt.x());

    let mut a = bx(40.0, -76.4, 40.1, -76.3);
    let pt = p(40.8, -76.1);
    a.expand_point(&pt);
    assert_eq!(a.maxy(), pt.y());
    assert_eq!(a.maxx(), pt.x());
}

#[test]
fn aabb2_test_pt_constructor() {
    let a = bx(40.0, -76.4, 40.1, -76.3);
    let b = Box2::from_points(&a.minpt(), &a.maxpt());
    assert_eq!(a, b, "Point Constructor test failed");
}

#[test]
fn aabb2_test_min_max_values() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    let e = f64::from(K_EPSILON);
    expect_near(f64::from(a.minx()), f64::from(39.8249f32), e);
    expect_near(f64::from(a.maxx()), f64::from(40.2559f32), e);
    expect_near(f64::from(a.miny()), f64::from(-76.8013f32), e);
    expect_near(f64::from(a.maxy()), f64::from(-75.8997f32), e);
}

#[test]
fn aabb2_test_width() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    expect_near(
        f64::from(a.width()),
        f64::from(0.431f32),
        f64::from(K_EPSILON),
    );
}

#[test]
fn aabb2_test_height() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    expect_near(
        f64::from(a.height()),
        f64::from(0.901604f32),
        f64::from(K_EPSILON),
    );
}

#[test]
fn aabb2_test_vector() {
    let a = bx(39.8249, -76.8013, 40.2559, -75.8997);
    let b = bx(40.0, -76.4, 40.1, -76.3);
    let pts = vec![
        a.center(),
        a.maxpt(),
        a.minpt(),
        b.center(),
        b.maxpt(),
        b.minpt(),
    ];
    let c = Box2::from_pts(&pts);
    assert_eq!(a, c, "Test Vector test failed");
}

#[test]
fn aabb2_test_intersects_circle() {
    let check = |a: bool, b: bool| {
        assert_eq!(
            a,
            b,
            "{}",
            if a {
                "Circle DOES intersect"
            } else {
                "Circle DOESNT intersect"
            }
        );
    };

    let b = bx(-1.0, -1.0, 1.0, 1.0);
    check(b.intersects_circle(&p(0.0, 0.0), 1.0), true);
    check(b.intersects_circle(&p(0.0, 0.0), 100.0), true);
    check(b.intersects_circle(&p(2.0, 1.0), 1.0), true);
    check(b.intersects_circle(&p(-2.0, -1.0), 1.0), true);
    check(b.intersects_circle(&p(-1.5, -1.5), 0.1), false);
    check(b.intersects_circle(&p(0.0, 5.0), 4.1), true);
    check(b.intersects_circle(&p(2.0, -2.0), 1.415), true);
    check(b.intersects_circle(&p(-2.0, 2.0), 1.413), false);
}

#[test]
fn aabb2_test_intersect() {
    let b = bx(-1.0, -1.0, 1.0, 1.0);

    // Case 1 - no intersection
    let i1 = b.intersection(&bx(2.0, 2.0, 3.0, 3.0));
    assert_eq!(i1.minx(), 0.0);
    assert_eq!(i1.miny(), 0.0);
    assert_eq!(i1.maxx(), 0.0);
    assert_eq!(i1.maxy(), 0.0);

    // Case 2 intersection.
    let i2 = b.intersection(&bx(0.0, 0.0, 3.0, 3.0));
    assert_eq!(i2.minx(), 0.0);
    assert_eq!(i2.miny(), 0.0);
    assert_eq!(i2.maxx(), 1.0);
    assert_eq!(i2.maxy(), 1.0);

    // Case 3 - other bounding box contains this box
    let i3 = b.intersection(&bx(-3.0, -3.0, 3.0, 3.0));
    assert_eq!(i3.minx(), -1.0);
    assert_eq!(i3.miny(), -1.0);
    assert_eq!(i3.maxx(), 1.0);
    assert_eq!(i3.maxy(), 1.0);

    // Case 4 - box contains other bounding box
    let i4 = b.intersection(&bx(-0.5, -0.5, 0.5, 0.5));
    assert_eq!(i4.minx(), -0.5);
    assert_eq!(i4.miny(), -0.5);
    assert_eq!(i4.maxx(), 0.5);
    assert_eq!(i4.maxy(), 0.5);
}
