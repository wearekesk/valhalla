// casts mirror the C++ integer conversions of the binary format
#![allow(clippy::cast_possible_truncation)]

use baldr::traffic_tile::{TRAFFIC_TILE_VERSION, UNKNOWN_TRAFFIC_SPEED_RAW};
use baldr::*;
use bytes::Bytes;

fn tile_bytes(version: u32, speeds: &[TrafficSpeed]) -> Bytes {
    let header = TrafficTileHeader {
        directed_edge_count: speeds.len() as u32,
        traffic_tile_version: version,
        ..TrafficTileHeader::default()
    };
    let mut words: Vec<u64> = bytemuck::cast::<_, [u64; 4]>(header).to_vec();
    words.extend(speeds.iter().map(|s| s.to_bits()));
    Bytes::from(bytemuck::cast_slice::<u64, u8>(&words).to_vec())
}

#[test]
fn traffic_tile_construction() {
    let mut third = TrafficSpeed::default();
    third.set_overall_encoded_speed(98 >> 1);
    third.set_encoded_speed1(98 >> 1);
    third.set_encoded_speed2(UNKNOWN_TRAFFIC_SPEED_RAW);
    third.set_encoded_speed3(UNKNOWN_TRAFFIC_SPEED_RAW);
    third.set_breakpoint1(255);
    let speeds = [TrafficSpeed::default(), TrafficSpeed::default(), third];

    let tile = TrafficTile::new(baldr::graph_tile::align_bytes(tile_bytes(
        TRAFFIC_TILE_VERSION,
        &speeds,
    )))
    .unwrap();
    let speed = tile.trafficspeed(2).unwrap();
    assert!(speed.speed_valid());
    assert!(!speed.closed());
    assert_eq!(speed.get_overall_speed(), 98);
    assert_eq!(speed.get_speed(0).unwrap(), 98);
    assert_eq!(
        u32::from(speed.get_speed(1).unwrap()),
        UNKNOWN_TRAFFIC_SPEED_RAW << 1
    );

    assert_eq!(3, TRAFFIC_TILE_VERSION);

    // C++ rewrites the version in the shared memory; here the tile is rebuilt with it
    let tile = TrafficTile::new(baldr::graph_tile::align_bytes(tile_bytes(78, &speeds))).unwrap();
    assert!(!tile.trafficspeed(2).unwrap().speed_valid());

    let tile = TrafficTile::new(baldr::graph_tile::align_bytes(tile_bytes(
        TRAFFIC_TILE_VERSION,
        &speeds,
    )))
    .unwrap();
    assert!(tile.trafficspeed(3).is_err());
}

#[test]
fn traffic_null_tile_construction() {
    let tile = TrafficTile::empty();
    let speed = tile.trafficspeed(99).unwrap();
    assert!(!speed.speed_valid());
    assert!(!speed.closed());
}

#[test]
fn traffic_closed() {
    let mut speed = TrafficSpeed::default();
    assert!(!speed.closed());
    speed.set_encoded_speed1(0);
    assert!(!speed.closed());
    assert!(!speed.closed_subsegment(0).unwrap());
    speed.set_breakpoint1(255);
    assert!(speed.closed());
    assert!(speed.closed_subsegment(0).unwrap());
    speed.set_overall_encoded_speed(0);
    assert!(speed.closed());
    assert!(speed.closed_subsegment(0).unwrap());
}

#[test]
fn traffic_speed_valid() {
    let mut speed = TrafficSpeed::default();
    speed.set_overall_encoded_speed(UNKNOWN_TRAFFIC_SPEED_RAW);
    assert!(!speed.speed_valid());
    speed.set_encoded_speed1(1);
    assert!(!speed.speed_valid());
    assert!(!speed.closed());
    speed.set_encoded_speed1(0);
    speed.set_congestion1(1);
    assert!(!speed.speed_valid());
    assert!(!speed.closed());
    speed.set_encoded_speed1(0);
    speed.set_congestion1(4);
    assert!(!speed.speed_valid());
    assert!(!speed.closed());
    speed.set_encoded_speed1(0);
    speed.set_breakpoint1(255);
    assert!(!speed.speed_valid());
    assert!(!speed.closed());
    speed.set_encoded_speed1(0);
    speed.set_breakpoint1(255);
    speed.set_overall_encoded_speed(0);
    assert!(speed.speed_valid());
    assert!(speed.closed());

    let overflow_value = UNKNOWN_TRAFFIC_SPEED_RAW + 1;
    speed.set_encoded_speed1(overflow_value);
    assert_eq!(speed.encoded_speed1(), 0);
}

#[test]
fn traffic_invalid_speed_constant() {
    let s = baldr::traffic_tile::INVALID_SPEED;
    assert_eq!(s.overall_encoded_speed(), UNKNOWN_TRAFFIC_SPEED_RAW);
    assert_eq!(s.encoded_speed3(), UNKNOWN_TRAFFIC_SPEED_RAW);
    assert_eq!(s.breakpoint1(), 0);
    assert!(!s.speed_valid());
    assert!(!s.closed_subsegment(3).unwrap());
    assert!(
        TrafficSpeed::new(1, 1, 1, 1, 255, 0, 0, 0, 0, false)
            .closed_subsegment(3)
            .is_err()
    );
}
