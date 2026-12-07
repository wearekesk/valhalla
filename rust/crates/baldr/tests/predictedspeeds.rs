//! Port of `test/predictedspeeds.cc`.

// literals and conversions are transcribed from the C++ test
#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::assert_is_empty,
    clippy::doc_markdown,
    clippy::format_collect,
    clippy::if_not_else,
    clippy::map_unwrap_or,
    clippy::trivially_copy_pass_by_ref
)]

use baldr::wave1::predictedspeeds::{
    compress_speed_buckets, decode64, decode_compressed_speeds, decompress_speed_bucket,
    encode_compressed_speeds, PredictedSpeeds, K_BUCKETS_PER_WEEK, K_COEFFICIENT_COUNT,
    K_DECODED_SPEED_SIZE,
};

mod fixtures {
    include!("data/predictedspeeds_fixtures.rs");
}

// Check if the speed is within threshold for the test
const K_SPEED_ERROR_THRESHOLD: u32 = 2;
fn within_threshold(v1: u32, v2: u32) -> bool {
    if v2 > v1 {
        (v2 - v1) < K_SPEED_ERROR_THRESHOLD
    } else {
        (v1 - v2) < K_SPEED_ERROR_THRESHOLD
    }
}

// normalized l1 norm of the vector
fn normalized_l1_norm(vec: &[f32]) -> f32 {
    assert!(!vec.is_empty());
    let mut sum = 0.0f32;
    for v in vec {
        sum += v.abs();
    }
    sum / vec.len() as f32
}

fn try_free_flow_speed(encoded_str: &str, exp_free_flow: u32, exp_constrained_flow: u32) {
    let raw = decode64(encoded_str).unwrap();
    let mut index = 0;
    let t = u32::from(raw[index] & 0x1f);
    index += 1;
    assert_eq!(t, 0);
    let free_flow_speed = u32::from(raw[index]);
    index += 1;
    assert_eq!(free_flow_speed, exp_free_flow);
    let constrained_flow_speed = u32::from(raw[index]);
    assert_eq!(constrained_flow_speed, exp_constrained_flow);
}

#[test]
fn predicted_speeds_test_free_flow_speed() {
    try_free_flow_speed("AAie", 8, 158);
    try_free_flow_speed("AACe", 0, 158);
}

/// Coefficients from a decoded fixture, starting at a 1 byte offset (upstream's "broken fixture"
/// HACK: the first byte is a version marker).
fn coefficients_from(encoded: &str) -> [i16; K_COEFFICIENT_COUNT as usize] {
    let raw = decode64(encoded).unwrap();
    assert_eq!(raw.len(), K_DECODED_SPEED_SIZE as usize + 1);
    assert_eq!(raw[0] as i8, 1, "First value should be 1");
    let mut coefficients = [0i16; K_COEFFICIENT_COUNT as usize];
    let mut idx = 1;
    for c in &mut coefficients {
        *c = i16::from_be_bytes([raw[idx], raw[idx + 1]]);
        idx += 2;
    }
    coefficients
}

#[test]
fn predicted_speeds_test_decoding() {
    let coefficients = coefficients_from(fixtures::DECODING_STRING);
    let indexes = [0u32];
    let pred_speeds = PredictedSpeeds::new(&indexes, &coefficients);
    for i in 0..2016u32 {
        let secs = i * 5 * 60;
        let s = (pred_speeds.speed(0, secs) + 0.5f32) as u32;
        assert!(
            within_threshold(s, u32::from(fixtures::SPEEDS[i as usize])),
            "Speed outside of range"
        );
    }
}

#[test]
fn predicted_speeds_test_negative_speeds() {
    let coefficients = coefficients_from(fixtures::NEGATIVE_SPEEDS_STRING);
    let indexes = [0u32];
    let pred_speeds = PredictedSpeeds::new(&indexes, &coefficients);
    for i in 0..2016u32 {
        let s = pred_speeds.speed(0, i * 5 * 60);
        assert!(s >= 0.0, "Negative speed");
    }
}

#[test]
fn predicted_speeds_test_compress_decompress_accuracy() {
    let mut speeds = vec![0.0f32; K_BUCKETS_PER_WEEK as usize];
    for (i, s) in speeds.iter_mut().enumerate() {
        *s = (30.0f32 + 15.0f32 * (i as f32 / 20.0f32).sin()).round();
    }
    let compressed_speeds = compress_speed_buckets(&speeds);
    let decompressed: Vec<f32> = (0..K_BUCKETS_PER_WEEK)
        .map(|i| decompress_speed_bucket(&compressed_speeds, i))
        .collect();
    let diff_speeds: Vec<f32> = speeds
        .iter()
        .zip(&decompressed)
        .map(|(a, b)| (a - b).abs())
        .collect();

    // average error of decompressing no more than threshold
    let l1_err = normalized_l1_norm(&diff_speeds);
    assert!(l1_err <= 1.0, "Low decompression accuracy");

    // all decompressed speed values differ from original by no more than threshold
    let max_diff = diff_speeds
        .iter()
        .copied()
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(max_diff <= 2.0, "Low decompression accuracy");
}

fn encoder_decoder_fixture() -> ([i16; K_COEFFICIENT_COUNT as usize], &'static str) {
    let mut coefficients = [0i16; K_COEFFICIENT_COUNT as usize];
    for (i, c) in coefficients.iter_mut().enumerate() {
        let i = i as i32;
        *c = if i % 2 == 0 {
            (10 * i) as i16
        } else {
            (-10 * i) as i16
        };
    }
    (coefficients, fixtures::ENCODED_COEFFICIENTS)
}

#[test]
fn encoder_decoder_test_test_speeds_encoder() {
    let (coefficients, encoded) = encoder_decoder_fixture();
    assert_eq!(
        encoded,
        encode_compressed_speeds(&coefficients),
        "Incorrect encoded string"
    );
}

#[test]
fn encoder_decoder_test_test_speeds_decoder() {
    let (coefficients, encoded) = encoder_decoder_fixture();
    let my_coefficients = decode_compressed_speeds(encoded).unwrap();
    assert_eq!(
        coefficients, my_coefficients,
        "Incorrect decoded coefficients"
    );
}
