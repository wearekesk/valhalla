//! The Valhalla configuration: a JSON document read the way `rapidjson::read_json` fills a
//! `boost::property_tree::ptree` (`src/config.cc`, `baldr/rapidjson_utils.h`).
//!
//! ptree stores every leaf as a string, so typed reads go through that string form:
//! JSON integers become their decimal text, doubles `%.17g`, booleans `true`/`false`, `null`
//! the text `null`, and objects/arrays have empty data. Values are then parsed with the
//! `std::istream >>` rules boost's stream translator uses (see [`FromPtree`]).
//!
//! # Errors
//! Fallible methods return [`ConfigError`]: `NoSuchNode` for a missing path, `BadData` when the
//! node's string does not convert, `Parse`/`Io` when loading fails.
#![allow(clippy::missing_errors_doc)]

use std::fmt;
use std::path::Path;
use std::sync::OnceLock;

use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    /// `ptree_bad_path`.
    NoSuchNode(String),
    /// `ptree_bad_data`.
    BadData {
        path: String,
        data: String,
        type_name: &'static str,
    },
    /// The document could not be parsed.
    Parse(String),
    /// A file could not be opened or read.
    Io(String),
    /// [`global`] was first called without a configuration.
    Uninitialized,
    /// `put` traversed through a non-object node.
    NotAnObject(String),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchNode(p) => write!(f, "No such node ({p})"),
            Self::BadData {
                path,
                data,
                type_name,
            } => {
                write!(
                    f,
                    "conversion of data \"{data}\" at {path} to type \"{type_name}\" failed"
                )
            }
            Self::Parse(m) | Self::Io(m) => f.write_str(m),
            Self::Uninitialized => f.write_str("Config singleton was not initialized before usage"),
            Self::NotAnObject(p) => write!(f, "cannot put a value under non-object node ({p})"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// A ptree-like view over a JSON document. Paths are `.`-separated keys.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    root: Value,
}

impl std::str::FromStr for Config {
    type Err = ConfigError;

    /// `rapidjson::read_json(stream, pt)`: the document must be an object or an array.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let root: Value = serde_json::from_str(s).map_err(|e| {
            ConfigError::Parse(format!(
                "Could not parse json, error at line {} column {}",
                e.line(),
                e.column()
            ))
        })?;
        Self::from_value(root)
    }
}

impl Config {
    /// Wraps a JSON document; like `read_json`, only objects and arrays are accepted.
    pub fn from_value(root: Value) -> Result<Self, ConfigError> {
        if root.is_object() || root.is_array() {
            Ok(Self { root })
        } else {
            Err(ConfigError::Parse(
                "Json is not an object or array".to_owned(),
            ))
        }
    }

    pub fn from_path(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .map_err(|_| ConfigError::Io(format!("Cannot open file {}", path.display())))?;
        text.parse()
    }

    /// `config(config_file_or_inline)` loading: a regular file path is read, anything else is
    /// parsed as inline JSON.
    pub fn from_file_or_inline(config_file_or_inline: &str) -> Result<Self, ConfigError> {
        if config_file_or_inline.is_empty() {
            return Err(ConfigError::Uninitialized);
        }
        if Path::new(config_file_or_inline).is_file() {
            Self::from_path(config_file_or_inline)
        } else {
            config_file_or_inline.parse()
        }
    }

    #[must_use]
    pub fn as_value(&self) -> &Value {
        &self.root
    }

    #[must_use]
    pub fn into_value(self) -> Value {
        self.root
    }

    fn find(&self, path: &str) -> Option<&Value> {
        if path.is_empty() {
            return Some(&self.root);
        }
        path.split('.')
            .try_fold(&self.root, |node, key| match node {
                Value::Object(m) => m.get(key),
                // Array children have empty keys in a ptree, so only "" can address one (the first).
                Value::Array(a) if key.is_empty() => a.first(),
                _ => None,
            })
    }

    /// The raw JSON node at `path`.
    #[must_use]
    pub fn get_value_at(&self, path: &str) -> Option<&Value> {
        self.find(path)
    }

