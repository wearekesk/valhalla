//! Validate-before-cache (`GraphTile::Initialize`: header present, `end_offset == size`), gzip
//! inflation (`GraphTile::DecompressTile`) and 8-byte alignment of tile buffers.

use std::io::Read;

use bytes::Bytes;

use crate::header;
use crate::provisional::{StoreError, TileBytes};

/// 8-byte aligned owned buffer so bytemuck casts over tile bytes are always legal.
struct AlignedBuf {
    words: Vec<u64>,
    len: usize,
}

impl AsRef<[u8]> for AlignedBuf {
    fn as_ref(&self) -> &[u8] {
        let bytes: &[u8] = bytemuck_cast(&self.words);
        &bytes[..self.len]
    }
}

fn bytemuck_cast(words: &[u64]) -> &[u8] {
    // SAFETY: u64 has no padding and any byte pattern is a valid u8; length is scaled by 8.
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), words.len() * 8) }
}

/// Copies `data` into an 8-byte aligned buffer.
#[must_use]
pub fn aligned(data: &[u8]) -> TileBytes {
    let mut words = vec![0u64; data.len().div_ceil(8)];
    // SAFETY: same reinterpretation as `bytemuck_cast`, mutable.
    let dst =
        unsafe { std::slice::from_raw_parts_mut(words.as_mut_ptr().cast::<u8>(), words.len() * 8) };
    dst[..data.len()].copy_from_slice(data);
    Bytes::from_owner(AlignedBuf {
        words,
        len: data.len(),
    })
}

/// Returns `b` unchanged when it is 8-byte aligned, otherwise an aligned copy.
#[must_use]
pub fn ensure_aligned(b: TileBytes) -> TileBytes {
    if b.as_ptr().align_offset(8) == 0 {
        b
    } else {
        aligned(&b)
    }
}

#[must_use]
pub fn is_gzip(data: &[u8]) -> bool {
    data.len() >= 2 && data[0] == 0x1f && data[1] == 0x8b
}

/// Inflates a gzip (or zlib) stream into an aligned buffer.
///
/// # Errors
/// `Integrity` when the stream is not valid gzip/zlib.
pub fn gunzip(data: &[u8]) -> Result<TileBytes, StoreError> {
    let mut out = Vec::with_capacity(data.len() * 7 / 2);
    let res = if is_gzip(data) {
        flate2::read::MultiGzDecoder::new(data).read_to_end(&mut out)
    } else {
        flate2::read::ZlibDecoder::new(data).read_to_end(&mut out)
    };
    res.map_err(|e| StoreError::Integrity(format!("failed to gunzip tile: {e}")))?;
    Ok(aligned(&out))
}

/// `GraphTile::Initialize` checks: at least a header and `end_offset == len`.
///
/// # Errors
/// `Integrity` describing the mismatch.
pub fn validate_graph_tile(tile: &[u8]) -> Result<(), StoreError> {
    if tile.len() < header::GRAPH_TILE_HEADER_SIZE {
        return Err(StoreError::Integrity(format!(
            "Invalid tile data size = {}. Tile file might me corrupted",
            tile.len()
        )));
    }
    let end = header::end_offset(tile).unwrap_or(0);
    if end as usize != tile.len() {
        return Err(StoreError::Integrity(format!(
            "Mismatch in end offset = {end} vs raw tile data size = {}. Tile file might me corrupted",
            tile.len()
        )));
    }
    Ok(())
}

/// Turns a downloaded body into validated, aligned tile bytes: inflates gzip bodies, then checks
/// the header.
///
/// # Errors
/// `Integrity` when inflation or validation fails.
pub fn decode_graph_tile(body: TileBytes) -> Result<TileBytes, StoreError> {
    let tile = if is_gzip(&body) {
        gunzip(&body)?
    } else {
        ensure_aligned(body)
    };
    validate_graph_tile(&tile)?;
    Ok(tile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn unaligned_input_is_copied_aligned() {
        let raw = vec![7u8; 41];
        let b = Bytes::from(raw).slice(1..);
        let a = ensure_aligned(b.clone());
        assert_eq!(a.as_ptr().align_offset(8), 0);
        assert_eq!(&a[..], &b[..]);
    }

    #[test]
    fn gzip_round_trip_and_validation() {
        let tile = header::synth_tile(5, 1, 2, 64);
        let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(&tile).unwrap();
        let gz = enc.finish().unwrap();
        let out = decode_graph_tile(Bytes::from(gz)).unwrap();
        assert_eq!(&out[..], &tile[..]);
        assert!(decode_graph_tile(Bytes::from_static(b"<html>error</html>")).is_err());
        let mut short = tile.clone();
        short.pop();
        assert!(validate_graph_tile(&short).is_err());
        assert!(gunzip(&[0x1f, 0x8b, 0, 1, 2]).is_err());
    }
}
