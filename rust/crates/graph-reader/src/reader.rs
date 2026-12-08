//! `baldr::GraphReader` (`valhalla/baldr/graphreader.h`, `src/baldr/graphreader.cc`): one shared,
//! thread-safe reader per process over a [`TileSource`], with the C++ tile cache semantics and
//! every graph traversal helper of the header.
//!
//! The C++ `graph_tile_ptr& tile` in/out parameters are `&mut Option<GraphTilePtr>`: on input a
//! tile the caller already holds (reused when it is the right one), on output the tile of the
//! returned object. Edges and nodes are returned by value (they are small `Pod` copies).

use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::Arc;

use baldr::edge_info::EdgeInfo;
use baldr::edge_tracker::EdgeTracker;
use baldr::graph_reader::{GraphTilePtr, LimitedGraphReader, TileEdge};
use baldr::graph_tile::align_bytes;
use baldr::{
    DirectedEdge, GraphId, GraphTile, GraphTileHeader, NodeInfo, TileHierarchy, TrafficTile,
};
use midgard::{AABB2, PointLL};
use tile_store::cache::TileCache;
use tile_store::config::{Interrupt, MjolnirStorageConfig, Resolved, ResolvedStore};
use tile_store::{StoreError, TileKey, TileSource};
use tracing::{debug, error, warn};

use crate::error::{ReaderError, record};
use crate::incidents::{IncidentWatcher, IncidentsTile};
use crate::shortcut_recovery::ShortcutRecovery;

/// `AVERAGE_MM_TILE_SIZE`: what a tile of the mmap'd extract counts for in the cache.
pub const AVERAGE_MM_TILE_SIZE: usize = 1024;

/// `IncidentResult`: the incidents of one edge are `tile.locations[start_index..end_index]`.
#[derive(Debug, Clone, Default)]
pub struct IncidentResult {
    pub tile: Option<Arc<IncidentsTile>>,
    pub start_index: usize,
    pub end_index: usize,
}

/// `baldr::GraphReader`.
pub struct GraphReader {
    store: ResolvedStore,
    cache: TileCache<GraphTilePtr>,
    tile_dir: String,
    tile_url: String,
    tile_extract: String,
    max_concurrent_users: usize,
    incidents: Option<Arc<IncidentWatcher>>,
    shortcuts: Option<Arc<ShortcutRecovery>>,
}

impl std::fmt::Debug for GraphReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GraphReader")
            .field("store", &self.store)
            .field("cache", &self.cache)
            .finish_non_exhaustive()
    }
}

impl LimitedGraphReader for GraphReader {
    fn get_graph_tile(&self, graphid: GraphId) -> Option<GraphTilePtr> {
        Self::get_graph_tile(self, graphid)
    }
}

impl GraphReader {
    /// `GraphReader(pt)`: `mjolnir` is the `mjolnir` config section. Resolves the tile source
    /// (`tile_extract`, then `tile_store`, then `tile_dir` / `tile_url`), starts the incident
    /// watcher when `incident_log` / `incident_dir` is set and fills the shortcut cache when
    /// `shortcut_caching` is true.
    ///
    /// # Errors
    /// Remote setup failures, an `id.txt` naming another URL, a bad `tile_store`, or an incident
    /// watcher that does not initialize within `incident_max_loading_latency`.
    pub fn new(mjolnir: &config::Config) -> Result<Self, ReaderError> {
        let cfg = MjolnirStorageConfig::from_json(mjolnir.as_value())?;
        let store = tile_store::config::resolve(&cfg, &tile_store::blocking::IoRuntime::shared())?;
        Self::with_store(mjolnir, store)
    }

    /// [`GraphReader::new`] over a JSON `mjolnir` section.
    ///
    /// # Errors
    /// See [`GraphReader::new`]; also a section that is not a JSON object.
    pub fn from_json(mjolnir: &serde_json::Value) -> Result<Self, ReaderError> {
        Self::new(&config::Config::from_value(mjolnir.clone())?)
    }

    /// A reader over an already resolved store (the C++ constructor's injected `tile_getter`).
    /// Every other `mjolnir` key is read from `mjolnir`.
    ///
    /// # Errors
    /// The incident watcher fails to initialize.
    pub fn with_store(mjolnir: &config::Config, store: ResolvedStore) -> Result<Self, ReaderError> {
        let is_extract = store.resolved == Resolved::Extract;
        let tile_extract = store
            .extract_path
            .as_ref()
            .filter(|_| is_extract)
            .map_or_else(String::new, |p| p.display().to_string());
        let tile_dir = if is_extract {
            String::new()
        } else {
            mjolnir.get_or("tile_dir", String::new())
        };
        let reader = Self {
            cache: TileCache::new(store.cache),
            store,
            tile_dir,
            tile_url: mjolnir.get_or("tile_url", String::new()),
            tile_extract,
            max_concurrent_users: mjolnir.get_or("max_concurrent_reader_users", 1usize),
            incidents: None,
            shortcuts: None,
        };
        let enable_incidents = !mjolnir.get_or("incident_log", String::new()).is_empty()
            || !mjolnir.get_or("incident_dir", String::new()).is_empty();
        let mut reader = if enable_incidents {
            let tileset: HashSet<GraphId> = if is_extract {
                reader.get_tile_set().into_iter().collect()
            } else {
                HashSet::new()
            };
            Self {
                incidents: Some(Arc::new(IncidentWatcher::start(mjolnir, tileset)?)),
                ..reader
            }
        } else {
            reader
        };
        if mjolnir.get_or("shortcut_caching", false) {
            reader.shortcuts = Some(Arc::new(ShortcutRecovery::new(Some(&reader))));
        }
        Ok(reader)
    }

