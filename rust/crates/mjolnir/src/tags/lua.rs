//! The bits of LuaJIT (Lua 5.1) semantics that `graph.lua` and `admin.lua` rely on: the
//! string/number value model of the `kv` table, `tostring` (`%.14g`), `tonumber`
//! (`lj_strscan`), `string.sub` and the script's own `round`.

use midgard::fast_hash::FastBuildHasher;
use std::fmt;

use indexmap::IndexMap;

use super::Tags;

/// A value stored in the script's `kv` table. The scripts only ever store strings and numbers
/// (never booleans or tables), so this is the whole value model.
#[derive(Debug, Clone, PartialEq)]
pub enum LuaValue {
    Str(String),
    Num(f64),
}

impl LuaValue {
    /// `tostring(v)` / `lua_tostring`.
    pub fn to_lua_string(&self) -> String {
        match self {
            LuaValue::Str(s) => s.clone(),
            LuaValue::Num(n) => number_to_string(*n),
        }
    }
}

impl From<&str> for LuaValue {
    fn from(s: &str) -> Self {
        LuaValue::Str(s.to_owned())
    }
}

impl From<String> for LuaValue {
    fn from(s: String) -> Self {
        LuaValue::Str(s)
    }
}

impl From<f64> for LuaValue {
    fn from(n: f64) -> Self {
        LuaValue::Num(n)
    }
}

/// A Lua runtime error raised by the script (e.g. arithmetic on `nil`). `lua_pcall` fails, so
/// `LuaTagTransform::Transform` logs it and returns an empty (filtered) result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LuaError(pub String);

impl fmt::Display for LuaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LuaError {}

/// The `kv` table handed to `*_proc`: assignment of `nil` deletes the key.
///
/// Keys keep the order they were first assigned in (input tags in PBF order, then the keys the
/// script adds), which is the order the parser's tag handlers see them in. LuaJIT's `lua_next`
/// order is a function of seeded string hashes and is not reproduced.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kv {
    map: IndexMap<String, LuaValue, FastBuildHasher>,
}

impl Kv {
    /// Builds the table like `LuaTagTransform::Transform` does (`lua_rawset` per tag).
    pub fn from_tags(tags: &Tags) -> Self {
        Kv {
            map: tags
                .iter()
                .map(|(k, v)| (k.clone(), LuaValue::Str(v.clone())))
                .collect(),
        }
    }

