//! `LayeredSource` (memory → bounded local disk cache → remote) and `ChainSource` (first source
//! that has the tile wins; used for `tile_dir` + `tile_url` and to attach a traffic extract).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing::warn;

use crate::cache::SingleFlight;
use crate::integrity;
use crate::{
    GraphId, SourceInfo, SourceKind, StoreError, TileBytes, TileKey,
    TileSource, file_suffix,
};
use crate::remote_tar::save_atomic;
use baldr::graph_tile::SUFFIX_NON_COMPRESSED;

#[derive(Debug, Clone)]
pub struct LayeredOptions {
    /// in-memory byte budget (0 disables the memory layer)
    pub memory_max_bytes: u64,
    /// local disk cache root; tiles go to `<dir>/<build_id>/<FileSuffix>`
    pub local_cache_dir: Option<PathBuf>,
    pub local_cache_max_bytes: u64,
}

impl Default for LayeredOptions {
    fn default() -> Self {
        Self {
            memory_max_bytes: 256 << 20,
            local_cache_dir: None,
            local_cache_max_bytes: 10 << 30,
        }
    }
}

/// Bounded write-through disk cache with LRU eviction by last use.
struct DiskCache {
    root: PathBuf,
    max: u64,
    state: Mutex<DiskState>,
}

#[derive(Default)]
struct DiskState {
    files: HashMap<PathBuf, (u64, u64)>, // path -> (size, last use tick)
    total: u64,
    tick: u64,
}

impl DiskCache {
    fn open(root: PathBuf, max: u64) -> Self {
        let mut st = DiskState::default();
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(md) = e.metadata() else { continue };
                if md.is_dir() {
                    stack.push(p);
                } else if p.to_string_lossy().contains(".tmp_") {
                    let _ = std::fs::remove_file(&p);
                } else if p.extension().is_some_and(|x| x == "gph") {
                    st.total += md.len();
                    st.files.insert(p, (md.len(), 0));
                }
            }
        }
        Self {
            root,
            max,
            state: Mutex::new(st),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, DiskState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn path(&self, dir: &str, id: GraphId) -> Option<PathBuf> {
        Some(
            self.root
                .join(dir)
                .join(file_suffix(id, SUFFIX_NON_COMPRESSED).ok()?),
        )
    }

    fn read(&self, path: &Path) -> Option<TileBytes> {
        let data = std::fs::read(path).ok()?;
        if integrity::validate_graph_tile(&data).is_err() {
            warn!("dropping corrupt cached tile {}", path.display());
            let _ = std::fs::remove_file(path);
            let mut st = self.lock();
            if let Some((sz, _)) = st.files.remove(path) {
                st.total -= sz;
            }
            return None;
        }
        let mut st = self.lock();
        st.tick += 1;
        let t = st.tick;
        st.files
            .entry(path.to_path_buf())
            .or_insert((data.len() as u64, 0))
            .1 = t;
        Some(integrity::aligned(&data))
    }

    fn write(&self, path: &Path, data: &[u8]) {
        let len = data.len() as u64;
        if len > self.max {
            return;
        }
        if let Err(e) = save_atomic(path, data) {
            warn!("failed to cache tile {}: {e}", path.display());
            return;
        }
        let mut st = self.lock();
        st.tick += 1;
        let t = st.tick;
        if let Some((old, _)) = st.files.insert(path.to_path_buf(), (len, t)) {
            st.total -= old;
        }
        st.total += len;
        while st.total > self.max {
            let Some(victim) = st
                .files
                .iter()
                .min_by_key(|(_, (_, t))| *t)
                .map(|(p, _)| p.clone())
            else {
                break;
            };
            if let Some((sz, _)) = st.files.remove(&victim) {
                st.total -= sz;
            }
            let _ = std::fs::remove_file(&victim);
        }
    }

    fn total(&self) -> u64 {
        self.lock().total
    }
}

/// memory → local disk → remote. Only validated graph tiles are cached; misses and errors pass
/// straight through and are never cached.
pub struct LayeredSource {
    remote: Arc<dyn TileSource>,
    memory: Option<moka::sync::Cache<TileKey, TileBytes>>,
    disk: Option<DiskCache>,
    flights: SingleFlight<TileBytes>,
}

impl std::fmt::Debug for LayeredSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayeredSource")
            .field("remote", &self.remote.describe())
            .finish_non_exhaustive()
    }
}

