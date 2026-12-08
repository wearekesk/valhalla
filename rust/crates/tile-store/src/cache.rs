//! Thread-safe tile caches with the C++ `TileCache` semantics (`src/baldr/graphreader.cc`):
//! Flat (default; indexed like `cache_indices_`, never evicts, `Trim` = `Clear`), Simple
//! (hash map, `Trim` = `Clear`) and LRU (`TileCacheLRU`: SOFT evicts only on `Trim`, HARD keeps the
//! size under `max_cache_size` on every insert). All variants load misses single-flight.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};

use arc_swap::ArcSwap;

use crate::{GraphId, StoreError};

/// 1 GiB, `DEFAULT_MAX_CACHE_SIZE`.
pub const DEFAULT_MAX_CACHE_SIZE: usize = 1_073_741_824;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LruControl {
    /// evict only on `trim()` (between requests)
    Soft,
    /// evict on insert so the size never exceeds the budget
    Hard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheKind {
    Flat,
    Simple,
    Lru(LruControl),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheConfig {
    pub kind: CacheKind,
    pub max_cache_size: usize,
    /// accepted for compatibility; every cache here is already shared and thread-safe
    pub global_synchronized: bool,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            kind: CacheKind::Flat,
            max_cache_size: DEFAULT_MAX_CACHE_SIZE,
            global_synchronized: false,
        }
    }
}

impl CacheConfig {
    /// `TileCacheFactory::createTileCache` precedence: LRU, then simple, then flat.
    #[must_use]
    #[allow(clippy::fn_params_excessive_bools)] // mirrors the five mjolnir keys one to one
    pub fn from_flags(
        max_cache_size: usize,
        use_lru: bool,
        lru_hard: bool,
        use_simple: bool,
        global: bool,
    ) -> Self {
        let kind = if use_lru {
            CacheKind::Lru(if lru_hard {
                LruControl::Hard
            } else {
                LruControl::Soft
            })
        } else if use_simple && !global {
            // the C++ global cache ignores use_simple_mem_cache and uses the flat cache
            CacheKind::Simple
        } else {
            CacheKind::Flat
        };
        Self {
            kind,
            max_cache_size,
            global_synchronized: global,
        }
    }
}

const CHUNK: usize = 4096;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Tiles per hierarchy level (`Tiles::TileCount`), levels 0 through the transit level.
fn level_tile_counts() -> &'static [usize; 4] {
    static COUNTS: OnceLock<[usize; 4]> = OnceLock::new();
    COUNTS.get_or_init(|| {
        std::array::from_fn(|l| {
            let level = u8::try_from(l).expect("four levels");
            let tiles = baldr::TileHierarchy::get_tiling(level).expect("levels 0-3 exist");
            tiles.tile_count() as usize
        })
    })
}

fn flat_offsets() -> &'static [usize; 5] {
    static OFFSETS: OnceLock<[usize; 5]> = OnceLock::new();
    OFFSETS.get_or_init(|| {
        let counts = level_tile_counts();
        let mut o = [0usize; 5];
        for l in 0..4 {
            o[l + 1] = o[l] + counts[l];
        }
        o
    })
}

/// `FlatTileCache::get_offset`: level offset + tile id; None for ids outside levels 0-3.
#[inline]
fn flat_index(id: GraphId) -> Option<usize> {
    let l = id.level() as usize;
    if l > 3 || id.tileid() as usize >= level_tile_counts()[l] {
        return None;
    }
    Some(flat_offsets()[l] + id.tileid() as usize)
}

/// Lazily allocated chunks of `OnceLock` slots covering every tile of levels 0-3.
type Chunk<V> = OnceLock<Box<[OnceLock<V>]>>;

struct FlatSlots<V> {
    chunks: Box<[Chunk<V>]>,
}

impl<V> FlatSlots<V> {
    fn new() -> Self {
        let total = flat_offsets()[4];
        Self {
            chunks: (0..total.div_ceil(CHUNK))
                .map(|_| OnceLock::new())
                .collect(),
        }
    }

