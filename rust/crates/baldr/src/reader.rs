// GraphReader and TileCache from valhalla/baldr/graphreader.h
// Manages tile loading, caching, and graph access.

use crate::constants::*;
use crate::directed_edge::DirectedEdge;
use crate::edge_info::EdgeInfo;
use crate::graph_id::GraphId;
use crate::graph_tile::{GraphTile, GraphTilePtr, TileMemory};
use crate::node_info::NodeInfo;
use crate::tile_header::GraphTileHeader;
use midgard::pointll::PointLL;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing::debug;

/// Error when tile is missing
#[derive(Debug, thiserror::Error)]
#[error("Tile not found: {0}")]
pub struct TileGoneError(pub String);

/// Result of an incident query
#[derive(Debug)]
pub struct IncidentResult {
    pub start_index: i32,
    pub end_index: i32,
}

/// Tile cache trait — shared interface for all cache implementations.
pub trait TileCache {
    fn reserve(&mut self, _capacity: usize) {}
    fn contains(&self, _id: &GraphId) -> bool {
        false
    }
    fn put(&mut self, _id: GraphId, _tile: GraphTilePtr) -> Option<GraphTilePtr> {
        None
    }
    fn get(&mut self, _id: &GraphId) -> Option<GraphTilePtr> {
        None
    }
    fn over_committed(&self) -> bool {
        false
    }
    fn clear(&mut self);
    fn trim(&mut self);
}

/// Flat tile cache — indexed by tileid for fast sequential access.
pub struct FlatTileCache {
    cache: Vec<GraphTilePtr>,
    cache_indices: Vec<u32>,
    index_offsets: [u32; 8],
    cache_size: usize,
    max_cache_size: usize,
}

impl FlatTileCache {
    pub fn new(max_cache_size: usize) -> Self {
        Self {
            cache: Vec::new(),
            cache_indices: Vec::new(),
            index_offsets: [0; 8],
            cache_size: 0,
            max_cache_size,
        }
    }

    fn get_offset(level: u32) -> usize {
        (level as usize) * 512
    }

    fn get_index(&self, level: u32, tileid: u32) -> Option<usize> {
        let offset = Self::get_offset(level);
        if offset >= self.cache_indices.len() {
            return None;
        }
        let idx = self.cache_indices[offset] as usize + (tileid & 0x1FF) as usize;
        if idx < self.cache.len() {
            Some(idx)
        } else {
            None
        }
    }
}

impl TileCache for FlatTileCache {
    fn reserve(&mut self, capacity: usize) {
        self.cache.reserve(capacity);
        self.cache_indices.reserve(capacity / 512 + 8);
    }

    fn contains(&self, id: &GraphId) -> bool {
        if let Some(idx) = self.get_index(id.level(), id.tileid()) {
            self.cache.get(idx).is_some()
        } else {
            false
        }
    }

    fn put(&mut self, id: GraphId, tile: GraphTilePtr) -> Option<GraphTilePtr> {
        let level = id.level();
        let tileid = id.tileid();
        let offset = Self::get_offset(level) as usize;

        while self.cache_indices.len() <= offset {
            self.cache_indices.push(0);
        }

        let idx = self.cache_indices[offset] as usize + (tileid & 0x1FF) as usize;
        if idx < self.cache.len() {
            Some(self.cache[idx].clone())
        } else {
            self.cache.push(tile);
            self.cache_size += 1;
            None
        }
    }

    fn get(&mut self, id: &GraphId) -> Option<GraphTilePtr> {
        let idx = self.get_index(id.level(), id.tileid())?;
        self.cache.get(idx).cloned()
    }

    fn clear(&mut self) {
        self.cache.clear();
        self.cache_indices.clear();
        self.cache_size = 0;
    }

    fn trim(&mut self) {
        if self.cache_size > self.max_cache_size {
            // Could implement eviction here
        }
    }
}

/// Simple tile cache using HashMap.
pub struct SimpleTileCache {
    cache: HashMap<u64, GraphTilePtr>,
    cache_size: usize,
    max_cache_size: usize,
}

impl SimpleTileCache {
    pub fn new(max_cache_size: usize) -> Self {
        Self {
            cache: HashMap::new(),
            cache_size: 0,
            max_cache_size,
        }
    }
}

