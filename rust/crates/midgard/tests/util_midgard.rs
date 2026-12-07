//! Port of test/util_midgard.cc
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

use std::collections::HashSet;
use std::panic::catch_unwind;

use common::{expect_double_eq, expect_float_eq, expect_near};
use midgard::constants::K_METERS_PER_DEGREE_LAT;
use midgard::encoded::decode_default;
use midgard::error::MidgardError;
use midgard::random::{Mt19937, UniformRealDistributionF32};
use midgard::util::{
    MemoryStatus, circular_range_clamp, decode64, encode64, enumerate, expand_meters_point,
    get_time, get_turn_degree, get_turn_degree180, length, length_range, polygon_area,
    resample_polyline, resample_spherical_polyline, tangent_angle, to_float, to_int,
    triangle_contains, trim_front, trim_polyline, trim_shape, uniform_resample_spherical_polyline,
};
use midgard::util_core::{equal, equal_default, similar};
use midgard::{DistanceApproximator, GeoPoint, Point2, PointLL, PointXY, Polyline2, Sequence};

/// Local copy of `sif::ranged_default_t` (valhalla/sif/dynamiccost.h), which this C++ test
/// exercises; the sif port carries the real one.
struct RangedDefault<T> {
    min: T,
    def: T,
    max: T,
}

impl<T: PartialOrd + Copy> RangedDefault<T> {
    fn call(&self, value: T, clamped: &mut bool) -> T {
        if value < self.min || value > self.max {
            *clamped = true;
            return self.def;
        }
        value
    }
}

#[test]
fn util_midgard_test_ranged_default_t() {
    let lower = -50.0f32;
    let upper = 70.0f32;
    let mut generator = Mt19937::new(0);
    let default_distributor = UniformRealDistributionF32::new(lower, upper);
    let test_distributor = UniformRealDistributionF32::new(lower - 40.0, upper + 40.0);

    for _ in 0..100 {
        let test_range = RangedDefault {
            min: lower,
            def: default_distributor.sample(&mut generator),
            max: upper,
        };
        let mut clamped = false;

        let test_val = test_distributor.sample(&mut generator);
        let final_val = test_range.call(test_val, &mut clamped);

        if test_val < test_range.min || test_val > test_range.max {
            assert_eq!(
                final_val, test_range.def,
                "Final value did not snap to the range default value"
            );
            assert!(clamped);
        } else {
            assert_eq!(final_val, test_val, "Final value moved invalidly");
            assert!(!clamped);
        }

        // boundaries
        let final_val = test_range.call(test_range.min, &mut clamped);
        assert_eq!(
            final_val, test_range.min,
            "Final value invalidly moves on lower bound"
        );
        let final_val = test_range.call(test_range.max, &mut clamped);
        assert_eq!(
            final_val, test_range.max,
            "Final value invalidly moves on upper bound"
        );
    }
}

#[test]
fn util_midgard_test_get_turn_degree() {
    assert_eq!(get_turn_degree(315, 335), 20, "Invalid turn degree");
    assert_eq!(get_turn_degree(0, 90), 90, "Invalid turn degree");
    assert_eq!(get_turn_degree(90, 180), 90, "Invalid turn degree");
    assert_eq!(get_turn_degree(180, 340), 160, "Invalid turn degree");
    assert_eq!(get_turn_degree(180, 352), 172, "Invalid turn degree");
    assert_eq!(get_turn_degree(180, 40), 220, "Invalid turn degree");
    assert_eq!(get_turn_degree(180, 10), 190, "Invalid turn degree");
    assert_eq!(get_turn_degree(0, 180), 180, "Invalid turn degree");
    assert_eq!(get_turn_degree(270, 180), 270, "Invalid turn degree");
    assert_eq!(get_turn_degree(90, 70), 340, "Invalid turn degree");
    assert_eq!(get_turn_degree(358, 2), 4, "Invalid turn degree");
}

#[test]
fn util_midgard_test_get_time() {
    assert_eq!(get_time(100.0, 100.0), 3600, "Invalid time");
    assert_eq!(get_time(5.0, 20.0), 900, "Invalid time");
    assert_eq!(get_time(5.0, 0.0), 0, "Invalid time");
}

#[test]
fn util_midgard_appx_equal() {
    assert!(equal::<f32>(-136.170790, -136.170800, 0.00002));
    assert!(equal::<f32>(-136.170800, -136.170790, 0.00002));
    assert!(equal::<f32>(16.645590, 16.645580, 0.00002));
    assert!(equal::<f32>(76.627980, 76.627970, 0.00002));
    assert!(equal_default::<i32>(0, 0));
    assert!(equal::<f32>(1.0, 1.0, 0.0));
}

