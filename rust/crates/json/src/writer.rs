//! rapidjson `Writer<StringBuffer>` (compact, UTF-8 in and out, default write flags) and
//! Valhalla's `writer_wrapper_t` from `baldr/rapidjson_utils.h`.

use crate::dtoa::{DEFAULT_MAX_DECIMAL_PLACES, write_dtoa};

/// `kWriteNanAndInfFlag`: emit `NaN` / `Infinity` / `-Infinity` instead of failing.
pub const WRITE_NAN_AND_INF_FLAG: u32 = 2;
/// `kWriteNanAndInfNullFlag`: emit `null` for NaN / Infinity instead of failing.
pub const WRITE_NAN_AND_INF_NULL_FLAG: u32 = 4;

#[derive(Debug, Clone, Copy)]
struct Level {
    value_count: usize,
    in_array: bool,
}

#[derive(Debug, Clone)]
pub struct Writer {
    out: String,
    level_stack: Vec<Level>,
    max_decimal_places: i32,
    has_root: bool,
    flags: u32,
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";

impl Writer {
    #[must_use]
    pub fn new() -> Self {
        Self::with_flags(0)
    }

    /// A writer with rapidjson `writeFlags` (only the NaN/Inf flags are meaningful).
    #[must_use]
    pub fn with_flags(flags: u32) -> Self {
        Self {
            out: String::new(),
            level_stack: Vec::new(),
            max_decimal_places: DEFAULT_MAX_DECIMAL_PLACES,
            has_root: false,
            flags,
        }
    }

    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        let mut w = Self::new();
        w.out.reserve(capacity);
        w
    }

    pub fn set_max_decimal_places(&mut self, max_decimal_places: i32) {
        self.max_decimal_places = max_decimal_places;
    }

    #[must_use]
    pub fn max_decimal_places(&self) -> i32 {
        self.max_decimal_places
    }

    /// `IsComplete()`: a complete root value has been written.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.has_root && self.level_stack.is_empty()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.out
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.out
    }

    /// Clears the output and nesting state, keeping settings.
    pub fn reset(&mut self) {
        self.out.clear();
        self.level_stack.clear();
        self.has_root = false;
    }

    fn prefix(&mut self) {
        if let Some(level) = self.level_stack.last_mut() {
            if level.value_count > 0 {
                if level.in_array || level.value_count % 2 == 0 {
                    self.out.push(',');
                } else {
                    self.out.push(':');
                }
            }
            level.value_count += 1;
        } else {
            self.has_root = true;
        }
    }

    pub fn null(&mut self) -> bool {
        self.prefix();
        self.out.push_str("null");
        true
    }

    pub fn bool(&mut self, b: bool) -> bool {
        self.prefix();
        self.out.push_str(if b { "true" } else { "false" });
        true
    }

    pub fn int(&mut self, i: i32) -> bool {
        self.int64(i64::from(i))
    }

    pub fn uint(&mut self, u: u32) -> bool {
        self.uint64(u64::from(u))
    }

    pub fn int64(&mut self, i: i64) -> bool {
        self.prefix();
        self.out.push_str(&i.to_string());
        true
    }

    pub fn uint64(&mut self, u: u64) -> bool {
        self.prefix();
        self.out.push_str(&u.to_string());
        true
    }

    /// Without a NaN/Inf flag a NaN/Inf writes only the separator and returns false, exactly like
    /// rapidjson.
    pub fn double(&mut self, d: f64) -> bool {
        self.prefix();
        if !d.is_finite() {
            if self.flags & (WRITE_NAN_AND_INF_FLAG | WRITE_NAN_AND_INF_NULL_FLAG) == 0 {
                return false;
            }
            if self.flags & WRITE_NAN_AND_INF_NULL_FLAG != 0 {
                self.out.push_str("null");
                return true;
            }
            if d.is_nan() {
                self.out.push_str("NaN");
            } else if d.is_sign_negative() {
                self.out.push_str("-Infinity");
            } else {
                self.out.push_str("Infinity");
            }
            return true;
        }
        write_dtoa(d, self.max_decimal_places, &mut self.out);
        true
    }

    pub fn string(&mut self, s: &str) -> bool {
        self.prefix();
        self.out.reserve(s.len() + 2);
        self.out.push('"');
        for c in s.chars() {
            match c {
                '"' => self.out.push_str("\\\""),
                '\\' => self.out.push_str("\\\\"),
                '\u{08}' => self.out.push_str("\\b"),
                '\t' => self.out.push_str("\\t"),
                '\n' => self.out.push_str("\\n"),
                '\u{0C}' => self.out.push_str("\\f"),
                '\r' => self.out.push_str("\\r"),
                c if (c as u32) < 0x20 => {
                    let b = c as usize;
                    self.out.push_str("\\u00");
                    self.out.push(char::from(HEX_DIGITS[b >> 4]));
                    self.out.push(char::from(HEX_DIGITS[b & 0xF]));
                }
                c => self.out.push(c),
            }
        }
        self.out.push('"');
        true
    }

    pub fn key(&mut self, s: &str) -> bool {
        self.string(s)
    }

    pub fn start_object(&mut self) -> bool {
        self.prefix();
        self.level_stack.push(Level {
            value_count: 0,
            in_array: false,
        });
        self.out.push('{');
        true
    }

    pub fn end_object(&mut self) -> bool {
        debug_assert!(self.level_stack.last().is_some_and(|l| !l.in_array));
        debug_assert!(
            self.level_stack
                .last()
                .is_some_and(|l| l.value_count % 2 == 0)
        );
        self.level_stack.pop();
        self.out.push('}');
        true
    }

    pub fn start_array(&mut self) -> bool {
        self.prefix();
        self.level_stack.push(Level {
            value_count: 0,
            in_array: true,
        });
        self.out.push('[');
        true
    }

    pub fn end_array(&mut self) -> bool {
        debug_assert!(self.level_stack.last().is_some_and(|l| l.in_array));
        self.level_stack.pop();
        self.out.push(']');
        true
    }

    /// `RawValue`: inserts already-serialized JSON verbatim as one value.
    pub fn raw_value(&mut self, json: &str) -> bool {
        self.prefix();
        self.out.push_str(json);
        true
    }
}