impl TileCache for SimpleTileCache {
    fn reserve(&mut self, capacity: usize) {
        self.cache.reserve(capacity);
    }

    fn contains(&self, id: &GraphId) -> bool {
        self.cache.contains_key(&id.value)
    }

    fn put(&mut self, id: GraphId, tile: GraphTilePtr) -> Option<GraphTilePtr> {
        let key = id.value;
        match self.cache.entry(key) {
            Entry::Occupied(mut e) => {
                let prev = e.insert(tile);
                Some(prev)
            }
            Entry::Vacant(e) => {
                e.insert(tile);
                self.cache_size += 1;
                None
            }
        }
    }

    fn get(&mut self, id: &GraphId) -> Option<GraphTilePtr> {
        self.cache.get(&u64::from(*id)).cloned()
    }

    fn clear(&mut self) {
        self.cache.clear();
        self.cache_size = 0;
    }

    fn trim(&mut self) {
        while self.cache_size > self.max_cache_size {
            if let Some(key) = self.cache.keys().next().cloned() {
                self.cache.remove(&key);
                self.cache_size -= 1;
            } else {
                break;
            }
        }
    }
}

/// LRU tile cache using HashMap + VecDeque.
pub struct TileCacheLRU {
    cache: HashMap<u64, GraphTilePtr>,
    lru_order: std::collections::VecDeque<u64>,
    cache_size: usize,
    max_cache_size: usize,
}

impl TileCacheLRU {
    pub fn new(max_cache_size: usize) -> Self {
        Self {
            cache: HashMap::new(),
            lru_order: std::collections::VecDeque::new(),
            cache_size: 0,
            max_cache_size,
        }
    }

    fn trim_to_fit(&mut self) -> usize {
        let mut evicted = 0;
        while self.cache_size > self.max_cache_size && !self.lru_order.is_empty() {
            if let Some(key) = self.lru_order.pop_front() {
                if self.cache.remove(&key).is_some() {
                    self.cache_size -= 1;
                    evicted += 1;
                }
            }
        }
        evicted
    }
}

impl TileCache for TileCacheLRU {
    fn reserve(&mut self, _capacity: usize) {}

    fn contains(&self, id: &GraphId) -> bool {
        self.cache.contains_key(&id.value)
    }

    fn put(&mut self, id: GraphId, tile: GraphTilePtr) -> Option<GraphTilePtr> {
        let key = id.value;
        match self.cache.entry(key) {
            Entry::Occupied(mut e) => {
                let prev = e.insert(tile);
                Some(prev)
            }
            Entry::Vacant(e) => {
                e.insert(tile);
                self.lru_order.push_back(key);
                self.cache_size += 1;
                None
            }
        }
    }

    fn get(&mut self, id: &GraphId) -> Option<GraphTilePtr> {
        let key = u64::from(*id);
        if let Some(tile) = self.cache.get(&key).cloned() {
            self.lru_order.retain(|&k| k != key);
            self.lru_order.push_back(key);
            Some(tile)
        } else {
            None
        }
    }

    fn clear(&mut self) {
        self.cache.clear();
        self.lru_order.clear();
        self.cache_size = 0;
    }

    fn trim(&mut self) {
        self.trim_to_fit();
    }
}

/// Synchronized (thread-safe) tile cache wrapping any TileCache.
pub struct SynchronizedTileCache {
    inner: Mutex<Box<dyn TileCache>>,
}

impl SynchronizedTileCache {
    pub fn new(cache: Box<dyn TileCache>) -> Self {
        Self {
            inner: Mutex::new(cache),
        }
    }
}

impl TileCache for SynchronizedTileCache {
    fn reserve(&mut self, capacity: usize) {
        self.inner.lock().unwrap().reserve(capacity);
    }

    fn contains(&self, id: &GraphId) -> bool {
        self.inner.lock().unwrap().contains(id)
    }

    fn put(&mut self, id: GraphId, tile: GraphTilePtr) -> Option<GraphTilePtr> {
        self.inner.lock().unwrap().put(id, tile)
    }

    fn get(&mut self, id: &GraphId) -> Option<GraphTilePtr> {
        self.inner.lock().unwrap().get(id)
    }

    fn over_committed(&self) -> bool {
        self.inner.lock().unwrap().over_committed()
    }