#[test]
fn util_midgard_memory_status() {
    // only where the os supports it (/proc/self/status)
    if MemoryStatus::supported() {
        let keys = ["VmSize", "VmSwap", "VmPeak"];
        let interest: HashSet<String> = keys.iter().map(|s| (*s).to_string()).collect();
        let status = MemoryStatus::new(&interest);
        for key in keys {
            let value = status
                .metrics
                .get(key)
                .unwrap_or_else(|| panic!("Missing memory statistic for {key}"));
            assert!(
                value.0 >= 0.,
                "Negative memory usage values are not allowed"
            );
            assert_eq!(
                value.1.chars().last(),
                Some('B'),
                "Units should be some magnitude of bytes"
            );
        }
    }
}

#[test]
fn util_midgard_test_clamp() {
    let c = |v: f64, lo: f64, hi: f64| {
        circular_range_clamp::<f32>(v as f32, lo as f32, hi as f32).expect("valid range")
    };
    assert!(equal_default::<f32>(c(467.0, -90.0, 90.0), -73.0));
    assert!(equal_default::<f32>(c(-467.0, -90.0, 90.0), 73.0));
    assert!(equal_default::<f32>(c(7.0, -90.0, 90.0), 7.0));
    assert!(equal_default::<f32>(c(-67.0, -90.0, 90.0), -67.0));
    assert!(equal_default::<f32>(c(-97.0, -90.0, 90.0), 83.0));
    assert!(equal_default::<f32>(c(-97.2, -90.0, 90.0), 82.8));
    assert!(equal_default::<f32>(c(-180.0, -90.0, 90.0), 0.0));
    assert!(equal_default::<f32>(c(270.0, -90.0, 90.0), -90.0));
    assert!(equal_default::<f32>(c(369.0, 0.0, 360.0), 9.0));
    assert!(equal_default::<f32>(c(-369.0, 0.0, 360.0), 351.0));
    assert!(equal_default::<f32>(c(739.0, -45.0, -8.0), -38.0));

    // invalid range
    assert!(
        matches!(
            circular_range_clamp::<f32>(739.0, -8.0, -45.0),
            Err(MidgardError::Runtime(_))
        ),
        "should throw exception (lower > upper)"
    );

    // inbound and outbound must be within [0,360)
    assert!(
        matches!(
            get_turn_degree180(420, 580),
            Err(MidgardError::InvalidArgument(_))
        ),
        "get_turn_degree should throw exception (inputs not in 0,360 range)"
    );
}

