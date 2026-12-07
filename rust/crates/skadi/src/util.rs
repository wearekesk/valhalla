//! Port of `valhalla/skadi/util.h` and `src/skadi/util.cc`.

// voids are detected by exact comparison with the no data value, as in C++
#![allow(clippy::float_cmp)]

use crate::sample::get_no_data_value;

/// Clamps the grade to between -10 and +15. Grades greater than 0 are weighted using
/// `1 + g / 7`, giving (grade, weight) of (0, 1), (6, 1.9), (15, 3.2). Grades less than 0 are
/// weighted using `1 + g / 17`, giving (0, 1), (-6, .6), (-10, .4).
pub fn energy_weighting(grade: &mut f64) -> f64 {
    // dont consider anything steeper than -10% or +15%
    // std::min(std::max(grade, low), high), which propagates NaN unlike f64::max/min
    let low = if *grade < -10.0 { -10.0 } else { *grade };
    *grade = if 15.0 < low { 15.0 } else { low };
    // ascent gets weighted more than descent
    1.0 + *grade / if *grade > 0.0 { 7.0 } else { 17.0 }
}

/// [`weighted_grade_with`] using [`energy_weighting`].
#[must_use]
pub fn weighted_grade(heights: &[f64], interval_distance: f64) -> (f64, f64, f64, f64) {
    weighted_grade_with(heights, interval_distance, energy_weighting)
}

/// Returns the normalized grade using the weighting method provided, the maximum upward grade
/// (or 0 if all downward), the maximum downward grade (or 0 if all upward) and the mean
/// elevation in meters.
///
/// Each section's grade is computed, weighted by `grade_weighting` (which may clamp the grade
/// it is given) and the weights normalized, approximating the most important grade on a scale
/// from -100 to +100. Voids ([`get_no_data_value`]) give a section a grade of 0 and are left
/// out of the mean. With fewer than two heights the grade is NaN, as in C++.
pub fn weighted_grade_with<F>(
    heights: &[f64],
    interval_distance: f64,
    mut grade_weighting: F,
) -> (f64, f64, f64, f64)
where
    F: FnMut(&mut f64) -> f64,
{
    let no_data = get_no_data_value();
    // grab the scaled grade for each section
    let mut total_grade = 0.0;
    let mut total_weight = 0.0;
    let mut max_up_grade = 0.0_f64;
    let mut max_down_grade = 0.0_f64;

    // accumulate elevation to compute the mean
    let mut n: u32 = 0;
    let mut total_elev = 0.0;
    if let Some(&front) = heights.first()
        && front != no_data
    {
        total_elev += front;
        n += 1;
    }

    // multiply grades by 100 to move from 0-1 into 0-100 for grade percentage
    let scale = 100.0 / interval_distance;
    for pair in heights.windows(2) {
        let (prev, h) = (pair[0], pair[1]);
        // get the grade for this section. Ignore any invalid elevation postings
        let mut grade = if h == no_data || prev == no_data {
            0.0
        } else {
            (h - prev) * scale
        };

        // add the elevation so we can compute the mean (assumes uniform sampling)
        if h != no_data {
            total_elev += h;
            n += 1;
        }

        // std::max(grade, up) and std::min(grade, down), which keep NaN grades
        max_up_grade = if grade < max_up_grade {
            max_up_grade
        } else {
            grade
        };
        max_down_grade = if max_down_grade < grade {
            max_down_grade
        } else {
            grade
        };

        // find the weight and possibly change the grade
        let weight = grade_weighting(&mut grade);
        total_grade += grade * weight;
        total_weight += weight;
    }

    // get the average weighted grade by homogenizing total weight
    (
        total_grade * (1.0 / total_weight),
        max_up_grade,
        max_down_grade,
        if n == 0 {
            no_data
        } else {
            total_elev / f64::from(n)
        },
    )
}
