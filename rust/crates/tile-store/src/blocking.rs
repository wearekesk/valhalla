//! `BlockingAdapter`: runs an `AsyncTileSource` on a dedicated IO tokio runtime behind the sync
//! `TileSource` facade. Callers (`GraphReader` on `spawn_blocking` threads) block on a channel, so
//! the adapter never needs to be inside, and never blocks, the service runtime.

use std::future::Future;
use std::sync::{Arc, OnceLock};

use crate::prefetch::{PrefetchConfig, PrefetchStats, Prefetcher};
use crate::{
    AsyncTileSource, GraphId, SourceInfo, StoreError, TileBytes, TileKey, TileSource, interrupt,
};

/// A dedicated multi-threaded tokio runtime for tile IO.
#[derive(Debug)]
pub struct IoRuntime {
    rt: tokio::runtime::Runtime,
}

impl IoRuntime {
    /// # Errors
    /// The runtime could not be created.
    pub fn new(worker_threads: usize) -> Result<Self, StoreError> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(worker_threads.max(1))
            .thread_name("tile-io")
            .enable_all()
            .build()
            .map_err(|e| StoreError::io("tile-io runtime", e))?;
        Ok(Self { rt })
    }

    /// The process-wide IO runtime (4 workers), created on first use.
    ///
    /// # Panics
    /// If the OS refuses to create the runtime threads.
    #[must_use]
    pub fn shared() -> Arc<Self> {
        static RT: OnceLock<Arc<IoRuntime>> = OnceLock::new();
        RT.get_or_init(|| Arc::new(Self::new(4).expect("failed to start the tile-io runtime")))
            .clone()
    }

    #[must_use]
    pub fn handle(&self) -> &tokio::runtime::Handle {
        self.rt.handle()
    }

    /// Runs `fut` on the IO runtime and blocks the calling thread until it finishes. Safe to call
    /// from any thread, including threads of another tokio runtime.
    ///
    /// # Panics
    /// Re-raises a panic from `fut`.
    pub fn run<T: Send + 'static>(&self, fut: impl Future<Output = T> + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        self.rt.spawn(async move {
            let _ = tx.send(fut.await);
        });
        match rx.recv() {
            Ok(v) => v,
            Err(std::sync::mpsc::RecvError) => panic!("tile-io task panicked"),
        }
    }
}

pub struct BlockingAdapter<S: AsyncTileSource> {
    inner: Arc<S>,
    rt: Arc<IoRuntime>,
    prefetch: Option<Arc<Prefetcher>>,
}

impl<S: AsyncTileSource> std::fmt::Debug for BlockingAdapter<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BlockingAdapter")
            .field("source", &self.inner.describe())
            .finish_non_exhaustive()
    }
}

impl<S: AsyncTileSource> BlockingAdapter<S> {
    #[must_use]
    pub fn new(inner: Arc<S>, rt: Arc<IoRuntime>) -> Self {
        Self {
            inner,
            rt,
            prefetch: None,
        }
    }

    /// Enables neighbour prefetch (see [`crate::prefetch`]); a radius of 0 leaves it off.
    #[must_use]
    pub fn with_prefetch(mut self, cfg: &PrefetchConfig) -> Self {
        self.prefetch = (cfg.radius > 0).then(|| Arc::new(Prefetcher::new(cfg)));
        self
    }

    /// Prefetch counters, when prefetch is on.
    #[must_use]
    pub fn prefetch_stats(&self) -> Option<&PrefetchStats> {
        self.prefetch.as_deref().map(Prefetcher::stats)
    }

    fn fetch(
        &self,
        key: TileKey,
    ) -> impl Future<Output = Result<Option<TileBytes>, StoreError>> + Send + 'static {
        let s = self.inner.clone();
        let pf = self.prefetch.clone();
        async move {
            match pf {
                Some(pf) => pf.get(&s, key).await,
                None => s.get(key).await,
            }
        }
    }

    #[must_use]
    pub fn inner(&self) -> &Arc<S> {
        &self.inner
    }

    #[must_use]
    pub fn runtime(&self) -> &Arc<IoRuntime> {
        &self.rt
    }
}

impl<S: AsyncTileSource> TileSource for BlockingAdapter<S> {
    /// The fetch sees the calling thread's [`interrupt`](crate::interrupt) only.
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        self.rt
            .run(tracing::Instrument::in_current_span(interrupt::scope(
                interrupt::current(),
                self.fetch(key),
            )))
    }

    /// All keys are fetched concurrently on the IO runtime.
    fn get_many(&self, keys: &[TileKey]) -> Vec<Result<Option<TileBytes>, StoreError>> {
        let futs: Vec<_> = keys.iter().map(|&k| self.fetch(k)).collect();
        self.rt
            .run(tracing::Instrument::in_current_span(interrupt::scope(
                interrupt::current(),
                futures::future::join_all(futs),
            )))
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        self.inner.contains(key)
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        self.inner.list(level)
    }

    fn tileset_id(&self) -> Option<u16> {
        self.inner.tileset_id()
    }

    fn describe(&self) -> SourceInfo {
        self.inner.describe()
    }
}