#[test]
fn util_midgard_test_resample() {
    let examples: &[(f32, &str)] = &[
        (
            100.,
            "cfcglAlj_~pCsiAdOaeAvN}_@|ImTyBiW}I}TsQ}d@}^cUyWcGaHoNcPc`@oh@ykAw`BuTeZkt@emAquAk}BucAelBwXqg@o|@{~@oSiBuOkAiCtDw`AxMaHxBmUpGcFzAe_Atm@_w@ju@wb@hWu_@~Ied@}@wb@uO}_@uDmTrFwb@~g@wNfw@jGrxBiClJy\\yBsvC_hAwN|@wNl^qBvYiH`fAjGxwGn|@vpFiC|eD?z@cK|pCcAhWsGjj@qQju@iWtOwXrF}s@?m}Agw@g`BmhAycC{rB}gAgw@ceAiw@_|AofAcPyByHsQy[kUgh@qHyvDjV_cApGa{@vm@iWfYuD?{AhLwXn^m@hL_I|@slClcEwb@fNalAoH{mA}^kdBk`Aso@iLm^z@cBzAsK|JvD~|@vXv`Am@rQwDpHso@e[_xDu~Cy}GqvEoT{Ked@oHen@z@gTzKwX|^egBnbEuh@dmAwdCdrF_eC~uF",
        ),
        (
            60.,
            "etgflAbin|pCjFxWvNls@vMhl@xM~]|JtYzEb\\dF~Rp\\ngAzObo@jQnh@xMfYfIlJvHxWtJb[tJvWjLxWlExMpVvl@hRbe@hRhb@zKp\\bGtYtJhMfNdPfI`RvHtOhN~SvHbQvMhV|Pnh@bPxWnTxWfMzUdKpR`CpGTpGcAbGqBfD_^l_@{PbPeFbRuJdYkPlJwNjAgIbGsApH~Cx`@dFdPbFjKt@nJ?lJyGfCcGiBuJkAoCfCOrGrFzU|DvCdFdFbAvCoC|IsFvDoJrFmYdPqBnHLrGdA~HpGnHfNnJpRvCvStOlTbQhM|TtEhMdOx`@jLlUdK~HlNvCxM|@vNpGdJMln@un@`XqRvRoSlPuOpGwCrFdDlU|_@cBtOaGzUaSre@aRfX}T~]mUz`@sZfc@cGtD_XtZ`BvCh\\_S|ErFxQjU`DvO`BrF{@zJyCbGd@xBpCiBnDaIpBeEvCzApCpH`BzJe@rQmEfYeEfCwDxMqB~R}D`SeEnHoDvCwDvDaBjK_@|JrBnIlDjAdFrFtDlJNbG\\lJbBrPt^vw@`]tx@`BnJtFfMtDhClEzUfDbQNtOeAlKaBpG_@lJqB~HMxMsFbFaD`HqB~HjAvDd@nIgCtEsFfCqHl@cFiBgEwDoCiCqB^qCxByLhWcGnIsAhMuD`HePdY}JjLsF|IuNfOyHbFeJ{AuJzAcGpG]nJu@`GqBj`@aC`I?xLtE`HvHbQrGdOfIxMvI~RrFjV|DtEhGdEpCLdOnIxCrGlDdc@NzK}DhMeAlJ^tF~BrEbB`Id@~HcAzKaCpGcGhWiGnTyMjUuI`HcLnIuJbGyMfCgS|@oCm@mF{AyG{AkFjAeEzBiCrFwCjAkB_@aGeOe@yBsA{@sA{AsA{AsBkAs@z@oDgCeK}@iBiB{@kAmAcGe@]aB}@yB{@kB?uIyCyCm@gIkAiBMe@L}@?aBMcBLiB?u@NwD?UkA{A{AsA}@m@wCkAiBkA{AsA{AqB{@yB_@yB|@iC?yBzAyBrF{@zAmAjAk@hBsBNqLpGsFjByBz@iCiBoC?qMLej@{J{y@rF_DxAgSfEcp@fN}EjAcVz@sExByBhCgIlJcB|@cBLoCdF{Al@aBz@g@xB{@\\cB^{@vCGhB\\zAFfDGxBe@l@aCjAFhC{AjAgChBu@NcBhBqB]qBl@qBjAqBjA}@|@aCzA{AhB_C\\aC^sBxAyBl@yAjBcBxA{AzA_D|@u@xBcAhB{AxBqBzAyBhBaCzAyBzAgChByBjAyBjB{BzA_Cz@yBzAiCzAyBzAyBxAqBjAkBzAyBjAiBjAcBlAaBjAkBjAiBzAkBjAqBzAiBjAu@z@cBjAiBzAyBjBcBxAiB|@aCNyB\\iC\\gCl@yBNaC?iC?gCLoDNqBLsB^aBjAkBhByB|@qBjA{@l@kBz@yBlAyBjA_DxByBjAxBvC?zAmJ}@iCbGFfDaMxMcFtD",
        ),
    ];
    for &(interval, encoded) in examples {
        let input_shape: Vec<PointLL> = decode_default(encoded).expect("decode");
        let resampled = resample_spherical_polyline(&input_shape, f64::from(interval), false);

        // nothing is too far apart
        for w in resampled.windows(2) {
            let dist = w[1].distance(&w[0]);
            assert!(
                dist <= f64::from(interval + 1.0),
                "Distance between any two points on the resampled line cannot be further than resample distance"
            );
        }

        // all the points are within a meter or so of the original line
        for p in &resampled {
            let cp = p.closest_point(&input_shape);
            assert!(
                equal(cp.1, 0., 1.2),
                "Sampled point was not found on original line"
            );
        }

        // all the original points are kept
        let resampled = resample_spherical_polyline(&input_shape, f64::from(interval), true);
        let mut current = 0;
        for p in &input_shape {
            while current != resampled.len() && resampled[current] != *p {
                current += 1;
            }
            assert_ne!(
                current,
                resampled.len(),
                "All original points should be found in resampled polyline"
            );
        }
        assert_eq!(
            current + 1,
            resampled.len(),
            "Last found point should be last point in resampled polyline"
        );

        // resample_polyline
        let pl = Polyline2::new(input_shape.clone());
        let resolution = 100.0f32;
        let len = pl.length();
        let resampled = resample_polyline(&input_shape, len as f32, resolution);
        let n = (len / f64::from(resolution)).round() as usize;
        assert_eq!(
            resampled.len(),
            n + 1,
            "resample_polyline - Sampled polyline is not the expected length"
        );
    }
}

#[test]
fn util_midgard_test_resample_duplicate() {
    let polyline = vec![
        PointLL::new(-75.589897, 39.776615),
        PointLL::new(-75.589996, 39.777287),
        PointLL::new(-75.589996, 39.777287),
        PointLL::new(-75.590080, 39.777798),
        PointLL::new(-75.590103, 39.777969),
    ];
    let interval = 30.0;
    let resampled = resample_spherical_polyline(&polyline, interval, false);

    for w in resampled.windows(2) {
        assert!(w[1].distance(&w[0]) <= interval + 1.0);
    }

    for p in &resampled {
        let cp = p.closest_point(&polyline);
        assert!(
            equal(cp.1, 0., 1.2),
            "Sampled point was not found on original line"
        );
    }

    assert!(
        resampled
            .last()
            .expect("non-empty")
            .distance(polyline.last().expect("non-empty"))
            <= interval,
        "Last resampled point too far from original polyline end"
    );
}

