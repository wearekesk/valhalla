//! Port of the `rapidjson::get` / `get_optional` / `get_child_optional` helpers of
//! `valhalla/baldr/rapidjson_utils.h` over `serde_json::Value`, with the same lenient
//! conversions: arithmetic targets accept numbers of any kind, booleans and numeric strings
//! (`boost::lexical_cast`), non-arithmetic targets only accept their exact JSON type.

use serde_json::Value;

/// `rapidjson::Pointer{source}.Get(v)`.
#[inline]
#[must_use]
pub fn get_child_optional<'a>(v: &'a Value, source: &str) -> Option<&'a Value> {
    v.pointer(source)
}

/// `rapidjson::get_child(v, source, dummy)`: the child or `Null`.
#[must_use]
pub fn get_child_or_null<'a>(v: &'a Value, source: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    v.pointer(source).unwrap_or(&NULL)
}

/// A type `rapidjson::get_optional<T>` can produce.
pub trait FromJson: Sized {
    fn from_json(v: &Value) -> Option<Self>;
}

/// `rapidjson::get_optional<T>(v, source)`.
#[inline]
#[must_use]
pub fn get_optional<T: FromJson>(v: &Value, source: &str) -> Option<T> {
    v.pointer(source).and_then(T::from_json)
}

/// `rapidjson::get<T>(v, source, default)`.
#[inline]
#[must_use]
pub fn get<T: FromJson>(v: &Value, source: &str, default: T) -> T {
    get_optional(v, source).unwrap_or(default)
}

/// The numeric classes rapidjson distinguishes, in the order `get_optional` probes them after
/// the exact-type check: Bool, Int, Uint, Int64, Uint64, Double.
enum Num {
    Bool(bool),
    Int(i32),
    Uint(u32),
    Int64(i64),
    Uint64(u64),
    Double(f64),
}

fn classify(v: &Value) -> Option<Num> {
    match v {
        Value::Bool(b) => Some(Num::Bool(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                if let Ok(i) = i32::try_from(i) {
                    Some(Num::Int(i))
                } else if let Ok(u) = u32::try_from(i) {
                    Some(Num::Uint(u))
                } else {
                    Some(Num::Int64(i))
                }
            } else if let Some(u) = n.as_u64() {
                Some(Num::Uint64(u))
            } else {
                n.as_f64().map(Num::Double)
            }
        }
        _ => None,
    }
}

/// `boost::lexical_cast` of an unsigned/signed integer: an optional sign then digits only.
/// A leading `-` on an unsigned target wraps, as boost does.
fn lexical_int(s: &str) -> Option<(bool, u64)> {
    let (neg, digits) = match s.as_bytes().first()? {
        b'-' => (true, &s[1..]),
        b'+' => (false, &s[1..]),
        _ => (false, s),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u64>().ok().map(|v| (neg, v))
}

impl FromJson for f32 {
    fn from_json(v: &Value) -> Option<Self> {
        if let Value::String(s) = v {
            return s.parse::<f32>().ok();
        }
        Some(match classify(v)? {
            Num::Bool(b) => f32::from(u8::from(b)),
            Num::Int(i) => i as f32,
            Num::Uint(u) => u as f32,
            Num::Int64(i) => i as f32,
            Num::Uint64(u) => u as f32,
            Num::Double(d) => d as f32,
        })
    }
}

impl FromJson for f64 {
    fn from_json(v: &Value) -> Option<Self> {
        if let Value::String(s) = v {
            return s.parse::<f64>().ok();
        }
        Some(match classify(v)? {
            Num::Bool(b) => f64::from(u8::from(b)),
            Num::Int(i) => f64::from(i),
            Num::Uint(u) => f64::from(u),
            Num::Int64(i) => i as f64,
            Num::Uint64(u) => u as f64,
            Num::Double(d) => d,
        })
    }
}

impl FromJson for u32 {
    fn from_json(v: &Value) -> Option<Self> {
        if let Value::String(s) = v {
            let (neg, mag) = lexical_int(s)?;
            let mag = u32::try_from(mag).ok()?;
            return Some(if neg { mag.wrapping_neg() } else { mag });
        }
        Some(match classify(v)? {
            Num::Bool(b) => u32::from(b),
            Num::Int(i) => i as u32,
            Num::Uint(u) => u,
            Num::Int64(i) => i as u32,
            Num::Uint64(u) => u as u32,
            // static_cast<uint32_t>(double) as x86-64 compilers emit it (64-bit truncation)
            Num::Double(d) => (d as i64) as u32,
        })
    }
}

impl FromJson for i32 {
    fn from_json(v: &Value) -> Option<Self> {
        if let Value::String(s) = v {
            let (neg, mag) = lexical_int(s)?;
            let signed = if neg {
                -i64::try_from(mag).ok()?
            } else {
                i64::try_from(mag).ok()?
            };
            return i32::try_from(signed).ok();
        }
        Some(match classify(v)? {
            Num::Bool(b) => i32::from(b),
            Num::Int(i) => i,
            Num::Uint(u) => u as i32,
            Num::Int64(i) => i as i32,
            Num::Uint64(u) => u as i32,
            Num::Double(d) => d as i32,
        })
    }
}

impl FromJson for u64 {
    fn from_json(v: &Value) -> Option<Self> {
        if let Value::String(s) = v {
            let (neg, mag) = lexical_int(s)?;
            return Some(if neg { mag.wrapping_neg() } else { mag });
        }
        Some(match classify(v)? {
            Num::Bool(b) => u64::from(b),
            Num::Int(i) => i as u64,
            Num::Uint(u) => u64::from(u),
            Num::Int64(i) => i as u64,
            Num::Uint64(u) => u,
            Num::Double(d) => d as u64,
        })
    }
}

impl FromJson for bool {
    fn from_json(v: &Value) -> Option<Self> {
        match v {
            Value::Bool(b) => Some(*b),
            // boost::lexical_cast<bool> accepts exactly "0" and "1"
            Value::String(s) => match s.as_str() {
                "1" => Some(true),
                "0" => Some(false),
                _ => None,
            },
            _ => Some(match classify(v)? {
                Num::Bool(b) => b,
                Num::Int(i) => i != 0,
                Num::Uint(u) => u != 0,
                Num::Int64(i) => i != 0,
                Num::Uint64(u) => u != 0,
                Num::Double(d) => d != 0.0,
            }),
        }
    }
}

impl FromJson for String {
    fn from_json(v: &Value) -> Option<Self> {
        v.as_str().map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lenient_numbers() {
        let v = json!({"a": 5, "b": "7.5", "c": true, "d": -1, "e": 2.9, "f": "x", "g": [1, 2]});
        assert_eq!(get::<f32>(&v, "/a", 0.0), 5.0);
        assert_eq!(get::<f32>(&v, "/b", 0.0), 7.5);
        assert_eq!(get::<f32>(&v, "/c", 0.0), 1.0);
        assert_eq!(get::<u32>(&v, "/d", 0), u32::MAX);
        assert_eq!(get::<u32>(&v, "/e", 0), 2);
        assert_eq!(get::<u32>(&v, "/f", 9), 9);
        assert_eq!(get::<u32>(&v, "/g/1", 0), 2);
        assert!(get::<bool>(&v, "/a", false));
        assert_eq!(get::<String>(&v, "/a", "z".into()), "z");
        assert_eq!(get::<u32>(&v, "/missing", 3), 3);
    }
}
