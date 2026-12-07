// Polyline encoding/decoding (Base-N, ZigZag, VarInt). Migrated from valhalla/midgard/encoded.h.
//
/// Encodes polylines as compact strings for web transmission and tile storage.
///
/// Two formats are supported:
/// - Shape5: Google-style 5-bit varint encoding (5-digit precision)
/// - Shape7: 7-bit varint encoding with offset (7-digit precision)
///
/// Valhalla tiles use 6-digit precision (DECODE_PRECISION = 1e-6).
/// Changing to 7-digit is a breaking change affecting planet-wide tiles.
use crate::constants::{DECODE_PRECISION, DIGITS_PRECISION, ENCODE_PRECISION};

/// Decodes a shape5-encoded polyline (6-digit precision by default).
///
/// This is a lazy decoder that wraps the encoded bytes and produces
/// `PointLL` values on iteration. Useful for edge geometries that are
/// stored as packed bytes in the tile binary.
pub struct ShapeDecoder<'a> {
    encoded: &'a [u8],
    precision: f64,
}

impl<'a> ShapeDecoder<'a> {
    /// Create a new decoder from raw encoded bytes.
    pub fn new(encoded: &'a [u8], size: usize) -> Self {
        ShapeDecoder {
            encoded: &encoded[..size],
            precision: DECODE_PRECISION,
        }
    }

    /// Return the encoded bytes.
    pub fn encoded(&self) -> &'a [u8] {
        self.encoded
    }

    /// Decode into a vector of lat/lng pairs.
    pub fn decode(&self) -> Vec<(f64, f64)> {
        let mut points = Vec::with_capacity(self.encoded.len() / 4);
        let mut lat = 0i32;
        let mut lon = 0i32;
        let mut i = 0;

        while i < self.encoded.len() {
            if let Ok((new_lat, next)) = decode_5bit_varint(&self.encoded, &mut i) {
                lat += zigzag_decode_i32(new_lat);
                let mut next = next;
                if let Ok((new_lon, next)) = decode_5bit_varint(&self.encoded, &mut next) {
                    lon += zigzag_decode_i32(new_lon);
                    points.push((lon as f64 * self.precision, lat as f64 * self.precision));
                    i = next;
                    continue;
                }
            }
            break;
        }

        points
    }
}

/// ZigZag encode a signed integer to unsigned.
///
/// Maps signed integers to unsigned so that numbers with small absolute
/// values have small encoded values: (0, -1, 1, -2, 2, ...).
#[inline]
pub fn zigzag_encode<T: SignedInt>(value: T) -> T::Unsigned {
    let shift = T::bit_width() - 1;
    let unsigned = value.to_unsigned();
    let max_u = T::max_value_u();
    (unsigned << 1) ^ ((unsigned & max_u) >> shift)
}

/// Simplified ZigZag encode for i32 -> u32.
#[inline]
pub fn zigzag_encode_i32(value: i32) -> u32 {
    ((value as u32) << 1) ^ ((value as i32 >> 31) as u32)
}

/// Simplified ZigZag decode for u32 -> i32.
#[inline]
pub fn zigzag_decode_i32(value: u32) -> i32 {
    ((value >> 1) as i32) ^ (-((value & 1) as i32))
}

/// Simplified ZigZag encode for i64 -> u64.
#[inline]
pub fn zigzag_encode_i64(value: i64) -> u64 {
    ((value as u64) << 1) ^ ((value as i64 >> 63) as u64)
}

/// Simplified ZigZag decode for u64 -> i64.
#[inline]
pub fn zigzag_decode_i64(value: u64) -> i64 {
    ((value >> 1) as i64) ^ (-((value & 1) as i64))
}

/// Decode a shape5-encoded polyline (Google-style 5-bit varint).
///
/// Points are stored as differential (delta) encoding with zigzag.
/// Latitudes are decoded first, then longitudes.
pub fn decode_shape5<T: Default + Copy + std::fmt::Debug>(
    encoded: &[u8],
    precision: f64,
) -> Result<Vec<T>, String>
where
    T: PointTrait,
{
    let mut points = Vec::with_capacity(encoded.len() / 4);
    let mut lat = 0i32;
    let mut lon = 0i32;
    let mut i = 0;

    while i < encoded.len() {
        let (new_lat, shift) = decode_5bit_varint(&encoded, &mut i)?;
        lat += zigzag_decode_i32(new_lat);

        let (new_lon, shift) = decode_5bit_varint(&encoded, &mut i)?;
        lon += zigzag_decode_i32(new_lon);

        i = shift;
        points.push(T::from_lat_lng(
            lon as f64 * precision,
            lat as f64 * precision,
        ));
    }

    Ok(points)
}

