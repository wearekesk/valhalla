//! The number parsing the C++ parser relies on: `midgard::to_int` / `to_float` (both
//! `std::from_chars` based), `std::strtoul` and `std::istream >> uint32_t`.

/// `std::from_chars` for a base-10 integer: an optional `-` (signed types only), then at least one
/// digit; parsing stops at the first non-digit. `None` on no digits or overflow.
fn from_chars_i64(s: &str, signed: bool) -> Option<(i128, usize)> {
    let b = s.as_bytes();
    let mut i = 0;
    let neg = signed && b.first() == Some(&b'-');
    if neg {
        i = 1;
    }
    let start = i;
    let mut v: i128 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v * 10 + i128::from(b[i] - b'0');
        if v > i128::from(u64::MAX) + 1 {
            // keep consuming digits but the value is already out of every supported range
            v = i128::from(u64::MAX) + 2;
        }
        i += 1;
    }
    if i == start {
        return None;
    }
    Some((if neg { -v } else { v }, i))
}

/// `midgard::try_to_int<int>`: a leading `+` is skipped (and then a negative result rejected).
pub(crate) fn try_to_int(value: &str) -> Option<i32> {
    let had_plus = value.starts_with('+');
    let value = if had_plus { &value[1..] } else { value };
    let (v, _) = from_chars_i64(value, true)?;
    if v < i128::from(i32::MIN) || v > i128::from(i32::MAX) {
        return None;
    }
    let v = v as i32;
    if had_plus && v < 0 {
        return None;
    }
    Some(v)
}

/// `midgard::to_int<int>`: throws `std::invalid_argument` where `try_to_int` fails.
pub(crate) fn to_int(value: &str) -> Result<i32, String> {
    try_to_int(value).ok_or_else(|| format!("Invalid int value: {value}"))
}

/// `midgard::to_float<float>` over `std::from_chars(..., float&)` (general format): an optional
/// `-`, then `inf`/`infinity`/`nan` (case-insensitive) or a decimal mantissa with an optional
/// exponent. Trailing characters are ignored. Out-of-range results (overflow, underflow to zero or
/// a subnormal) are errors, as `from_chars` reports `result_out_of_range`.
pub(crate) fn to_float(value: &str) -> Result<f32, String> {
    let err = || format!("Invalid float value: {value}");
    let had_plus = value.starts_with('+');
    let v = if had_plus { &value[1..] } else { value };
    let b = v.as_bytes();
    let mut i = 0;
    let neg = b.first() == Some(&b'-');
    if neg {
        i = 1;
    }
    let rest = &v[i..];
    let lower: String = rest
        .chars()
        .take(8)
        .collect::<String>()
        .to_ascii_lowercase();
    let special = if lower.starts_with("inf") {
        Some(f32::INFINITY)
    } else if lower.starts_with("nan") {
        Some(f32::NAN)
    } else {
        None
    };
    let result = if let Some(s) = special {
        if neg { -s } else { s }
    } else {
        let mant_start = i;
        let mut digits = 0;
        let mut nonzero = false;
        while i < b.len() && b[i].is_ascii_digit() {
            nonzero |= b[i] != b'0';
            digits += 1;
            i += 1;
        }
        if i < b.len() && b[i] == b'.' {
            i += 1;
            while i < b.len() && b[i].is_ascii_digit() {
                nonzero |= b[i] != b'0';
                digits += 1;
                i += 1;
            }
        }
        if digits == 0 {
            return Err(err());
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            let mut j = i + 1;
            if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
                j += 1;
            }
            let exp_digits_start = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            if j > exp_digits_start {
                i = j;
            }
        }
        let text = &v[mant_start..i];
        let parsed: f32 = text.parse().map_err(|_| err())?;
        if parsed.is_infinite() || (nonzero && (parsed == 0.0 || parsed.is_subnormal())) {
            return Err(err());
        }
        if neg { -parsed } else { parsed }
    };
    if had_plus && result < 0.0 {
        return Err(err());
    }
    Ok(result)
}

