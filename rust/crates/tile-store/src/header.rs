//! `GraphTileHeader` reads over raw, possibly unaligned tile bytes, plus synthetic tiles for
//! tests and tools that need a structurally valid header.

use baldr::traffic_tile::TrafficTileHeader;
use baldr::{GraphId, GraphTileHeader, TrafficSpeed};

pub const GRAPH_TILE_HEADER_SIZE: usize = std::mem::size_of::<GraphTileHeader>();
pub const TRAFFIC_TILE_HEADER_SIZE: usize = std::mem::size_of::<TrafficTileHeader>();
pub const TRAFFIC_SPEED_SIZE: usize = std::mem::size_of::<TrafficSpeed>();
pub use baldr::traffic_tile::TRAFFIC_TILE_VERSION;

/// The header of `tile`, or `None` when it is shorter than a header.
#[must_use]
pub fn read(tile: &[u8]) -> Option<GraphTileHeader> {
    tile.get(..GRAPH_TILE_HEADER_SIZE)
        .map(bytemuck::pod_read_unaligned)
}

/// `header->end_offset()`.
#[must_use]
pub fn end_offset(tile: &[u8]) -> Option<u32> {
    read(tile).map(|h| h.end_offset())
}

/// `header->build_id()`.
#[must_use]
pub fn build_id(tile: &[u8]) -> Option<u16> {
    read(tile).map(|h| h.build_id())
}

/// `header->tile_checksum()`.
#[must_use]
pub fn tile_checksum(tile: &[u8]) -> Option<u64> {
    read(tile).map(|h| h.tile_checksum())
}

/// `header->directededgecount()`.
#[must_use]
pub fn directededgecount(tile: &[u8]) -> Option<u32> {
    read(tile).map(|h| h.directededgecount())
}

/// A `TrafficTileHeader { tile_id, 0, edge_count, TRAFFIC_TILE_VERSION, 0, 0 }` followed by
/// `edge_count` zeroed speeds.
#[must_use]
pub fn empty_traffic_tile(tile_id: GraphId, edge_count: u32) -> Vec<u8> {
    let h = TrafficTileHeader {
        tile_id: tile_id.value,
        directed_edge_count: edge_count,
        traffic_tile_version: TRAFFIC_TILE_VERSION,
        ..TrafficTileHeader::default()
    };
    let mut v =
        Vec::with_capacity(TRAFFIC_TILE_HEADER_SIZE + edge_count as usize * TRAFFIC_SPEED_SIZE);
    v.extend_from_slice(bytemuck::bytes_of(&h));
    v.resize(v.len() + edge_count as usize * TRAFFIC_SPEED_SIZE, 0);
    v
}

/// Synthetic tile: a header with the given fields followed by `body_len` deterministic bytes,
/// `end_offset` set to the total size.
#[must_use]
pub fn synth_tile(graphid: GraphId, edge_count: u32, build_id: u16, body_len: usize) -> Vec<u8> {
    let total = GRAPH_TILE_HEADER_SIZE + body_len;
    let tile_hash =
        graphid.value.wrapping_mul(0x9e37_79b9) & ((1u64 << baldr::K_TILE_HASH_BITS) - 1);
    let mut h = GraphTileHeader::default();
    h.set_graphid(graphid);
    h.set_directededgecount(edge_count);
    h.set_raw_checksum((u64::from(build_id) << baldr::K_TILE_HASH_BITS) | tile_hash);
    h.set_end_offset(u32::try_from(total).unwrap_or(u32::MAX));
    let mut v = bytemuck::bytes_of(&h).to_vec();
    // truncation intended: filler pattern
    #[allow(clippy::cast_possible_truncation)]
    v.extend((0..body_len).map(|i| (i as u64 ^ graphid.value) as u8));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_fields() {
        let id = GraphId::from_value(0x1234_5678);
        let t = synth_tile(id, 777, 0xbeef, 100);
        assert_eq!(end_offset(&t), Some(372));
        assert_eq!(build_id(&t), Some(0xbeef));
        assert_eq!(read(&t).unwrap().graphid(), id);
        assert_eq!(directededgecount(&t), Some(777));
        assert_eq!(
            tile_checksum(&t),
            Some(0x1234_5678u64.wrapping_mul(0x9e37_79b9) & ((1 << 48) - 1))
        );
        assert_eq!(end_offset(&t[..100]), None);
        // unaligned input
        let mut shifted = vec![0u8];
        shifted.extend_from_slice(&t);
        assert_eq!(build_id(&shifted[1..]), Some(0xbeef));
    }

    #[test]
    fn traffic_tile_layout() {
        let t = empty_traffic_tile(GraphId::new(5, 2, 0), 3);
        assert_eq!(t.len(), 32 + 3 * 8);
        assert_eq!(
            u64::from_le_bytes(t[..8].try_into().unwrap()),
            GraphId::new(5, 2, 0).value
        );
        assert_eq!(u32::from_le_bytes(t[16..20].try_into().unwrap()), 3);
        assert_eq!(
            u32::from_le_bytes(t[20..24].try_into().unwrap()),
            TRAFFIC_TILE_VERSION
        );
    }
}
