//! Port of `valhalla/midgard/encoded.h`: polyline5/6 and 7-bit varint shape encodings.

use crate::coord::Coord;
use crate::error::MidgardError;
use crate::precision::Precision;

/// Tiles store 6 digits of precision; changing it is a breaking change.
pub const DECODE_PRECISION: f64 = 1e-6;
pub const ENCODE_PRECISION: i32 = 1_000_000;
pub const DIGITS_PRECISION: usize = 6;

/// Integer types usable with zigzag coding.
pub trait ZigZag: Copy {
    type Unsigned: Copy;
    fn zigzag_encode(self) -> Self::Unsigned;
    fn zigzag_decode(u: Self::Unsigned) -> Self;
}

macro_rules! zigzag {
    ($($s:ty => $u:ty),*) => {$(
        impl ZigZag for $s {
            type Unsigned = $u;
            #[inline]
            fn zigzag_encode(self) -> $u {
                (self.wrapping_shl(1) as $u) ^ ((self >> (<$s>::BITS - 1)) as $u)
            }
            #[inline]
            fn zigzag_decode(u: $u) -> $s {
                ((u >> 1) as $s) ^ (((u & 1) as $s).wrapping_neg())
            }
        }
    )*};
}
zigzag!(i8 => u8, i16 => u16, i32 => u32, i64 => u64);

/// Move the sign bit to the least significant bit.
#[inline]
pub fn zigzag_encode<T: ZigZag>(value: T) -> T::Unsigned {
    value.zigzag_encode()
}

/// Restore the sign bit from the least significant bit.
#[inline]
pub fn zigzag_decode<T: ZigZag>(value: T::Unsigned) -> T {
    T::zigzag_decode(value)
}

fn bad_polyline() -> MidgardError {
    MidgardError::Runtime("Bad encoded polyline".into())
}

/// Lazy decoder of the 7-bit varint shape encoding stored in tiles.
#[derive(Debug, Clone)]
pub struct Shape7Decoder<'a, P> {
    data: &'a [u8],
    pos: usize,
    lat: i32,
    lon: i32,
    prec: f64,
    _p: std::marker::PhantomData<P>,
}

impl<'a, P: Coord> Shape7Decoder<'a, P> {
    pub fn new(data: &'a [u8]) -> Self {
        Self::with_precision(data, DECODE_PRECISION)
    }

    pub fn with_precision(data: &'a [u8], precision: f64) -> Self {
        Self {
            data,
            pos: 0,
            lat: 0,
            lon: 0,
            prec: precision,
            _p: std::marker::PhantomData,
        }
    }

    pub fn pop(&mut self) -> Result<P, MidgardError> {
        let lat_diff = self.read_varint()?;
        let lon_diff = self.read_varint()?;
        self.lat = self.lat.wrapping_add(zigzag_decode::<i32>(lat_diff));
        self.lon = self.lon.wrapping_add(zigzag_decode::<i32>(lon_diff));
        Ok(P::new(
            P::Value::from_f64(f64::from(self.lon) * self.prec),
            P::Value::from_f64(f64::from(self.lat) * self.prec),
        ))
    }

    pub fn empty(&self) -> bool {
        self.pos == self.data.len()
    }

