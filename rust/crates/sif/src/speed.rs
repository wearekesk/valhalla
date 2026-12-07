//! Speed resolution of an edge. `GraphTile::GetSpeed` (`valhalla/baldr/graphtile.h`) and the
//! predicted speed DCT decoding (`src/baldr/predictedspeeds.cc`) are not in baldr yet; they are
//! ported here privately so the costings can use them.
// port: baldr::GraphTile::GetSpeed, baldr::PredictedSpeeds::speed, baldr::decompress_speed_bucket

#![allow(
    clippy::float_cmp,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::if_not_else
)]

use std::sync::OnceLock;

use baldr::traffic_tile::{INVALID_SPEED, UNKNOWN_TRAFFIC_SPEED_RAW};
use baldr::{
    DirectedEdge, GraphTile, K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK, K_FREE_FLOW_MASK,
    K_INVALID_SECONDS_OF_WEEK, K_NO_FLOW_MASK, K_PREDICTED_FLOW_MASK, valid_speed,
};

const K_SECONDS_PER_WEEK: u64 = 604_800;
const K_SECONDS_PER_DAY: u64 = 86_400;

const K_SPEED_BUCKET_SIZE_SECONDS: u32 = 5 * 60;
const K_BUCKETS_PER_WEEK: usize = (7 * 24 * 60) / 5;
const K_COEFFICIENT_COUNT: usize = 200;

const K_1_OVER_SQRT2: f32 = 0.707_106_781;
const K_PI_BUCKET_CONSTANT: f32 = 3.141_592_65 / 2016.0;
const K_SPEED_NORMALIZATION: f32 = 0.031_497_039;

/// `BucketCosTable`: `cosf(kPiBucketConstant * (bucket + 0.5f) * c)` per bucket and coefficient.
fn bucket_cos_table() -> &'static [f32] {
    static TABLE: OnceLock<Box<[f32]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut t = Vec::with_capacity(K_COEFFICIENT_COUNT * K_BUCKETS_PER_WEEK);
        for bucket in 0..K_BUCKETS_PER_WEEK {
            for c in 0..K_COEFFICIENT_COUNT {
                t.push((K_PI_BUCKET_CONSTANT * (bucket as f32 + 0.5) * c as f32).cos());
            }
        }
        t.into_boxed_slice()
    })
}

/// `decompress_speed_bucket`: DCT-III of the compressed profile for one 5-minute bucket.
#[must_use]
pub fn decompress_speed_bucket(coefficients: &[i16], bucket_idx: u32) -> f32 {
    let start = bucket_idx as usize * K_COEFFICIENT_COUNT;
    let b = &bucket_cos_table()[start..start + K_COEFFICIENT_COUNT];
    let mut speed = f32::from(coefficients[0]) * K_1_OVER_SQRT2;
    for i in 1..K_COEFFICIENT_COUNT {
        speed += f32::from(coefficients[i]) * b[i];
    }
    speed * K_SPEED_NORMALIZATION
}

/// `PredictedSpeeds::speed`.
fn predicted_speed(tile: &GraphTile, idx: u32, seconds_of_week: u32) -> Option<f32> {
    let offset = *tile.predicted_speed_offsets().get(idx as usize)? as usize;
    let coefficients = tile
        .predicted_speed_profiles()
        .get(offset..offset + K_COEFFICIENT_COUNT)?;
    Some(decompress_speed_bucket(
        coefficients,
        seconds_of_week / K_SPEED_BUCKET_SIZE_SECONDS,
    ))
}

