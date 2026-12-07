//! Polyline and integer varint codecs, ported from `valhalla/midgard/encoded.h`.
//!
//! Shape5 is the Google polyline alphabet (ASCII); shape7 and int7 are raw 7-bit varints and
//! therefore produce arbitrary bytes, so they work on `[u8]`/`Vec<u8>` rather than `str`.

use crate::constants::{DECODE_PRECISION, ENCODE_PRECISION};
use crate::geometry::pointll::PointLL;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    BadPolyline,
    BadVarint,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::BadPolyline => "Bad encoded polyline",
            Self::BadVarint => "Bad varint offset encoding",
        })
    }
}

impl std::error::Error for DecodeError {}

#[inline]
#[must_use]
pub const fn zigzag_encode_i32(value: i32) -> u32 {
    ((value << 1) as u32) ^ ((value >> 31) as u32)
}

#[inline]
#[must_use]
pub const fn zigzag_decode_i32(value: u32) -> i32 {
    ((value >> 1) as i32) ^ (-((value & 1) as i32))
}

#[inline]
#[must_use]
pub const fn zigzag_encode_i64(value: i64) -> u64 {
    ((value << 1) as u64) ^ ((value >> 63) as u64)
}

#[inline]
#[must_use]
pub const fn zigzag_decode_i64(value: u64) -> i64 {
    ((value >> 1) as i64) ^ (-((value & 1) as i64))
}

/// Lazy shape7 decoder over the raw bytes stored in an edge info record.
#[derive(Debug, Clone)]
pub struct Shape7Decoder<'a> {
    bytes: &'a [u8],
    lat: i32,
    lon: i32,
    prec: f64,
}

impl<'a> Shape7Decoder<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self::with_precision(bytes, DECODE_PRECISION)
    }

    #[must_use]
    pub fn with_precision(bytes: &'a [u8], prec: f64) -> Self {
        Self { bytes, lat: 0, lon: 0, prec }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn pop(&mut self) -> Result<PointLL, DecodeError> {
        let lat_diff = self.read_varint()?;
        let lon_diff = self.read_varint()?;
        self.lat = self.lat.wrapping_add(zigzag_decode_i32(lat_diff));
        self.lon = self.lon.wrapping_add(zigzag_decode_i32(lon_diff));
        Ok(PointLL::new(f64::from(self.lon) * self.prec, f64::from(self.lat) * self.prec))
    }

    fn read_varint(&mut self) -> Result<u32, DecodeError> {
        let mut shift = 0u32;
        let mut result = 0u32;
        loop {
            let (&byte, rest) = self.bytes.split_first().ok_or(DecodeError::BadPolyline)?;
            self.bytes = rest;
            let byte = u32::from(byte);
            result |= (byte & 0x7f).wrapping_shl(shift);
            shift += 7;
            if byte & 0x80 == 0 {
                return Ok(result);
            }
        }
    }
}

impl Iterator for Shape7Decoder<'_> {
    type Item = Result<PointLL, DecodeError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.is_empty() { None } else { Some(self.pop()) }
    }
}

/// Lazy shape5 (Google polyline alphabet) decoder.
#[derive(Debug, Clone)]
pub struct Shape5Decoder<'a> {
    bytes: &'a [u8],
    lat: i32,
    lon: i32,
    prec: f64,
}

impl<'a> Shape5Decoder<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self::with_precision(bytes, DECODE_PRECISION)
    }

    #[must_use]
    pub fn with_precision(bytes: &'a [u8], prec: f64) -> Self {
        Self { bytes, lat: 0, lon: 0, prec }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn pop(&mut self) -> Result<PointLL, DecodeError> {
        let lat_diff = self.read_varint()?;
        let lon_diff = self.read_varint()?;
        self.lat = self.lat.wrapping_add(zigzag_decode_i32(lat_diff));
        self.lon = self.lon.wrapping_add(zigzag_decode_i32(lon_diff));
        Ok(PointLL::new(f64::from(self.lon) * self.prec, f64::from(self.lat) * self.prec))
    }

    fn read_varint(&mut self) -> Result<u32, DecodeError> {
        let mut shift = 0u32;
        let mut result = 0u32;
        loop {
            let (&byte, rest) = self.bytes.split_first().ok_or(DecodeError::BadPolyline)?;
            self.bytes = rest;
            let byte = u32::from(byte).wrapping_sub(63);
            result |= (byte & 0x1f).wrapping_shl(shift);
            shift += 5;
            if byte < 0x20 {
                return Ok(result);
            }
        }
    }
}