#[test]
fn util_midgard_test_resample_na_n() {
    let polyline: Vec<PointLL> = [
        (7.352027, 61.509228),
        (7.351497, 61.509380),
        (7.351492, 61.509380),
        (7.351396, 61.509392),
        (7.351055, 61.509422),
        (7.350566, 61.509468),
        (7.350335, 61.509457),
        (7.349923, 61.509434),
        (7.349367, 61.509399),
        (7.348414, 61.509300),
        (7.348321, 61.509289),
        (7.347424, 61.509171),
        (7.346537, 61.508907),
        (7.346060, 61.508823),
        (7.345624, 61.508743),
        (7.344470, 61.508533),
        (7.343616, 61.508457),
        (7.342905, 61.508396),
        (7.342904, 61.508396),
        (7.342876, 61.508396),
        (7.342579, 61.508369),
        (7.341682, 61.508293),
        (7.341307, 61.508297),
        (7.340835, 61.508335),
        (7.340475, 61.508385),
        (7.339778, 61.508404),
        (7.339155, 61.508469),
        (7.338962, 61.508476),
        (7.338703, 61.508492),
        (7.337630, 61.508873),
        (7.337096, 61.509018),
        (7.337174, 61.509315),
        (7.337319, 61.509407),
        (7.337530, 61.509678),
        (7.337515, 61.509705),
        (7.337448, 61.509823),
        (7.337380, 61.509937),
        (7.337365, 61.509964),
        (7.337200, 61.510159),
        (7.337186, 61.510174),
        (7.336964, 61.510437),
        (7.336693, 61.510567),
    ]
    .iter()
    .map(|&(x, y)| PointLL::new(x, y))
    .collect();
    let l = length(&polyline);
    let exp = 20u32;
    let resampled = uniform_resample_spherical_polyline(&polyline, l, exp);
    assert_eq!(
        resampled.len(),
        exp as usize,
        "uniform_resample_spherical_polyline does not yield expected vertex count"
    );
}

fn zigzag_line<T: midgard::Precision>() -> Vec<PointXY<T>> {
    [
        (0, 0),
        (0, 0),
        (20, 20),
        (31, 1),
        (31, 1),
        (12, 23),
        (7, 2),
        (7, 2),
    ]
    .iter()
    .map(|&(x, y)| PointXY::new(T::from_i32(x), T::from_i32(y)))
    .collect()
}

#[test]
fn util_midgard_test_trim_polyline() {
    let line = zigzag_line::<f32>();
    let pt = |x: f32, y: f32| Point2::new(x, y);
    let full = length_range(&line);
    let near = |clip: &[Point2], frac: f32| {
        expect_near(f64::from(length_range(clip)), f64::from(full * frac), 1e-5);
    };

    let clip = trim_polyline(&line, 0.0, 1.0);
    expect_float_eq(length_range(&clip), full);

    near(&trim_polyline(&line, 0.0, 0.1), 0.1);
    near(&trim_polyline(&line, 0.5, 1.0), 0.5);
    near(&trim_polyline(&line, 0.5, 0.7), 0.2);
    near(&trim_polyline(&line, 0.65, 0.7), 0.05);
    let clip = trim_polyline(&line, 0.4999, 0.5);
    near(&clip, 0.0001);

    assert!(
        trim_polyline(&line, 0.65, 0.5).is_empty(),
        "nothing should be clipped since [0.65, 0.5]"
    );
    assert!(
        trim_polyline(&line, -2.0, -1.0).is_empty(),
        "nothing should be clipped since negative [-2, -1]"
    );
    assert_eq!(
        *trim_polyline(&line, 0.0, 0.0).last().expect("non-empty"),
        pt(0.0, 0.0)
    );
    assert_eq!(
        *trim_polyline(&line, -1.0, 0.0).last().expect("non-empty"),
        pt(0.0, 0.0)
    );
    assert_eq!(trim_polyline(&line, 1.0, 1.0)[0], pt(7.0, 2.0));
    assert_eq!(trim_polyline(&line, 1.0, 2.0)[0], pt(7.0, 2.0));
    assert!(
        trim_polyline(&line, 1.001, 2.0).is_empty(),
        "out of range [1.001, 2]"
    );
    assert!(
        trim_polyline(&line, 0.5, 0.1).is_empty(),
        "empty set [0.5, 0.1]"
    );

    assert_eq!(
        length_range(&clip[..0]),
        0.0,
        "incorrect length when iterators are equal"
    );
}

