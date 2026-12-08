//! Port of `test/util_skadi.cc`.

use skadi::{energy_weighting, get_no_data_value, weighted_grade};

#[test]
#[allow(clippy::float_cmp)]
fn util_skadi_grade() {
    // we'll do a series of hundred percent grades up and down
    let mut down_grade = -100.0;
    let down_weight = energy_weighting(&mut down_grade);
    let mut up_grade = 100.0;
    let up_weight = energy_weighting(&mut up_grade);
    let answer = (down_grade * down_weight + up_grade * up_weight) / (down_weight + up_weight);

    // check it
    let grade = weighted_grade(
        &[0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0],
        1.0,
    )
    .0;
    assert!(
        (grade - answer).abs() <= 0.00001,
        "Weighted grade was not right"
    );

    // check another
    let answer =
        (down_grade * down_weight * 3.0 + up_grade * up_weight) / (down_weight * 3.0 + up_weight);
    let grade = weighted_grade(&[0.0, 1.0, 0.0, -1.0, -2.0], 1.0).0;
    assert!(
        (grade - answer).abs() <= 0.00001,
        "Weighted grade was not right"
    );

    // check mean elevation
    let elev = weighted_grade(
        &[
            f64::from(0.0f32),
            f64::from(15.0f32),
            f64::from(-32768.0f32),
        ],
        1.0,
    )
    .3;
    assert!((elev - f64::from(7.5f32)).abs() <= 0.00001);

    // check mean elevation
    let elev = weighted_grade(&[-32768.0, -32768.0], 1.0).3;
    assert_eq!(elev, get_no_data_value());
}