    /// A reader with a tile cache of its own over the same tiles, for one more service worker.
    /// The incident watcher and the shortcut recovery cache are shared, as the C++ process-wide
    /// singletons are. A tile extract or directory source is shared too; a remote source is
    /// resolved again from `mjolnir` so that each reader has its own transfer pool, as each C++
    /// worker does.
    ///
    /// # Errors
    /// See [`GraphReader::new`].
    pub fn sibling(&self, mjolnir: &config::Config) -> Result<Self, ReaderError> {
        let store = match self.store.resolved {
            Resolved::Extract | Resolved::Dir | Resolved::Nothing => self.store.clone(),
            Resolved::ObjectStore | Resolved::Url | Resolved::DirAndUrl => {
                let cfg = MjolnirStorageConfig::from_json(mjolnir.as_value())?;
                tile_store::config::resolve(&cfg, &tile_store::blocking::IoRuntime::shared())?
            }
        };
        Ok(Self {
            cache: TileCache::new(store.cache),
            store,
            tile_dir: self.tile_dir.clone(),
            tile_url: self.tile_url.clone(),
            tile_extract: self.tile_extract.clone(),
            max_concurrent_users: self.max_concurrent_users,
            incidents: self.incidents.clone(),
            shortcuts: self.shortcuts.clone(),
        })
    }

    /// A reader over any tile source with the default cache, as tools and tests inject one.
    ///
    /// # Errors
    /// See [`GraphReader::with_store`].
    pub fn with_source(
        mjolnir: &config::Config,
        source: Arc<dyn TileSource>,
    ) -> Result<Self, ReaderError> {
        let cfg = MjolnirStorageConfig::from_json(mjolnir.as_value())?;
        Self::with_store(
            mjolnir,
            ResolvedStore::from_source(source, Resolved::Dir, cfg.cache),
        )
    }

    /// The resolved storage backend.
    #[must_use]
    pub fn store(&self) -> &ResolvedStore {
        &self.store
    }

    /// The tile source.
    #[must_use]
    pub fn source(&self) -> &Arc<dyn TileSource> {
        &self.store.source
    }

    /// The tile cache.
    #[must_use]
    pub fn cache(&self) -> &TileCache<GraphTilePtr> {
        &self.cache
    }

    /// `SetInterrupt`: checked by in-flight remote transfers, which abort when it returns true.
    pub fn set_interrupt(&self, interrupt: Option<Interrupt>) {
        self.store.set_interrupt(interrupt);
    }

    /// `DoesTileExist`: the extract index or tile directory, and (unlike C++) any remote index
    /// that knows its tiles.
    #[must_use]
    pub fn does_tile_exist(&self, graphid: GraphId) -> bool {
        if !graphid.is_valid() || graphid.level() > u32::from(TileHierarchy::get_max_level()) {
            return false;
        }
        let base = graphid.tile_base();
        if self.store.resolved != Resolved::Extract && self.cache.contains(base) {
            return true;
        }
        self.store
            .source
            .contains(TileKey::Graph(base))
            .unwrap_or(false)
    }

    /// `HasLiveTraffic`: a traffic extract with usable tiles is attached.
    #[must_use]
    pub fn has_live_traffic(&self) -> bool {
        self.store.has_traffic
    }

    fn is_remote(&self) -> bool {
        matches!(
            self.store.resolved,
            Resolved::Url | Resolved::DirAndUrl | Resolved::ObjectStore
        )
    }

    fn load_tile(&self, base: GraphId) -> Result<Option<GraphTilePtr>, StoreError> {
        match self.store.source.get(TileKey::Graph(base))? {
            Some(bytes) => self.build_tile(base, bytes).map(Some),
            None => Ok(None),
        }
    }

    fn cache_size_of(&self, tile: &GraphTilePtr) -> usize {
        if self.store.resolved == Resolved::Extract {
            AVERAGE_MM_TILE_SIZE
        } else {
            tile.header().end_offset() as usize
        }
    }

    /// The tile view over `bytes` with this tile's live traffic attached, whatever the source.
    fn build_tile(
        &self,
        base: GraphId,
        bytes: tile_store::TileBytes,
    ) -> Result<GraphTilePtr, StoreError> {
        let traffic = if self.store.has_traffic {
            match self.store.source.get(TileKey::Traffic(base)) {
                Ok(Some(t)) => TrafficTile::new(align_bytes(t)).unwrap_or_else(|e| {
                    warn!("Traffic tile {base} is unusable: {e}");
                    TrafficTile::empty()
                }),
                Ok(None) | Err(_) => TrafficTile::empty(),
            }
        } else {
            TrafficTile::empty()
        };
        GraphTile::with_traffic(base, bytes, traffic)
            .map(Arc::new)
            .map_err(|e| StoreError::Integrity(e.to_string()))
    }