    fn get(&self, i: usize) -> Option<&V> {
        self.chunks[i / CHUNK].get()?[i % CHUNK].get()
    }

    fn slot(&self, i: usize) -> &OnceLock<V> {
        &self.chunks[i / CHUNK].get_or_init(|| (0..CHUNK).map(|_| OnceLock::new()).collect())
            [i % CHUNK]
    }
}

struct Flight<V> {
    done: Mutex<Option<Result<Option<V>, StoreError>>>,
    cv: Condvar,
}

/// Coalesces concurrent loads of the same tile: one caller runs the loader, the others wait
/// for and share its result (errors included, but nothing is remembered afterwards).
pub struct SingleFlight<V> {
    inflight: Mutex<HashMap<GraphId, Arc<Flight<V>>>>,
}

impl<V: Clone> Default for SingleFlight<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Clone> SingleFlight<V> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            inflight: Mutex::new(HashMap::new()),
        }
    }

    /// Runs `load` unless a load of `id` is already in flight, in which case its result is shared.
    ///
    /// # Errors
    /// The loader's error.
    pub fn run(
        &self,
        id: GraphId,
        load: impl FnOnce() -> Result<Option<V>, StoreError>,
    ) -> Result<Option<V>, StoreError> {
        let (flight, leader) = {
            let mut m = self
                .inflight
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(f) = m.get(&id) {
                (f.clone(), false)
            } else {
                let f = Arc::new(Flight {
                    done: Mutex::new(None),
                    cv: Condvar::new(),
                });
                m.insert(id, f.clone());
                (f, true)
            }
        };
        if leader {
            // remove the flight even if `load` panics
            struct Cleanup<'a, V> {
                sf: &'a SingleFlight<V>,
                id: GraphId,
            }
            impl<V> Drop for Cleanup<'_, V> {
                fn drop(&mut self) {
                    self.sf
                        .inflight
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .remove(&self.id);
                }
            }
            let cleanup = Cleanup { sf: self, id };
            let res = load();
            *flight
                .done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(res.clone());
            drop(cleanup);
            flight.cv.notify_all();
            res
        } else {
            let mut g = flight
                .done
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            while g.is_none() {
                g = flight
                    .cv
                    .wait(g)
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            g.clone().unwrap_or(Ok(None))
        }
    }
}

enum Store<V: Clone + Send + Sync + 'static> {
    Flat(ArcSwap<FlatSlots<V>>),
    Simple(RwLock<HashMap<GraphId, V>>),
    Lru {
        lru: Mutex<Lru<V>>,
        control: LruControl,
    },
}

const NIL: usize = usize::MAX;

struct LruNode<V> {
    id: GraphId,
    value: V,
    size: usize,
    prev: usize,
    next: usize,
}

/// `TileCacheLRU`: a map into a doubly linked list (most recently used at the head), stored in a
/// slab so moving an entry needs no allocation.
struct Lru<V> {
    map: HashMap<GraphId, usize>,
    nodes: Vec<Option<LruNode<V>>>,
    free: Vec<usize>,
    head: usize,
    tail: usize,
    size: usize,
}

