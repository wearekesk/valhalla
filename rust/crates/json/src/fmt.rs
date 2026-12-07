//! C stdio-style float formatting (`std::fixed` / `std::defaultfloat` iostream output), as used by
//! `json::fixed_t`, `json::float_t` and `boost::property_tree`'s stream translator.

fn non_finite(value: f64) -> &'static str {
    if value.is_nan() {
        if value.is_sign_negative() {
            "-nan"
        } else {
            "nan"
        }
    } else if value.is_sign_negative() {
        "-inf"
    } else {
        "inf"
    }
}

/// `printf("%.*f", precision, value)`.
#[must_use]
pub fn format_fixed(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return non_finite(value).to_owned();
    }
    format!("{value:.precision$}")
}

/// `printf("%.*e", precision, value)`: mantissa, `e`, sign, at least two exponent digits.
#[must_use]
pub fn format_exp(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return non_finite(value).to_owned();
    }
    let (mantissa, exp) = split_exp(value, precision);
    let sign = if exp < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exp.unsigned_abs())
}

fn split_exp(value: f64, precision: usize) -> (String, i32) {
    let s = format!("{value:.precision$e}");
    let (m, e) = s.split_once('e').expect("LowerExp always has an exponent");
    (
        m.to_owned(),
        e.parse().expect("LowerExp exponent is an integer"),
    )
}

fn strip_trailing_zeros(s: &mut String) {
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
}

/// `printf("%.*g", precision, value)` (no `#` flag): trailing zeros and a bare decimal point removed.
#[must_use]
#[allow(
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation
)]
pub fn format_g(value: f64, precision: usize) -> String {
    if !value.is_finite() {
        return non_finite(value).to_owned();
    }
    let p = if precision == 0 { 1 } else { precision };
    let (mut mantissa, x) = split_exp(value, p - 1);
    let p = p as i32;
    if p > x && x >= -4 {
        let mut s = format_fixed(value, (p - 1 - x) as usize);
        strip_trailing_zeros(&mut s);
        s
    } else {
        strip_trailing_zeros(&mut mantissa);
        let sign = if x < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", x.unsigned_abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g_formatting() {
        assert_eq!(format_g(0.0, 6), "0");
        assert_eq!(format_g(-0.0, 6), "-0");
        assert_eq!(format_g(1.0, 6), "1");
        assert_eq!(format_g(0.1, 6), "0.1");
        assert_eq!(format_g(123_456.0, 6), "123456");
        assert_eq!(format_g(1_234_567.0, 6), "1.23457e+06");
        assert_eq!(format_g(999_999.5, 6), "1e+06");
        assert_eq!(format_g(0.0001, 6), "0.0001");
        assert_eq!(format_g(0.000_012_345, 6), "1.2345e-05");
        assert_eq!(format_g(2.718_281_9, 6), "2.71828");
        assert_eq!(format_g(1e100, 6), "1e+100");
        assert_eq!(format_g(0.1, 17), "0.10000000000000001");
        assert_eq!(format_g(100.0, 17), "100");
        assert_eq!(format_g(1e21, 17), "1e+21");
        assert_eq!(format_g(f64::NAN, 6), "nan");
        assert_eq!(format_g(f64::NEG_INFINITY, 6), "-inf");
    }

    #[test]
    fn fixed_formatting() {
        assert_eq!(format_fixed(40.744_377, 3), "40.744");
        assert_eq!(format_fixed(-73.990_433, 3), "-73.990");
        assert_eq!(format_fixed(0.125, 2), "0.12");
        assert_eq!(format_fixed(-0.0001, 3), "-0.000");
        assert_eq!(format_fixed(2.5, 0), "2");
        assert_eq!(format_fixed(f64::INFINITY, 3), "inf");
        assert_eq!(format_exp(1234.5, 2), "1.23e+03");
        assert_eq!(format_exp(0.00012, 1), "1.2e-04");
    }
}
