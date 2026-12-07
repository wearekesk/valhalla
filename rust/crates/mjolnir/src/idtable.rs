//! Port of `src/mjolnir/idtable.h`: a sparse bitset of OSM ids.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};

/// `UnorderedIdTable`: 64-id blocks keyed by `id / 64`.
///
/// The C++ map (`ankerl::unordered_dense::map`) iterates in insertion order, which decides the
/// record order of [`UnorderedIdTable::serialize`]; blocks are kept in that order here too.
#[derive(Debug, Clone, Default)]
pub struct UnorderedIdTable {
    keys: Vec<u64>,
    values: Vec<u64>,
    index: HashMap<u64, usize>,
}

impl UnorderedIdTable {
    /// `size_hint`: hint about the total number of ids.
    pub fn new(size_hint: u64) -> Self {
        let blocks = usize::try_from(size_hint / 64 + 1).unwrap_or(usize::MAX);
        Self {
            keys: Vec::new(),
            values: Vec::new(),
            index: HashMap::with_capacity(blocks.min(1 << 20)),
        }
    }

    fn block_mut(&mut self, idx: u64) -> &mut u64 {
        let slot = if let Some(&slot) = self.index.get(&idx) {
            slot
        } else {
            self.keys.push(idx);
            self.values.push(0);
            self.index.insert(idx, self.keys.len() - 1);
            self.keys.len() - 1
        };
        &mut self.values[slot]
    }

    /// Sets the OSM id as used.
    pub fn set(&mut self, id: u64) {
        *self.block_mut(id / 64) |= 1u64 << (id % 64);
    }

    /// Whether the OSM id is set.
    pub fn get(&self, id: u64) -> bool {
        self.index
            .get(&(id / 64))
            .is_some_and(|&slot| self.values[slot] & (1u64 << (id % 64)) != 0)
    }

    /// Writes the `(key, value)` u64 pairs, native endian, in insertion order.
    pub fn serialize(&self, file_name: &str) -> bool {
        let Ok(file) = File::create(file_name) else {
            return false;
        };
        let mut out = BufWriter::new(file);
        for (k, v) in self.keys.iter().zip(&self.values) {
            if out.write_all(&k.to_ne_bytes()).is_err() || out.write_all(&v.to_ne_bytes()).is_err()
            {
                return false;
            }
        }
        out.flush().is_ok()
    }

    /// Reads `(key, value)` pairs written by [`UnorderedIdTable::serialize`]; later pairs
    /// overwrite earlier ones with the same key.
    pub fn deserialize(&mut self, file_name: &str) -> bool {
        let Ok(file) = File::open(file_name) else {
            return false;
        };
        let Ok(len) = file.metadata().map(|m| m.len()) else {
            return false;
        };
        let mut entries = len / 16;
        let mut input = BufReader::new(file);
        let mut buf = [0u8; 16];
        while entries > 0 && input.read_exact(&mut buf).is_ok() {
            let key = u64::from_ne_bytes(buf[..8].try_into().unwrap_or_default());
            let value = u64::from_ne_bytes(buf[8..].try_into().unwrap_or_default());
            *self.block_mut(key) = value;
            entries -= 1;
        }
        true
    }
}

impl PartialEq for UnorderedIdTable {
    /// Map equality: the same blocks with the same bits, regardless of order.
    fn eq(&self, other: &Self) -> bool {
        self.keys.len() == other.keys.len()
            && self.keys.iter().zip(&self.values).all(|(k, v)| {
                other
                    .index
                    .get(k)
                    .is_some_and(|&slot| other.values[slot] == *v)
            })
    }
}

impl Eq for UnorderedIdTable {}
