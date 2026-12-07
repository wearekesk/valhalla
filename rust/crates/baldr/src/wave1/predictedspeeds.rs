//! Port of `valhalla/baldr/predictedspeeds.h` and `src/baldr/predictedspeeds.cc`, plus the
//! `midgard::encode64`/`decode64` helpers they use (midgard's `util.cc`).
//!
//! The DCT runs in `f32` with the same constants, table and summation order as C++. Note that a C++
//! compiler may contract `speed += c * b` into an FMA on some targets; Rust never does.

use std::sync::OnceLock;

pub const K_SPEED_BUCKET_SIZE_MINUTES: u32 = 5;
pub const K_SPEED_BUCKET_SIZE_SECONDS: u32 = K_SPEED_BUCKET_SIZE_MINUTES * 60;
pub const K_BUCKETS_PER_WEEK: u32 = (7 * 24 * 60) / K_SPEED_BUCKET_SIZE_MINUTES;
/// Length of the transformed speed buckets array.
pub const K_COEFFICIENT_COUNT: u32 = 200;
/// Size of the decoded predicted speed coefficients (two bytes per `i16`).
pub const K_DECODED_SPEED_SIZE: u32 = 2 * K_COEFFICIENT_COUNT;

// the literal values of predictedspeeds.cc
#[allow(clippy::approx_constant, clippy::excessive_precision)]
const K_1_OVER_SQRT2: f32 = 0.707_106_781_f32;
#[allow(clippy::approx_constant, clippy::excessive_precision)]
const K_PI_BUCKET_CONSTANT: f32 = 3.141_592_65_f32 / 2016.0_f32;
#[allow(clippy::excessive_precision)]
const K_SPEED_NORMALIZATION: f32 = 0.031_497_039_f32;

/// Errors where upstream throws.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SpeedsError {
    #[error("Decoded speed string size expected= {expected} actual={actual}")]
    DecodedSize { expected: u32, actual: usize },
    #[error("invalid base64 input")]
    InvalidBase64,
}

/// cos table for every bucket of the week (about 1.6MB), filled in bucket order.
fn cos_table() -> &'static [f32] {
    static TABLE: OnceLock<Vec<f32>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = Vec::with_capacity((K_COEFFICIENT_COUNT * K_BUCKETS_PER_WEEK) as usize);
        for bucket in 0..K_BUCKETS_PER_WEEK {
            for c in 0..K_COEFFICIENT_COUNT {
                t.push((K_PI_BUCKET_CONSTANT * (bucket as f32 + 0.5f32) * c as f32).cos());
            }
        }
        t
    })
}

fn bucket_cos(bucket: u32) -> &'static [f32] {
    let start = (bucket * K_COEFFICIENT_COUNT) as usize;
    &cos_table()[start..start + K_COEFFICIENT_COUNT as usize]
}

/// DCT-II of the week's speed buckets (`speeds` holds `kBucketsPerWeek` values).
#[must_use]
pub fn compress_speed_buckets(speeds: &[f32]) -> [i16; K_COEFFICIENT_COUNT as usize] {
    let mut coefficients = [0.0f32; K_COEFFICIENT_COUNT as usize];
    for bucket in 0..K_BUCKETS_PER_WEEK {
        let cos_values = bucket_cos(bucket);
        for c in 0..K_COEFFICIENT_COUNT as usize {
            coefficients[c] += cos_values[c] * speeds[bucket as usize];
        }
    }
    coefficients[0] *= K_1_OVER_SQRT2;
    let mut result = [0i16; K_COEFFICIENT_COUNT as usize];
    for (r, c) in result.iter_mut().zip(coefficients) {
        *r = (K_SPEED_NORMALIZATION * c).round() as i16;
    }
    result
}

/// DCT-III of one bucket from the compressed coefficients.
#[must_use]
pub fn decompress_speed_bucket(coefficients: &[i16], bucket_idx: u32) -> f32 {
    let b = bucket_cos(bucket_idx);
    let mut speed = f32::from(coefficients[0]) * K_1_OVER_SQRT2;
    for i in 1..K_COEFFICIENT_COUNT as usize {
        speed += f32::from(coefficients[i]) * b[i];
    }
    speed * K_SPEED_NORMALIZATION
}