    /// True if `path` names an existing node (`get_child_optional(path)` is set).
    #[must_use]
    pub fn contains(&self, path: &str) -> bool {
        self.find(path).is_some()
    }

    /// The node's ptree string data (`ptree::data()`), or `None` if absent.
    #[must_use]
    pub fn data(&self, path: &str) -> Option<String> {
        self.find(path).map(ptree_data)
    }

    /// `get<T>(path)`.
    pub fn get<T: FromPtree>(&self, path: &str) -> Result<T, ConfigError> {
        let node = self
            .find(path)
            .ok_or_else(|| ConfigError::NoSuchNode(path.to_owned()))?;
        let data = ptree_data(node);
        T::from_ptree_data(&data).ok_or_else(|| ConfigError::BadData {
            path: path.to_owned(),
            data,
            type_name: T::TYPE_NAME,
        })
    }

    /// `get_optional<T>(path)`: `None` if the node is missing or does not convert.
    #[must_use]
    pub fn get_optional<T: FromPtree>(&self, path: &str) -> Option<T> {
        self.get(path).ok()
    }

    /// `get<T>(path, default)`: the default if the node is missing or does not convert.
    #[must_use]
    pub fn get_or<T: FromPtree>(&self, path: &str, default: T) -> T {
        self.get_optional(path).unwrap_or(default)
    }

    /// `get_child(path)` (a copy of the subtree).
    pub fn get_child(&self, path: &str) -> Result<Config, ConfigError> {
        self.get_child_optional(path)
            .ok_or_else(|| ConfigError::NoSuchNode(path.to_owned()))
    }

    /// `get_child_optional(path)` (a copy of the subtree).
    #[must_use]
    pub fn get_child_optional(&self, path: &str) -> Option<Config> {
        self.find(path).map(|v| Config { root: v.clone() })
    }

    /// The node's own value converted (`get_value<T>()`).
    pub fn value<T: FromPtree>(&self) -> Result<T, ConfigError> {
        self.get("")
    }

    /// Direct children in document order; array elements have the empty key, like ptree.
    #[must_use]
    pub fn children(&self) -> Vec<(String, Config)> {
        match &self.root {
            Value::Object(m) => m
                .iter()
                .map(|(k, v)| (k.clone(), Config { root: v.clone() }))
                .collect(),
            Value::Array(a) => a
                .iter()
                .map(|v| (String::new(), Config { root: v.clone() }))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// `put(path, value)`: stores the ptree string form, creating intermediate objects.
    pub fn put<T: ToPtree + ?Sized>(&mut self, path: &str, value: &T) -> Result<(), ConfigError> {
        let data = Value::String(value.to_ptree_data());
        if path.is_empty() {
            self.root = data;
            return Ok(());
        }
        let mut node = &mut self.root;
        let mut keys = path.split('.').peekable();
        while let Some(key) = keys.next() {
            if node.is_null() || (node.is_string() && node.as_str() == Some("")) {
                *node = Value::Object(serde_json::Map::new());
            }
            let Value::Object(m) = node else {
                return Err(ConfigError::NotAnObject(path.to_owned()));
            };
            if keys.peek().is_none() {
                m.insert(key.to_owned(), data);
                return Ok(());
            }
            node = m.entry(key.to_owned()).or_insert(Value::Null);
        }
        Ok(())
    }
}

/// The string `boost::property_tree` holds for a JSON node read by `rapidjson::read_json`.
#[must_use]
pub fn ptree_data(v: &Value) -> String {
    match v {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i.to_string()
            } else if let Some(u) = n.as_u64() {
                u.to_string()
            } else {
                json::fmt::format_g(n.as_f64().unwrap_or(f64::NAN), 17)
            }
        }
        Value::String(s) => s.clone(),
        Value::Object(_) | Value::Array(_) => String::new(),
    }
}