impl Iterator for Shape5Decoder<'_> {
    type Item = Result<PointLL, DecodeError>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.is_empty() { None } else { Some(self.pop()) }
    }
}

/// Decodes a shape5 (polyline6 by default) string.
pub fn decode(encoded: &[u8], precision: f64) -> Result<Vec<PointLL>, DecodeError> {
    let mut out = Vec::with_capacity(encoded.len() / 4);
    let mut d = Shape5Decoder::with_precision(encoded, precision);
    while !d.is_empty() {
        out.push(d.pop()?);
    }
    Ok(out)
}

/// Decodes a shape7 byte string (the tile edge-info shape encoding).
pub fn decode7(encoded: &[u8], precision: f64) -> Result<Vec<PointLL>, DecodeError> {
    let mut out = Vec::with_capacity(encoded.len() / 4);
    let mut d = Shape7Decoder::with_precision(encoded, precision);
    while !d.is_empty() {
        out.push(d.pop()?);
    }
    Ok(out)
}

fn round_coord(v: f64, precision: i32) -> i32 {
    (v * f64::from(precision)).round() as i32
}

/// Encodes points as a shape5 polyline string.
#[must_use]
pub fn encode(points: &[PointLL], precision: i32) -> String {
    let mut out = String::with_capacity(points.len() * 8);
    let mut write_varint = |mut number: u32| {
        while number >= 0x20 {
            out.push(char::from(((0x20 | (number & 0x1f)) + 63) as u8));
            number >>= 5;
        }
        out.push(char::from((number + 63) as u8));
    };
    let (mut last_lon, mut last_lat) = (0i32, 0i32);
    for p in points {
        let lon = round_coord(p.lng(), precision);
        let lat = round_coord(p.lat(), precision);
        write_varint(zigzag_encode_i32(lat.wrapping_sub(last_lat)));
        write_varint(zigzag_encode_i32(lon.wrapping_sub(last_lon)));
        last_lon = lon;
        last_lat = lat;
    }
    out
}

/// Encodes points with the default 6-digit precision.
#[must_use]
pub fn encode_default(points: &[PointLL]) -> String {
    encode(points, ENCODE_PRECISION)
}

fn write_varint7(out: &mut Vec<u8>, mut number: u64) {
    while number > 0x7f {
        out.push((0x80 | (number & 0x7f)) as u8);
        number >>= 7;
    }
    out.push((number & 0x7f) as u8);
}

/// Encodes points as shape7 bytes.
#[must_use]
pub fn encode7(points: &[PointLL], precision: i32) -> Vec<u8> {
    let mut out = Vec::with_capacity(points.len() * 8);
    let (mut last_lon, mut last_lat) = (0i32, 0i32);
    for p in points {
        let lon = round_coord(p.lng(), precision);
        let lat = round_coord(p.lat(), precision);
        write_varint7(&mut out, u64::from(zigzag_encode_i32(lat.wrapping_sub(last_lat))));
        write_varint7(&mut out, u64::from(zigzag_encode_i32(lon.wrapping_sub(last_lon))));
        last_lon = lon;
        last_lat = lat;
    }
    out
}

/// Integer types usable with [`encode7int`] / [`Int7Decoder`]; mirrors the C++ template's
/// `make_signed`/`make_unsigned` wrapping arithmetic.
pub trait Int7: Copy + Default {
    fn wrapping_diff_zigzag(self, last: Self) -> u64;
    fn wrapping_add_zigzag(self, encoded: u64) -> Self;
    const BITS: u32;
}

