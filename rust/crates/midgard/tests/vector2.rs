//! Port of test/vector2.cc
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

use common::expect_float_eq;
use midgard::constants::K_DEG_PER_RAD;
use midgard::{Point2, Vector2};

fn v(x: f32, y: f32) -> Vector2 {
    Vector2::new(x, y)
}

fn p(x: f32, y: f32) -> Point2 {
    Point2::new(x, y)
}

#[test]
fn vector2_test_ctor_default() {
    let target = Vector2::default();
    assert_eq!(v(0.0, 0.0), target);
}

#[test]
fn vector2_test_ctor_point2() {
    assert_eq!(Vector2::from(p(3.0, 0.0)), v(3.0, 0.0));
    assert_eq!(Vector2::from(p(-8.0, 6.0)), v(-8.0, 6.0));
}

#[test]
fn vector2_test_ctor_float_float() {
    assert_eq!(Vector2::new(3.0, 0.0), v(3.0, 0.0));
    assert_eq!(Vector2::new(-8.0, 6.0), v(-8.0, 6.0));
}

#[test]
fn vector2_test_ctor_point2_point2() {
    assert_eq!(
        Vector2::from_points(&p(4.0, 0.0), &p(3.0, 3.0)),
        v(-1.0, 3.0)
    );
    assert_eq!(
        Vector2::from_points(&p(4.0, 2.0), &p(4.0, -2.0)),
        v(0.0, -4.0)
    );
}

#[test]
fn vector2_test_ctor_vector2() {
    let a = v(3.0, 0.0);
    let result = a;
    assert_eq!(v(3.0, 0.0), result);
    let b = v(-8.0, 6.0);
    let result = b;
    assert_eq!(v(-8.0, 6.0), result);
}

#[test]
#[allow(unused_assignments)]
fn vector2_test_op_assignment() {
    let mut result = Vector2::default();
    result = v(3.0, 0.0);
    assert_eq!(v(3.0, 0.0), result);
    result = v(-8.0, 6.0);
    assert_eq!(v(-8.0, 6.0), result);
}

#[test]
fn vector2_test_get_x() {
    expect_float_eq(3.0, v(3.0, 0.0).x());
    expect_float_eq(-8.0, v(-8.0, 6.0).x());
}

#[test]
fn vector2_test_get_y() {
    expect_float_eq(2.0, v(3.0, 2.0).y());
    expect_float_eq(6.0, v(-8.0, 6.0).y());
}

#[test]
fn vector2_test_set_x() {
    let mut a = v(1.0, 1.0);
    a.set_x(3.0);
    expect_float_eq(3.0, a.x());
    a.set_x(-8.0);
    expect_float_eq(-8.0, a.x());
}

#[test]
fn vector2_test_set_y() {
    let mut a = v(1.0, 1.0);
    a.set_y(3.0);
    expect_float_eq(3.0, a.y());
    a.set_y(-8.0);
    expect_float_eq(-8.0, a.y());
}

#[test]
fn vector2_test_set_float_float() {
    let mut result = Vector2::default();
    result.set(3.0, 0.0);
    assert_eq!(v(3.0, 0.0), result);
    let mut result = Vector2::default();
    result.set(-8.0, 6.0);
    assert_eq!(v(-8.0, 6.0), result);
}

#[test]
fn vector2_test_set_point2() {
    let mut result = Vector2::default();
    result.set_point(&p(3.0, 0.0));
    assert_eq!(v(3.0, 0.0), result);
    let mut result = Vector2::default();
    result.set_point(&p(-8.0, 6.0));
    assert_eq!(v(-8.0, 6.0), result);
}

#[test]
fn vector2_test_set_point2_point2() {
    let mut result = Vector2::default();
    result.set_points(&p(4.0, 0.0), &p(3.0, 3.0));
    assert_eq!(v(-1.0, 3.0), result);
    let mut result = Vector2::default();
    result.set_points(&p(4.0, 2.0), &p(4.0, -2.0));
    assert_eq!(v(0.0, -4.0), result);
}

#[test]
fn vector2_test_op_addition() {
    assert_eq!(v(7.0, 1.0), v(4.0, -2.0) + v(3.0, 3.0));
    assert_eq!(v(2.0, 0.0), v(4.0, 2.0) + v(-2.0, -2.0));
}

#[test]
fn vector2_test_op_addition_assignment() {
    let mut v1 = v(4.0, -2.0);
    v1 += v(3.0, 3.0);
    assert_eq!(v(7.0, 1.0), v1);
    let mut v2 = v(4.0, 2.0);
    v2 += v(-2.0, -2.0);
    assert_eq!(v(2.0, 0.0), v2);
}