    fn store_error(
        &self,
        base: GraphId,
        e: StoreError,
    ) -> Result<Option<GraphTilePtr>, ReaderError> {
        match e {
            StoreError::Http { code, url } => {
                debug!("Tile {base} unavailable from {url} (HTTP status {code})");
                Ok(None)
            }
            StoreError::Io { path, source } => {
                error!("Failed to read tile {base} from {path}: {source}");
                Ok(None)
            }
            StoreError::Integrity(m) if self.is_remote() => {
                warn!("Failed to load tile {base}: {m}");
                Ok(None)
            }
            e => Err(e.into()),
        }
    }

    /// `GetGraphTile(graphid)` with the C++ exceptions as errors: a tileset change (446), a
    /// corrupt local tile or a tile too big for the LRU cache. Transport failures and invalid
    /// downloads are "no tile", and remembered until `clear_retryable_failures` when retryable.
    ///
    /// # Errors
    /// See above.
    pub fn try_get_graph_tile(
        &self,
        graphid: GraphId,
    ) -> Result<Option<GraphTilePtr>, ReaderError> {
        if !graphid.is_valid() {
            return Ok(None);
        }
        let base = graphid.tile_base();
        if let Some(t) = self.cache.get(base) {
            return Ok(Some(t));
        }
        let _miss = tracing::debug_span!("tile_cache_miss", tile = %base).entered();
        match self
            .cache
            .get_or_load(base, |t| self.cache_size_of(t), || self.load_tile(base))
        {
            Ok(t) => Ok(t),
            Err(e) => self.store_error(base, e),
        }
    }

    /// `GetGraphTile(graphid)`: the tile containing `graphid`, `None` if it is absent. Errors
    /// C++ throws are logged and kept for [`crate::take_last_error`].
    #[must_use]
    pub fn get_graph_tile(&self, graphid: GraphId) -> Option<GraphTilePtr> {
        match self.try_get_graph_tile(graphid) {
            Ok(t) => t,
            Err(e) => {
                error!("{e}");
                record(e);
                None
            }
        }
    }

    /// `GetGraphTile(graphid, tile)`: reuses `tile` when it already is the tile of `graphid`,
    /// otherwise loads it into `tile`. Returns whether a tile is held.
    #[inline]
    pub fn get_graph_tile_reuse(&self, graphid: GraphId, tile: &mut Option<GraphTilePtr>) -> bool {
        let reuse = tile.as_ref().is_some_and(|t| t.id() == graphid.tile_base());
        if !reuse {
            *tile = self.get_graph_tile(graphid);
        }
        tile.is_some()
    }

