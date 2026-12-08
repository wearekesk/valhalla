//! Request-scoped tile handles.
//!
//! The reader is shared by all service threads, so every tile it hands out is an `Arc` clone and
//! every drop a decrement on a refcount those threads contend for. C++ gives each worker its own
//! reader, so its `graph_tile_ptr` counts stay thread local. A search that keeps its tiles in a
//! [`TileCursor`] moves them in and out instead, and pays the shared refcount once per tile.

use baldr::GraphId;
use baldr::graph_reader::GraphTilePtr;

use crate::reader::GraphReader;

const SLOTS: usize = 16;

/// A small direct-mapped set of tiles a search holds between lookups. Holding a tile keeps it
/// alive past a cache trim, like a C++ `graph_tile_ptr`; owners drop it with [`TileCursor::clear`]
/// at the end of the request.
#[derive(Default)]
pub struct TileCursor {
    slots: [Option<GraphTilePtr>; SLOTS],
}

impl std::fmt::Debug for TileCursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.slots.iter().flatten().map(|t| t.id()))
            .finish()
    }
}

impl TileCursor {
    #[inline]
    fn slot(id: GraphId) -> usize {
        // north/south neighbours differ by a row of tiles, so the tile value is mixed first
        (u64::from(id.tile_value()).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 60) as usize
    }

    /// The tile of `graphid` as [`GraphReader::get_graph_tile`] returns it, moved out of the
    /// cursor when it holds that tile. Hand it back with [`TileCursor::put`].
    #[inline]
    pub fn take(&mut self, reader: &GraphReader, graphid: GraphId) -> Option<GraphTilePtr> {
        let slot = &mut self.slots[Self::slot(graphid)];
        if slot.as_ref().is_some_and(|t| t.id() == graphid.tile_base()) {
            return slot.take();
        }
        reader.get_graph_tile(graphid)
    }

    /// Keeps `tile` for later lookups, replacing the tile held in its slot.
    #[inline]
    pub fn put(&mut self, tile: GraphTilePtr) {
        let slot = Self::slot(tile.id());
        self.slots[slot] = Some(tile);
    }

    /// Drops every held tile.
    pub fn clear(&mut self) {
        self.slots = Default::default();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn slots_spread_neighbouring_tiles() {
        // a level 2 tile, its east neighbour and its north neighbour (1440 columns)
        let t = GraphId::new(818_660, 2, 0);
        let e = GraphId::new(818_661, 2, 0);
        let n = GraphId::new(818_660 + 1440, 2, 0);
        let up = GraphId::new(51_305, 1, 0);
        let s = [t, e, n, up].map(TileCursor::slot);
        for i in 0..s.len() {
            for j in i + 1..s.len() {
                assert_ne!(s[i], s[j], "{i} and {j} share a slot");
            }
        }
    }

    #[test]
    fn take_moves_the_held_tile() {
        let Ok(fixtures) = std::env::var("VALHALLA_FIXTURES_DIR") else {
            return;
        };
        let tiles = std::path::Path::new(&fixtures).join("test/data/utrecht_tiles");
        if !tiles.exists() {
            return;
        }
        let reader = GraphReader::from_json(&serde_json::json!({
            "tile_dir": tiles.to_str().unwrap(),
        }))
        .unwrap();
        let id = GraphId::new(818_660, 2, 5);
        let mut cursor = TileCursor::default();
        let tile = cursor.take(&reader, id).unwrap();
        let count = Arc::strong_count(&tile);
        cursor.put(tile);
        let again = cursor.take(&reader, id).unwrap();
        assert_eq!(Arc::strong_count(&again), count);
        assert_eq!(again.id(), id.tile_base());
        // the slot is empty while the tile is out, so a second lookup goes to the reader
        let other = cursor.take(&reader, id).unwrap();
        assert!(Arc::ptr_eq(&again, &other));
        assert_eq!(Arc::strong_count(&again), count + 1);
        cursor.put(again);
        cursor.clear();
        assert_eq!(Arc::strong_count(&other), count);
    }
}