impl<V> Lru<V> {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            nodes: Vec::new(),
            free: Vec::new(),
            head: NIL,
            tail: NIL,
            size: 0,
        }
    }

    fn node(&self, i: usize) -> &LruNode<V> {
        self.nodes[i].as_ref().expect("linked lru slot is occupied")
    }

    fn node_mut(&mut self, i: usize) -> &mut LruNode<V> {
        self.nodes[i].as_mut().expect("linked lru slot is occupied")
    }

    fn unlink(&mut self, i: usize) {
        let (prev, next) = {
            let n = self.node(i);
            (n.prev, n.next)
        };
        if prev == NIL {
            self.head = next;
        } else {
            self.node_mut(prev).next = next;
        }
        if next == NIL {
            self.tail = prev;
        } else {
            self.node_mut(next).prev = prev;
        }
    }

    fn link_front(&mut self, i: usize) {
        let head = self.head;
        {
            let n = self.node_mut(i);
            n.prev = NIL;
            n.next = head;
        }
        if head == NIL {
            self.tail = i;
        } else {
            self.node_mut(head).prev = i;
        }
        self.head = i;
    }

    /// `MoveToLruHead`.
    fn move_to_head(&mut self, i: usize) {
        if self.head != i {
            self.unlink(i);
            self.link_front(i);
        }
    }

    /// `TrimToFit`: evicts from the tail until `required` more bytes fit.
    fn trim_to_fit(&mut self, max: usize, required: usize) {
        while (self.size > max || max - self.size < required) && self.tail != NIL {
            let i = self.tail;
            self.unlink(i);
            let n = self.nodes[i].take().expect("linked lru slot is occupied");
            self.size -= n.size;
            self.map.remove(&n.id);
            self.free.push(i);
        }
    }

    fn clear(&mut self) {
        *self = Self::new();
    }
}

/// A shared tile cache. `V` is whatever the reader stores (e.g. `Arc<GraphTile>` or raw bytes);
/// sizes are passed explicitly like `TileCache::Put`.
pub struct TileCache<V: Clone + Send + Sync + 'static> {
    store: Store<V>,
    size: AtomicUsize,
    max: usize,
    flights: SingleFlight<V>,
}

impl<V: Clone + Send + Sync + 'static> std::fmt::Debug for TileCache<V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TileCache")
            .field("size", &self.size())
            .field("max", &self.max)
            .finish_non_exhaustive()
    }
}