    /// The tile of `edge`'s end node: `tile` (the edge's own tile) unless the edge leaves it, in
    /// which case the end node's tile is loaded once into `fetched`. Borrowing `tile` saves the
    /// shared refcount update a clone of it would cost.
    #[inline]
    pub fn end_node_tile<'a>(
        &self,
        edge: &DirectedEdge,
        tile: &'a GraphTilePtr,
        fetched: &'a OnceCell<Option<GraphTilePtr>>,
    ) -> Option<&'a GraphTilePtr> {
        if edge.leaves_tile() {
            fetched
                .get_or_init(|| self.get_graph_tile(edge.endnode()))
                .as_ref()
        } else {
            Some(tile)
        }
    }

    /// `GetGraphTile(pointll, level)`.
    #[must_use]
    pub fn get_graph_tile_at(&self, pointll: &PointLL, level: u8) -> Option<GraphTilePtr> {
        let id = TileHierarchy::get_graph_id(pointll, level);
        if id.is_valid() {
            self.get_graph_tile(id)
        } else {
            None
        }
    }

    /// `GetGraphTile(pointll)`: the tile on the local (most detailed) level.
    #[must_use]
    pub fn get_graph_tile_at_local(&self, pointll: &PointLL) -> Option<GraphTilePtr> {
        let level = TileHierarchy::levels().last().map_or(2, |l| l.level);
        self.get_graph_tile_at(pointll, level)
    }

    /// Loads several tiles at once; uncached ones are fetched with one `get_many`, which remote
    /// backends run in parallel. Failures are handled as in [`GraphReader::get_graph_tile`].
    #[must_use]
    pub fn get_graph_tiles(&self, ids: &[GraphId]) -> Vec<Option<GraphTilePtr>> {
        let mut missing: Vec<GraphId> = ids
            .iter()
            .filter(|id| id.is_valid() && !self.cache.contains(id.tile_base()))
            .map(|id| id.tile_base())
            .collect();
        missing.sort_unstable();
        missing.dedup();
        if missing.len() > 1 {
            let keys: Vec<TileKey> = missing.iter().map(|&id| TileKey::Graph(id)).collect();
            for (base, res) in missing.into_iter().zip(self.store.source.get_many(&keys)) {
                let res = res.and_then(|b| b.map(|b| self.build_tile(base, b)).transpose());
                match res {
                    Ok(Some(tile)) => {
                        let size = self.cache_size_of(&tile);
                        if let Err(e) = self.cache.put(base, tile, size) {
                            record(e.into());
                        }
                    }
                    Ok(None) => {}
                    Err(e) => {
                        if let Err(e) = self.store_error(base, e) {
                            error!("{e}");
                            record(e);
                        }
                    }
                }
            }
        }
        ids.iter().map(|&id| self.get_graph_tile(id)).collect()
    }

    /// `GetGraphTileHeader`: from the cache, the extract or the tile file without caching the
    /// tile; remote and gzipped tiles are loaded (and cached) whole.
    #[must_use]
    pub fn get_graph_tile_header(&self, graphid: GraphId) -> Option<GraphTileHeader> {
        if !graphid.is_valid() {
            return None;
        }
        let base = graphid.tile_base();
        if let Some(t) = self.cache.get(base) {
            return Some(*t.header());
        }
        if !self.is_remote() {
            return match self.store.source.get(TileKey::Graph(base)) {
                Ok(Some(bytes)) => tile_store::header::read(&bytes),
                Ok(None) => None,
                Err(e) => {
                    warn!("Failed to read the header of tile {base}: {e}");
                    None
                }
            };
        }
        self.get_graph_tile(base).map(|t| *t.header())
    }

    /// `Clear`.
    pub fn clear(&self) {
        self.cache.clear();
    }

    /// `Trim`: Flat and Simple caches clear, LRU evicts down to its budget.
    pub fn trim(&self) {
        self.cache.trim();
    }

    /// `OverCommitted`.
    #[must_use]
    pub fn over_committed(&self) -> bool {
        self.cache.over_committed()
    }

    /// `ClearRetryableFailures`: forget failed downloads with HTTP 0/408/429/5xx; called after
    /// each request.
    pub fn clear_retryable_failures(&self) {
        self.store.clear_retryable_failures();
    }

    /// `MaxConcurrentUsers`.
    #[must_use]
    pub fn max_concurrent_users(&self) -> usize {
        self.max_concurrent_users
    }

    /// `directededge(edgeid, tile)`.
    pub fn directededge(
        &self,
        edgeid: GraphId,
        tile: &mut Option<GraphTilePtr>,
    ) -> Option<TileEdge> {
        if !self.get_graph_tile_reuse(edgeid, tile) {
            return None;
        }
        TileEdge::new(Arc::clone(tile.as_ref()?), edgeid.id() as usize)
    }

    /// `nodeinfo(nodeid, tile)`.
    #[inline]
    pub fn nodeinfo(&self, nodeid: GraphId, tile: &mut Option<GraphTilePtr>) -> Option<NodeInfo> {
        if !self.get_graph_tile_reuse(nodeid, tile) {
            return None;
        }
        tile.as_ref()?.node(nodeid.id() as usize).ok().copied()
    }

    /// `GetOpposingEdgeId(edgeid, opp_tile)`: invalid for transit lines and missing tiles.
    pub fn get_opposing_edge_id(
        &self,
        edgeid: GraphId,
        opp_tile: &mut Option<GraphTilePtr>,
    ) -> GraphId {
        let fetched;
        let tile = match opp_tile.as_ref() {
            Some(t) if edgeid.is_valid() && t.id() == edgeid.tile_base() => t,
            _ => {
                fetched = self.get_graph_tile(edgeid);
                match fetched.as_ref() {
                    Some(t) => t,
                    None => return GraphId::INVALID,
                }
            }
        };
        let Ok(&directededge) = tile.directededge(edgeid.id() as usize) else {
            return GraphId::INVALID;
        };
        if directededge.is_transit_line() {
            return GraphId::INVALID;
        }
        let mut id = directededge.endnode();
        let Some(node) = self.nodeinfo(id, opp_tile) else {
            return GraphId::INVALID;
        };
        id.set_id(node.edge_index() + directededge.opp_index());
        id
    }

    /// [`GraphReader::get_opposing_edge_id`] for an edge of `tile`, with `opp_tile` starting as
    /// `tile`: returns the id and what `opp_tile` ends up as, borrowed from `tile` or from the end
    /// node's tile loaded into `fetched` rather than cloned.
    pub fn get_opposing_edge_id_in<'a>(
        &self,
        edgeid: GraphId,
        tile: &'a GraphTilePtr,
        fetched: &'a OnceCell<Option<GraphTilePtr>>,
    ) -> (GraphId, Option<&'a GraphTilePtr>) {
        debug_assert_eq!(tile.id(), edgeid.tile_base());
        let Ok(&directededge) = tile.directededge(edgeid.id() as usize) else {
            return (GraphId::INVALID, Some(tile));
        };
        if directededge.is_transit_line() {
            return (GraphId::INVALID, Some(tile));
        }
        let mut id = directededge.endnode();
        let end_tile = if id.tile_base() == tile.id() {
            tile
        } else {
            match fetched.get_or_init(|| self.get_graph_tile(id)).as_ref() {
                Some(t) => t,
                None => return (GraphId::INVALID, None),
            }
        };
        let Ok(node) = end_tile.node(id.id() as usize) else {
            return (GraphId::INVALID, Some(end_tile));
        };
        id.set_id(node.edge_index() + directededge.opp_index());
        (id, Some(end_tile))
    }

    /// `GetOpposingEdgeId(edgeid, opp_edge, opp_tile)`.
    pub fn get_opposing_edge_with(
        &self,
        edgeid: GraphId,
        opp_tile: &mut Option<GraphTilePtr>,
    ) -> (GraphId, Option<TileEdge>) {
        let opp_edgeid = self.get_opposing_edge_id(edgeid, opp_tile);
        if !opp_edgeid.is_valid() {
            return (opp_edgeid, None);
        }
        let opp_edge = opp_tile
            .as_ref()
            .and_then(|t| TileEdge::new(Arc::clone(t), opp_edgeid.id() as usize));
        (opp_edgeid, opp_edge)
    }

    /// `GetOpposingEdge(edgeid, opp_tile)`.
    pub fn get_opposing_edge(
        &self,
        edgeid: GraphId,
        opp_tile: &mut Option<GraphTilePtr>,
    ) -> Option<TileEdge> {
        self.get_opposing_edge_with(edgeid, opp_tile).1
    }

    /// `GetOpposingEdge(const DirectedEdge*, opp_tile)`.
    pub fn get_opposing_edge_of(
        &self,
        edge: &DirectedEdge,
        opp_tile: &mut Option<GraphTilePtr>,
    ) -> Option<TileEdge> {
        let node = self.nodeinfo(edge.endnode(), opp_tile)?;
        TileEdge::new(
            Arc::clone(opp_tile.as_ref()?),
            (node.edge_index() + edge.opp_index()) as usize,
        )
    }

    /// `GetEndNode(edge, end_node_tile)`.
    pub fn get_end_node(
        &self,
        edge: &DirectedEdge,
        end_node_tile: &mut Option<GraphTilePtr>,
    ) -> Option<NodeInfo> {
        self.nodeinfo(edge.endnode(), end_node_tile)
    }

    /// `GetBeginNodeId(edge, begin_node_tile)`: on success `begin_node_tile` holds the begin
    /// node's tile.
    pub fn get_begin_node_id(
        &self,
        edge: &DirectedEdge,
        begin_node_tile: &mut Option<GraphTilePtr>,
    ) -> GraphId {
        let mut maybe_other_tile = begin_node_tile.clone();
        let Some(node) = self.nodeinfo(edge.endnode(), &mut maybe_other_tile) else {
            return GraphId::INVALID;
        };
        let Some(opp_edge) = maybe_other_tile.as_ref().and_then(|t| {
            t.directededge((node.edge_index() + edge.opp_index()) as usize)
                .ok()
                .copied()
        }) else {
            return GraphId::INVALID;
        };
        self.get_graph_tile_reuse(opp_edge.endnode(), begin_node_tile);
        opp_edge.endnode()
    }

    /// Whether `n1` has a node transition to `n2` (on another level).
    fn is_transition(&self, n1: GraphId, n2: GraphId) -> bool {
        if n1.level() == n2.level() {
            return false;
        }
        let Some(tile) = self.get_graph_tile(n1) else {
            return false;
        };
        let Ok(ni) = tile.node(n1.id() as usize) else {
            return false;
        };
        if ni.transition_count() == 0 {
            return false;
        }
        tile.node_transitions(ni)
            .is_ok_and(|ts| ts.iter().any(|t| t.endnode() == n2))
    }

    /// `AreEdgesConnected`: the edges share a node (possibly through a level transition).
    #[must_use]
    pub fn are_edges_connected(&self, edge1: GraphId, edge2: GraphId) -> bool {
        let mut t1 = self.get_graph_tile(edge1);
        if t1.is_none() {
            return false;
        }
        let mut t2 = t1.clone();
        if !self.get_graph_tile_reuse(edge2, &mut t2) {
            return false;
        }
        let (Some(de1), Some(de2)) = (
            t1.as_ref()
                .and_then(|t| t.directededge(edge1.id() as usize).ok().copied()),
            t2.as_ref()
                .and_then(|t| t.directededge(edge2.id() as usize).ok().copied()),
        ) else {
            return false;
        };

        if de1.endnode() == de2.endnode() || self.is_transition(de1.endnode(), de2.endnode()) {
            return true;
        }

        let de1_opp = self.get_opposing_edge(edge1, &mut t1);
        if let Some(o) = &de1_opp
            && (o.endnode() == de2.endnode() || self.is_transition(o.endnode(), de2.endnode()))
        {
            return true;
        }

        let de2_opp = self.get_opposing_edge(edge2, &mut t2);
        match (de1_opp, de2_opp) {
            (Some(o1), Some(o2)) => {
                o2.endnode() == de1.endnode()
                    || o2.endnode() == o1.endnode()
                    || self.is_transition(o2.endnode(), de1.endnode())
                    || self.is_transition(o2.endnode(), o1.endnode())
            }
            _ => false,
        }
    }

    /// `AreEdgesConnectedForward(edge1, edge2, tile)`: `edge2` leaves the end node of `edge1`
    /// (following a level transition if `edge2` is on another level).
    pub fn are_edges_connected_forward(
        &self,
        edge1: GraphId,
        edge2: GraphId,
        tile: &mut Option<GraphTilePtr>,
    ) -> bool {
        let mut endnode = self.edge_endnode(edge1, tile);
        if endnode.tile_base() != edge1.tile_base() {
            *tile = self.get_graph_tile(endnode);
            if tile.is_none() {
                return false;
            }
        }
        let Some(t) = tile.clone() else { return false };

        let mut t = t;
        if edge2.level() != endnode.level() {
            let Ok(n) = t.node(endnode.id() as usize) else {
                return false;
            };
            let transitions: Vec<GraphId> = t.node_transitions(n).map_or_else(
                |_| Vec::new(),
                |ts| ts.iter().map(baldr::NodeTransition::endnode).collect(),
            );
            for trans_end in transitions {
                if trans_end.level() == edge2.level() {
                    endnode = trans_end;
                    *tile = self.get_graph_tile(endnode);
                    match tile.clone() {
                        Some(nt) => t = nt,
                        None => return false,
                    }
                    break;
                }
            }
        }

        let Ok(node) = t.node(endnode.id() as usize) else {
            return false;
        };
        node.edge_index() <= edge2.id() && edge2.id() < node.edge_index() + node.edge_count()
    }

    /// `GetShortcut`: the shortcut that supersedes `id`, `id` itself if it is a shortcut, or
    /// invalid.
    #[must_use]
    pub fn get_shortcut(&self, id: GraphId) -> GraphId {
        // no shortcuts on the local level or transit level
        let local = TileHierarchy::levels().last().map_or(2, |l| l.level);
        if id.level() >= u32::from(local) {
            debug!(
                "GraphReader::GetShortcut was called with a level that doesn't contain shortcuts"
            );
            return GraphId::INVALID;
        }

        let Some(mut tile) = self.get_graph_tile(id) else {
            return GraphId::INVALID;
        };
        let Ok(directededge) = tile.directededge(id.id() as usize).copied() else {
            return GraphId::INVALID;
        };
        if directededge.is_shortcut() {
            return id;
        }

        // Walk backwards along the opposing edge until a shortcut beginning is found, or until
        // there is no single continuing edge. C++ compares edge pointers; edges are identified
        // by id here.
        let mut edgeid = id;
        let mut node: Option<NodeInfo> = None;
        let mut opp_tile = None;
        let first = match self.get_opposing_edge_with(id, &mut opp_tile) {
            (fid, Some(de)) => Some((fid, *de)),
            _ => None,
        };
        loop {
            let mut shortcut_at_node = false;
            let cont = if let Some(n) = node {
                let c = continuing_edge(&tile, edgeid, &n, &mut shortcut_at_node);
                if c.is_some() && c.map(|x| x.0) == first.map(|x| x.0) {
                    debug!(
                        "GraphReader::GetShortcut edges are in a loop and found no shortcut among them"
                    );
                    break;
                }
                c
            } else {
                first
            };
            let Some((_, cont_de)) = cont else {
                debug!("GraphReader::GetShortcut found no clear continuing edge");
                break;
            };

            let endnode = cont_de.endnode();
            if cont_de.leaves_tile() {
                match self.get_graph_tile(endnode.tile_base()) {
                    Some(t) => tile = t,
                    None => break,
                }
            }
            let Ok(n) = tile.node(endnode.id() as usize).copied() else {
                break;
            };
            node = Some(n);

            let idx = n.edge_index() + cont_de.opp_index();
            edgeid = GraphId::new(endnode.tileid(), endnode.level(), idx);
            let Ok(de) = tile.directededge(idx as usize).copied() else {
                break;
            };

            // a shortcut at this node that does not supersede the edge we arrived on means the
            // walk started outside of a shortcut's internal edges
            if de.superseded() == 0 && shortcut_at_node {
                debug!(
                    "GraphReader::GetShortcut found a shortcut but it's not superseding the edge it arrived on"
                );
                break;
            }
            if de.superseded() != 0 {
                let idx = n.edge_index() + de.superseded_idx() - 1;
                return GraphId::new(endnode.tileid(), endnode.level(), idx);
            }
        }
        GraphId::INVALID
    }

    /// `RecoverShortcut`: the base edges a shortcut replaces (from the shortcut cache when
    /// `shortcut_caching` filled it), or just `shortcutid` if it cannot be recovered.
    #[must_use]
    pub fn recover_shortcut(&self, shortcutid: GraphId) -> Vec<GraphId> {
        match self.shortcuts.as_deref() {
            Some(cache) => cache.get(shortcutid, self),
            None => crate::shortcut_recovery::recover_shortcut(self, shortcutid),
        }
    }

    /// `GetEdgeDensity`: the density of the edge's begin node, 0 if unknown.
    #[must_use]
    pub fn get_edge_density(&self, edgeid: GraphId) -> u32 {
        let Some(opp_edge) = self.get_opposing_edge(edgeid, &mut None) else {
            return 0;
        };
        let id = opp_edge.endnode();
        self.get_graph_tile(id)
            .and_then(|t| t.node(id.id() as usize).ok().map(NodeInfo::density))
            .unwrap_or(0)
    }

    /// `GetDirectedEdgeNodes(tile, edge)`: (begin node, end node); the begin node is invalid
    /// when the end node's tile is missing.
    #[must_use]
    pub fn get_directed_edge_nodes(
        &self,
        tile: &GraphTilePtr,
        edge: &DirectedEdge,
    ) -> (GraphId, GraphId) {
        let end_node = edge.endnode();
        let t2 = if edge.leaves_tile() {
            self.get_graph_tile(end_node)
        } else {
            Some(tile.clone())
        };
        let start_node = t2
            .and_then(|t2| {
                let idx = t2.node(end_node.id() as usize).ok()?.edge_index() + edge.opp_index();
                t2.directededge(idx as usize)
                    .ok()
                    .map(DirectedEdge::endnode)
            })
            .unwrap_or(GraphId::INVALID);
        (start_node, end_node)
    }

    /// `GetDirectedEdgeNodes(edgeid, edge_tile)`.
    pub fn get_directed_edge_nodes_by_id(
        &self,
        edgeid: GraphId,
        edge_tile: &mut Option<GraphTilePtr>,
    ) -> (GraphId, GraphId) {
        if edge_tile
            .as_ref()
            .is_none_or(|t| t.id().tile_base() != edgeid.tile_base())
        {
            *edge_tile = self.get_graph_tile(edgeid);
        }
        let Some(t) = edge_tile.clone() else {
            return (GraphId::INVALID, GraphId::INVALID);
        };
        match t.directededge(edgeid.id() as usize) {
            Ok(edge) => self.get_directed_edge_nodes(&t, edge),
            Err(_) => (GraphId::INVALID, GraphId::INVALID),
        }
    }

    /// `edge_endnode(edgeid, tile)`.
    pub fn edge_endnode(&self, edgeid: GraphId, tile: &mut Option<GraphTilePtr>) -> GraphId {
        self.directededge(edgeid, tile)
            .map_or(GraphId::INVALID, |de| de.endnode())
    }

    /// `edge_startnode(edgeid, tile)`.
    pub fn edge_startnode(&self, edgeid: GraphId, tile: &mut Option<GraphTilePtr>) -> GraphId {
        let opp_edgeid = self.get_opposing_edge_id(edgeid, tile);
        if opp_edgeid.is_valid()
            && let Some(de) = self.directededge(opp_edgeid, tile)
        {
            return de.endnode();
        }
        GraphId::INVALID
    }

    /// `edgeinfo(edgeid, edge_tile)`: the edge info borrows the tile left in `edge_tile`.
    ///
    /// # Errors
    /// "Cannot find edgeinfo for edge" when the edge or its tile is missing, or a corrupt record.
    pub fn edgeinfo<'t>(
        &self,
        edgeid: GraphId,
        edge_tile: &'t mut Option<GraphTilePtr>,
    ) -> Result<EdgeInfo<'t>, ReaderError> {
        let missing =
            || ReaderError::runtime(format!("Cannot find edgeinfo for edge: {}", edgeid.value));
        if !self.get_graph_tile_reuse(edgeid, edge_tile) {
            return Err(missing());
        }
        let edge_tile: &'t Option<GraphTilePtr> = edge_tile;
        let tile = edge_tile.as_ref().ok_or_else(missing)?;
        let edge = tile
            .directededge(edgeid.id() as usize)
            .map_err(|_| missing())?;
        tile.edgeinfo(edge)
            .map_err(|e| ReaderError::runtime(e.to_string()))
    }

    /// `edgeinfo(edgeid).GetNames()`.
    ///
    /// # Errors
    /// See [`GraphReader::edgeinfo`].
    pub fn edgeinfo_names(&self, edgeid: GraphId) -> Result<Vec<String>, String> {
        let mut tile = None;
        self.edgeinfo(edgeid, &mut tile)
            .and_then(|ei| {
                ei.get_names()
                    .map_err(|e| ReaderError::runtime(e.to_string()))
            })
            .map_err(|e| e.to_string())
    }

    /// `encoded_edge_shape`: the edge's shape in its direction of travel as polyline6, empty if
    /// the tile is missing.
    #[must_use]
    pub fn encoded_edge_shape(&self, edgeid: GraphId) -> String {
        let Some(tile) = self.get_graph_tile(edgeid) else {
            return String::new();
        };
        let Ok(edge) = tile.directededge(edgeid.id() as usize) else {
            return String::new();
        };
        let Ok(mut shape) = tile
            .edgeinfo(edge)
            .map_err(|_| ())
            .and_then(|ei| ei.shape().map_err(|_| ()))
        else {
            return String::new();
        };
        if !edge.forward() {
            shape.reverse();
        }
        midgard::encoded::encode_default(&shape)
    }

    /// `GetTileSet()`: every tile (all levels) the source can enumerate: the extract, the tile
    /// directory, and (unlike C++) remote indexes. Sorted by level, tile.
    #[must_use]
    pub fn get_tile_set(&self) -> Vec<GraphId> {
        let mut ids = self.store.source.list(None).unwrap_or_default();
        ids.sort_by(GraphId::cache_cmp);
        ids
    }

    /// `GetTileSet(level)`.
    #[must_use]
    pub fn get_tile_set_level(&self, level: u8) -> Vec<GraphId> {
        let mut ids = self.store.source.list(Some(level)).unwrap_or_default();
        ids.sort_by(GraphId::cache_cmp);
        ids
    }

    /// `tile_dir()`: empty when an extract is in use.
    #[must_use]
    pub fn tile_dir(&self) -> &str {
        &self.tile_dir
    }

    /// `tile_extract()`: the extract path, empty when none is loaded.
    #[must_use]
    pub fn tile_extract(&self) -> &str {
        &self.tile_extract
    }

    /// `tile_extract_->checksum` (`data_processing.scan_tar` only).
    #[must_use]
    pub fn tile_extract_checksum(&self) -> Option<u64> {
        self.store.extract_checksum
    }

    /// `GetTileSetLocation`: the extract, else the tile directory, else the tile URL.
    #[must_use]
    pub fn get_tile_set_location(&self) -> String {
        if !self.tile_extract.is_empty() {
            return self.tile_extract.clone();
        }
        if !self.tile_dir.is_empty() {
            return self.tile_dir.clone();
        }
        self.tile_url.clone()
    }

    /// `GetMinimumBoundingBox`: the box around the nodes inside `bb` and the shapes of their
    /// outbound edges; invalid when no node is inside.
    pub fn get_minimum_bounding_box(&self, bb: &AABB2<PointLL>) -> AABB2<PointLL> {
        let mut min_bb = AABB2::from_points(&PointLL::default(), &PointLL::default());
        for tile_id in TileHierarchy::get_graph_ids(bb) {
            if self.over_committed() {
                self.trim();
            }
            let Some(tile) = self.get_graph_tile(tile_id) else {
                continue;
            };
            let base_ll = tile.header().base_ll();
            for (i, node) in tile.nodes().iter().enumerate() {
                let node_ll = node.latlng(base_ll);
                if !bb.contains(&node_ll) {
                    continue;
                }
                if !min_bb.minpt().is_valid() {
                    min_bb = AABB2::from_points(&node_ll, &node_ll);
                }
                let Ok(edges) = tile.node_edges(i) else {
                    continue;
                };
                for edge in edges {
                    let Ok(ei) = tile.edgeinfo(edge) else {
                        continue;
                    };
                    let mut shape = ei.lazy_shape();
                    while !shape.empty() {
                        match shape.pop() {
                            Ok(p) => {
                                min_bb.expand_point(&p);
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        }
        min_bb
    }

    /// `GetTimezone(node, tile)`: 0 when the node's tile is missing.
    pub fn get_timezone(&self, node: GraphId, tile: &mut Option<GraphTilePtr>) -> u32 {
        self.nodeinfo(node, tile).map_or(0, |n| n.timezone())
    }

    /// `GetTimezoneFromEdge(edge, tile)`: the begin node's time zone, else the end node's.
    pub fn get_timezone_from_edge(&self, edge: GraphId, tile: &mut Option<GraphTilePtr>) -> u32 {
        let (begin, end) = self.get_directed_edge_nodes_by_id(edge, tile);
        if let Some(n) = self.nodeinfo(begin, tile) {
            return n.timezone();
        }
        if let Some(n) = self.nodeinfo(end, tile) {
            return n.timezone();
        }
        0
    }

    /// The incident watcher, when `incident_log` / `incident_dir` enables incidents.
    #[must_use]
    pub fn incident_watcher(&self) -> Option<&Arc<IncidentWatcher>> {
        self.incidents.as_ref()
    }

    /// `GetIncidentTile`.
    #[must_use]
    pub fn get_incident_tile(&self, tile_id: GraphId) -> Option<Arc<IncidentsTile>> {
        self.incidents.as_ref()?.get(tile_id.tile_base())
    }

    /// `GetIncidents(edge_id, tile)`: the incidents on an edge whose live traffic record flags
    /// incidents.
    pub fn get_incidents(
        &self,
        edge_id: GraphId,
        tile: &mut Option<GraphTilePtr>,
    ) -> IncidentResult {
        if self.incidents.is_none() || !self.get_graph_tile_reuse(edge_id, tile) {
            return IncidentResult::default();
        }
        let Some(t) = tile.as_ref() else {
            return IncidentResult::default();
        };
        let Ok(edge) = t.directededge(edge_id.id() as usize) else {
            return IncidentResult::default();
        };
        if !t.trafficspeed(edge).has_incidents() {
            return IncidentResult::default();
        }
        let Some(itile) = self.get_incident_tile(edge_id) else {
            return IncidentResult::default();
        };
        let locs = &itile.locations;
        let begin = locs.partition_point(|c| c.edge_index < edge_id.id());
        let end = begin + locs[begin..].partition_point(|c| c.edge_index <= edge_id.id());
        IncidentResult {
            tile: Some(itile.clone()),
            start_index: begin,
            end_index: end,
        }
    }

    /// `edge_tracker::create(tiles, reader)`: a visited set over the edges of `tiles`.
    #[must_use]
    pub fn create_edge_tracker(&self, tiles: &[GraphId]) -> EdgeTracker {
        let mut counts = Vec::with_capacity(tiles.len());
        for &tile_id in tiles {
            let count = self
                .get_graph_tile(tile_id)
                .map_or(0, |t| t.header().directededgecount());
            counts.push((tile_id, count));
            if self.over_committed() {
                self.trim();
            }
        }
        EdgeTracker::from_tile_counts(counts)
    }
}

/// The continuing edge lambda of `GetShortcut`: skips `edgeid`, transition, shortcut and transit
/// connection edges; `None` unless exactly one edge remains.
fn continuing_edge(
    tile: &GraphTile,
    edgeid: GraphId,
    nodeinfo: &NodeInfo,
    shortcut_at_node: &mut bool,
) -> Option<(GraphId, DirectedEdge)> {
    let mut found: Option<(GraphId, DirectedEdge)> = None;
    let mut multiple = false;
    *shortcut_at_node = false;
    for idx in nodeinfo.edge_index()..nodeinfo.edge_index() + nodeinfo.edge_count() {
        let Ok(de) = tile.directededge(idx as usize).copied() else {
            break;
        };
        *shortcut_at_node = *shortcut_at_node || de.is_shortcut();
        if idx == edgeid.id() || !de.can_form_shortcut() {
            continue;
        }
        if found.is_some() {
            multiple = true;
            continue;
        }
        let mut id = tile.id();
        id.set_id(idx);
        found = Some((id, de));
    }
    if multiple { None } else { found }
}