/// The process-wide configuration (`valhalla::config()`): initialized by the first call, which
/// must pass a file path or inline JSON; later calls return the same instance and ignore their
/// argument.
pub fn global(config_file_or_inline: &str) -> Result<&'static Config, ConfigError> {
    static INSTANCE: OnceLock<Config> = OnceLock::new();
    if let Some(c) = INSTANCE.get() {
        return Ok(c);
    }
    let c = Config::from_file_or_inline(config_file_or_inline)?;
    Ok(INSTANCE.get_or_init(|| c))
}

fn is_c_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r')
}

/// Splits `[+-]?digits` off the front (after leading whitespace), as `num_get` scans integers.
fn scan_integer(s: &str) -> (bool, &str, &str) {
    let s = s.trim_start_matches(is_c_space);
    let (neg, rest) = match s.as_bytes().first() {
        Some(b'-') => (true, &s[1..]),
        Some(b'+') => (false, &s[1..]),
        _ => (false, s),
    };
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    (neg, &rest[..end], &rest[end..])
}

fn only_trailing_space(rest: &str) -> bool {
    rest.chars().all(is_c_space)
}

/// Types readable from ptree string data with `std::istream >>` semantics.
pub trait FromPtree: Sized {
    const TYPE_NAME: &'static str;
    fn from_ptree_data(data: &str) -> Option<Self>;
}

impl FromPtree for String {
    const TYPE_NAME: &'static str = "std::string";
    fn from_ptree_data(data: &str) -> Option<Self> {
        Some(data.to_owned())
    }
}

impl FromPtree for bool {
    const TYPE_NAME: &'static str = "bool";
    fn from_ptree_data(data: &str) -> Option<Self> {
        let (neg, digits, rest) = scan_integer(data);
        if !digits.is_empty() {
            // noboolalpha extraction: a long that must be exactly 0 or 1.
            let v: i128 = digits.parse().ok()?;
            let v = if neg { -v } else { v };
            return match v {
                0 if only_trailing_space(rest) => Some(false),
                1 if only_trailing_space(rest) => Some(true),
                _ => None,
            };
        }
        // Retry with boolalpha from where the failed numeric scan stopped.
        let rest = rest.trim_start_matches(is_c_space);
        let (value, tail) = match rest.strip_prefix("true") {
            Some(t) => (true, t),
            None => (false, rest.strip_prefix("false")?),
        };
        only_trailing_space(tail).then_some(value)
    }
}

macro_rules! signed_from_ptree {
    ($($t:ty => $name:literal),*) => {$(
        impl FromPtree for $t {
            const TYPE_NAME: &'static str = $name;
            fn from_ptree_data(data: &str) -> Option<Self> {
                let (neg, digits, rest) = scan_integer(data);
                if digits.is_empty() || !only_trailing_space(rest) {
                    return None;
                }
                let magnitude: i128 = digits.parse().ok()?;
                let v = if neg { -magnitude } else { magnitude };
                <$t>::try_from(v).ok()
            }
        }
    )*};
}

macro_rules! unsigned_from_ptree {
    ($($t:ty => $name:literal),*) => {$(
        impl FromPtree for $t {
            const TYPE_NAME: &'static str = $name;
            fn from_ptree_data(data: &str) -> Option<Self> {
                let (neg, digits, rest) = scan_integer(data);
                if digits.is_empty() || !only_trailing_space(rest) {
                    return None;
                }
                // strtoull semantics: the magnitude must fit, then a '-' negates modulo 2^N.
                let magnitude: u128 = digits.parse().ok()?;
                let v = <$t>::try_from(magnitude).ok()?;
                Some(if neg { v.wrapping_neg() } else { v })
            }
        }
    )*};
}

signed_from_ptree!(i16 => "short", i32 => "int", i64 => "long", isize => "long");
unsigned_from_ptree!(u16 => "unsigned short", u32 => "unsigned int", u64 => "unsigned long", usize => "unsigned long");

