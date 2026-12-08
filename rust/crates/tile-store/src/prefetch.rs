//! Neighbour prefetch for remote sources (`mjolnir.tile_store.prefetch_*`): the first time a
//! request touches a graph tile, the same-level tiles around it that the remote index lists are
//! fetched in the background on the IO runtime. A later request for one of them takes the
//! in-flight (or finished) fetch instead of issuing its own GET.
//!
//! A prefetch never records a failed download and never stores a negative result: a failed or
//! empty prefetch is dropped and the request that wanted the tile fetches it itself, with the
//! usual failure bookkeeping. Prefetches run outside every request's interrupt scope, so an
//! interrupted request stops waiting without cancelling a fetch other requests may share.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use baldr::TileHierarchy;
use futures::FutureExt;
use futures::future::Shared;
use tokio::sync::Semaphore;

use crate::{AsyncTileSource, BoxFuture, GraphId, StoreError, TileBytes, TileKey, interrupt};

/// Default `prefetch_max_inflight`.
pub const DEFAULT_MAX_INFLIGHT: usize = 16;
/// Default `prefetch_max_bytes`.
pub const DEFAULT_MAX_BYTES: usize = 64 << 20;

/// Limits shared by every prefetcher that uses it: concurrent prefetch GETs, and bytes of
/// prefetched tiles no request has taken yet (the oldest are dropped beyond it).
#[derive(Debug)]
pub struct PrefetchBudget {
    permits: Arc<Semaphore>,
    max_bytes: usize,
    bytes: AtomicUsize,
}

impl PrefetchBudget {
    #[must_use]
    pub fn new(max_inflight: usize, max_bytes: usize) -> Arc<Self> {
        Arc::new(Self {
            permits: Arc::new(Semaphore::new(max_inflight)),
            max_bytes,
            bytes: AtomicUsize::new(0),
        })
    }

    /// The process-wide budget; the first caller's limits win.
    #[must_use]
    pub fn shared(max_inflight: usize, max_bytes: usize) -> Arc<Self> {
        static B: OnceLock<Arc<PrefetchBudget>> = OnceLock::new();
        B.get_or_init(|| Self::new(max_inflight, max_bytes)).clone()
    }

    /// Bytes of finished prefetches waiting for a request.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }

    fn release(&self, n: usize) {
        self.bytes.fetch_sub(n, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone)]
pub struct PrefetchConfig {
    /// rings of neighbours: 1 = the 8 surrounding tiles, 0 = off
    pub radius: u32,
    pub budget: Arc<PrefetchBudget>,
}

/// Counters for tests and benchmarks.
#[derive(Debug, Default)]
pub struct PrefetchStats {
    /// prefetch GETs started
    pub started: AtomicU64,
    /// prefetches that returned a tile
    pub completed: AtomicU64,
    /// prefetches that failed or found nothing (dropped, never remembered)
    pub failed: AtomicU64,
    /// requests served by a prefetch
    pub hits: AtomicU64,
    /// finished prefetches dropped to stay within the byte budget
    pub evicted: AtomicU64,
    /// neighbours not prefetched because the budget was exhausted
    pub skipped: AtomicU64,
}

type Flight = Shared<BoxFuture<'static, Result<Option<TileBytes>, StoreError>>>;

struct Entry {
    flight: Flight,
    /// size once finished successfully (counted in the budget)
    ready: Option<usize>,
    seq: u64,
}

#[derive(Default)]
struct State {
    /// tiles a request asked for
    touched: HashSet<GraphId>,
    /// tiles prefetched once already
    prefetched: HashSet<GraphId>,
    flights: HashMap<GraphId, Entry>,
    /// finished flights, oldest first (entries may be stale)
    ready: VecDeque<(GraphId, u64)>,
    seq: u64,
}

pub(crate) struct Prefetcher {
    radius: i32,
    budget: Arc<PrefetchBudget>,
    state: Mutex<State>,
    stats: PrefetchStats,
}

impl Drop for Prefetcher {
    fn drop(&mut self) {
        let st = self
            .state
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let held: usize = st.flights.values().filter_map(|e| e.ready).sum();
        self.budget.release(held);
    }
}

/// The same-level tiles within `radius` rings of `base`, wrapping around the antimeridian.
pub(crate) fn neighbours(base: GraphId, radius: i32) -> Vec<GraphId> {
    let Ok(level) = u8::try_from(base.level()) else {
        return Vec::new();
    };
    let Ok(tiles) = TileHierarchy::get_tiling(level) else {
        return Vec::new();
    };
    let Ok(tileid) = i32::try_from(base.tileid()) else {
        return Vec::new();
    };
    let (row, col) = tiles.get_row_column(tileid);
    let (nrows, ncols) = (tiles.nrows(), tiles.ncolumns());
    let mut out = Vec::with_capacity(usize::try_from((2 * radius + 1).pow(2) - 1).unwrap_or(0));
    for dr in -radius..=radius {
        for dc in -radius..=radius {
            if dr == 0 && dc == 0 {
                continue;
            }
            let r = row + dr;
            if !(0..nrows).contains(&r) {
                continue;
            }
            let mut c = col + dc;
            if !(0..ncols).contains(&c) {
                if !tiles.wrapx() {
                    continue;
                }
                c = c.rem_euclid(ncols);
            }
            let id = tiles.tile_id_col_row(c, r);
            if id != tileid
                && let Ok(id) = u32::try_from(id)
            {
                out.push(GraphId::new(id, base.level(), 0));
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

tokio::task_local! {
    static PREFETCH: ();
}

/// Whether the running task is a prefetch: its GETs are bounded by the prefetch budget instead
/// of the transport's per-request slots.
#[cfg(feature = "http")]
pub(crate) fn in_prefetch() -> bool {
    PREFETCH.try_with(|()| ()).is_ok()
}

fn interrupted(base: GraphId) -> StoreError {
    StoreError::Io {
        path: format!("tile {base}"),
        source: std::io::Error::new(std::io::ErrorKind::Interrupted, "Interrupt"),
    }
}

impl Prefetcher {
    pub(crate) fn new(cfg: &PrefetchConfig) -> Self {
        Self {
            radius: i32::try_from(cfg.radius).unwrap_or(i32::MAX).min(8),
            budget: cfg.budget.clone(),
            state: Mutex::new(State::default()),
            stats: PrefetchStats::default(),
        }
    }

    pub(crate) fn stats(&self) -> &PrefetchStats {
        &self.stats
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A request's fetch of `key`, through a prefetch of it when there is one. Must run on the
    /// IO runtime.
    pub(crate) async fn get<S: AsyncTileSource>(
        self: &Arc<Self>,
        source: &Arc<S>,
        key: TileKey,
    ) -> Result<Option<TileBytes>, StoreError> {
        let TileKey::Graph(id) = key else {
            return source.get(key).await;
        };
        if !crate::valid_graph_id(id) {
            return source.get(key).await;
        }
        let base = id.tile_base();
        let (first, flight) = {
            let mut st = self.lock();
            let first = st.touched.insert(base);
            let flight = st.flights.get(&base).map(|e| (e.flight.clone(), e.seq));
            (first, flight)
        };
        if first {
            self.spawn_neighbours(source, base);
        }
        if let Some((flight, seq)) = flight {
            // an interrupted request leaves the prefetch to whoever asks next
            let res = match interrupt::task_current() {
                None => flight.await,
                Some(int) => tokio::select! {
                    r = flight => r,
                    () = interrupt::wait(int) => return Err(interrupted(base)),
                },
            };
            {
                let mut st = self.lock();
                if st.flights.get(&base).is_some_and(|e| e.seq == seq)
                    && let Some(e) = st.flights.remove(&base)
                    && let Some(n) = e.ready
                {
                    self.budget.release(n);
                }
            }
            if let Ok(Some(tile)) = res {
                self.stats.hits.fetch_add(1, Ordering::Relaxed);
                source.adopt(TileKey::Graph(base), &tile);
                return Ok(Some(tile));
            }
        }
        source.get(key).await
    }

    fn spawn_neighbours<S: AsyncTileSource>(self: &Arc<Self>, source: &Arc<S>, base: GraphId) {
        if self.radius <= 0 {
            return;
        }
        let candidates: Vec<GraphId> = neighbours(base, self.radius)
            .into_iter()
            .filter(|&n| source.prefetchable(TileKey::Graph(n)))
            .collect();
        if candidates.is_empty() {
            return;
        }
        let mut st = self.lock();
        for n in candidates {
            if st.touched.contains(&n) || st.prefetched.contains(&n) {
                continue;
            }
            if self.budget.held_bytes() >= self.budget.max_bytes {
                self.stats.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let Ok(permit) = self.budget.permits.clone().try_acquire_owned() else {
                self.stats.skipped.fetch_add(1, Ordering::Relaxed);
                continue;
            };
            st.prefetched.insert(n);
            st.seq += 1;
            let seq = st.seq;
            let (src, me) = (source.clone(), self.clone());
            let task = tokio::spawn(PREFETCH.scope(
                (),
                interrupt::scope(None, async move {
                    let res = src.prefetch(TileKey::Graph(n)).await;
                    drop(permit);
                    me.finish(n, seq, &res);
                    res
                }),
            ));
            let flight: BoxFuture<'static, _> = Box::pin(async move {
                task.await.unwrap_or_else(|e| {
                    Err(StoreError::Io {
                        path: format!("prefetch of tile {n}"),
                        source: std::io::Error::other(e.to_string()),
                    })
                })
            });
            self.stats.started.fetch_add(1, Ordering::Relaxed);
            st.flights.insert(
                n,
                Entry {
                    flight: flight.shared(),
                    ready: None,
                    seq,
                },
            );
        }
    }

    fn finish(&self, id: GraphId, seq: u64, res: &Result<Option<TileBytes>, StoreError>) {
        let mut st = self.lock();
        let live = st.flights.get(&id).is_some_and(|e| e.seq == seq);
        let Ok(Some(tile)) = res else {
            self.stats.failed.fetch_add(1, Ordering::Relaxed);
            if live {
                st.flights.remove(&id);
            }
            return;
        };
        self.stats.completed.fetch_add(1, Ordering::Relaxed);
        if !live {
            return;
        }
        if let Some(e) = st.flights.get_mut(&id) {
            e.ready = Some(tile.len());
        }
        self.budget.bytes.fetch_add(tile.len(), Ordering::Relaxed);
        st.ready.push_back((id, seq));
        while self.budget.held_bytes() > self.budget.max_bytes {
            let Some((old, old_seq)) = st.ready.pop_front() else {
                break;
            };
            if let Some(e) = st.flights.get(&old)
                && e.seq == old_seq
                && let Some(n) = e.ready
            {
                st.flights.remove(&old);
                self.budget.release(n);
                self.stats.evicted.fetch_add(1, Ordering::Relaxed);
            }
        }
        if st.ready.len() > 2 * st.flights.len() + 64 {
            let State { ready, flights, .. } = &mut *st;
            ready.retain(|(i, s)| flights.get(i).is_some_and(|e| e.seq == *s));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_of_a_tile() {
        // level 2 is 1440 x 720 tiles
        let id = GraphId::new(756_425, 2, 0);
        let n = neighbours(id, 1);
        assert_eq!(n.len(), 8);
        for d in [1, 1439, 1440, 1441] {
            assert!(n.contains(&GraphId::new(756_425 - d, 2, 0)));
            assert!(n.contains(&GraphId::new(756_425 + d, 2, 0)));
        }
        assert_eq!(neighbours(id, 2).len(), 24);
        // bottom-left corner: the row below does not exist, columns wrap
        let n = neighbours(GraphId::new(0, 2, 0), 1);
        assert_eq!(n.len(), 5);
        assert!(n.contains(&GraphId::new(1439, 2, 0)));
        assert!(n.contains(&GraphId::new(1440 + 1439, 2, 0)));
    }
}
