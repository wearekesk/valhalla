//! Port of `test/hilbert.cc`.

use baldr::TileHierarchy;
use midgard::PointLL;
use mjolnir::hilbert::{K_HILBERT_STEPS, hilbert_index, hilbert_index_bits, tile_hilbert_index};

// Orders small enough to enumerate: 2x2 up to 256x256.
const K_ORDERS: [u32; 4] = [1, 2, 4, 8];

// The 2x2 base case is a U, where a Morton code would give a Z.
#[test]
fn hilbert_base_case() {
    assert_eq!(hilbert_index_bits(0, 0, 1), 0);
    assert_eq!(hilbert_index_bits(0, 1, 1), 1);
    assert_eq!(hilbert_index_bits(1, 1, 1), 2);
    assert_eq!(hilbert_index_bits(1, 0, 1), 3);
}

#[test]
fn hilbert_visits_every_position_once() {
    for bits in K_ORDERS {
        let side = 1u32 << bits;
        let mut positions = Vec::with_capacity((side * side) as usize);
        for x in 0..side {
            for y in 0..side {
                positions.push(hilbert_index_bits(x, y, bits));
            }
        }
        positions.sort_unstable();
        let len = positions.len();
        positions.dedup();
        assert_eq!(positions.len(), len, "duplicate position at 2^{bits}");
        assert_eq!(positions[0], 0);
        assert_eq!(*positions.last().unwrap(), side * side - 1);
    }
}

// The property the sort key relies on: consecutive positions are always grid neighbours.
#[test]
fn hilbert_is_continuous() {
    for bits in K_ORDERS {
        let side = 1u32 << bits;
        let mut positions = vec![(0u32, 0u32); (side * side) as usize];
        for x in 0..side {
            for y in 0..side {
                positions[hilbert_index_bits(x, y, bits) as usize] = (x, y);
            }
        }
        for i in 1..positions.len() {
            let step = (i64::from(positions[i].0) - i64::from(positions[i - 1].0)).abs()
                + (i64::from(positions[i].1) - i64::from(positions[i - 1].1)).abs();
            assert_eq!(step, 1, "curve of 2^{bits} jumps at position {i}");
        }
    }
}

// `Node::sort_key` is a u32, so the default order must fill it without overflowing.
#[test]
fn hilbert_fills_a_uint32() {
    assert_eq!(K_HILBERT_STEPS, 65536);
    assert_eq!(hilbert_index(0, 0), 0);
    assert_eq!(hilbert_index(K_HILBERT_STEPS - 1, 0), u32::MAX);
    assert_eq!(hilbert_index(0, K_HILBERT_STEPS - 1), 1_431_655_765);
    assert_eq!(
        hilbert_index(K_HILBERT_STEPS - 1, K_HILBERT_STEPS - 1),
        2_863_311_530
    );
}

#[test]
fn hilbert_tile_corners_and_clamping() {
    let tiling = &TileHierarchy::levels()[2].tiles;
    let tileid = tiling.tile_id(&PointLL::new(13.1, 55.6));
    let base = tiling.base(tileid);
    let size = f64::from(tiling.tile_size());

    assert_eq!(tile_hilbert_index(&base, tiling, tileid), 0);
    // Both borders clamp rather than wrapping or overflowing.
    assert_eq!(
        tile_hilbert_index(
            &PointLL::new(base.lng() - size, base.lat() - size),
            tiling,
            tileid
        ),
        0
    );
    assert_eq!(
        tile_hilbert_index(&PointLL::new(base.lng() + size, base.lat()), tiling, tileid),
        hilbert_index(K_HILBERT_STEPS - 1, 0)
    );

    // One quantization step in is one position along each axis.
    let step = size / f64::from(K_HILBERT_STEPS);
    assert_eq!(
        tile_hilbert_index(
            &PointLL::new(base.lng() + step, base.lat() + step),
            tiling,
            tileid
        ),
        hilbert_index(1, 1)
    );
}