impl<V: Clone + Send + Sync + 'static> TileCache<V> {
    #[must_use]
    pub fn new(cfg: CacheConfig) -> Self {
        let store = match cfg.kind {
            CacheKind::Flat => Store::Flat(ArcSwap::from_pointee(FlatSlots::new())),
            CacheKind::Simple => Store::Simple(RwLock::new(HashMap::new())),
            CacheKind::Lru(control) => Store::Lru {
                lru: Mutex::new(Lru::new()),
                control,
            },
        };
        Self {
            store,
            size: AtomicUsize::new(0),
            max: cfg.max_cache_size,
            flights: SingleFlight::new(),
        }
    }

    #[must_use]
    pub fn kind(&self) -> CacheKind {
        match &self.store {
            Store::Flat(_) => CacheKind::Flat,
            Store::Simple(_) => CacheKind::Simple,
            Store::Lru { control, .. } => CacheKind::Lru(*control),
        }
    }

    #[must_use]
    pub fn get(&self, id: GraphId) -> Option<V> {
        match &self.store {
            Store::Flat(s) => s.load().get(flat_index(id)?).cloned(),
            Store::Simple(m) => m
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&id)
                .cloned(),
            Store::Lru { lru, .. } => {
                let mut l = lock(lru);
                let i = *l.map.get(&id)?;
                l.move_to_head(i);
                Some(l.node(i).value.clone())
            }
        }
    }

    /// `Contains`: unlike `get`, does not refresh the LRU position.
    #[must_use]
    pub fn contains(&self, id: GraphId) -> bool {
        match &self.store {
            Store::Lru { lru, .. } => lock(lru).map.contains_key(&id),
            _ => self.get(id).is_some(),
        }
    }

    /// `TileCache::Put`. Returns the cached value (for Flat, an existing entry wins).
    ///
    /// # Errors
    /// LRU only: a tile larger than the whole budget (C++ throws the same).
    pub fn put(&self, id: GraphId, value: V, size: usize) -> Result<V, StoreError> {
        match &self.store {
            Store::Flat(s) => {
                let Some(i) = flat_index(id) else {
                    return Ok(value);
                };
                let slots = s.load();
                let slot = slots.slot(i);
                let mut inserted = false;
                let v = slot.get_or_init(|| {
                    inserted = true;
                    value
                });
                if inserted {
                    self.size.fetch_add(size, Ordering::Relaxed);
                }
                Ok(v.clone())
            }
            Store::Simple(m) => {
                let mut m = m.write().unwrap_or_else(std::sync::PoisonError::into_inner);
                // like SimpleTileCache, an overwrite still adds its size
                self.size.fetch_add(size, Ordering::Relaxed);
                Ok(m.entry(id).or_insert(value).clone())
            }
            Store::Lru { lru, control } => {
                if size > self.max {
                    return Err(StoreError::Config(
                        "TileCacheLRU: tile size is bigger than max cache size".into(),
                    ));
                }
                let hard = *control == LruControl::Hard;
                let mut l = lock(lru);
                if let Some(&i) = l.map.get(&id) {
                    let old = l.node(i).size;
                    // moved first so trimming cannot evict the entry being updated
                    l.move_to_head(i);
                    if hard && size > old {
                        l.trim_to_fit(self.max, size - old);
                    }
                    let n = l.node_mut(i);
                    n.value = value.clone();
                    n.size = size;
                    l.size = l.size - old + size;
                } else {
                    if hard {
                        l.trim_to_fit(self.max, size);
                    }
                    let node = LruNode {
                        id,
                        value: value.clone(),
                        size,
                        prev: NIL,
                        next: NIL,
                    };
                    let i = if let Some(i) = l.free.pop() {
                        l.nodes[i] = Some(node);
                        i
                    } else {
                        l.nodes.push(Some(node));
                        l.nodes.len() - 1
                    };
                    l.link_front(i);
                    l.map.insert(id, i);
                    l.size += size;
                }
                Ok(value)
            }
        }
    }

    /// Cached value, or `load()` run once across all concurrent callers for `id`; successful
    /// `Some` results are cached with `size_of`. `None` and errors are never cached.
    ///
    /// # Errors
    /// Whatever `load` returns (shared with the waiters of the same flight).
    pub fn get_or_load(
        &self,
        id: GraphId,
        size_of: impl Fn(&V) -> usize,
        load: impl FnOnce() -> Result<Option<V>, StoreError>,
    ) -> Result<Option<V>, StoreError> {
        if let Some(v) = self.get(id) {
            return Ok(Some(v));
        }
        self.flights.run(id, || {
            if let Some(v) = self.get(id) {
                return Ok(Some(v));
            }
            match load()? {
                Some(v) => {
                    let size = size_of(&v);
                    self.put(id, v, size).map(Some)
                }
                None => Ok(None),
            }
        })
    }

    /// Bytes accounted for.
    #[must_use]
    pub fn size(&self) -> usize {
        match &self.store {
            Store::Lru { lru, .. } => lock(lru).size,
            _ => self.size.load(Ordering::Relaxed),
        }
    }

    #[must_use]
    pub fn max_size(&self) -> usize {
        self.max
    }

    /// `OverCommitted`: more than `max_cache_size` bytes held.
    #[must_use]
    pub fn over_committed(&self) -> bool {
        self.size() > self.max
    }

    /// `Clear`.
    pub fn clear(&self) {
        match &self.store {
            Store::Flat(s) => s.store(Arc::new(FlatSlots::new())),
            Store::Simple(m) => m
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear(),
            Store::Lru { lru, .. } => lock(lru).clear(),
        }
        self.size.store(0, Ordering::Relaxed);
    }

    /// `Trim`: Flat and Simple clear everything, LRU evicts least recently used tiles until the
    /// budget fits.
    pub fn trim(&self) {
        match &self.store {
            Store::Lru { lru, .. } => lock(lru).trim_to_fit(self.max, 0),
            _ => self.clear(),
        }
    }

    #[must_use]
    pub fn entry_count(&self) -> u64 {
        match &self.store {
            Store::Lru { lru, .. } => lock(lru).map.len() as u64,
            Store::Simple(m) => m
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .len() as u64,
            Store::Flat(s) => {
                let s = s.load();
                s.chunks
                    .iter()
                    .filter_map(|c| c.get())
                    .map(|c| c.iter().filter(|x| x.get().is_some()).count() as u64)
                    .sum()
            }
        }
    }
}