#[test]
fn util_midgard_test_trim_polyline_with_doubles() {
    let line = zigzag_line::<f64>();
    let pt = |x: f64, y: f64| PointXY::<f64>::new(x, y);
    let f = f64::from;
    let full = length_range(&line);
    let near =
        |clip: &[PointXY<f64>], frac: f32| expect_near(length_range(clip), full * f(frac), 1e-5);

    let clip = trim_polyline(&line, f(0.0f32), f(1.0f32));
    expect_double_eq(length_range(&clip), full);

    near(&trim_polyline(&line, f(0.0f32), f(0.1f32)), 0.1);
    near(&trim_polyline(&line, f(0.5f32), f(1.0f32)), 0.5);
    near(&trim_polyline(&line, f(0.5f32), f(0.7f32)), 0.2);
    near(&trim_polyline(&line, f(0.65f32), f(0.7f32)), 0.05);
    let clip = trim_polyline(&line, f(0.4999f32), f(0.5f32));
    near(&clip, 0.0001);

    assert!(trim_polyline(&line, f(0.65f32), f(0.5f32)).is_empty());
    assert!(trim_polyline(&line, f(-2.0f32), f(-1.0f32)).is_empty());
    assert_eq!(
        *trim_polyline(&line, 0.0, 0.0).last().expect("non-empty"),
        pt(0.0, 0.0)
    );
    assert_eq!(
        *trim_polyline(&line, -1.0, 0.0).last().expect("non-empty"),
        pt(0.0, 0.0)
    );
    assert_eq!(trim_polyline(&line, 1.0, 1.0)[0], pt(7.0, 2.0));
    assert_eq!(trim_polyline(&line, 1.0, 2.0)[0], pt(7.0, 2.0));
    assert!(trim_polyline(&line, f(1.001f32), 2.0).is_empty());
    assert!(trim_polyline(&line, f(0.5f32), f(0.1f32)).is_empty());

    assert_eq!(
        length_range(&clip[..0]),
        0.0,
        "incorrect length when iterators are equal"
    );
}

fn calgary() -> (Vec<GeoPoint<f64>>, GeoPoint<f64>, GeoPoint<f64>) {
    let a = GeoPoint::new(-114.15266990661621, 51.037804967049205);
    let b = GeoPoint::new(-114.15078163146973, 51.03777798155202);
    let c = GeoPoint::new(-114.15073871612549, 51.03696840932836);
    let d = GeoPoint::new(-114.14949417114258, 51.036995395297026);
    let e = GeoPoint::new(-114.14897918701172, 51.03637471404114);
    (vec![a, a, b, c, c, d, e, e], a, e)
}

#[test]
fn util_midgard_test_trim_polyline_with_float_geo_point() {
    let (line, a, e) = calgary();
    let f = f64::from;
    // floats can only quantize to ~1.69m intervals here; these checks do better than that
    const MAX_FLOAT_PRECISION: f64 = 0.07;
    let full = length_range(&line);
    let near = |clip: &[GeoPoint<f64>], frac: f32| {
        expect_near(length_range(clip), full * f(frac), MAX_FLOAT_PRECISION);
    };

    let clip = trim_polyline(&line, f(0.0f32), f(1.0f32));
    expect_double_eq(length_range(&clip), full);

    near(&trim_polyline(&line, f(0.0f32), f(0.1f32)), 0.1);
    near(&trim_polyline(&line, f(0.5f32), f(1.0f32)), 0.5);
    near(&trim_polyline(&line, f(0.5f32), f(0.7f32)), 0.2);
    near(&trim_polyline(&line, f(0.65f32), f(0.7f32)), 0.05);
    let clip = trim_polyline(&line, f(0.4999f32), f(0.5f32));
    near(&clip, 0.0001);

    assert!(trim_polyline(&line, f(0.65f32), f(0.5f32)).is_empty());
    assert!(trim_polyline(&line, f(-2.0f32), f(-1.0f32)).is_empty());
    assert_eq!(
        *trim_polyline(&line, 0.0, 0.0).last().expect("non-empty"),
        a
    );
    assert_eq!(
        *trim_polyline(&line, -1.0, 0.0).last().expect("non-empty"),
        a
    );
    assert_eq!(trim_polyline(&line, 1.0, 1.0)[0], e);
    assert_eq!(trim_polyline(&line, 1.0, 2.0)[0], e);
    assert!(trim_polyline(&line, f(1.001f32), 2.0).is_empty());
    assert!(trim_polyline(&line, f(0.5f32), f(0.1f32)).is_empty());

    assert_eq!(
        length_range(&clip[..0]),
        0.0,
        "incorrect length when iterators are equal"
    );
}

#[test]
fn util_midgard_test_trim_polyline_with_double_geo_point() {
    let (line, a, e) = calgary();
    let f = f64::from;
    const MAX_DOUBLE_PRECISION: f64 = 0.0002; // 0.2mm at this lon/lat using doubles
    let full = length_range(&line);
    let near = |clip: &[GeoPoint<f64>], frac: f64| {
        expect_near(length_range(clip), full * frac, MAX_DOUBLE_PRECISION);
    };

    let clip = trim_polyline(&line, f(0.0f32), f(1.0f32));
    expect_double_eq(length_range(&clip), full);

    near(&trim_polyline(&line, f(0.0f32), f(0.1f32)), 0.1);
    near(&trim_polyline(&line, f(0.5f32), f(1.0f32)), 0.5);
    near(&trim_polyline(&line, f(0.5f32), f(0.7f32)), 0.2);
    near(&trim_polyline(&line, f(0.65f32), f(0.7f32)), 0.05);

    // points ~3cm apart are hard to measure precisely
    let clip = trim_polyline(&line, 0.4999, 0.5);
    expect_near(length_range(&clip), full * f(0.0001f32), 0.04);

    assert!(trim_polyline(&line, f(0.65f32), f(0.5f32)).is_empty());
    assert!(trim_polyline(&line, f(-2.0f32), f(-1.0f32)).is_empty());
    assert_eq!(
        *trim_polyline(&line, 0.0, 0.0).last().expect("non-empty"),
        a
    );
    assert_eq!(
        *trim_polyline(&line, -1.0, 0.0).last().expect("non-empty"),
        a
    );
    assert_eq!(trim_polyline(&line, 1.0, 1.0)[0], e);
    assert_eq!(trim_polyline(&line, 1.0, 2.0)[0], e);
    assert!(trim_polyline(&line, f(1.001f32), 2.0).is_empty());
    assert!(trim_polyline(&line, f(0.5f32), f(0.1f32)).is_empty());

    assert_eq!(
        length_range(&clip[..0]),
        0.0,
        "incorrect length when iterators are equal"
    );
}

