//! `incident_singleton_t` (`src/baldr/incident_singleton.h`): a background thread keeps per-tile
//! `IncidentsTile`s loaded from `mjolnir.incident_dir` (directory scan mode) or from the tiles
//! named in the `mjolnir.incident_log` changelog (memory mapped log mode).
//!
//! C++ keeps one detached watcher per process. Here the watcher belongs to its reader and stops
//! when the reader is dropped.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arc_swap::ArcSwapOption;
use baldr::{GraphId, GraphTile};
use prost::Message;
use tracing::{debug, error, info, warn};

use crate::error::ReaderError;

pub use proto::IncidentsTile;

/// `DEFAULT_MAX_LOADING_LATENCY`, seconds.
pub const DEFAULT_MAX_LOADING_LATENCY: i64 = 60;

/// The `mjolnir` keys the watcher reads.
#[derive(Debug, Clone, Default)]
pub struct IncidentConfig {
    pub incident_log: String,
    pub incident_dir: String,
    /// seconds; also how long the constructor waits for the first load
    pub max_loading_latency: i64,
}

impl IncidentConfig {
    #[must_use]
    pub fn from_config(mjolnir: &config::Config) -> Self {
        Self {
            incident_log: mjolnir.get_or("incident_log", String::new()),
            incident_dir: mjolnir.get_or("incident_dir", String::new()),
            max_loading_latency: mjolnir
                .get_or("incident_max_loading_latency", DEFAULT_MAX_LOADING_LATENCY),
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `state_t`: what the watcher thread shares with readers.
#[derive(Debug, Default)]
pub struct IncidentState {
    /// the watcher finished its first pass
    initialized: AtomicBool,
    /// the tileset is static, so no slots are ever added after the first pass
    lock_free: AtomicBool,
    /// the owner went away; the watcher stops at its next wake up
    stop: AtomicBool,
    signal: Condvar,
    mutex: Mutex<()>,
    cache: RwLock<HashMap<GraphId, ArcSwapOption<IncidentsTile>>>,
}

impl IncidentState {
    #[must_use]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn read(
        &self,
    ) -> std::sync::RwLockReadGuard<'_, HashMap<GraphId, ArcSwapOption<IncidentsTile>>> {
        self.cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn write(
        &self,
    ) -> std::sync::RwLockWriteGuard<'_, HashMap<GraphId, ArcSwapOption<IncidentsTile>>> {
        self.cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[must_use]
    pub fn is_initialized(&self) -> bool {
        self.initialized.load(Ordering::Acquire)
    }

    /// Marks the first pass done (or not) and wakes the constructor.
    pub fn set_initialized(&self, initialized: bool) {
        let _g = lock(&self.mutex);
        self.initialized.store(initialized, Ordering::Release);
        self.signal.notify_all();
    }

    #[must_use]
    pub fn is_lock_free(&self) -> bool {
        self.lock_free.load(Ordering::Acquire)
    }

    pub fn set_lock_free(&self, lock_free: bool) {
        self.lock_free.store(lock_free, Ordering::Release);
    }

    /// Number of slots in the cache (loaded or not).
    #[must_use]
    pub fn len(&self) -> usize {
        self.read().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.read().is_empty()
    }

    /// Whether `tile_id` has a slot.
    #[must_use]
    pub fn contains(&self, tile_id: GraphId) -> bool {
        self.read().contains_key(&tile_id)
    }

    /// The loaded tile of a slot.
    #[must_use]
    pub fn get(&self, tile_id: GraphId) -> Option<Arc<IncidentsTile>> {
        self.read().get(&tile_id)?.load_full()
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// Sleeps up to `secs` seconds, returning early when stopped.
    fn sleep(&self, secs: i64) {
        let deadline = Instant::now() + Duration::from_secs(u64::try_from(secs).unwrap_or(0));
        let mut g = lock(&self.mutex);
        while !self.stopped() {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            g = self
                .signal
                .wait_timeout(g, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
    }
}

/// `read_tile`: an incident tile from disk; `None` when the file is missing, does not parse, or
/// has no locations.
#[must_use]
pub fn read_tile(filename: &Path) -> Option<Arc<IncidentsTile>> {
    let buffer = std::fs::read(filename).ok()?;
    let Ok(tile) = IncidentsTile::decode(buffer.as_slice()) else {
        warn!("Incident Watcher failed to parse {}", filename.display());
        return None;
    };
    if tile.locations.is_empty() {
        return None;
    }
    Some(Arc::new(tile))
}

/// `update_tile`: stores `tile` (or clears the slot with `None`). A new slot is only added when
/// the tileset is not static; returns whether the slot was updated.
pub fn update_tile(
    state: &IncidentState,
    tile_id: GraphId,
    tile: Option<Arc<IncidentsTile>>,
) -> bool {
    let loaded = tile.is_some();
    {
        let cache = state.read();
        if let Some(slot) = cache.get(&tile_id) {
            slot.store(tile);
            debug!(
                "Incident watcher {} {}",
                if loaded { "loaded" } else { "unloaded" },
                tile_id.value
            );
            return true;
        }
    }
    if state.is_lock_free() {
        warn!(
            "Incident watcher skipped {} because it was not found in the configured tile extract",
            tile_id.value
        );
        return false;
    }
    state.write().entry(tile_id).or_default().store(tile);
    debug!(
        "Incident watcher {} {}",
        if loaded { "loaded" } else { "unloaded" },
        tile_id.value
    );
    true
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn mtime_secs(path: &Path) -> Option<i64> {
    let m = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(
        m.duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX)),
    )
}

/// The memory mapped changelog: little-endian `u64` entries, 25 bits of tile id then 39 bits of
/// timestamp.
struct ChangeLog {
    path: PathBuf,
    map: Option<memmap2::Mmap>,
}

impl ChangeLog {
    fn open(path: &Path) -> std::io::Result<Self> {
        let file = std::fs::File::open(path)?;
        let len = file.metadata()?.len();
        // SAFETY: the log is only read; writers update whole entries in place
        let map = if len == 0 {
            None
        } else {
            Some(unsafe { memmap2::Mmap::map(&file)? })
        };
        Ok(Self {
            path: path.to_path_buf(),
            map,
        })
    }

    fn entries(&self) -> Vec<u64> {
        let Some(m) = &self.map else {
            return Vec::new();
        };
        m.as_chunks::<8>()
            .0
            .iter()
            .map(|c| u64::from_le_bytes(*c))
            .collect()
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk(&path, out);
        } else {
            out.push(path);
        }
    }
}

/// Interrupt for [`watch`]: called after each pass with the pass count; true stops the loop.
pub type WatchInterrupt = Box<dyn FnMut(usize) -> bool + Send>;

/// `watch`: the watcher thread's loop. Each pass loads every tile whose changelog timestamp or
/// file modification time is at or after the previous pass, and clears tiles that disappeared.
/// A non-empty `tileset` (a static extract) preallocates every slot so lookups never add any.
#[allow(clippy::implicit_hasher)]
pub fn watch(
    config: &IncidentConfig,
    tileset: &HashSet<GraphId>,
    state: &IncidentState,
    mut interrupt: Option<WatchInterrupt>,
) {
    info!("Incident watcher started");
    let inc_log_path = PathBuf::from(&config.incident_log);
    let mut changelog = if config.incident_log.is_empty() {
        None
    } else {
        ChangeLog::open(&inc_log_path).ok()
    };
    let mut inc_dir = PathBuf::new();
    let mut inc_dir_exists = false;
    if changelog.is_some() {
        info!("Incident watcher configured for mmap changelog mode");
    } else {
        inc_dir = PathBuf::from(&config.incident_dir);
        inc_dir_exists = !config.incident_dir.is_empty() && inc_dir.is_dir();
        if inc_dir_exists {
            info!("Incident watcher configured for directory scan mode");
        }
    }

    if changelog.is_none() && !inc_dir_exists {
        info!("Incident watcher disabled");
        state.set_initialized(true);
        return;
    }

    state.set_lock_free(!tileset.is_empty());
    {
        let mut cache = state.write();
        cache.reserve(tileset.len());
        for &tile_id in tileset {
            cache.insert(tile_id, ArcSwapOption::empty());
        }
    }

    let mut run_count: usize = 0;
    let mut last_scan: i64 = 0;
    let mut seen: HashSet<GraphId> = HashSet::with_capacity(tileset.len());
    loop {
        let current_scan = now_secs();
        let mut update_count: usize = 0;
        seen.clear();

        if let Some(log) = changelog.as_mut() {
            // a static tileset keeps its original mapping
            if !state.is_lock_free() {
                let Ok(l) = ChangeLog::open(&log.path) else {
                    error!(
                        "Incident watcher could not map incident_log: {}",
                        log.path.display()
                    );
                    break;
                };
                *log = l;
            }
            for entry in log.entries() {
                let tile_id = GraphId::from_value(((1u64 << 25) - 1) & entry);
                seen.insert(tile_id);
                let timestamp = ((entry >> 25) & ((1u64 << 39) - 1)) as i64;
                if last_scan <= timestamp {
                    let Ok(suffix) = GraphTile::file_suffix(tile_id, ".pbf", None) else {
                        continue;
                    };
                    let file_location = log
                        .path
                        .parent()
                        .unwrap_or_else(|| Path::new(""))
                        .join(suffix);
                    update_count +=
                        usize::from(update_tile(state, tile_id, read_tile(&file_location)));
                }
            }
        } else if inc_dir_exists {
            let mut files = Vec::new();
            walk(&inc_dir, &mut files);
            for path in files {
                if !path.is_file() {
                    continue;
                }
                let generic = path
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                let Ok(tile_id) = GraphId::from_tile_path(&generic) else {
                    continue;
                };
                if !tile_id.is_valid() {
                    continue;
                }
                seen.insert(tile_id);
                if let Some(m_time) = mtime_secs(&path)
                    && last_scan <= m_time
                {
                    update_count += usize::from(update_tile(state, tile_id, read_tile(&path)));
                }
            }
        }

        // tiles no longer in the directory or changelog are cleared
        let gone: Vec<GraphId> = state
            .read()
            .iter()
            .filter(|(id, t)| !seen.contains(id) && t.load().is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            update_count += usize::from(update_tile(state, id, None));
        }

        last_scan = current_scan;
        let latency = now_secs() - current_scan;
        let mut wait = 0;
        if latency > config.max_loading_latency {
            warn!("Incident watcher is not meeting max loading latency requirement");
        } else {
            wait = config.max_loading_latency - latency;
        }
        info!("Incident watcher updated {update_count} tiles in {latency} seconds");

        if run_count == 0 {
            info!("Incident watcher initialized");
            state.set_initialized(true);
        }
        run_count += 1;

        state.sleep(wait);
        if state.stopped() || interrupt.as_mut().is_some_and(|f| f(run_count)) {
            break;
        }
    }
    info!("Incident watcher has stopped");
}

/// The watch loop a [`IncidentWatcher`] runs on its thread.
pub type WatchFunction = Box<
    dyn FnOnce(IncidentConfig, HashSet<GraphId>, Arc<IncidentState>, Option<WatchInterrupt>) + Send,
>;

/// The incident cache plus the thread that keeps it current.
#[derive(Debug)]
pub struct IncidentWatcher {
    state: Arc<IncidentState>,
}

impl Drop for IncidentWatcher {
    fn drop(&mut self) {
        let _g = lock(&self.state.mutex);
        self.state.stop.store(true, Ordering::Release);
        self.state.signal.notify_all();
    }
}

impl IncidentWatcher {
    /// Starts the watcher for the `mjolnir` config. `tileset` is the static extract's tile set,
    /// empty for tile directories.
    ///
    /// # Errors
    /// "Unable to initialize incident watcher in the configured time period".
    pub fn start(mjolnir: &config::Config, tileset: HashSet<GraphId>) -> Result<Self, ReaderError> {
        Self::with_watch(
            IncidentConfig::from_config(mjolnir),
            tileset,
            Box::new(|config, tileset, state, interrupt| {
                watch(&config, &tileset, &state, interrupt);
            }),
        )
    }

    /// Starts `watch_func` on a thread and waits up to `max_loading_latency` seconds for it to
    /// report its first pass.
    ///
    /// # Errors
    /// The watcher did not initialize in time.
    pub fn with_watch(
        config: IncidentConfig,
        tileset: HashSet<GraphId>,
        watch_func: WatchFunction,
    ) -> Result<Self, ReaderError> {
        let state = IncidentState::new();
        let latency = config.max_loading_latency;
        let thread_state = state.clone();
        let me = Self { state };
        std::thread::Builder::new()
            .name("incident-watcher".into())
            .spawn(move || watch_func(config, tileset, thread_state, None))
            .map_err(|e| {
                ReaderError::runtime(format!("Unable to start the incident watcher: {e}"))
            })?;

        let deadline = Instant::now() + Duration::from_secs(u64::try_from(latency).unwrap_or(0));
        let mut g = lock(&me.state.mutex);
        while !me.state.is_initialized() {
            let now = Instant::now();
            if now >= deadline {
                drop(g);
                return Err(ReaderError::runtime(
                    "Unable to initialize incident watcher in the configured time period",
                ));
            }
            g = me
                .state
                .signal
                .wait_timeout(g, deadline - now)
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .0;
        }
        drop(g);
        Ok(me)
    }

    /// `get`: the incident tile of `tile_id`, if one is loaded.
    #[must_use]
    pub fn get(&self, tile_id: GraphId) -> Option<Arc<IncidentsTile>> {
        self.state.get(tile_id)
    }

    #[must_use]
    pub fn state(&self) -> &Arc<IncidentState> {
        &self.state
    }
}