    fn read_varint(&mut self) -> Result<u32, MidgardError> {
        let mut shift = 0u32;
        let mut result = 0u32;
        loop {
            if self.empty() {
                return Err(bad_polyline());
            }
            // C++ reads a (signed) char; only the low byte matters after masking
            let byte = u32::from(self.data[self.pos]);
            self.pos += 1;
            result |= (byte & 0x7f).checked_shl(shift).unwrap_or(0);
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        Ok(result)
    }
}

/// Integer types usable with [`Int7Decoder`] / [`encode7int`]: the value is delta coded
/// through its signed counterpart and accumulated with wrapping, as in C++.
pub trait VarInt: Copy + Default {
    type Unsigned: Copy + Default;
    /// `value += zigzag_decode(diff)`
    fn add_zigzag(self, diff: Self::Unsigned) -> Self;
    fn or_shifted(acc: Self::Unsigned, byte: u8, shift: u32) -> Self::Unsigned;
    /// `zigzag_encode(make_signed(value - last))` widened to u64.
    fn zigzag_diff(value: Self, last: Self) -> u64;
}

macro_rules! varint {
    ($($t:ty, $s:ty, $u:ty);*) => {$(
        impl VarInt for $t {
            type Unsigned = $u;
            #[allow(clippy::cast_lossless, clippy::cast_sign_loss, clippy::cast_possible_wrap)]
            fn add_zigzag(self, diff: $u) -> Self {
                self.wrapping_add(zigzag_decode::<$s>(diff) as $t)
            }
            fn or_shifted(acc: $u, byte: u8, shift: u32) -> $u {
                acc | (<$u>::from(byte) & 0x7f).checked_shl(shift).unwrap_or(0)
            }
            #[allow(clippy::cast_lossless, clippy::cast_possible_wrap)]
            fn zigzag_diff(value: Self, last: Self) -> u64 {
                zigzag_encode(value.wrapping_sub(last) as $s) as u64
            }
        }
    )*};
}
varint!(i8, i8, u8; i16, i16, u16; i32, i32, u32; i64, i64, u64;
        u8, i8, u8; u16, i16, u16; u32, i32, u32; u64, i64, u64; usize, i64, u64);

/// Delta + zigzag + 7-bit varint decoder of integers.
#[derive(Debug, Clone)]
pub struct Int7Decoder<'a, T: VarInt> {
    data: &'a [u8],
    pos: usize,
    value: T,
}

impl<'a, T: VarInt> Int7Decoder<'a, T> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            value: T::default(),
        }
    }

    pub fn pop(&mut self) -> Result<T, MidgardError> {
        let diff = self.read_varint()?;
        self.value = self.value.add_zigzag(diff);
        Ok(self.value)
    }

    pub fn empty(&self) -> bool {
        self.pos == self.data.len()
    }

    fn read_varint(&mut self) -> Result<T::Unsigned, MidgardError> {
        let mut shift = 0u32;
        let mut result = T::Unsigned::default();
        loop {
            if self.empty() {
                return Err(MidgardError::Runtime("Bad varint offset encoding".into()));
            }
            let byte = self.data[self.pos];
            self.pos += 1;
            result = T::or_shifted(result, byte, shift);
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        Ok(result)
    }
}

/// Lazy decoder of Google's polyline (5 bits per printable char) encoding.
#[derive(Debug, Clone)]
pub struct Shape5Decoder<'a, P> {
    data: &'a [u8],
    pos: usize,
    lat: i32,
    lon: i32,
    prec: f64,
    _p: std::marker::PhantomData<P>,
}

impl<'a, P: Coord> Shape5Decoder<'a, P> {
    pub fn new(data: &'a [u8]) -> Self {
        Self::with_precision(data, DECODE_PRECISION)
    }

    pub fn with_precision(data: &'a [u8], precision: f64) -> Self {
        Self {
            data,
            pos: 0,
            lat: 0,
            lon: 0,
            prec: precision,
            _p: std::marker::PhantomData,
        }
    }

    pub fn pop(&mut self) -> Result<P, MidgardError> {
        let lat_diff = self.read_varint()?;
        let lon_diff = self.read_varint()?;
        self.lat = self.lat.wrapping_add(zigzag_decode::<i32>(lat_diff));
        self.lon = self.lon.wrapping_add(zigzag_decode::<i32>(lon_diff));
        Ok(P::new(
            P::Value::from_f64(f64::from(self.lon) * self.prec),
            P::Value::from_f64(f64::from(self.lat) * self.prec),
        ))
    }

    pub fn empty(&self) -> bool {
        self.pos == self.data.len()
    }

    fn read_varint(&mut self) -> Result<u32, MidgardError> {
        let mut shift = 0u32;
        let mut result = 0u32;
        loop {
            if self.empty() {
                return Err(bad_polyline());
            }
            // C++ sign-extends the char; the low 5 bits and the >= 0x20 test agree either way
            let byte = (self.data[self.pos] as i8 as i32 as u32).wrapping_sub(63);
            self.pos += 1;
            result |= (byte & 0x1f).checked_shl(shift).unwrap_or(0);
            shift += 5;
            if byte < 0x20 {
                break;
            }
        }
        Ok(result)
    }
}