/// Decode a shape7-encoded polyline (7-bit varint, offset encoding).
pub fn decode_shape7<T: Default + Copy + std::fmt::Debug>(
    encoded: &[u8],
    precision: f64,
) -> Result<Vec<T>, String>
where
    T: PointTrait,
{
    let mut points = Vec::with_capacity(encoded.len() / 4);
    let mut lat = 0i32;
    let mut lon = 0i32;
    let mut i = 0;

    while i < encoded.len() {
        let (new_lat, shift) = decode_7bit_varint_i32(&encoded, &mut i)?;
        lat += zigzag_decode_i32(new_lat);

        let (new_lon, shift) = decode_7bit_varint_i32(&encoded, &mut i)?;
        lon += zigzag_decode_i32(new_lon);

        i = shift;
        points.push(T::from_lat_lng(
            lon as f64 * precision,
            lat as f64 * precision,
        ));
    }

    Ok(points)
}

/// Decode 7-bit varint for i32 values (for integer arrays, not coordinates).
pub fn decode7int<T: Default + Copy>(encoded: &[u8]) -> Result<Vec<T>, String>
where
    T: IntegerTrait,
{
    let mut values = Vec::with_capacity(encoded.len() / 8);
    let mut value = T::default();
    let mut i = 0;

    while i < encoded.len() {
        let (diff, shift) = decode_7bit_varint_t::<T>(encoded, &mut i)?;
        value = value.wrapping_add(diff);
        values.push(value);
        i = shift;
    }

    Ok(values)
}

/// Encode a container of points as a shape5 polyline string.
///
/// Uses differential encoding with zigzag to compress coordinate deltas.
pub fn encode_shape5<T: PointTrait>(points: &[T], precision: i32) -> String {
    let mut output = String::with_capacity(points.len() * 8);
    let mut last_lat = 0i32;
    let mut last_lon = 0i32;

    for point in points {
        let lat = (point.lat() * precision as f64).round() as i32;
        let lon = (point.lng() * precision as f64).round() as i32;

        encode_5bit_varint(&mut output, zigzag_encode_i32(lat - last_lat));
        encode_5bit_varint(&mut output, zigzag_encode_i32(lon - last_lon));

        last_lat = lat;
        last_lon = lon;
    }

    output
}

/// Encode a container of points as a shape7 polyline string.
///
/// Uses 7-bit varint with offset encoding (not differential).
pub fn encode_shape7<T: PointTrait>(points: &[T], precision: i32) -> String {
    let mut output = String::with_capacity(points.len() * 8);
    let mut last_lat = 0i32;
    let mut last_lon = 0i32;

    for point in points {
        let lat = (point.lat() * precision as f64).round() as i32;
        let lon = (point.lng() * precision as f64).round() as i32;

        encode_7bit_varint(&mut output, zigzag_encode_i32(lat - last_lat));
        encode_7bit_varint(&mut output, zigzag_encode_i32(lon - last_lon));

        last_lat = lat;
        last_lon = lon;
    }

    output
}

/// Encode integer values as 7-bit varint string.
pub fn encode7int<T: IntegerTrait>(values: &[T]) -> String
where
    T: std::fmt::Display + Default + Copy,
{
    let mut output = String::with_capacity(values.len() * 8);
    let mut last_value = T::default();

    for &value in values {
        let diff = value.wrapping_sub(last_value);
        encode_7bit_varint_signed(&mut output, diff);
        last_value = value;
    }

    output
}

// --- Internal helpers ---

fn decode_5bit_varint(data: &[u8], i: &mut usize) -> Result<(u32, usize), String> {
    let mut result = 0u32;
    let mut shift = 0u32;

    loop {
        if *i >= data.len() {
            return Err("Bad encoded polyline".to_string());
        }
        let byte = (data[*i] as u32) - 63;
        *i += 1;
        result |= (byte & 0x1f) << shift;
        shift += 5;
        if byte < 0x20 {
            break;
        }
    }

    Ok((result, *i))
}