#[test]
fn vector2_test_op_subtraction() {
    assert_eq!(v(1.0, -5.0), v(4.0, -2.0) - v(3.0, 3.0));
    assert_eq!(v(6.0, 4.0), v(4.0, 2.0) - v(-2.0, -2.0));
}

#[test]
fn vector2_test_op_subtraction_assignment() {
    let mut v1 = v(4.0, -2.0);
    v1 -= v(3.0, 3.0);
    assert_eq!(v(1.0, -5.0), v1);
    let mut v2 = v(4.0, 2.0);
    v2 -= v(-2.0, -2.0);
    assert_eq!(v(6.0, 4.0), v2);
}

#[test]
fn vector2_test_op_multiplication() {
    let t = |a: Vector2, scalar: f32, expected: Vector2| {
        assert_eq!(expected, a * scalar, "scalar pre");
        assert_eq!(expected, scalar * a, "scalar post");
    };
    t(v(4.0, -2.0), 3.0, v(12.0, -6.0));
    t(v(-4.0, 2.0), -2.0, v(8.0, -4.0));
}

#[test]
fn vector2_test_op_multiplication_assignment() {
    let mut v1 = v(4.0, -2.0);
    v1 *= 3.0;
    assert_eq!(v(12.0, -6.0), v1);
    let mut v2 = v(-4.0, 2.0);
    v2 *= -2.0;
    assert_eq!(v(8.0, -4.0), v2);
}

#[test]
fn vector2_test_op_equal_to() {
    for (a, b) in [
        (v(1.0, 3.0), v(1.0, 3.0)),
        (v(4.0, -2.0), v(4.0, -2.0)),
        (v(-4.0, 2.0), v(-4.0, 2.0)),
    ] {
        assert_eq!(b, a);
        assert_eq!(a, b);
    }
}

#[test]
fn vector2_test_dot_product() {
    expect_float_eq(15.0, v(3.0, 0.0).dot(&v(5.0, 5.0)));
    expect_float_eq(0.0, v(3.0, 4.0).dot(&v(-8.0, 6.0)));
}

#[test]
fn vector2_test_cross_product() {
    expect_float_eq(15.0, v(3.0, 0.0).cross(&v(5.0, 5.0)));
    expect_float_eq(50.0, v(3.0, 4.0).cross(&v(-8.0, 6.0)));
}

#[test]
fn vector2_test_perpendicular() {
    assert_eq!(v(-4.0, 3.0), v(3.0, 4.0).get_perpendicular(false));
}

#[test]
fn vector2_test_norm() {
    expect_float_eq(5.0, v(3.0, 4.0).norm());
    expect_float_eq(10.0, v(6.0, 8.0).norm());
}

#[test]
fn vector2_test_norm_squared() {
    expect_float_eq(25.0, v(3.0, 4.0).norm_squared());
    expect_float_eq(100.0, v(6.0, 8.0).norm_squared());
}

#[test]
fn vector2_test_normalize() {
    let mut a = v(3.0, 4.0);
    a.normalize();
    assert_eq!(v(3.0 / 5.0, 4.0 / 5.0), a);
    let mut w = v(6.0, 8.0);
    w.normalize();
    assert_eq!(v(6.0 / 10.0, 8.0 / 10.0), w);
}

#[test]
fn vector2_test_component() {
    expect_float_eq(0.5, v(3.0, 4.0).component(&v(6.0, 8.0)));
    expect_float_eq(2.0, v(6.0, 8.0).component(&v(3.0, 4.0)));
}

#[test]
fn vector2_test_projection() {
    assert_eq!(v(3.0, 4.0), v(3.0, 4.0).projection(&v(6.0, 8.0)));
    assert_eq!(v(6.0, 8.0), v(6.0, 8.0).projection(&v(3.0, 4.0)));
    assert_eq!(
        v(6.0 / 25.0, -8.0 / 25.0),
        v(2.0, 1.0).projection(&v(-3.0, 4.0))
    );
}

#[test]
fn vector2_test_angle_between() {
    expect_float_eq(
        45.0,
        v(3.0, 0.0).angle_between(&v(5.0, 5.0)) * K_DEG_PER_RAD,
    );
    expect_float_eq(
        90.0,
        v(3.0, 4.0).angle_between(&v(-8.0, 6.0)) * K_DEG_PER_RAD,
    );
}

#[test]
fn vector2_test_reflect() {
    let mut n1 = v(0.0, 2.0);
    n1.normalize();
    assert_eq!(v(4.0, 2.0), v(4.0, -2.0).reflect(&n1));
    let mut n2 = v(-3.0, 0.0);
    n2.normalize();
    assert_eq!(v(-3.0, -4.0), v(3.0, -4.0).reflect(&n2));
}