    /// Reads the table back like `LuaTagTransform::Transform` does (`lua_tostring` per value).
    pub fn into_tags(self) -> Tags {
        self.map
            .into_iter()
            .map(|(k, v)| {
                let s = match v {
                    LuaValue::Str(s) => s,
                    LuaValue::Num(n) => number_to_string(n),
                };
                (k, s)
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// `kv[k]`.
    pub fn get(&self, k: &str) -> Option<&LuaValue> {
        self.map.get(k)
    }

    /// `kv[k]` when it holds a string. Every key the scripts pass to string functions only ever
    /// holds input (string) values at that point.
    pub fn s(&self, k: &str) -> Option<&str> {
        match self.map.get(k) {
            Some(LuaValue::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// `kv[k] ~= nil` (truthiness: only `nil` and `false` are falsy, and no booleans are stored).
    pub fn has(&self, k: &str) -> bool {
        self.map.contains_key(k)
    }

    /// `kv[k] == v` for a string literal `v`.
    pub fn is(&self, k: &str, v: &str) -> bool {
        self.s(k) == Some(v)
    }

    /// `kv[k] = v` (`nil` deletes).
    pub fn set<V: Into<LuaValue>>(&mut self, k: &str, v: Option<V>) {
        match v {
            Some(v) => {
                self.map.insert(k.to_owned(), v.into());
            }
            None => {
                self.map.shift_remove(k);
            }
        }
    }

    /// `kv[k] = "literal"`.
    pub fn set_str(&mut self, k: &str, v: &str) {
        self.map.insert(k.to_owned(), LuaValue::Str(v.to_owned()));
    }

    /// `kv[k] = number`.
    pub fn set_num(&mut self, k: &str, v: f64) {
        self.map.insert(k.to_owned(), LuaValue::Num(v));
    }

    /// `kv[k] = kv[from]` (a copy that keeps the value's type, `nil` deletes).
    pub fn copy(&mut self, k: &str, from: &str) {
        let v = self.map.get(from).cloned();
        match v {
            Some(v) => {
                self.map.insert(k.to_owned(), v);
            }
            None => {
                self.map.shift_remove(k);
            }
        }
    }

    /// `local t = kv[a]; kv[a] = kv[b]; kv[b] = t`.
    pub fn swap(&mut self, a: &str, b: &str) {
        let va = self.map.get(a).cloned();
        let vb = self.map.get(b).cloned();
        self.set(a, vb);
        self.set(b, va);
    }

    /// `pairs(kv)` (callers must not depend on the order).
    pub fn iter(&self) -> impl Iterator<Item = (&String, &LuaValue)> {
        self.map.iter()
    }
}

/// LuaJIT `tostring(number)`: `%.14g`, with `inf`, `-inf` and `nan` for the specials.
pub fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "nan".to_owned();
    }
    if n.is_infinite() {
        return if n > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    format_g(n, 14)
}

/// C `printf("%.{precision}g", n)` for finite `n`.
pub fn format_g(n: f64, precision: usize) -> String {
    let p = precision.max(1);
    if n == 0.0 {
        return if n.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    // `{:.*e}` is exactly rounded, like glibc's printf.
    let sci = format!("{:.*e}", p - 1, n);
    let (mantissa, exp) = sci.split_once('e').expect("exponent");
    let exp: i32 = exp.parse().expect("exponent value");
    if exp < -4 || exp >= p as i32 {
        let m = strip_zeros(mantissa);
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{m}e{sign}{:02}", exp.abs())
    } else {
        let decimals = (p as i32 - 1 - exp).max(0) as usize;
        strip_zeros(&format!("{n:.decimals$}")).to_owned()
    }
}

fn strip_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// `lj_char_isspace`.
fn is_lua_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// LuaJIT `tonumber(s)` for a string (`lj_strscan_num`): surrounding whitespace, an optional
/// sign, `inf`/`infinity`/`nan`, decimal with optional fraction and exponent, or `0x` hex with
/// optional fraction and `p` exponent. Anything else is `nil`.
pub fn tonumber(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && is_lua_space(b[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && b[i] == b'-' {
        neg = true;
        i += 1;
    } else if i < b.len() && b[i] == b'+' {
        i += 1;
    }
    let at = |j: usize| b.get(j).map_or(0u8, u8::to_ascii_lowercase);
    let value;
    if at(i) == b'i' && at(i + 1) == b'n' && at(i + 2) == b'f' {
        i += 3;
        if at(i) == b'i'
            && at(i + 1) == b'n'
            && at(i + 2) == b'i'
            && at(i + 3) == b't'
            && at(i + 4) == b'y'
        {
            i += 5;
        }
        value = f64::INFINITY;
    } else if at(i) == b'n' && at(i + 1) == b'a' && at(i + 2) == b'n' {
        i += 3;
        value = f64::NAN;
    } else if at(i) == b'0' && at(i + 1) == b'x' {
        i += 2;
        let (v, next) = scan_hex(b, i)?;
        value = v;
        i = next;
    } else {
        let (v, next) = scan_dec(b, i)?;
        value = v;
        i = next;
    }
    while i < b.len() && is_lua_space(b[i]) {
        i += 1;
    }
    if i != b.len() {
        return None;
    }
    Some(if neg { -value } else { value })
}

fn scan_dec(b: &[u8], mut i: usize) -> Option<(f64, usize)> {
    let mut text = String::new();
    let mut has_dig = false;
    let mut seen_dot = false;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_digit() {
            has_dig = true;
            text.push(c as char);
        } else if c == b'.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
            text.push('.');
        } else {
            break;
        }
        i += 1;
    }
    if !has_dig {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        text.push('e');
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            text.push(b[i] as char);
            i += 1;
        }
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            text.push(b[i] as char);
            i += 1;
        }
        if i == start {
            return None;
        }
    }
    // Rust's parser is correctly rounded, as is lj_strscan.
    let text = if text.starts_with('.') {
        format!("0{text}")
    } else {
        text
    };
    text.parse::<f64>().ok().map(|v| (v, i))
}

fn scan_hex(b: &[u8], mut i: usize) -> Option<(f64, usize)> {
    let mut value = 0.0f64;
    let mut has_dig = false;
    let mut seen_dot = false;
    let mut frac_digits = 0i32;
    while i < b.len() {
        let c = b[i];
        if let Some(d) = (c as char).to_digit(16) {
            has_dig = true;
            value = value * 16.0 + f64::from(d);
            if seen_dot {
                frac_digits += 1;
            }
        } else if c == b'.' {
            if seen_dot {
                return None;
            }
            seen_dot = true;
        } else {
            break;
        }
        i += 1;
    }
    if !has_dig {
        return None;
    }
    let mut exp = -4 * frac_digits;
    if i < b.len() && (b[i] == b'p' || b[i] == b'P') {
        i += 1;
        let mut eneg = false;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            eneg = b[i] == b'-';
            i += 1;
        }
        let start = i;
        let mut e: i32 = 0;
        while i < b.len() && b[i].is_ascii_digit() {
            e = e.saturating_mul(10).saturating_add(i32::from(b[i] - b'0'));
            i += 1;
        }
        if i == start {
            return None;
        }
        exp = exp.saturating_add(if eneg { -e } else { e });
    }
    Some((value * 2f64.powi(exp), i))
}

/// Lua 5.1 `string.sub(s, i, j)` on bytes (a cut inside a UTF-8 sequence is replaced lossily).
pub fn sub(s: &str, i: i64, j: i64) -> String {
    let b = s.as_bytes();
    let len = b.len() as i64;
    let posrelat = |pos: i64| {
        let pos = if pos < 0 { pos + len + 1 } else { pos };
        pos.max(0)
    };
    let mut start = posrelat(i);
    let mut end = posrelat(j);
    if start < 1 {
        start = 1;
    }
    if end > len {
        end = len;
    }
    if start <= end {
        String::from_utf8_lossy(&b[(start - 1) as usize..end as usize]).into_owned()
    } else {
        String::new()
    }
}

/// graph.lua `round(val, n)`: `math.floor((val * 10^n) + 0.5) / (10^n)`, or
/// `math.floor(val + 0.5)` without `n`.
pub fn round(val: f64, n: Option<i32>) -> f64 {
    match n {
        Some(n) => {
            let scale = 10f64.powi(n);
            ((val * scale) + 0.5).floor() / scale
        }
        None => (val + 0.5).floor(),
    }
}

/// `round` called with a `nil` value: Lua raises "attempt to perform arithmetic on a nil value".
pub fn round_opt(val: Option<f64>, n: Option<i32>) -> Result<f64, LuaError> {
    val.map(|v| round(v, n)).ok_or_else(|| {
        LuaError("attempt to perform arithmetic on local 'val' (a nil value)".to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_like_percent_14g() {
        assert_eq!(number_to_string(5.0), "5");
        assert_eq!(number_to_string(0.33), "0.33");
        assert_eq!(number_to_string(1.1), "1.1");
        assert_eq!(number_to_string(-2.5), "-2.5");
        assert_eq!(number_to_string(1e17), "1e+17");
        assert_eq!(number_to_string(1e14), "1e+14");
        assert_eq!(number_to_string(12345678901234.0), "12345678901234");
        assert_eq!(number_to_string(0.0001), "0.0001");
        assert_eq!(number_to_string(0.00001), "1e-05");
        assert_eq!(number_to_string(1.0 / 3.0), "0.33333333333333");
        assert_eq!(number_to_string(f64::INFINITY), "inf");
    }

    #[test]
    fn tonumber_like_luajit() {
        assert_eq!(tonumber("5"), Some(5.0));
        assert_eq!(tonumber(" 5.5 "), Some(5.5));
        assert_eq!(tonumber("3."), Some(3.0));
        assert_eq!(tonumber(".5"), Some(0.5));
        assert_eq!(tonumber("."), None);
        assert_eq!(tonumber("3..35"), None);
        assert_eq!(tonumber("1e2"), Some(100.0));
        assert_eq!(tonumber("1e"), None);
        assert_eq!(tonumber("0x10"), Some(16.0));
        assert_eq!(tonumber("-0x1p4"), Some(-16.0));
        assert_eq!(tonumber("0x"), None);
        assert_eq!(tonumber("+7"), Some(7.0));
        assert_eq!(tonumber("1 m"), None);
        assert_eq!(tonumber(""), None);
        assert_eq!(tonumber(" "), None);
        assert_eq!(tonumber("inf"), Some(f64::INFINITY));
        assert!(tonumber("nan").is_some_and(f64::is_nan));
    }

    #[test]
    fn sub_like_lua() {
        assert_eq!(sub("hello", 0, 3), "hel");
        assert_eq!(sub("hello", 0, 0), "");
        assert_eq!(sub("hello", -3, -1), "llo");
        assert_eq!(sub("hello", 2, 100), "ello");
        assert_eq!(sub("hello", 5, 5), "o");
        assert_eq!(sub("hi", -5, 1), "h");
    }
}