/// Values accepted by [`WriterWrapper`], dispatched like the `if constexpr` chain in
/// `writer_wrapper_t`.
pub trait WriterValue {
    /// The bare `operator()(value)` form.
    fn write(&self, w: &mut Writer);
    /// The keyed `operator()(key, value)` form; differs only for floats (NaN becomes `null`).
    fn write_keyed(&self, w: &mut Writer) {
        self.write(w);
    }
}

macro_rules! signed_value {
    ($($t:ty),*) => {$(
        impl WriterValue for $t {
            fn write(&self, w: &mut Writer) {
                w.int64(i64::from(*self));
            }
        }
    )*};
}
macro_rules! unsigned_value {
    ($($t:ty),*) => {$(
        impl WriterValue for $t {
            fn write(&self, w: &mut Writer) {
                w.uint64(u64::from(*self));
            }
        }
    )*};
}
signed_value!(i32, i64);
unsigned_value!(u32, u64);

impl WriterValue for f64 {
    fn write(&self, w: &mut Writer) {
        w.double(*self);
    }
    fn write_keyed(&self, w: &mut Writer) {
        if self.is_nan() {
            w.null();
        } else {
            w.double(*self);
        }
    }
}

impl WriterValue for f32 {
    fn write(&self, w: &mut Writer) {
        f64::from(*self).write(w);
    }
    fn write_keyed(&self, w: &mut Writer) {
        f64::from(*self).write_keyed(w);
    }
}

impl WriterValue for bool {
    fn write(&self, w: &mut Writer) {
        w.bool(*self);
    }
}

impl WriterValue for () {
    fn write(&self, w: &mut Writer) {
        w.null();
    }
}

impl WriterValue for str {
    fn write(&self, w: &mut Writer) {
        w.string(self);
    }
}

impl WriterValue for String {
    fn write(&self, w: &mut Writer) {
        w.string(self);
    }
}

impl<T: WriterValue + ?Sized> WriterValue for &T {
    fn write(&self, w: &mut Writer) {
        (**self).write(w);
    }
    fn write_keyed(&self, w: &mut Writer) {
        (**self).write_keyed(w);
    }
}

/// `rapidjson::writer_wrapper_t`.
#[derive(Debug, Clone, Default)]
pub struct WriterWrapper {
    writer: Writer,
}

impl WriterWrapper {
    #[must_use]
    pub fn new(reservation: usize) -> Self {
        Self {
            writer: Writer::with_capacity(reservation),
        }
    }

    pub fn start_object(&mut self) {
        self.writer.start_object();
    }

    pub fn start_object_named(&mut self, name: &str) {
        self.writer.string(name);
        self.writer.start_object();
    }

    pub fn start_array(&mut self) {
        self.writer.start_array();
    }

    pub fn start_array_named(&mut self, name: &str) {
        self.writer.string(name);
        self.writer.start_array();
    }

    pub fn end_object(&mut self) {
        self.writer.end_object();
    }

    pub fn end_array(&mut self) {
        self.writer.end_array();
    }

    #[must_use]
    pub fn get_buffer(&self) -> &str {
        self.writer.as_str()
    }

    #[must_use]
    pub fn get_precision(&self) -> i32 {
        self.writer.max_decimal_places()
    }

    pub fn set_precision(&mut self, precision: i32) {
        self.writer.set_max_decimal_places(precision);
    }

    /// `operator()(key, value)`.
    pub fn kv<V: WriterValue + ?Sized>(&mut self, key: &str, value: &V) {
        self.writer.string(key);
        value.write_keyed(&mut self.writer);
    }

    /// `operator()(value)`.
    pub fn value<V: WriterValue + ?Sized>(&mut self, value: &V) {
        value.write(&mut self.writer);
    }

    /// Direct access to the underlying writer (e.g. for `raw_value`).
    pub fn writer(&mut self) -> &mut Writer {
        &mut self.writer
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.writer.into_string()
    }
}