/// The characters `num_get` accepts for a floating-point value: `[+-]?digits[.digits][e[+-]digits]`.
fn float_text(data: &str) -> Option<&str> {
    let s = data.trim_start_matches(is_c_space);
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let int_start = i;
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let mut mantissa_digits = i - int_start;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        mantissa_digits += i - frac_start;
    }
    if mantissa_digits == 0 {
        return None;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let exp_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == exp_start {
            return None;
        }
    }
    only_trailing_space(&s[i..]).then_some(&s[..i])
}

impl FromPtree for f64 {
    const TYPE_NAME: &'static str = "double";
    fn from_ptree_data(data: &str) -> Option<Self> {
        let v: f64 = float_text(data)?.parse().ok()?;
        v.is_finite().then_some(v)
    }
}

impl FromPtree for f32 {
    const TYPE_NAME: &'static str = "float";
    fn from_ptree_data(data: &str) -> Option<Self> {
        let v: f32 = float_text(data)?.parse().ok()?;
        v.is_finite().then_some(v)
    }
}

/// Types storable with `ptree::put`, producing the stream translator's string form.
pub trait ToPtree {
    fn to_ptree_data(&self) -> String;
}

impl ToPtree for str {
    fn to_ptree_data(&self) -> String {
        self.to_owned()
    }
}

impl ToPtree for String {
    fn to_ptree_data(&self) -> String {
        self.clone()
    }
}

impl ToPtree for bool {
    fn to_ptree_data(&self) -> String {
        self.to_string()
    }
}

macro_rules! int_to_ptree {
    ($($t:ty),*) => {$(
        impl ToPtree for $t {
            fn to_ptree_data(&self) -> String {
                self.to_string()
            }
        }
    )*};
}
int_to_ptree!(i16, i32, i64, isize, u16, u32, u64, usize);

impl ToPtree for f64 {
    fn to_ptree_data(&self) -> String {
        json::fmt::format_g(*self, 17)
    }
}