#[test]
fn util_midgard_test_trim_front() {
    let p = |x: f32, y: f32| Point2::new(x, y);
    let mut pts = vec![
        p(-1.0, -1.0),
        p(-1.0, 1.0),
        p(0.0, 1.0),
        p(1.0, 1.0),
        p(4.0, 5.0),
        p(5.0, 5.0),
    ];

    let tolerance = 0.0001f32;
    let l = length(&pts);
    let trim = trim_front(&mut pts, 9.0);
    expect_near(f64::from(length(&trim)), 9.0, f64::from(tolerance));
    assert!(
        (l - length(&pts) - 9.0).abs() <= tolerance,
        "length of remaining polyline not correct"
    );
    assert_eq!(pts.len(), 2, "number of remaining points not correct");

    let mut pts2 = vec![
        p(-81.0, -45.0),
        p(-18.0, 17.0),
        p(8.0, 8.0),
        p(6.0, 19.0),
        p(49.0, -5.0),
        p(75.0, 45.0),
    ];
    let l = length(&pts2);
    let d = l * 0.75;
    let trim2 = trim_front(&mut pts2, d);
    expect_near(
        f64::from(length(&trim2)),
        f64::from(d),
        f64::from(tolerance),
    );

    let d2 = l * 0.25;
    let l2 = length(&pts2);
    expect_near(f64::from(d2), f64::from(l2), f64::from(tolerance));

    // trimming past the end returns everything and leaves nothing
    let mut pts3 = vec![
        p(-81.0, -45.0),
        p(-18.0, 17.0),
        p(8.0, 8.0),
        p(6.0, 19.0),
        p(49.0, -5.0),
        p(75.0, 45.0),
    ];
    let n = pts3.len();
    let l = length(&pts3);
    let trim3 = trim_front(&mut pts3, l + 1.0);
    expect_near(
        f64::from(length(&trim3)),
        f64::from(l),
        f64::from(tolerance),
    );
    assert_eq!(
        trim3.len(),
        n,
        "trimmed polyline not equal size of original when trim distance exceeds length"
    );
    assert!(
        pts3.is_empty(),
        "some of original polyline remains when trim distance exceeds length"
    );
}

#[test]
fn util_midgard_test_length_with_empty_vector() {
    let mut empty: Vec<PointLL> = Vec::new();
    assert_eq!(
        length(&empty),
        0.0,
        "empty polyline returns non-zero length"
    );
    empty.push(PointLL::new(f64::from(-70.0f32), f64::from(30.0f32)));
    assert_eq!(
        length(&empty),
        0.0,
        "one point polyline returns non-zero length"
    );
}

fn llf(x: f32, y: f32) -> PointLL {
    PointLL::new(f64::from(x), f64::from(y))
}

#[test]
fn util_midgard_test_tangent_angle() {
    let point = llf(-122.839554, 38.3990479);
    let shape = vec![
        llf(-122.839104, 38.3988266),
        llf(-122.839539, 38.3988342),
        llf(-122.839546, 38.3990479),
    ];
    let k_test_distance = 24.0f32; // the maximum distance from GetOffsetForHeading
    let expected = shape[1].heading(&shape[2]) as f32;
    let tang = tangent_angle(1, &point, &shape, k_test_distance, true, 0, usize::MAX);
    expect_near(f64::from(tang), f64::from(expected), 5.0);

    let point2 = llf(-122.839125, 38.3988266);
    let expected = shape[1].heading(&shape[0]) as f32;
    let tang = tangent_angle(0, &point2, &shape, k_test_distance, false, 0, usize::MAX);
    expect_near(f64::from(tang), f64::from(expected), 5.0);
}

#[test]
fn util_midgard_test_tangent_angle_on_segment() {
    let shape = vec![
        llf(-122.839104, 38.3988266),
        llf(-122.839539, 38.3988342),
        llf(-122.839546, 38.3990479),
    ];
    let k_test_distance = length(&shape) as f32;

    // only the second and third points
    let expected = shape[1].heading(&shape[2]) as f32;
    let tang = tangent_angle(1, &shape[1], &shape, k_test_distance, true, 1, 2);
    expect_near(f64::from(tang), f64::from(expected), 5.0);

    // only the first and second points
    let expected = shape[1].heading(&shape[0]) as f32;
    let tang = tangent_angle(1, &shape[1], &shape, k_test_distance, false, 0, 1);
    expect_near(f64::from(tang), f64::from(expected), 5.0);
}

