//! `valhalla/baldr/json.h`: a small JSON DOM whose `Display` matches the C++ `operator<<`.
//! Maps keep insertion order (the C++ `unordered_map` order is unspecified).

use std::fmt::{self, Write as _};

use crate::fmt::{format_fixed, format_g};

/// `json::fixed_t`: a fixed number of decimal places.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fixed {
    pub value: f64,
    pub precision: usize,
}

/// `json::float_t`: `%g` with precision 6.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Float {
    pub value: f64,
}

/// `json::RawJSON`: inserted verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawJson {
    pub data: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    String(String),
    U64(u64),
    I64(i64),
    Fixed(Fixed),
    Float(Float),
    Bool(bool),
    Null,
    Map(Map),
    Array(Array),
    Raw(RawJson),
}

/// `json::Jmap`.
///
/// C++ derives `Jmap` from `std::unordered_map`, so its key order is libstdc++'s hash order.
/// This map writes keys in insertion order instead; tests compare such documents semantically.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Map {
    entries: Vec<(String, Value)>,
}

/// `json::Jarray`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Array {
    items: Vec<Value>,
}

impl Map {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `emplace`: inserts only if `key` is absent; returns whether it was inserted.
    pub fn emplace(&mut self, key: impl Into<String>, value: impl Into<Value>) -> bool {
        let key = key.into();
        if self.contains_key(&key) {
            return false;
        }
        self.entries.push((key, value.into()));
        true
    }

    /// `operator[] =`: replaces the value of an existing key in place, else appends.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<Value>) {
        let key = key.into();
        let value = value.into();
        if let Some(slot) = self.get_mut(&key) {
            *slot = value;
        } else {
            self.entries.push((key, value));
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.entries
            .iter_mut()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }

    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub fn remove(&mut self, key: &str) -> Option<Value> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(pos).1)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Value)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }
}

impl Array {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, value: impl Into<Value>) {
        self.items.push(value.into());
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[must_use]
    pub fn get(&self, i: usize) -> Option<&Value> {
        self.items.get(i)
    }

    pub fn get_mut(&mut self, i: usize) -> Option<&mut Value> {
        self.items.get_mut(i)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Value> {
        self.items.iter()
    }
}

impl<'a> IntoIterator for &'a Array {
    type Item = &'a Value;
    type IntoIter = std::slice::Iter<'a, Value>;
    fn into_iter(self) -> Self::IntoIter {
        self.items.iter()
    }
}

impl<K: Into<String>, V: Into<Value>> FromIterator<(K, V)> for Map {
    fn from_iter<I: IntoIterator<Item = (K, V)>>(iter: I) -> Self {
        let mut m = Self::new();
        for (k, v) in iter {
            m.emplace(k, v);
        }
        m
    }
}

impl<V: Into<Value>> FromIterator<V> for Array {
    fn from_iter<I: IntoIterator<Item = V>>(iter: I) -> Self {
        Self {
            items: iter.into_iter().map(Into::into).collect(),
        }
    }
}

/// `json::map({...})`. Like the C++ initializer-list constructor, a repeated key keeps the first.
#[must_use]
pub fn map<K: Into<String>, const N: usize>(entries: [(K, Value); N]) -> Map {
    entries.into_iter().collect()
}

/// `json::array({...})`.
#[must_use]
pub fn array<const N: usize>(items: [Value; N]) -> Array {
    items.into_iter().collect()
}

impl From<String> for Value {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}
impl From<&str> for Value {
    fn from(v: &str) -> Self {
        Self::String(v.to_owned())
    }
}
impl From<u64> for Value {
    fn from(v: u64) -> Self {
        Self::U64(v)
    }
}
impl From<u32> for Value {
    fn from(v: u32) -> Self {
        Self::U64(u64::from(v))
    }
}
impl From<i64> for Value {
    fn from(v: i64) -> Self {
        Self::I64(v)
    }
}
impl From<i32> for Value {
    fn from(v: i32) -> Self {
        Self::I64(i64::from(v))
    }
}
impl From<bool> for Value {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}
impl From<Fixed> for Value {
    fn from(v: Fixed) -> Self {
        Self::Fixed(v)
    }
}
impl From<Float> for Value {
    fn from(v: Float) -> Self {
        Self::Float(v)
    }
}
impl From<RawJson> for Value {
    fn from(v: RawJson) -> Self {
        Self::Raw(v)
    }
}
impl From<Map> for Value {
    fn from(v: Map) -> Self {
        Self::Map(v)
    }
}
impl From<Array> for Value {
    fn from(v: Array) -> Self {
        Self::Array(v)
    }
}
impl From<()> for Value {
    fn from((): ()) -> Self {
        Self::Null
    }
}
impl<T: Into<Value>> From<Option<T>> for Value {
    fn from(v: Option<T>) -> Self {
        v.map_or(Self::Null, Into::into)
    }
}

fn write_string(f: &mut fmt::Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '\\' => f.write_str("\\\\")?,
            '"' => f.write_str("\\\"")?,
            '/' => f.write_str("\\/")?,
            '\u{08}' => f.write_str("\\b")?,
            '\u{0C}' => f.write_str("\\f")?,
            '\n' => f.write_str("\\n")?,
            '\r' => f.write_str("\\r")?,
            '\t' => f.write_str("\\t")?,
            // iscntrl() in the C locale: 0x00-0x1F and 0x7F. Bytes >= 0x80 are negative chars,
            // which iscntrl rejects, so non-ASCII passes through untouched.
            c if (c as u32) < 0x20 || c == '\u{7F}' => write!(f, "\\u{:04X}", c as u32)?,
            c => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.value.is_finite() {
            f.write_str(&format_fixed(self.value, self.precision))
        } else {
            write!(f, "\"{}\"", format_fixed(self.value, self.precision))
        }
    }
}

impl fmt::Display for Float {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.value.is_finite() {
            f.write_str(&format_g(self.value, 6))
        } else {
            write!(f, "\"{}\"", format_g(self.value, 6))
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(s) => write_string(f, s),
            Self::U64(v) => write!(f, "{v}"),
            Self::I64(v) => write!(f, "{v}"),
            Self::Fixed(v) => write!(f, "{v}"),
            Self::Float(v) => write!(f, "{v}"),
            Self::Bool(v) => f.write_str(if *v { "true" } else { "false" }),
            Self::Null => f.write_str("null"),
            Self::Map(m) => write!(f, "{m}"),
            Self::Array(a) => write!(f, "{a}"),
            Self::Raw(r) => f.write_str(&r.data),
        }
    }
}

impl fmt::Display for Map {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('{')?;
        for (i, (k, v)) in self.entries.iter().enumerate() {
            if i > 0 {
                f.write_char(',')?;
            }
            // Keys are written unescaped, as in the C++ operator<<.
            write!(f, "\"{k}\":{v}")?;
        }
        f.write_char('}')
    }
}

impl fmt::Display for Array {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('[')?;
        for (i, v) in self.items.iter().enumerate() {
            if i > 0 {
                f.write_char(',')?;
            }
            write!(f, "{v}")?;
        }
        f.write_char(']')
    }
}