impl ToPtree for f32 {
    fn to_ptree_data(&self) -> String {
        // max_digits10 for float is 9.
        json::fmt::format_g(f64::from(*self), 9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(s: &str) -> Config {
        s.parse().unwrap()
    }

    #[test]
    fn typed_reads_coerce_like_ptree() {
        let c = cfg(
            r#"{"a":{"b":{"i":4,"neg":-3,"f":0.1,"t":true,"s":"12","bs":"true","n":null,
            "one":"1","zero":" 0 ","big":18446744073709551615,"d":2.0,"x":"1.5","sp":" 7 "}}}"#,
        );
        assert_eq!(c.get::<u32>("a.b.i").unwrap(), 4);
        assert_eq!(c.get::<String>("a.b.i").unwrap(), "4");
        assert_eq!(c.get::<f32>("a.b.i").unwrap(), 4.0);
        assert_eq!(c.get::<i32>("a.b.neg").unwrap(), -3);
        assert_eq!(c.get::<u32>("a.b.neg").unwrap(), u32::MAX - 2);
        assert_eq!(c.get::<String>("a.b.f").unwrap(), "0.10000000000000001");
        assert_eq!(c.get::<f32>("a.b.f").unwrap(), 0.1f32);
        assert!(c.get::<u32>("a.b.f").is_err());
        assert!(c.get::<bool>("a.b.t").unwrap());
        assert_eq!(c.get::<String>("a.b.t").unwrap(), "true");
        assert!(c.get::<u32>("a.b.t").is_err());
        assert_eq!(c.get::<u64>("a.b.s").unwrap(), 12);
        assert!(c.get::<bool>("a.b.bs").unwrap());
        assert!(c.get::<bool>("a.b.one").unwrap());
        assert!(!c.get::<bool>("a.b.zero").unwrap());
        assert!(c.get::<bool>("a.b.i").is_err());
        assert_eq!(c.get::<String>("a.b.n").unwrap(), "null");
        assert!(c.get::<bool>("a.b.n").is_err());
        assert_eq!(c.get::<u64>("a.b.big").unwrap(), u64::MAX);
        assert!(c.get::<i64>("a.b.big").is_err());
        assert_eq!(c.get::<u32>("a.b.d").unwrap(), 2);
        assert!(c.get::<i32>("a.b.x").is_err());
        assert_eq!(c.get::<f64>("a.b.x").unwrap(), 1.5);
        assert_eq!(c.get::<i32>("a.b.sp").unwrap(), 7);
        assert_eq!(c.get::<String>("a.b").unwrap(), "");
        assert!(c.get::<u32>("a.b").is_err());
    }

    #[test]
    fn missing_and_defaults() {
        let c = cfg(r#"{"a":{"v":"nope"}}"#);
        assert_eq!(
            c.get::<u32>("a.missing"),
            Err(ConfigError::NoSuchNode("a.missing".into()))
        );
        assert_eq!(c.get_or("a.missing", 5u32), 5);
        assert_eq!(c.get_or("a.v", 5u32), 5);
        assert_eq!(c.get_optional::<String>("a.v").as_deref(), Some("nope"));
        assert!(c.get_optional::<u32>("a.v").is_none());
        assert!(c.contains("a"));
        assert!(!c.contains("b"));
    }

    #[test]
    fn float_grammar() {
        for ok in ["1", "1.", ".5", "-2.5e3", "+1E-2", " 3 "] {
            assert!(f64::from_ptree_data(ok).is_some(), "{ok}");
        }
        for bad in [
            "", ".", "1e", "inf", "nan", "0x10", "1e400", "1.5x", "infinity",
        ] {
            assert!(f64::from_ptree_data(bad).is_none(), "{bad}");
        }
        assert!(f32::from_ptree_data("1e39").is_none());
        assert_eq!(f64::from_ptree_data("1e-400"), Some(0.0));
    }

    #[test]
    fn integer_ranges() {
        assert_eq!(i16::from_ptree_data("32767"), Some(32767));
        assert_eq!(i16::from_ptree_data("32768"), None);
        assert_eq!(u16::from_ptree_data("65536"), None);
        assert_eq!(u64::from_ptree_data("-1"), Some(u64::MAX));
        assert_eq!(u32::from_ptree_data("+8"), Some(8));
        assert_eq!(i32::from_ptree_data("0x10"), None);
        assert_eq!(i32::from_ptree_data("-"), None);
        assert_eq!(bool::from_ptree_data("2"), None);
        assert_eq!(bool::from_ptree_data("True"), None);
        assert_eq!(bool::from_ptree_data("01"), Some(true));
        assert_eq!(bool::from_ptree_data("truex"), None);
    }

    #[test]
    fn children_and_put() {
        let mut c = cfg(r#"{"arr":[1,"two",{"k":3}],"obj":{"x":1,"y":2}}"#);
        let kids = c.get_child("arr").unwrap().children();
        assert_eq!(kids.len(), 3);
        assert!(kids.iter().all(|(k, _)| k.is_empty()));
        assert_eq!(kids[1].1.value::<String>().unwrap(), "two");
        assert_eq!(kids[2].1.get::<u32>("k").unwrap(), 3);
        assert_eq!(c.get::<u32>("arr.").unwrap(), 1);
        let keys: Vec<String> = c
            .get_child("obj")
            .unwrap()
            .children()
            .into_iter()
            .map(|(k, _)| k)
            .collect();
        assert_eq!(keys, ["x", "y"]);
        c.put("new.deep.val", &2.5f64).unwrap();
        c.put("obj.x", "str").unwrap();
        c.put("f", &0.1f32).unwrap();
        assert_eq!(c.get::<f64>("new.deep.val").unwrap(), 2.5);
        assert_eq!(c.get::<String>("obj.x").unwrap(), "str");
        assert_eq!(c.get::<String>("f").unwrap(), "0.100000001");
        assert!(c.put("obj.x.y", &1u32).is_err());
        assert!(c.get_child("nope").is_err());
    }

    #[test]
    fn rejects_scalar_documents() {
        assert!("5".parse::<Config>().is_err());
        assert!("{bad".parse::<Config>().is_err());
        assert!(Config::from_file_or_inline("").is_err());
    }
}