#[test]
fn util_midgard_test_expand_location() {
    // a box approx 200x200 meters
    let loc = llf(-77.0, 39.0);
    let b = expand_meters_point(&loc, 100.0).expect("non-negative meters");
    let area = ((b.height() * K_METERS_PER_DEGREE_LAT)
        * b.width()
        * DistanceApproximator::<f64>::meters_per_lng_degree(loc.lat())) as f32;
    assert!(area <= 201.0 * 201.0);
    assert!(area >= 199.0 * 199.0);

    assert!(
        matches!(
            expand_meters_point(&loc, -10.0),
            Err(MidgardError::InvalidArgument(_))
        ),
        "ExpandLocation: should throw exception with negative meters supplied"
    );
}

#[test]
fn util_midgard_test_similar_and_equal() {
    // no negative epsilons
    assert!(catch_unwind(|| equal::<f32>(10.0, 10.0, -0.0001)).is_err());

    assert!(
        similar::<f32>(45.0, 45.0, f64::from(0.0001f32)),
        "Similar test fails for equal values"
    );

    // opposing signs are never similar
    assert!(
        !similar::<f32>(0.00001, -0.00001, f64::from(0.0001f32)),
        "Similar test fails for values with opposing signs"
    );
}

#[test]
fn util_midgard_trim_shape_asan() {
    // https://github.com/valhalla/valhalla/issues/2201#issuecomment-582656499
    let start = 42.2698097f32;
    let end = 47.0f32;
    let mut shape = vec![
        PointLL::new(8.5468483, 47.3655319),
        PointLL::new(8.54691314, 47.365448),
        PointLL::new(8.54711914, 47.3651543),
    ];
    let (front, back) = (shape[0], shape[2]);
    trim_shape(start, front, end, back, &mut shape);
    assert_eq!(shape.len(), 2);
    expect_float_eq(shape[0].lat() as f32, 47.365532);
    expect_float_eq(shape[0].lng() as f32, 8.5468483);
    expect_float_eq(shape[1].lat() as f32, 47.365154);
    expect_float_eq(shape[1].lng() as f32, 8.54712);
}

#[test]
fn util_midgard_trim_shape_empty() {
    let start_vertex = PointLL::default();
    let end_vertex = PointLL::default();
    let mut shape: Vec<PointLL> = Vec::new();
    trim_shape(0.0, start_vertex, 0.0, end_vertex, &mut shape);
    assert_eq!(shape.len(), 0);
}

#[test]
fn util_midgard_base64() {
    // https://tools.ietf.org/html/rfc4648#section-10
    let cases = [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ];
    for (decoded, encoded) in cases {
        assert_eq!(encode64(decoded.as_bytes()), encoded);
        assert_eq!(decode64(encoded).expect("decode"), decoded.as_bytes());
        assert_eq!(
            decode64(&encode64(decoded.as_bytes())).expect("decode"),
            decoded.as_bytes()
        );
    }
}

