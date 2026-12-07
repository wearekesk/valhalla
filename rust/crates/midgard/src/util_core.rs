//! Port of `valhalla/midgard/util_core.h`.

use std::ops::{Neg, Sub};

/// Signed numbers usable with [`equal`].
pub trait EqualNum: Copy + PartialOrd + Sub<Output = Self> + Neg<Output = Self> {
    const ZERO_VALUE: Self;
    /// `static_cast<T>(.00001)`
    fn default_equal_epsilon() -> Self;
}

macro_rules! equal_num {
    ($zero:expr, $eps:expr; $($t:ty),*) => {$(
        impl EqualNum for $t {
            const ZERO_VALUE: Self = $zero;
            #[allow(clippy::cast_possible_truncation, clippy::cast_lossless)]
            fn default_equal_epsilon() -> Self {
                $eps as $t
            }
        }
    )*};
}
equal_num!(0, 0.00001f64; i8, i16, i32, i64, isize);
equal_num!(0.0, 0.00001f64; f32, f64);

/// Equality with an epsilon for approximation.
///
/// # Panics
/// On a negative epsilon (C++ throws `std::logic_error`).
pub fn equal<T: EqualNum>(a: T, b: T, epsilon: T) -> bool {
    assert!(
        !(epsilon < T::ZERO_VALUE),
        "Using a negative epsilon is not supported"
    );
    let diff = a - b;
    let negative = diff < T::ZERO_VALUE;
    (!negative && diff <= epsilon) || (negative && diff >= -epsilon)
}

/// `equal(a, b)` with the default epsilon.
pub fn equal_default<T: EqualNum>(a: T, b: T) -> bool {
    equal(a, b, T::default_equal_epsilon())
}

/// Values usable with [`similar`].
pub trait SimilarValue: Copy + PartialOrd {
    fn is_zero(self) -> bool;
    fn is_negative(self) -> bool;
    fn as_f64(self) -> f64;
}

macro_rules! similar_int {
    ($($t:ty),*) => {$(
        impl SimilarValue for $t {
            fn is_zero(self) -> bool { self == 0 }
            #[allow(unused_comparisons)]
            fn is_negative(self) -> bool { self < 0 }
            #[allow(clippy::cast_lossless, clippy::cast_precision_loss)]
            fn as_f64(self) -> f64 { self as f64 }
        }
    )*};
}
similar_int!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);

impl SimilarValue for f32 {
    fn is_zero(self) -> bool {
        self == 0.0
    }
    fn is_negative(self) -> bool {
        self < 0.0
    }
    fn as_f64(self) -> f64 {
        f64::from(self)
    }
}

impl SimilarValue for f64 {
    fn is_zero(self) -> bool {
        self == 0.0
    }
    fn is_negative(self) -> bool {
        self < 0.0
    }
    fn as_f64(self) -> f64 {
        self
    }
}

/// Whether `min(a,b) / max(a,b) >= similarity` (C++ default similarity is `.99`).
pub fn similar<T: SimilarValue>(a: T, b: T, similarity: f64) -> bool {
    if a.is_zero() || b.is_zero() {
        return a == b;
    }
    if a.is_negative() != b.is_negative() {
        return false;
    }
    let mn = if b < a { b } else { a };
    let mx = if a < b { b } else { a };
    mn.as_f64() / mx.as_f64() >= similarity
}