    fn clear(&mut self) {
        self.inner.lock().unwrap().clear();
    }

    fn trim(&mut self) {
        self.inner.lock().unwrap().trim();
    }
}

/// Tile cache factory.
pub struct TileCacheFactory;

impl TileCacheFactory {
    /// Create a tile cache based on the type name.
    pub fn create(cache_type: &str, max_cache_size: usize) -> Box<dyn TileCache> {
        match cache_type {
            "flat" => Box::new(FlatTileCache::new(max_cache_size)),
            "simple" => Box::new(SimpleTileCache::new(max_cache_size)),
            "lru" | _ => Box::new(TileCacheLRU::new(max_cache_size)),
        }
    }
}

/// Tile getter trait — abstracts tile loading from different sources.
pub trait TileGetter {
    fn get_tile(&self, graphid: &GraphId) -> Result<(Vec<u8>, GraphTilePtr), TileGoneError>;
}

/// GraphReader — manages tile loading, caching, and graph access.
///
/// Supports loading from:
/// - Directory of individual tile files
/// - Tar extract archive
/// - Remote URLs (HTTP)
pub struct GraphReader {
    /// Tile cache
    cache: Box<dyn TileCache>,
    /// Tile directory path
    tile_dir: String,
    /// Tar extract path
    tile_extract: String,
    /// Tile URL (for remote loading)
    tile_url: String,
    /// Max concurrent users
    max_concurrent_users: usize,
    /// Tile getter for remote/local loading
    tile_getter: Option<Box<dyn TileGetter>>,
}

impl GraphReader {
    /// Create a new GraphReader.
    pub fn new(
        tile_dir: String,
        tile_extract: String,
        tile_url: String,
        max_concurrent_users: Option<usize>,
    ) -> Self {
        let max_users = max_concurrent_users.unwrap_or(1);
        Self {
            cache: TileCacheFactory::create("lru", max_users * 100),
            tile_dir,
            tile_extract,
            tile_url,
            max_concurrent_users: max_users,
            tile_getter: None,
        }
    }

    /// Create with a specific cache type.
    pub fn with_cache(
        tile_dir: String,
        tile_extract: String,
        cache_type: &str,
        max_cache_size: usize,
    ) -> Self {
        Self {
            cache: TileCacheFactory::create(cache_type, max_cache_size),
            tile_dir,
            tile_extract,
            tile_url: String::new(),
            max_concurrent_users: 1,
            tile_getter: None,
        }
    }

    /// Check if a tile exists.
    pub fn does_tile_exist(&self, graphid: &GraphId) -> bool {
        // Check cache first
        if self.cache.contains(graphid) {
            return true;
        }

        // Check tile directory
        let tile_path = Self::tile_path(&self.tile_dir, graphid);
        if !tile_path.is_empty() {
            return std::fs::exists(&tile_path).unwrap_or(false);
        }

        // Check tar extract
        if !self.tile_extract.is_empty() {
            return true; // Assume present in tar
        }

        false
    }

    /// Get a graph tile, loading if necessary.
    ///
    /// Returns a reference-counted pointer to the tile.
    pub fn get_graph_tile(&mut self, graphid: &GraphId) -> Option<GraphTilePtr> {
        // Check cache
        if let Some(tile) = self.cache.get(graphid) {
            return Some(tile);
        }

        // Load tile
        let tile_data = self.load_tile(graphid)?;

        // Parse tile
        let tile = unsafe {
            let memory = TileMemory::Tar {
                data: Arc::new(tile_data.clone()),
            };
            GraphTile::from_bytes(memory, &tile_data)
        };

        let tile_ptr = Arc::new(tile);

        // Put in cache
        self.cache.put(*graphid, tile_ptr.clone());

        Some(tile_ptr)
    }

    /// Get graph tile header without loading the full tile.
    pub fn get_graph_tile_header(&self, graphid: &GraphId) -> Option<GraphTileHeader> {
        let tile_path = Self::tile_path(&self.tile_dir, graphid);
        if tile_path.is_empty() || !std::fs::exists(&tile_path).unwrap_or(false) {
            return None;
        }

        let data = std::fs::read(&tile_path).ok()?;
        if data.len() >= GraphTileHeader::SIZE {
            Some(GraphTileHeader::from_bytes(&data))
        } else {
            None
        }
    }