#[test]
fn util_midgard_sequence_sort() {
    let dir = common::test_dir("util_midgard_sequence_sort");
    let merge_name = dir
        .join("char_sequence_test_merge.bin")
        .to_string_lossy()
        .to_string();
    let standard_name = dir
        .join("char_sequence_test_standard.bin")
        .to_string_lossy()
        .to_string();
    let mut in_mem: Vec<u8> = Vec::new();
    let mut merge = Sequence::<u8>::new(&merge_name, true, 1327).expect("open");
    let mut standard = Sequence::<u8>::new(&standard_name, true, 1327 * 5).expect("open");

    // rand() % 255
    let mut rng = Mt19937::new(Mt19937::DEFAULT_SEED);
    for _ in 0..(1327.0 * 4.5) as i32 {
        let n = (rng.next_u32() % u32::from(u8::MAX)) as u8;
        in_mem.push(n);
        merge.push_back(n).expect("push");
        standard.push_back(n).expect("push");
    }

    in_mem.sort_unstable();
    merge.sort(|a, b| a < b, 4, 1327).expect("sort");
    standard.sort(|a, b| a < b, 4, 1327 * 5).expect("sort");

    assert!(in_mem.iter().copied().eq(merge.iter().take(in_mem.len())));
    assert!(
        in_mem
            .iter()
            .copied()
            .eq(standard.iter().take(in_mem.len()))
    );
    drop(merge);
    drop(standard);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn util_midgard_triangle_contains() {
    let ll = PointLL::new;
    let (a, b, c) = (ll(1.0, 1.0), ll(2.0, 1.0), ll(2.0, 2.0));

    // obviously not in triangle
    for p in [
        ll(0.0, 0.0),
        ll(1.0, 0.0),
        ll(2.0, 0.0),
        ll(3.0, 1.0),
        ll(3.0, 3.0),
        ll(2.0, 2.0),
        ll(0.0, 1.0),
    ] {
        assert!(!triangle_contains(&a, &b, &c, &p));
    }

    // close but not in triangle
    assert!(!triangle_contains(&a, &b, &c, &ll(1.01, 1.1)));
    assert!(!triangle_contains(&a, &b, &c, &ll(1.5, 0.99)));

    // in triangle
    assert!(triangle_contains(&a, &b, &c, &ll(1.2, 1.01)));
    assert!(triangle_contains(&a, &b, &c, &ll(1.5, 1.3)));
    assert!(triangle_contains(&a, &b, &c, &ll(1.7, 1.1)));

    // corners are not contained
    assert!(!triangle_contains(&a, &b, &c, &a));
    assert!(!triangle_contains(&a, &b, &c, &b));
    assert!(!triangle_contains(&a, &b, &c, &c));

    // edges are not contained
    assert!(!triangle_contains(
        &a,
        &b,
        &c,
        &ll((a.x() + b.x()) / 2.0, (a.y() + b.y()) / 2.0)
    ));
    assert!(!triangle_contains(
        &a,
        &b,
        &c,
        &ll((a.x() + c.x()) / 2.0, (a.y() + c.y()) / 2.0)
    ));
    assert!(!triangle_contains(
        &a,
        &b,
        &c,
        &ll((c.x() + b.x()) / 2.0, (c.y() + b.y()) / 2.0)
    ));
}

#[test]
fn util_midgard_polygon_area() {
    let mut a = vec![
        PointLL::new(1.0, 1.0),
        PointLL::new(2.0, 2.0),
        PointLL::new(3.0, 1.0),
    ];
    // negative for clockwise order
    let area = polygon_area(&a) as f32;
    expect_near(f64::from(area), -1.0, 1e-7);

    a.reverse();
    // positive for counterclockwise order
    let area = polygon_area(&a) as f32;
    expect_near(f64::from(area), 1.0, 1e-7);
}

#[test]
fn util_midgard_enumerate() {
    let values = vec![10, 20, 30, 40, 50];

    let mut expected_index = 0;
    for (i, value) in enumerate(&values) {
        assert_eq!(i, expected_index);
        assert_eq!(*value, values[expected_index]);
        expected_index += 1;
    }
    assert_eq!(expected_index, values.len());

    // lazily filtered range
    let filtered = values.iter().filter(|x| **x > 20);
    let enumerated_results: Vec<(usize, i32)> = enumerate(filtered).map(|(i, v)| (i, *v)).collect();
    assert_eq!(enumerated_results.len(), 3);
    assert_eq!(enumerated_results[0], (0, 30));
    assert_eq!(enumerated_results[1], (1, 40));
    assert_eq!(enumerated_results[2], (2, 50));
}

#[test]
fn util_midgard_to_float() {
    expect_float_eq(to_float::<f32>("123.456").expect("ok"), 123.456);
    expect_float_eq(to_float::<f32>("-42.5").expect("ok"), -42.5);
    expect_float_eq(to_float::<f32>("0.0").expect("ok"), 0.0);
    expect_float_eq(to_float::<f64>("3.14159").expect("ok") as f32, 3.14159);
    expect_float_eq(to_float::<f32>("123.456extra").expect("ok"), 123.456);
    expect_float_eq(to_float::<f32>("+1.1").expect("ok"), 1.1);
    expect_float_eq(to_float::<f32>("+0").expect("ok"), 0.0);
    expect_float_eq(to_float::<f32>("-0").expect("ok"), 0.0);
    expect_float_eq(to_float::<f32>("-1").expect("ok"), -1.0);

    for bad in ["not_a_number", "", "+", "++1.1", "+-1.1"] {
        assert!(
            matches!(to_float::<f32>(bad), Err(MidgardError::InvalidArgument(_))),
            "{bad}"
        );
    }
}

#[test]
fn util_midgard_to_int() {
    assert_eq!(to_int::<i32>("123").expect("ok"), 123);
    assert_eq!(to_int::<i32>("-456").expect("ok"), -456);
    assert_eq!(to_int::<i32>("0").expect("ok"), 0);
    assert_eq!(
        to_int::<i64>("9223372036854775807").expect("ok"),
        9_223_372_036_854_775_807
    );
    assert_eq!(to_int::<u32>("4294967295").expect("ok"), 4_294_967_295);
    assert_eq!(to_int::<i32>("123.456").expect("ok"), 123);
    assert_eq!(to_int::<i32>("+1").expect("ok"), 1);
    assert_eq!(to_int::<i32>("+0").expect("ok"), 0);
    assert_eq!(to_int::<i32>("-0").expect("ok"), 0);
    assert_eq!(to_int::<i32>("-1").expect("ok"), -1);

    for bad in ["not_a_number", "", "+", "++1", "+-1"] {
        assert!(
            matches!(to_int::<i32>(bad), Err(MidgardError::InvalidArgument(_))),
            "{bad}"
        );
    }
}
