//! A fast, non-cryptographic hasher for in-process maps keyed by ids or short strings. It is
//! not DoS resistant, so it is only for keys that do not come from request input in bulk.
//! Iteration order of maps using it is as arbitrary as with `RandomState`, so it can replace
//! `RandomState` wherever iteration order is not relied on.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

const K: u64 = 0x9e37_79b9_7f4a_7c15;

#[inline]
fn fold(x: u64) -> u64 {
    let m = u128::from(x) * u128::from(K);
    (m as u64) ^ ((m >> 64) as u64)
}

/// One folded 64x64->128 multiply per 8 input bytes.
#[derive(Debug, Default, Clone, Copy)]
pub struct FastHasher(u64);

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, rest) = bytes.as_chunks::<8>();
        for c in chunks {
            self.write_u64(u64::from_le_bytes(*c));
        }
        if !rest.is_empty() {
            let mut b = [0u8; 8];
            b[..rest.len()].copy_from_slice(rest);
            self.write_u64(u64::from_le_bytes(b) ^ ((rest.len() as u64) << 56));
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.write_u64(u64::from(i));
    }

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.write_u64(u64::from(i));
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write_u64(u64::from(i));
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = fold(self.0 ^ i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
}

pub type FastBuildHasher = BuildHasherDefault<FastHasher>;
pub type FastHashMap<K, V> = HashMap<K, V, FastBuildHasher>;
pub type FastHashSet<K> = HashSet<K, FastBuildHasher>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinct_ids_spread_over_low_bits() {
        // graph ids of one tile differ only in their high bits
        let mut low = HashSet::new();
        for id in 0u64..4096 {
            let mut h = FastHasher::default();
            h.write_u64((id << 25) | (756_425 << 3) | 2);
            low.insert(h.finish() & 0xfff);
        }
        assert!(low.len() > 2000, "{}", low.len());
    }

    #[test]
    fn strings_hash_by_content() {
        let mut m: FastHashMap<&str, u32> = FastHashMap::default();
        m.insert("edge.names", 1);
        m.insert("edge.name", 2);
        assert_eq!(m.get("edge.names"), Some(&1));
        assert_eq!(m.get("edge.name"), Some(&2));
        assert_eq!(m.get("edge.nam"), None);
    }
}