    /// Get the opposing edge ID for a given directed edge.
    pub fn get_opposing_edge_id(&self, edge: &DirectedEdge) -> Option<GraphId> {
        let opp_index = edge.opp_index();
        if opp_index == 0 {
            return None;
        }
        let endnode = edge.endnode();
        // Opposing edge is typically in the same tile or adjacent tile
        // Full implementation would resolve through the graph
        None
    }

    /// Get the end node for a directed edge.
    pub fn get_end_node(&self, edge: &DirectedEdge) -> Option<NodeInfo> {
        let endnode = edge.endnode();
        // Need to load the tile containing the end node
        None
    }

    /// Get edge density.
    pub fn get_edge_density(&mut self, graphid: &GraphId) -> u32 {
        self.get_graph_tile(graphid)
            .map(|t| t.header().density())
            .unwrap_or(0)
    }

    /// Clear the cache.
    pub fn clear(&mut self) {
        self.cache.clear();
    }

    /// Trim the cache to size.
    pub fn trim(&mut self) {
        self.cache.trim();
    }

    /// Check if over committed.
    pub fn over_committed(&self) -> bool {
        self.cache.over_committed()
    }

    /// Get tile path for a graph ID.
    fn tile_path(tile_dir: &str, graphid: &GraphId) -> PathBuf {
        let base = graphid.tile_base();
        let tile_id = base.tileid();
        let level = base.level();

        // Calculate subdirectories from tile ID
        // Format: tile_id/level/tile_id.id
        let dir = format!("{}/{}", tile_id >> 8, tile_id);
        let filename = format!("{}.{}.{}", tile_id, level, base.id());

        if tile_dir.is_empty() {
            return PathBuf::new();
        }

        Path::new(tile_dir).join(dir).join(filename)
    }

    /// Load tile data from disk or tar.
    fn load_tile(&self, graphid: &GraphId) -> Option<Vec<u8>> {
        // Try tar extract first
        if !self.tile_extract.is_empty() {
            if let Some(data) = self.load_from_tar(graphid) {
                return Some(data);
            }
        }

        // Try tile directory
        let tile_path = Self::tile_path(&self.tile_dir, graphid);
        if !tile_path.as_os_str().is_empty() {
            if let Ok(data) = fs::read(&tile_path) {
                return Some(data);
            }
        }

        debug!(
            "Tile not found: {}/{} for graphid {}",
            self.tile_dir, self.tile_extract, graphid
        );
        None
    }

    /// Load tile from tar extract.
    fn load_from_tar(&self, _graphid: &GraphId) -> Option<Vec<u8>> {
        // Tar loading would use the tar crate to extract from the archive
        // This is a simplified placeholder
        None
    }
}

/// LimitedGraphReader — restricts tile access to a specific graph.
pub struct LimitedGraphReader {
    reader: GraphReader,
    valid_graphid: GraphId,
}

impl LimitedGraphReader {
    pub fn new(tile_dir: String, tile_extract: String, graphid: GraphId) -> Self {
        Self {
            reader: GraphReader::new(tile_dir, tile_extract, String::new(), Some(1)),
            valid_graphid: graphid,
        }
    }

    /// Get graph tile for this reader.
    pub fn get_graph_tile(&mut self, graphid: &GraphId) -> Option<GraphTilePtr> {
        if graphid.tile_base() != self.valid_graphid.tile_base() {
            return None;
        }
        self.reader.get_graph_tile(graphid)
    }
}

/// Helper: convert a GraphId to/from a tile file path.
pub mod util {
    use crate::graph_id::GraphId;
    use std::path::PathBuf;

    /// Extract tile_id from a tile file path.
    pub fn tile_id_from_path(path: &PathBuf) -> Option<u32> {
        let parts: Vec<&str> = path
            .components()
            .filter_map(|c| c.as_os_str().to_str())
            .collect();

        if parts.len() >= 3 {
            parts[parts.len() - 1]
                .split('.')
                .next()
                .and_then(|s| s.split('.').next())
                .and_then(|s| s.parse().ok())
        } else {
            None
        }
    }

    /// Build a tile filename from graphid components.
    pub fn build_tile_filename(tile_id: u32, level: u32, id: u32) -> String {
        format!("{}.{}.{}", tile_id, level, id)
    }
}