fn decode_7bit_varint_i32(data: &[u8], i: &mut usize) -> Result<(u32, usize), String> {
    let mut result = 0u32;
    let mut shift = 0u32;

    loop {
        if *i >= data.len() {
            return Err("Bad varint offset encoding".to_string());
        }
        let byte = data[*i] as u32;
        *i += 1;
        result |= (byte & 0x7f) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            break;
        }
    }

    Ok((result, *i))
}

fn decode_7bit_varint_t<T: IntegerTrait>(data: &[u8], i: &mut usize) -> Result<(T, usize), String> {
    let mut result: T::Unsigned = T::all_ones();
    let mut shift: u32 = 0;
    let max_shift = T::bit_width() as u32 - 1;

    loop {
        if *i >= data.len() {
            return Err("Bad varint offset encoding".to_string());
        }
        let byte = data[*i];
        *i += 1;
        let shifted = T::unsigned_shr(T::unsigned_from_u32(byte as u32), shift);
        result = T::unsigned_or(T::unsigned_and(result, T::all_ones()), shifted);
        shift += 7;
        if shift > max_shift {
            break;
        }
    }

    Ok((T::from_bits(result), *i))
}

fn encode_5bit_varint(output: &mut String, mut number: u32) {
    while number >= 0x20 {
        let next_value = (0x20 | (number & 0x1f)) + 63;
        output.push((next_value as u8) as char);
        number >>= 5;
    }
    output.push(((number + 63) as u8) as char);
}

fn encode_7bit_varint(output: &mut String, mut number: u32) {
    while number > 0x7f {
        let next_value = 0x80u32 | (number & 0x7f);
        output.push((next_value as u8) as char);
        number >>= 7;
    }
    output.push((number as u8) as char);
}

fn encode_7bit_varint_signed<T: IntegerTrait>(output: &mut String, number: T) {
    let mut unsigned = number.to_unsigned();
    let mask = T::unsigned_shr(T::max_value_u(), 7);
    let cont_val = T::unsigned_from_u32(0x80);
    while unsigned > mask {
        let next_value = T::unsigned_or(cont_val, T::unsigned_and(unsigned, mask));
        let val = T::unsigned_to_u32(next_value);
        output.push(val as u8 as char);
        unsigned = T::unsigned_shr(unsigned, 7);
    }
    let val = T::unsigned_to_u32(unsigned);
    output.push(val as u8 as char);
}

/// Trait for types representing points with lat/lng accessors.
pub trait PointTrait {
    fn lat(&self) -> f64;
    fn lng(&self) -> f64;
    fn from_lat_lng(lat: f64, lng: f64) -> Self;
}

/// Trait for integer types used in encoding.
pub trait IntegerTrait:
    Copy
    + Default
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::BitOr<Output = Self>
    + std::ops::Shl<u32, Output = Self>
    + std::ops::Shr<u32, Output = Self>
    + std::ops::BitAnd<Output = Self>
    + std::ops::Not<Output = Self>
    + std::cmp::PartialOrd
    + std::fmt::Display
{
    type Unsigned: std::ops::BitAnd<Output = Self::Unsigned>
        + std::ops::Not<Output = Self::Unsigned>
        + std::ops::Shl<u32, Output = Self::Unsigned>
        + std::ops::Shr<u32, Output = Self::Unsigned>
        + std::ops::BitOr<Output = Self::Unsigned>
        + std::cmp::PartialOrd
        + Copy;
    fn to_unsigned(self) -> Self::Unsigned;
    fn from_bits(unsigned: Self::Unsigned) -> Self;
    fn bit_width() -> u32;
    fn wrapping_add(self, other: Self) -> Self;
    fn wrapping_sub(self, other: Self) -> Self;
    fn max_value() -> Self;
    fn max_value_u() -> Self::Unsigned;
    fn all_ones() -> Self::Unsigned;
    // Helper methods to work around associated type casting limitations
    fn unsigned_from_u32(val: u32) -> Self::Unsigned;
    fn unsigned_to_u32(val: Self::Unsigned) -> u32;
    fn unsigned_to_u64(val: Self::Unsigned) -> u64;
    fn unsigned_shr(val: Self::Unsigned, shift: u32) -> Self::Unsigned;
    fn unsigned_or(a: Self::Unsigned, b: Self::Unsigned) -> Self::Unsigned;
    fn unsigned_and(a: Self::Unsigned, b: Self::Unsigned) -> Self::Unsigned;
}