macro_rules! int7_impl {
    ($t:ty, $s:ty, $u:ty) => {
        impl Int7 for $t {
            const BITS: u32 = <$t>::BITS;
            #[inline]
            fn wrapping_diff_zigzag(self, last: Self) -> u64 {
                let diff = self.wrapping_sub(last) as $s;
                (((diff << 1) as $u) ^ ((diff >> (<$s>::BITS - 1)) as $u)) as u64
            }
            #[inline]
            fn wrapping_add_zigzag(self, encoded: u64) -> Self {
                let e = encoded as $u;
                let d = ((e >> 1) as $s) ^ (-((e & 1) as $s));
                self.wrapping_add(d as $t)
            }
        }
    };
}
int7_impl!(i32, i32, u32);
int7_impl!(u32, i32, u32);
int7_impl!(i64, i64, u64);
int7_impl!(u64, i64, u64);

/// Delta + zigzag + 7-bit varint encoding of an integer list.
#[must_use]
pub fn encode7int<T: Int7>(values: &[T]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 8);
    let mut last = T::default();
    for &v in values {
        write_varint7(&mut out, v.wrapping_diff_zigzag(last));
        last = v;
    }
    out
}

/// Lazy decoder for [`encode7int`] output.
#[derive(Debug, Clone)]
pub struct Int7Decoder<'a, T: Int7> {
    bytes: &'a [u8],
    value: T,
}

impl<'a, T: Int7> Int7Decoder<'a, T> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, value: T::default() }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn pop(&mut self) -> Result<T, DecodeError> {
        let mut shift = 0u32;
        let mut result = 0u64;
        loop {
            let (&byte, rest) = self.bytes.split_first().ok_or(DecodeError::BadVarint)?;
            self.bytes = rest;
            if shift < T::BITS {
                result |= (u64::from(byte) & 0x7f) << shift;
            }
            shift += 7;
            if byte & 0x80 == 0 {
                break;
            }
        }
        self.value = self.value.wrapping_add_zigzag(result);
        Ok(self.value)
    }
}

/// Decodes an [`encode7int`] byte string.
pub fn decode7int<T: Int7>(encoded: &[u8]) -> Result<Vec<T>, DecodeError> {
    let mut out = Vec::with_capacity(encoded.len() / 8);
    let mut d = Int7Decoder::<T>::new(encoded);
    while !d.is_empty() {
        out.push(d.pop()?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape7_round_trip() {
        let pts = vec![PointLL::new(-76.3002, 40.0433), PointLL::new(-76.3036, 40.043)];
        let enc = encode7(&pts, ENCODE_PRECISION);
        let dec = decode7(&enc, DECODE_PRECISION).unwrap();
        assert_eq!(dec.len(), 2);
        for (a, b) in pts.iter().zip(&dec) {
            assert!((a.lng() - b.lng()).abs() < 1e-6 && (a.lat() - b.lat()).abs() < 1e-6);
        }
    }

    #[test]
    fn shape5_known_polyline() {
        // polyline6 for (lon, lat) [(-120.2, 38.5), (-120.95, 40.7)]
        let pts = vec![PointLL::new(-120.2, 38.5), PointLL::new(-120.95, 40.7)];
        let enc = encode(&pts, 100_000);
        assert_eq!(enc, "_p~iF~ps|U_ulLnnqC");
        let dec = decode(enc.as_bytes(), 1e-5).unwrap();
        assert!((dec[1].lng() + 120.95).abs() < 1e-9);
    }

    #[test]
    fn int7_round_trip() {
        let ids: Vec<u64> = vec![987_653, 987_654, 987_655, 1, u64::MAX];
        assert_eq!(decode7int::<u64>(&encode7int(&ids)).unwrap(), ids);
        let small: Vec<i32> = vec![5, -10, 100];
        assert_eq!(decode7int::<i32>(&encode7int(&small)).unwrap(), small);
    }

    #[test]
    fn truncated_is_error() {
        assert_eq!(decode7(&[0x80], DECODE_PRECISION), Err(DecodeError::BadPolyline));
    }
}