/// `GraphTile::GetSpeed`: live traffic, then predicted, constrained, free-flow and finally the
/// edge's own speed, blending a partial live speed into whatever covers the rest of the edge.
/// `flow_sources` receives the sources used.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn get_speed(
    tile: &GraphTile,
    de: &DirectedEdge,
    flow_mask: u8,
    mut seconds: u64,
    is_truck: bool,
    flow_sources: &mut u8,
    seconds_from_now: u64,
) -> u32 {
    const LIVE_SPEED_FADE: f64 = 1. / 3600.;
    *flow_sources = K_NO_FLOW_MASK;

    let live_traffic_multiplier: f32 =
        (1. - (seconds_from_now as f64 * LIVE_SPEED_FADE).min(1.)) as f32;
    let mut partial_live_speed: u32 = 0;
    let mut partial_live_pct: f32 = 0.0;
    let invalid_time = seconds == K_INVALID_SECONDS_OF_WEEK;
    // an edge outside of this tile has no traffic or predicted speeds to look up
    let edge_index = tile.edge_index_of(de);
    if !invalid_time
        && (flow_mask & K_CURRENT_FLOW_MASK) != 0
        && tile.traffic().is_present()
        && live_traffic_multiplier != 0.0
        && let Some(idx) = edge_index
    {
        {
            let live_speed = tile.traffic().trafficspeed(idx).unwrap_or(INVALID_SPEED);
            // only use current speed if its valid and non zero
            if live_speed.speed_valid() && {
                partial_live_speed = u32::from(live_speed.get_overall_speed());
                partial_live_speed > 0
            } {
                *flow_sources |= K_CURRENT_FLOW_MASK;
                if live_speed.breakpoint1() == 255 {
                    partial_live_pct = 1.0;
                } else {
                    let covered =
                        (if live_speed.encoded_speed1() != UNKNOWN_TRAFFIC_SPEED_RAW {
                            live_speed.breakpoint1() as i32
                        } else {
                            0
                        }) + (if live_speed.encoded_speed2() != UNKNOWN_TRAFFIC_SPEED_RAW {
                            live_speed.breakpoint2() as i32 - live_speed.breakpoint1() as i32
                        } else {
                            0
                        }) + (if live_speed.encoded_speed3() != UNKNOWN_TRAFFIC_SPEED_RAW {
                            255 - live_speed.breakpoint2() as i32
                        } else {
                            0
                        });
                    partial_live_pct = (f64::from(covered) / 255.0) as f32;
                }
                partial_live_pct *= live_traffic_multiplier;
                if partial_live_pct == 1.0 {
                    return partial_live_speed;
                }
            }
        }
    }

    // use predicted speed if a time was passed in, the predicted speed layer was requested, and if
    // the edge has predicted speed
    if !invalid_time
        && (flow_mask & K_PREDICTED_FLOW_MASK) != 0
        && de.has_predicted_speed()
        && let Some(idx) = edge_index
    {
        {
            seconds %= K_SECONDS_PER_WEEK;
            if let Some(speed) = predicted_speed(tile, idx, seconds as u32) {
                *flow_sources |= K_PREDICTED_FLOW_MASK;
                return (partial_live_speed as f32 * partial_live_pct
                    + (1.0 - partial_live_pct) * (speed.max(0.5) + 0.5))
                    as u32;
            }
        }
    }

    // fallback to constrained if time of week is within 7am to 7pm (or if no time was passed in)
    seconds %= K_SECONDS_PER_DAY;
    let is_daytime = 25200 < seconds && seconds < 68400;
    if (invalid_time || is_daytime)
        && (flow_mask & K_CONSTRAINED_FLOW_MASK) != 0
        && valid_speed(de.constrained_flow_speed())
    {
        *flow_sources |= K_CONSTRAINED_FLOW_MASK;
        return (partial_live_speed as f32 * partial_live_pct
            + (1.0 - partial_live_pct) * de.constrained_flow_speed() as f32) as u32;
    }

    // fallback to freeflow if time of week is not within 7am to 7pm (or if no time was passed in)
    if (invalid_time || !is_daytime)
        && (flow_mask & K_FREE_FLOW_MASK) != 0
        && valid_speed(de.free_flow_speed())
    {
        *flow_sources |= K_FREE_FLOW_MASK;
        return (partial_live_speed as f32 * partial_live_pct
            + (1.0 - partial_live_pct) * de.free_flow_speed() as f32) as u32;
    }

    // Fallback further to specified or derived speed
    let speed = (partial_live_speed as f32 * partial_live_pct
        + (1.0 - partial_live_pct) * de.speed() as f32) as u32;
    if is_truck && de.truck_speed() > 0 {
        de.truck_speed().min(speed)
    } else {
        speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decompress_constant_profile() {
        // a constant profile only has the DC coefficient: speed = c0 / sqrt(2) * norm
        let mut c = [0i16; K_COEFFICIENT_COUNT];
        c[0] = 1000;
        let s = decompress_speed_bucket(&c, 0);
        assert!((s - 1000.0 * K_1_OVER_SQRT2 * K_SPEED_NORMALIZATION).abs() < 1e-4);
        assert_eq!(s, decompress_speed_bucket(&c, 2015));
    }
}
