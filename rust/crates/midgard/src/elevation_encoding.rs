//! Port of `valhalla/midgard/elevation_encoding.h`.

/// Maximum sampling interval (meters) used when encoding elevation along an edge.
pub const K_MAX_EDGE_ELEVATION_SAMPLING: u32 = 32;

/// Elevation where no data exists (e.g. high latitudes).
pub const ELEVATION_NO_DATA_VALUE: i32 = -32768;

/// Fixed precision of 0.25 meters (C++ initialises this double from a float literal).
pub const K_ELEVATION_PRECISION: f64 = 0.25f32 as f64;
pub const K_INV_ELEVATION_PRECISION: f64 = 4.0;

#[inline]
pub fn to_fixed_precision(v: f64) -> i32 {
    (v * K_INV_ELEVATION_PRECISION).round() as i32
}

#[inline]
pub fn from_fixed_precision(v: i8) -> f32 {
    (f64::from(v) * K_ELEVATION_PRECISION) as f32
}

/// Spacing that splits `length` into equal intervals of at most
/// [`K_MAX_EDGE_ELEVATION_SAMPLING`].
#[inline]
pub fn sampling_interval(length: f64) -> f64 {
    let sample_count = (length / f64::from(K_MAX_EDGE_ELEVATION_SAMPLING)) as u32;
    length / f64::from(sample_count.wrapping_add(1))
}

/// Number of encoded (interior) elevation samples for an edge of `length` meters.
#[inline]
pub fn encoded_elevation_count(length: u32) -> u32 {
    let l = f64::from(length);
    ((l / sampling_interval(l)).round() as u32).wrapping_sub(1)
}

/// Delta encode the interior samples at 0.25m into single bytes. Ends are stored
/// elsewhere. `error` is set when a delta exceeds what clamping can recover.
pub fn encode_elevation(elevation: &[f64], error: &mut bool) -> Vec<i8> {
    let mut encoding = Vec::new();
    let no_data = f64::from(ELEVATION_NO_DATA_VALUE);
    let (Some(&front), Some(&back)) = (elevation.first(), elevation.last()) else {
        return encoding;
    };
    if front == no_data || back == no_data {
        return encoding;
    }

    let mut prior = to_fixed_precision(elevation[0]);
    for &e in elevation.iter().take(elevation.len() - 1).skip(1) {
        if e == no_data {
            encoding.push(0);
            continue;
        }

        // clamp to one byte and make up any shortfall on later postings
        let v = to_fixed_precision(e);
        let mut delta = v - prior;
        if delta > 127 {
            if delta > 256 {
                *error = true;
            }
            delta = 127;
            prior += 127;
        } else if delta < -128 {
            if delta < -256 {
                *error = true;
            }
            delta = -128;
            prior -= 128;
        } else {
            prior = v;
        }
        encoding.push(delta as i8);
    }
    encoding
}

/// Rebuild the full elevation profile from its end heights and encoded deltas.
pub fn decode_elevation(encoded: &[i8], h1: f32, h2: f32, forward: bool) -> Vec<f32> {
    let mut elevation = vec![0.0f32; encoded.len() + 2];
    elevation[0] = if forward { h1 } else { h2 };
    let last = elevation.len() - 1;
    elevation[last] = if forward { h2 } else { h1 };

    for (i, &e) in encoded.iter().enumerate() {
        elevation[i + 1] = elevation[i] + from_fixed_precision(e);
    }

    if !forward {
        elevation.reverse();
    }
    elevation
}

#[cfg(test)]
mod tests {
    use super::*;

    // upstream abbd278: fixed precision values are rounded, not truncated
    #[test]
    fn to_fixed_precision_rounds() {
        assert_eq!(to_fixed_precision(1.13), 5);
        assert_eq!(to_fixed_precision(-1.13), -5);
        assert_eq!(to_fixed_precision(1.1), 4);
        let mut error = false;
        let encoded = encode_elevation(&[0.0, 1.13, 2.4, 3.0], &mut error);
        assert!(!error);
        assert_eq!(encoded, vec![5, 5]);
        let decoded = decode_elevation(&encoded, 0.0, 3.0, true);
        assert_eq!(decoded, vec![0.0, 1.25, 2.5, 3.0]);
    }
}