impl IntegerTrait for i32 {
    type Unsigned = u32;
    fn to_unsigned(self) -> u32 {
        self as u32
    }
    fn from_bits(unsigned: u32) -> i32 {
        unsigned as i32
    }
    fn bit_width() -> u32 {
        32
    }
    fn wrapping_add(self, other: Self) -> Self {
        i32::wrapping_add(self, other)
    }
    fn wrapping_sub(self, other: Self) -> Self {
        i32::wrapping_sub(self, other)
    }
    fn max_value() -> Self {
        i32::MAX
    }
    fn max_value_u() -> Self::Unsigned {
        u32::MAX
    }
    fn all_ones() -> Self::Unsigned {
        !0u32
    }
    fn unsigned_from_u32(val: u32) -> Self::Unsigned {
        val
    }
    fn unsigned_to_u32(val: Self::Unsigned) -> u32 {
        val
    }
    fn unsigned_to_u64(val: Self::Unsigned) -> u64 {
        val as u64
    }
    fn unsigned_shr(val: Self::Unsigned, shift: u32) -> Self::Unsigned {
        val >> shift
    }
    fn unsigned_or(a: Self::Unsigned, b: Self::Unsigned) -> Self::Unsigned {
        a | b
    }
    fn unsigned_and(a: Self::Unsigned, b: Self::Unsigned) -> Self::Unsigned {
        a & b
    }
}

impl IntegerTrait for i64 {
    type Unsigned = u64;
    fn to_unsigned(self) -> u64 {
        self as u64
    }
    fn from_bits(unsigned: u64) -> i64 {
        unsigned as i64
    }
    fn bit_width() -> u32 {
        64
    }
    fn wrapping_add(self, other: Self) -> Self {
        i64::wrapping_add(self, other)
    }
    fn wrapping_sub(self, other: Self) -> Self {
        i64::wrapping_sub(self, other)
    }
    fn max_value() -> Self {
        i64::MAX
    }
    fn max_value_u() -> Self::Unsigned {
        u64::MAX
    }
    fn all_ones() -> Self::Unsigned {
        !0u64
    }
    fn unsigned_from_u32(val: u32) -> Self::Unsigned {
        val as u64
    }
    fn unsigned_to_u32(val: Self::Unsigned) -> u32 {
        val as u32
    }
    fn unsigned_to_u64(val: Self::Unsigned) -> u64 {
        val
    }
    fn unsigned_shr(val: Self::Unsigned, shift: u32) -> Self::Unsigned {
        val >> shift
    }
    fn unsigned_or(a: Self::Unsigned, b: Self::Unsigned) -> Self::Unsigned {
        a | b
    }
    fn unsigned_and(a: Self::Unsigned, b: Self::Unsigned) -> Self::Unsigned {
        a & b
    }
}

trait SignedInt {
    type Unsigned: std::ops::BitAnd<Output = Self::Unsigned>
        + std::ops::Not<Output = Self::Unsigned>
        + std::ops::Shl<u32, Output = Self::Unsigned>
        + std::ops::Shr<u32, Output = Self::Unsigned>
        + std::ops::BitOr<Output = Self::Unsigned>
        + std::ops::BitXor<Output = Self::Unsigned>
        + std::cmp::PartialOrd
        + Copy;
    fn to_unsigned(self) -> Self::Unsigned;
    fn bit_width() -> u32;
    fn max_value_u() -> Self::Unsigned;
}

impl SignedInt for i32 {
    type Unsigned = u32;
    fn to_unsigned(self) -> u32 {
        self as u32
    }
    fn bit_width() -> u32 {
        32
    }
    fn max_value_u() -> u32 {
        u32::MAX
    }
}

impl SignedInt for i64 {
    type Unsigned = u64;
    fn to_unsigned(self) -> u64 {
        self as u64
    }
    fn bit_width() -> u32 {
        64
    }
    fn max_value_u() -> u64 {
        u64::MAX
    }
}
