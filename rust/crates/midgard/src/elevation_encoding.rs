// Elevation encoding/decoding. Migrated from valhalla/midgard/elevation_encoding.h.
//
/// Encodes elevation profiles along road edges using delta encoding
/// with fixed-precision offsets. Designed for compact storage in tiles.
use crate::constants::{
    ELEVATION_NO_DATA_VALUE, K_INV_ELEVATION_PRECISION, K_MAX_EDGE_ELEVATION_SAMPLING,
};

/// Convert a double-precision elevation to fixed-precision (0.25m resolution).
#[inline]
pub fn to_fixed_precision(v: f64) -> i32 {
    (v * K_INV_ELEVATION_PRECISION + 0.5) as i32
}

/// Convert fixed-precision back to meters.
#[inline]
pub fn from_fixed_precision(v: i8) -> f32 {
    (v as f32) * 0.25
}

/// Get the sampling interval for an edge of a given length.
///
/// Breaks the edge into an integral number of samples,
/// not exceeding kMaxEdgeElevationSampling (32m).
#[inline]
pub fn sampling_interval(length: f64) -> f64 {
    let sample_count = (length / K_MAX_EDGE_ELEVATION_SAMPLING as f64) as u32;
    length / (sample_count + 1) as f64
}

/// Get the number of encoded elevations for an edge of given length.
///
/// Excludes the first and last vertices (stored in NodeInfo).
#[inline]
pub fn encoded_elevation_count(length: u32) -> u32 {
    let interval = sampling_interval(length as f64);
    (length as f64 / interval).round() as u32 - 1
}

/// Encode elevation along an edge.
///
/// Uses delta/offset encoding with fixed precision (0.25m).
/// Does NOT encode the first or last shape point (stored in NodeInfo).
///
/// Returns (encoded_data, error_occurred).
/// `error_occurred` is true if a delta exceeded ±127 fixed-precision units.
pub fn encode_elevation(elevation: &[f64]) -> (Vec<i8>, bool) {
    // Return empty if first or last value is NO_DATA
    if elevation.is_empty()
        || elevation.first() == Some(&(ELEVATION_NO_DATA_VALUE as f64))
        || elevation.last() == Some(&(ELEVATION_NO_DATA_VALUE as f64))
    {
        return (Vec::new(), false);
    }

    if elevation.len() <= 2 {
        return (Vec::new(), false);
    }

    // First elevation is stored in NodeInfo — skip it
    let mut prior = to_fixed_precision(elevation[0]);
    let mut encoding = Vec::with_capacity(elevation.len() - 2);
    let mut error = false;

    for i in 1..elevation.len() - 1 {
        let val = elevation[i];

        // Special case for NO_DATA
        if val == ELEVATION_NO_DATA_VALUE as f64 {
            encoding.push(0);
            continue;
        }

        let v = to_fixed_precision(val);
        let delta = v - prior;

        if delta > 127 {
            if delta > 256 {
                error = true;
            }
            encoding.push(127);
            prior += 127;
        } else if delta < -128 {
            if delta < -256 {
                error = true;
            }
            encoding.push(-128);
            prior -= 128;
        } else {
            encoding.push(delta as i8);
            prior = v;
        }
    }

    (encoding, error)
}

/// Decode elevation from delta-encoded data.
///
/// The start and end elevations (at the end nodes of the edge) are provided.
///
/// # Arguments
/// * `encoded` — Delta-encoded elevation offsets
/// * `h1` — Elevation at the start node
/// * `h2` — Elevation at the end node
/// * `forward` — Direction of traversal (true = start to end)
///
/// Returns the full elevation profile including start and end nodes.
pub fn decode_elevation(encoded: &[i8], h1: f32, h2: f32, forward: bool) -> Vec<f32> {
    let mut elevation = vec![0.0f32; encoded.len() + 2];
    let last_idx = encoded.len() + 1;

    if forward {
        elevation[0] = h1;
        elevation[last_idx] = h2;
    } else {
        elevation[0] = h2;
        elevation[last_idx] = h1;
    }

    for i in 0..encoded.len() {
        elevation[i + 1] = elevation[i] + from_fixed_precision(encoded[i]);
    }

    if !forward {
        elevation.reverse();
    }

    elevation
}