/// Base64 of the coefficients as big endian `i16`s.
#[must_use]
pub fn encode_compressed_speeds(coefficients: &[i16]) -> String {
    let mut bytes = Vec::with_capacity(K_DECODED_SPEED_SIZE as usize);
    for c in &coefficients[..K_COEFFICIENT_COUNT as usize] {
        bytes.extend_from_slice(&c.to_be_bytes());
    }
    encode64(&bytes)
}

/// Inverse of [`encode_compressed_speeds`].
///
/// # Errors
/// Invalid base64 or not exactly `kDecodedSpeedSize` bytes.
pub fn decode_compressed_speeds(
    encoded: &str,
) -> Result<[i16; K_COEFFICIENT_COUNT as usize], SpeedsError> {
    let decoded = decode64(encoded)?;
    if decoded.len() != K_DECODED_SPEED_SIZE as usize {
        return Err(SpeedsError::DecodedSize {
            expected: K_DECODED_SPEED_SIZE,
            actual: decoded.len(),
        });
    }
    let mut coefficients = [0i16; K_COEFFICIENT_COUNT as usize];
    for (i, c) in coefficients.iter_mut().enumerate() {
        *c = i16::from_be_bytes([decoded[2 * i], decoded[2 * i + 1]]);
    }
    Ok(coefficients)
}

/// Predicted speed profiles of a tile: per-edge offsets into the shared coefficient array.
#[derive(Debug, Clone, Copy, Default)]
pub struct PredictedSpeeds<'a> {
    offset: &'a [u32],
    profiles: &'a [i16],
}

impl<'a> PredictedSpeeds<'a> {
    #[must_use]
    pub fn new(offset: &'a [u32], profiles: &'a [i16]) -> Self {
        Self { offset, profiles }
    }

    pub fn set_offset(&mut self, offset: &'a [u32]) {
        self.offset = offset;
    }

    pub fn set_profiles(&mut self, profiles: &'a [i16]) {
        self.profiles = profiles;
    }

    /// Predicted speed of directed edge `idx` at a second of the week. Only valid for edges with a
    /// profile (`DirectedEdge::has_predicted_speed`).
    #[must_use]
    pub fn speed(&self, idx: u32, seconds_of_week: u32) -> f32 {
        let start = self.offset[idx as usize] as usize;
        decompress_speed_bucket(
            &self.profiles[start..],
            seconds_of_week / K_SPEED_BUCKET_SIZE_SECONDS,
        )
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `midgard::encode64`: standard base64 with `=` padding.
#[must_use]
pub fn encode64(text: &[u8]) -> String {
    let mut out = String::with_capacity(text.len().div_ceil(3) * 4);
    for chunk in text.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(B64[((n >> (18 - 6 * i)) & 0x3f) as usize] as char);
        }
    }
    let num_pad_chars = (3 - text.len() % 3) % 3;
    out.extend(std::iter::repeat_n('=', num_pad_chars));
    out
}

/// `midgard::decode64`: pads to a multiple of 4, treats every `=` as zero bits, skips whitespace,
/// then drops one trailing byte per `=`.
///
/// # Errors
/// A character outside the base64 alphabet.
pub fn decode64(encoded: &str) -> Result<Vec<u8>, SpeedsError> {
    let num_pad_chars = (4 - encoded.len() % 4) % 4;
    let mut padded: Vec<u8> = encoded.as_bytes().to_vec();
    padded.extend(std::iter::repeat_n(b'=', num_pad_chars));
    #[allow(clippy::naive_bytecount)]
    let pad_chars = padded.iter().filter(|&&c| c == b'=').count();
    let mut acc: u32 = 0;
    let mut nbits = 0;
    let mut decoded = Vec::with_capacity(padded.len() / 4 * 3);
    for c in padded {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => 0,
            b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c' => continue,
            _ => return Err(SpeedsError::InvalidBase64),
        };
        acc = (acc << 6) | u32::from(v);
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            decoded.push((acc >> nbits) as u8);
            acc &= (1 << nbits) - 1;
        }
    }
    decoded.truncate(decoded.len().saturating_sub(pad_chars));
    Ok(decoded)
}
