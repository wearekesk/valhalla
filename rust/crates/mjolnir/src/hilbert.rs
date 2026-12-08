//! Port of `valhalla/mjolnir/hilbert.h`: Hilbert-curve positions used as node sort keys.

use midgard::{PointLL, Tiles};

/// `kHilbertBits`: bits each axis is quantized to (16 fills a `u32` index).
pub const K_HILBERT_BITS: u32 = 16;
/// `kHilbertSteps`.
pub const K_HILBERT_STEPS: u32 = 1 << K_HILBERT_BITS;

/// `HilbertIndex(x, y, bits)`: position of (x, y) along a Hilbert curve filling a `2^bits` square.
pub fn hilbert_index_bits(mut x: u32, mut y: u32, bits: u32) -> u32 {
    let side = 1u32 << bits;
    let mut d = 0u32;
    let mut s = side >> 1;
    while s > 0 {
        let rx = u32::from(x & s != 0);
        let ry = u32::from(y & s != 0);
        // positions covered by the preceding quadrants (wraps like the C++ unsigned math)
        d = d.wrapping_add(s.wrapping_mul(s).wrapping_mul((3 * rx) ^ ry));
        if ry == 0 {
            if rx == 1 {
                x = side.wrapping_sub(1).wrapping_sub(x);
                y = side.wrapping_sub(1).wrapping_sub(y);
            }
            std::mem::swap(&mut x, &mut y);
        }
        s >>= 1;
    }
    d
}

/// `HilbertIndex(x, y)` with the default [`K_HILBERT_BITS`].
pub fn hilbert_index(x: u32, y: u32) -> u32 {
    hilbert_index_bits(x, y, K_HILBERT_BITS)
}

/// `TileHilbertIndex`: position of a point along a Hilbert curve filling the tile it falls in.
pub fn tile_hilbert_index(ll: &PointLL, tiling: &Tiles<PointLL>, tileid: i32) -> u32 {
    let base = tiling.base(tileid);
    let step = f64::from(tiling.tile_size()) / f64::from(K_HILBERT_STEPS);
    let quantize = |offset: f64| -> u32 {
        let steps = offset / step;
        if steps <= 0.0 {
            return 0;
        }
        if steps >= f64::from(K_HILBERT_STEPS - 1) {
            K_HILBERT_STEPS - 1
        } else {
            steps as u32
        }
    };
    hilbert_index(
        quantize(ll.lng() - base.lng()),
        quantize(ll.lat() - base.lat()),
    )
}