/// Decode a polyline5/6 string (`decode<container_t>`).
pub fn decode<P: Coord>(encoded: &[u8], precision: f64) -> Result<Vec<P>, MidgardError> {
    let mut shape = Shape5Decoder::<P>::with_precision(encoded, precision);
    let mut c = Vec::with_capacity(encoded.len() / 4);
    while !shape.empty() {
        c.push(shape.pop()?);
    }
    Ok(c)
}

/// Decode with [`DECODE_PRECISION`] (polyline6).
pub fn decode_default<P: Coord>(encoded: &str) -> Result<Vec<P>, MidgardError> {
    decode(encoded.as_bytes(), DECODE_PRECISION)
}

/// Decode a 7-bit varint shape (`decode7<container_t>`).
pub fn decode7<P: Coord>(encoded: &[u8], precision: f64) -> Result<Vec<P>, MidgardError> {
    let mut shape = Shape7Decoder::<P>::with_precision(encoded, precision);
    let mut c = Vec::with_capacity(encoded.len() / 4);
    while !shape.empty() {
        c.push(shape.pop()?);
    }
    Ok(c)
}

/// Decode delta-varint integers (`decode7int<container_t>`).
pub fn decode7int<T: VarInt>(encoded: &[u8]) -> Result<Vec<T>, MidgardError> {
    let mut decoder = Int7Decoder::<T>::new(encoded);
    let mut c = Vec::with_capacity(encoded.len() / 8);
    while !decoder.empty() {
        c.push(decoder.pop()?);
    }
    Ok(c)
}

/// `static_cast<int32_t>(round(double(v) * precision))`.
#[inline]
fn fixed<T: Precision>(v: T, precision: i32) -> i32 {
    (v.to_f64() * f64::from(precision)).round() as i32
}

/// Polyline5/6 encode (`encode<container_t>`); `precision` is `1e5`/`1e6`.
pub fn encode<P: Coord>(points: &[P], precision: i32) -> String {
    let mut output = String::with_capacity(points.len() * 8);
    let mut write_varint = |mut number: u32| {
        while number >= 0x20 {
            let next_value = (0x20 | (number & 0x1f)) + 63;
            output.push(char::from(next_value as u8));
            number >>= 5;
        }
        output.push(char::from((number + 63) as u8));
    };

    let mut last_lon = 0i32;
    let mut last_lat = 0i32;
    for p in points {
        let lon = fixed(p.x(), precision);
        let lat = fixed(p.y(), precision);
        write_varint(zigzag_encode(lat.wrapping_sub(last_lat)));
        write_varint(zigzag_encode(lon.wrapping_sub(last_lon)));
        last_lon = lon;
        last_lat = lat;
    }
    output
}

/// [`encode`] with [`ENCODE_PRECISION`] (polyline6).
pub fn encode_default<P: Coord>(points: &[P]) -> String {
    encode(points, ENCODE_PRECISION)
}

fn write_varint7(output: &mut Vec<u8>, mut number: u64) {
    while number > 0x7f {
        output.push((0x80 | (number & 0x7f)) as u8);
        number >>= 7;
    }
    output.push((number & 0x7f) as u8);
}

/// 7-bit varint shape encode (`encode7<container_t>`), the tile shape format.
pub fn encode7<P: Coord>(points: &[P], precision: i32) -> Vec<u8> {
    let mut output = Vec::with_capacity(points.len() * 8);
    let mut last_lon = 0i32;
    let mut last_lat = 0i32;
    for p in points {
        let lon = fixed(p.x(), precision);
        let lat = fixed(p.y(), precision);
        write_varint7(
            &mut output,
            u64::from(zigzag_encode(lat.wrapping_sub(last_lat))),
        );
        write_varint7(
            &mut output,
            u64::from(zigzag_encode(lon.wrapping_sub(last_lon))),
        );
        last_lon = lon;
        last_lat = lat;
    }
    output
}

/// [`encode7`] with [`ENCODE_PRECISION`].
pub fn encode7_default<P: Coord>(points: &[P]) -> Vec<u8> {
    encode7(points, ENCODE_PRECISION)
}

/// Delta + zigzag + 7-bit varint encode of integers (`encode7int`).
pub fn encode7int<T: VarInt>(values: &[T]) -> Vec<u8> {
    let mut output = Vec::with_capacity(values.len() * 8);
    let mut last_value = T::default();
    for &value in values {
        write_varint7(&mut output, T::zigzag_diff(value, last_value));
        last_value = value;
    }
    output
}
