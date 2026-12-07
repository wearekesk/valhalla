//! Port of test/distanceapproximator.cc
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
use midgard::constants::{K_EPSILON, K_METERS_PER_DEGREE_LAT};
use midgard::{DistanceApproximator, PointLL};

#[test]
fn distance_approximator_test_meters_per_degree_longitude() {
    let p = PointLL::new(f64::from(-80.0f32), f64::from(0.0f32));
    let d2 = K_METERS_PER_DEGREE_LAT as f32;
    expect_near(
        DistanceApproximator::<f64>::meters_per_lng_degree(p.lat()),
        f64::from(d2),
        f64::from(K_EPSILON),
    );
}

fn try_distance_squared_from_test_pt(testpt: &PointLL, p: &PointLL, d2: f32) {
    // within 2% of the spherical distance
    let approx = DistanceApproximator::new(testpt);
    let d = (approx.distance_squared(p) as f32).sqrt();
    expect_near(f64::from(d / d2), 1.0, f64::from(0.02f32));
}

#[test]
fn distance_approximator_test_distance_squared_from_test_pt() {
    let p1 = PointLL::new(-80.0, 42.0);
    let p2 = PointLL::new(-78.0, 40.0);
    try_distance_squared_from_test_pt(&p2, &p1, p1.distance(&p2) as f32);
    try_distance_squared_from_test_pt(&p1, &p2, p1.distance(&p2) as f32);
}

#[test]
fn distance_approximator_test_distance_squared() {
    let a = PointLL::new(-80.0, 42.0);
    let b = PointLL::new(-78.0, 40.0);
    let d = a.distance(&b);
    let d2 = (d * d) as f32;
    let dd = (DistanceApproximator::<f64>::distance_squared_between(&a, &b) as f32).sqrt();
    expect_near(f64::from(dd / d2), 1.0, 2.0);
}
