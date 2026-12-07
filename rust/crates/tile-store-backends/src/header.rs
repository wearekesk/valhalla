//! Minimal reads of `GraphTileHeader` fields by byte offset (`valhalla/baldr/graphtileheader.h`,
//! x86-64/aarch64 little-endian layout, 272 bytes). Replace with baldr's `GraphTileHeader` view
//! once it lands; these are the only header fields this crate needs.

pub const GRAPH_TILE_HEADER_SIZE: usize = 272;
/// `uint64_t graphid_:46 | density_:4 | ...` word.
pub const OFFSET_GRAPHID_WORD: usize = 0;
/// `nodecount_:21 | directededgecount_:21 | predictedspeeds_count_:21 | spare1_:1` word.
pub const OFFSET_COUNTS_WORD: usize = 40;
/// `uint64_t checksum_` = `build_id << 48 | tile_hash`.
pub const OFFSET_CHECKSUM: usize = 88;
/// `uint32_t tile_size_` (`end_offset()`).
pub const OFFSET_END_OFFSET: usize = 224;
/// `kTileHashBits` (`valhalla/baldr/graphconstants.h`).
pub const TILE_HASH_BITS: u32 = 48;

/// `TrafficTileHeader` size (`valhalla/baldr/traffictile.h`).
pub const TRAFFIC_TILE_HEADER_SIZE: usize = 32;
pub const TRAFFIC_SPEED_SIZE: usize = 8;
pub const TRAFFIC_TILE_VERSION: u32 = 3;

fn u64_at(b: &[u8], off: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(off..off + 8)?.try_into().ok()?))
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(off..off + 4)?.try_into().ok()?))
}

/// `header->end_offset()`.
#[must_use]
pub fn end_offset(tile: &[u8]) -> Option<u32> {
    if tile.len() < GRAPH_TILE_HEADER_SIZE {
        return None;
    }
    u32_at(tile, OFFSET_END_OFFSET)
}

/// Raw `checksum_`.
#[must_use]
pub fn raw_checksum(tile: &[u8]) -> Option<u64> {
    if tile.len() < GRAPH_TILE_HEADER_SIZE {
        return None;
    }
    u64_at(tile, OFFSET_CHECKSUM)
}

/// `header->build_id()`.
#[must_use]
pub fn build_id(tile: &[u8]) -> Option<u16> {
    // high 16 bits after the shift
    #[allow(clippy::cast_possible_truncation)]
    raw_checksum(tile).map(|c| (c >> TILE_HASH_BITS) as u16)
}

/// `header->tile_checksum()`.
#[must_use]
pub fn tile_checksum(tile: &[u8]) -> Option<u64> {
    raw_checksum(tile).map(|c| c & ((1u64 << TILE_HASH_BITS) - 1))
}

/// `header->graphid()` (46-bit value).
#[must_use]
pub fn graphid_value(tile: &[u8]) -> Option<u64> {
    if tile.len() < GRAPH_TILE_HEADER_SIZE {
        return None;
    }
    u64_at(tile, OFFSET_GRAPHID_WORD).map(|w| w & ((1u64 << 46) - 1))
}

/// `header->directededgecount()`.
#[must_use]
pub fn directededgecount(tile: &[u8]) -> Option<u32> {
    // 21-bit field
    #[allow(clippy::cast_possible_truncation)]
    u64_at(tile, OFFSET_COUNTS_WORD).map(|w| ((w >> 21) & 0x1f_ffff) as u32)
}

/// Writes the fields above into a zeroed 272-byte header; used to synthesize test tiles and by
/// writers that only need a structurally valid header.
#[must_use]
pub fn synth_header(
    graphid: u64,
    edge_count: u32,
    build_id: u16,
    tile_hash: u64,
    end_offset: u32,
) -> [u8; GRAPH_TILE_HEADER_SIZE] {
    let mut h = [0u8; GRAPH_TILE_HEADER_SIZE];
    h[OFFSET_GRAPHID_WORD..OFFSET_GRAPHID_WORD + 8]
        .copy_from_slice(&(graphid & ((1u64 << 46) - 1)).to_le_bytes());
    h[OFFSET_COUNTS_WORD..OFFSET_COUNTS_WORD + 8]
        .copy_from_slice(&((u64::from(edge_count) & 0x1f_ffff) << 21).to_le_bytes());
    let checksum =
        (u64::from(build_id) << TILE_HASH_BITS) | (tile_hash & ((1u64 << TILE_HASH_BITS) - 1));
    h[OFFSET_CHECKSUM..OFFSET_CHECKSUM + 8].copy_from_slice(&checksum.to_le_bytes());
    h[OFFSET_END_OFFSET..OFFSET_END_OFFSET + 4].copy_from_slice(&end_offset.to_le_bytes());
    h
}

/// Synthetic tile: header + `body_len` deterministic bytes, `end_offset` set to the total size.
#[must_use]
pub fn synth_tile(graphid: u64, edge_count: u32, build_id: u16, body_len: usize) -> Vec<u8> {
    let total = GRAPH_TILE_HEADER_SIZE + body_len;
    let total32 = u32::try_from(total).unwrap_or(u32::MAX);
    let mut v = synth_header(
        graphid,
        edge_count,
        build_id,
        graphid.wrapping_mul(0x9e37_79b9),
        total32,
    )
    .to_vec();
    // truncation intended: filler pattern
    #[allow(clippy::cast_possible_truncation)]
    v.extend((0..body_len).map(|i| (i as u64 ^ graphid) as u8));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_fields() {
        let t = synth_tile(0x1234_5678, 777, 0xbeef, 100);
        assert_eq!(end_offset(&t), Some(372));
        assert_eq!(build_id(&t), Some(0xbeef));
        assert_eq!(graphid_value(&t), Some(0x1234_5678));
        assert_eq!(directededgecount(&t), Some(777));
        assert_eq!(
            tile_checksum(&t),
            Some(0x1234_5678u64.wrapping_mul(0x9e37_79b9) & ((1 << 48) - 1))
        );
        assert_eq!(end_offset(&t[..100]), None);
    }
}
