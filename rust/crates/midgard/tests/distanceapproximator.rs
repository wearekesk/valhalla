//! Port of test/distanceapproximator.cc
mod common;

use common::expect_near;
use midgard::constants::{K_EPSILON, K_METERS_PER_DEGREE_LAT};
use midgard::{DistanceApproximator, PointLL};

#[test]
fn distance_approximator_test_meters_per_degree_longitude() {
    let p = PointLL::new(f64::from(-80.0f32), f64::from(0.0f32));
    let d2 = K_METERS_PER_DEGREE_LAT as f32;
    expect_near(DistanceApproximator::<f64>::meters_per_lng_degree(p.lat()), f64::from(d2), f64::from(K_EPSILON));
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