impl LayeredSource {
    #[must_use]
    pub fn new(remote: Arc<dyn TileSource>, opts: &LayeredOptions) -> Self {
        let memory = (opts.memory_max_bytes > 0).then(|| {
            moka::sync::Cache::builder()
                .max_capacity(opts.memory_max_bytes)
                .weigher(|_k, v: &TileBytes| u32::try_from(v.len()).unwrap_or(u32::MAX))
                .build()
        });
        let disk = opts
            .local_cache_dir
            .clone()
            .map(|d| DiskCache::open(d, opts.local_cache_max_bytes));
        Self {
            remote,
            memory,
            disk,
            flights: SingleFlight::new(),
        }
    }

    /// Bytes currently in the disk cache.
    #[must_use]
    pub fn disk_bytes(&self) -> u64 {
        self.disk.as_ref().map_or(0, DiskCache::total)
    }

    fn disk_dir(&self) -> String {
        self.remote
            .tileset_id()
            .map_or_else(|| "unknown".to_string(), |b| b.to_string())
    }

    fn load_graph(&self, id: GraphId) -> Result<Option<TileBytes>, StoreError> {
        let dir = self.disk_dir();
        let path = self.disk.as_ref().and_then(|d| d.path(&dir, id));
        if let (Some(d), Some(p)) = (&self.disk, &path)
            && let Some(b) = d.read(p)
        {
            return Ok(Some(b));
        }
        let Some(tile) = self.remote.get(TileKey::Graph(id))? else {
            return Ok(None);
        };
        integrity::validate_graph_tile(&tile)?;
        if let Some(d) = &self.disk {
            // the build id may have become known with this very tile
            if let Some(p) = d.path(&self.disk_dir(), id) {
                d.write(&p, &tile);
            }
        }
        Ok(Some(tile))
    }
}

impl TileSource for LayeredSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        let TileKey::Graph(id) = key else {
            return self.remote.get(key);
        };
        let id = id.tile_base();
        let key = TileKey::Graph(id);
        if let Some(b) = self.memory.as_ref().and_then(|m| m.get(&key)) {
            return Ok(Some(b));
        }
        self.flights.run(id, || {
            if let Some(b) = self.memory.as_ref().and_then(|m| m.get(&key)) {
                return Ok(Some(b));
            }
            let tile = self.load_graph(id)?;
            if let (Some(m), Some(b)) = (&self.memory, &tile) {
                m.insert(key, b.clone());
            }
            Ok(tile)
        })
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        self.remote.contains(key)
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        self.remote.list(level)
    }

    fn tileset_id(&self) -> Option<u16> {
        self.remote.tileset_id()
    }

    fn describe(&self) -> SourceInfo {
        let r = self.remote.describe();
        SourceInfo {
            kind: SourceKind::Layered,
            location: r.location,
            tile_count: r.tile_count,
            tileset_id: r.tileset_id,
        }
    }
}

/// Queries sources in order; the first `Ok(Some)` wins, `Unsupported` is skipped, any other
/// error is returned immediately.
pub struct ChainSource {
    sources: Vec<Arc<dyn TileSource>>,
}

impl std::fmt::Debug for ChainSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.sources.iter().map(|s| s.describe()))
            .finish()
    }
}

impl ChainSource {
    #[must_use]
    pub fn new(sources: Vec<Arc<dyn TileSource>>) -> Self {
        Self { sources }
    }

    #[must_use]
    pub fn sources(&self) -> &[Arc<dyn TileSource>] {
        &self.sources
    }
}

impl TileSource for ChainSource {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        for s in &self.sources {
            match s.get(key) {
                Ok(Some(b)) => return Ok(Some(b)),
                Ok(None) | Err(StoreError::Unsupported(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        let mut any = None;
        for s in &self.sources {
            match s.contains(key) {
                Some(true) => return Some(true),
                Some(false) => any = Some(false),
                None => {}
            }
        }
        any
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        let mut all: Option<Vec<GraphId>> = None;
        for s in &self.sources {
            if let Some(v) = s.list(level) {
                all.get_or_insert_with(Vec::new).extend(v);
            }
        }
        all.map(|mut v| {
            v.sort_unstable();
            v.dedup();
            v
        })
    }

    fn tileset_id(&self) -> Option<u16> {
        self.sources.iter().find_map(|s| s.tileset_id())
    }

    fn describe(&self) -> SourceInfo {
        self.sources.last().map_or_else(
            || SourceInfo {
                kind: SourceKind::Dir,
                location: String::new(),
                tile_count: None,
                tileset_id: None,
            },
            |s| s.describe(),
        )
    }
}