/// `std::strtoul(s, nullptr, 10)`: leading whitespace, an optional sign, then digits; a negative
/// value wraps, overflow saturates, and no digits gives 0.
pub(crate) fn strtoul(s: &str) -> u64 {
    let t = s.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let b = t.as_bytes();
    let mut i = 0;
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut v: u64 = 0;
    let mut overflow = false;
    let start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        match v
            .checked_mul(10)
            .and_then(|x| x.checked_add(u64::from(b[i] - b'0')))
        {
            Some(x) => v = x,
            None => overflow = true,
        }
        i += 1;
    }
    if i == start {
        return 0;
    }
    if overflow {
        return u64::MAX;
    }
    if neg { v.wrapping_neg() } else { v }
}

/// A `std::stringstream` reading `uint32_t`s with `>>` and skipping single characters with
/// `ignore()`, as the C++ ferry `duration` handler does.
pub(crate) struct U32Stream<'a> {
    b: &'a [u8],
    pos: usize,
    fail: bool,
    eof: bool,
}

impl<'a> U32Stream<'a> {
    pub(crate) fn new(s: &'a str) -> Self {
        Self {
            b: s.as_bytes(),
            pos: 0,
            fail: false,
            eof: false,
        }
    }

    /// `ss >> value`. On a failed extraction the value becomes 0 (or the max on overflow); when the
    /// stream is already failed or at EOF the value is left untouched.
    pub(crate) fn read(&mut self, value: &mut u32) {
        if self.fail || self.eof {
            self.fail = true;
            return;
        }
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
        if self.pos >= self.b.len() {
            self.eof = true;
            self.fail = true;
            *value = 0;
            return;
        }
        let mut neg = false;
        if self.b[self.pos] == b'+' || self.b[self.pos] == b'-' {
            neg = self.b[self.pos] == b'-';
            self.pos += 1;
        }
        let start = self.pos;
        let mut v: u64 = 0;
        let mut overflow = false;
        while self.pos < self.b.len() && self.b[self.pos].is_ascii_digit() {
            v = v * 10 + u64::from(self.b[self.pos] - b'0');
            if v > u64::from(u32::MAX) {
                overflow = true;
                v = u64::from(u32::MAX) + 1;
            }
            self.pos += 1;
        }
        if self.pos >= self.b.len() {
            self.eof = true;
        }
        if self.pos == start {
            self.fail = true;
            *value = 0;
            return;
        }
        if overflow {
            self.fail = true;
            *value = u32::MAX;
            return;
        }
        *value = if neg {
            (v as u32).wrapping_neg()
        } else {
            v as u32
        };
    }

    /// `ss.ignore()`: skips one character, or sets EOF at the end.
    pub(crate) fn ignore(&mut self) {
        if self.fail || self.eof {
            return;
        }
        if self.pos < self.b.len() {
            self.pos += 1;
        } else {
            self.eof = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_chars_semantics() {
        assert_eq!(try_to_int("12abc"), Some(12));
        assert_eq!(try_to_int("+5"), Some(5));
        assert_eq!(try_to_int("+-5"), None);
        assert_eq!(try_to_int("-5"), Some(-5));
        assert_eq!(try_to_int(" 5"), None);
        assert_eq!(try_to_int("99999999999"), None);
        assert_eq!(to_float("3.5 m").unwrap(), 3.5);
        assert_eq!(to_float("0x10").unwrap(), 0.0);
        assert!(to_float("abc").is_err());
        assert!(to_float("1e100").is_err());
        assert_eq!(to_float("2e").unwrap(), 2.0);
        assert_eq!(to_float(".5").unwrap(), 0.5);
        assert_eq!(strtoul("-1"), u64::MAX);
        assert_eq!(strtoul(" 12x"), 12);
    }

    #[test]
    fn duration_stream() {
        let mut s = U32Stream::new("01:30");
        let (mut h, mut m) = (0, 0);
        s.read(&mut h);
        s.ignore();
        s.read(&mut m);
        assert_eq!((h, m), (1, 30));
    }
}
