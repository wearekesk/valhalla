//! GoogleTest assertion equivalents shared by the ported midgard tests.
#![allow(dead_code)]

fn f32_ulps(a: f32, b: f32) -> u32 {
    let to_biased = |f: f32| {
        let bits = f.to_bits();
        if bits & 0x8000_0000 != 0 {
            !bits + 1
        } else {
            bits | 0x8000_0000
        }
    };
    let (x, y) = (to_biased(a), to_biased(b));
    x.abs_diff(y)
}

fn f64_ulps(a: f64, b: f64) -> u64 {
    let to_biased = |f: f64| {
        let bits = f.to_bits();
        if bits & 0x8000_0000_0000_0000 != 0 {
            !bits + 1
        } else {
            bits | 0x8000_0000_0000_0000
        }
    };
    let (x, y) = (to_biased(a), to_biased(b));
    x.abs_diff(y)
}

/// `EXPECT_FLOAT_EQ`: within 4 ULPs.
#[track_caller]
pub fn expect_float_eq(expected: f32, actual: f32) {
    assert!(
        !expected.is_nan() && !actual.is_nan() && f32_ulps(expected, actual) <= 4,
        "EXPECT_FLOAT_EQ failed: expected {expected}, actual {actual}"
    );
}

/// `EXPECT_DOUBLE_EQ`: within 4 ULPs.
#[track_caller]
pub fn expect_double_eq(expected: f64, actual: f64) {
    assert!(
        !expected.is_nan() && !actual.is_nan() && f64_ulps(expected, actual) <= 4,
        "EXPECT_DOUBLE_EQ failed: expected {expected}, actual {actual}"
    );
}

/// `EXPECT_NEAR`
#[track_caller]
pub fn expect_near(a: f64, b: f64, abs_error: f64) {
    assert!(
        (a - b).abs() <= abs_error,
        "EXPECT_NEAR failed: {a} vs {b} (tolerance {abs_error})"
    );
}

/// A scratch directory unique to one test.
pub fn test_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("midgard_tests_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create test dir");
    dir
}
