//! Neighbour prefetch over a remote tar: one GET per tile, failures that never poison later
//! requests, interrupts that do not cancel shared prefetches, and the budget.

mod common;

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::{HeaderMap, header};
use common::{Fault, ServeOptions, make_tile, serve_with, tar_url, write_tiles};
use tile_store::blocking::{BlockingAdapter, IoRuntime};
use tile_store::http::{HttpConfig, HttpSource, HttpSourceOptions};
use tile_store::prefetch::{PrefetchBudget, PrefetchConfig, PrefetchStats};
use tile_store::tar::build_extract;
use tile_store::{GraphId, StoreError, TileKey, TileSource, interrupt};

const CENTER: u32 = 756_425;

fn tile(dr: i32, dc: i32) -> GraphId {
    GraphId::new(CENTER.checked_add_signed(dr * 1440 + dc).unwrap(), 2, 0)
}

/// A 5x5 block of level-2 tiles around `CENTER`.
struct Grid {
    tmp: tempfile::TempDir,
    tiles: BTreeMap<GraphId, Vec<u8>>,
    /// tar byte offset of each tile's data
    offsets: BTreeMap<u64, GraphId>,
}

fn grid() -> Grid {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("tiles");
    let mut tiles = BTreeMap::new();
    for dr in -2..=2 {
        for dc in -2..=2 {
            let id = tile(dr, dc);
            tiles.insert(
                id,
                make_tile(id, common::BUILD_ID, 1000 + id.tileid() as usize % 97),
            );
        }
    }
    write_tiles(&dir, &tiles);
    let tar = tmp.path().join("tiles.tar");
    build_extract(&dir, &tar, None).unwrap();
    let bytes = std::fs::read(&tar).unwrap();
    let size = std::str::from_utf8(&bytes[124..135]).unwrap();
    let size = usize::from_str_radix(size.trim_matches(char::from(0)).trim(), 8).unwrap();
    let offsets = tile_store::tar::parse_index(&bytes[512..512 + size])
        .into_iter()
        .map(|(id, off, _)| (off, id))
        .collect();
    Grid {
        tmp,
        tiles,
        offsets,
    }
}

impl Grid {
    fn tar(&self) -> std::path::PathBuf {
        self.tmp.path().join("tiles.tar")
    }

    /// The tile a `Range` request reads, if it reads one.
    fn tile_of(&self, h: &HeaderMap) -> Option<GraphId> {
        let r = h.get(header::RANGE)?.to_str().ok()?;
        let start: u64 = r.strip_prefix("bytes=")?.split('-').next()?.parse().ok()?;
        self.offsets.get(&start).copied()
    }
}

fn source(
    g: &Grid,
    opts: ServeOptions,
    prefetch: Option<PrefetchConfig>,
    tile_dir: Option<&std::path::Path>,
) -> BlockingAdapter<HttpSource> {
    let log = opts.log.clone();
    let base = serve_with(&g.tmp.path().join("tiles"), &g.tar(), None, opts);
    let rt = IoRuntime::shared();
    let src = rt
        .run(HttpSource::connect(HttpSourceOptions {
            tile_url: tar_url(&base),
            http: HttpConfig {
                backoff_base: Duration::from_millis(1),
                backoff_cap: Duration::from_millis(5),
                ..HttpConfig::default()
            },
            tile_dir: tile_dir.map(std::path::Path::to_path_buf),
            verify_build_id: true,
            ..HttpSourceOptions::default()
        }))
        .unwrap();
    // only count what requests fetch, not the index load
    log.lock().unwrap().clear();
    let a = BlockingAdapter::new(Arc::new(src), rt);
    match prefetch {
        Some(p) => a.with_prefetch(&p),
        None => a,
    }
}

fn on(max_inflight: usize, max_bytes: usize) -> PrefetchConfig {
    PrefetchConfig {
        radius: 1,
        budget: PrefetchBudget::new(max_inflight, max_bytes),
    }
}

fn n(c: &std::sync::atomic::AtomicU64) -> u64 {
    c.load(Ordering::Relaxed)
}

/// Waits until every started prefetch has finished.
fn settle(stats: &PrefetchStats) {
    let t = Instant::now();
    while n(&stats.completed) + n(&stats.failed) < n(&stats.started) {
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "prefetch did not settle"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn get(src: &dyn TileSource, id: GraphId) -> Result<Option<Vec<u8>>, StoreError> {
    src.get(TileKey::Graph(id)).map(|o| o.map(|b| b.to_vec()))
}

fn ring1() -> Vec<GraphId> {
    let mut v = Vec::new();
    for dr in -1..=1 {
        for dc in -1..=1 {
            if (dr, dc) != (0, 0) {
                v.push(tile(dr, dc));
            }
        }
    }
    v
}

fn tile_gets(g: &Grid, opts: &ServeOptions) -> Vec<GraphId> {
    opts.log
        .lock()
        .unwrap()
        .iter()
        .filter_map(|h| g.tile_of(h))
        .collect()
}

#[test]
fn every_tile_is_fetched_once() {
    let g = grid();
    let opts = ServeOptions::default();
    let src = source(&g, opts.clone(), Some(on(16, 64 << 20)), None);
    let stats = src.prefetch_stats().unwrap();

    assert_eq!(
        get(&src, tile(0, 0)).unwrap().unwrap(),
        g.tiles[&tile(0, 0)]
    );
    settle(stats);
    assert_eq!(n(&stats.started), 8);
    // a second touch prefetches nothing new
    get(&src, tile(0, 0)).unwrap();
    assert_eq!(n(&stats.started), 8);

    for id in ring1() {
        assert_eq!(get(&src, id).unwrap().unwrap(), g.tiles[&id], "{id}");
    }
    settle(stats);
    assert_eq!(n(&stats.hits), 8);
    // the ring-1 touches prefetched the outer ring of the grid
    assert_eq!(n(&stats.started), 24);
    let gets = tile_gets(&g, &opts);
    let unique: HashSet<_> = gets.iter().collect();
    // the center twice (no cache in the source itself), every other tile once
    assert_eq!(gets.len(), 26, "{gets:?}");
    assert_eq!(unique.len(), 25);
    assert_eq!(src.inner().failed_downloads().snapshot().len(), 0);
}

#[test]
fn a_request_waits_for_the_inflight_prefetch() {
    let g = grid();
    let slow = Arc::new(Mutex::new(HashSet::new()));
    let opts = ServeOptions {
        hook: Some({
            let slow = slow.clone();
            let offsets = g.offsets.clone();
            Arc::new(move |h: &HeaderMap| {
                let id = h
                    .get(header::RANGE)
                    .and_then(|r| r.to_str().ok())
                    .and_then(|r| r.strip_prefix("bytes="))
                    .and_then(|r| r.split('-').next()?.parse::<u64>().ok())
                    .and_then(|o| offsets.get(&o).copied());
                let delay = if id.is_some_and(|i| slow.lock().unwrap().contains(&i)) {
                    Duration::from_millis(300)
                } else {
                    Duration::ZERO
                };
                Fault {
                    delay,
                    status: None,
                }
            })
        }),
        ..ServeOptions::default()
    };
    slow.lock().unwrap().insert(tile(0, 1));
    let src = source(&g, opts.clone(), Some(on(16, 64 << 20)), None);
    get(&src, tile(0, 0)).unwrap();
    // the prefetch of (0, 1) is still on the wire: the request takes it instead of a new GET
    assert_eq!(
        get(&src, tile(0, 1)).unwrap().unwrap(),
        g.tiles[&tile(0, 1)]
    );
    let gets = tile_gets(&g, &opts);
    assert_eq!(gets.iter().filter(|&&i| i == tile(0, 1)).count(), 1);
    assert_eq!(n(&src.prefetch_stats().unwrap().hits), 1);
}

#[test]
fn failed_prefetches_do_not_poison_later_requests() {
    for status in [503u16, 404] {
        let g = grid();
        let failing = Arc::new(AtomicBool::new(true));
        let bad = tile(1, 1);
        let opts = ServeOptions {
            hook: Some({
                let failing = failing.clone();
                let offsets = g.offsets.clone();
                Arc::new(move |h: &HeaderMap| {
                    let hit = h
                        .get(header::RANGE)
                        .and_then(|r| r.to_str().ok())
                        .and_then(|r| r.strip_prefix("bytes="))
                        .and_then(|r| r.split('-').next()?.parse::<u64>().ok())
                        .and_then(|o| offsets.get(&o).copied())
                        == Some(bad);
                    Fault {
                        delay: Duration::ZERO,
                        status: (hit && failing.load(Ordering::SeqCst)).then_some(status),
                    }
                })
            }),
            ..ServeOptions::default()
        };
        let src = source(&g, opts.clone(), Some(on(16, 64 << 20)), None);
        let stats = src.prefetch_stats().unwrap();
        get(&src, tile(0, 0)).unwrap();
        settle(stats);
        assert_eq!(n(&stats.failed), 1, "{status}");
        assert_eq!(src.inner().failed_downloads().get(bad), None, "{status}");

        failing.store(false, Ordering::SeqCst);
        assert_eq!(get(&src, bad).unwrap().unwrap(), g.tiles[&bad], "{status}");
        assert_eq!(n(&stats.hits), 0);

        // a request's own failure is still remembered
        failing.store(true, Ordering::SeqCst);
        let _ = get(&src, bad);
        assert_eq!(src.inner().failed_downloads().get(bad), Some(status));
    }
}

#[test]
fn an_interrupt_stops_waiting_but_keeps_the_prefetch() {
    let g = grid();
    let target = tile(-1, 0);
    let opts = ServeOptions {
        hook: Some({
            let offsets = g.offsets.clone();
            Arc::new(move |h: &HeaderMap| {
                let hit = h
                    .get(header::RANGE)
                    .and_then(|r| r.to_str().ok())
                    .and_then(|r| r.strip_prefix("bytes="))
                    .and_then(|r| r.split('-').next()?.parse::<u64>().ok())
                    .and_then(|o| offsets.get(&o).copied())
                    == Some(target);
                Fault {
                    delay: if hit {
                        Duration::from_millis(400)
                    } else {
                        Duration::ZERO
                    },
                    status: None,
                }
            })
        }),
        ..ServeOptions::default()
    };
    let src = source(&g, opts.clone(), Some(on(16, 64 << 20)), None);
    get(&src, tile(0, 0)).unwrap();

    interrupt::set_current(Some(Arc::new(|| true)));
    let t = Instant::now();
    let e = get(&src, target).unwrap_err();
    interrupt::set_current(None);
    assert!(
        matches!(&e, StoreError::Io { source, .. } if source.kind() == std::io::ErrorKind::Interrupted),
        "{e}"
    );
    assert!(
        t.elapsed() < Duration::from_millis(300),
        "{:?}",
        t.elapsed()
    );

    // the shared prefetch went on and serves the next request
    assert_eq!(get(&src, target).unwrap().unwrap(), g.tiles[&target]);
    let gets = tile_gets(&g, &opts);
    assert_eq!(gets.iter().filter(|&&i| i == target).count(), 1);
    assert_eq!(n(&src.prefetch_stats().unwrap().hits), 1);
    assert_eq!(src.inner().failed_downloads().get(target), None);
}

#[test]
fn the_budget_bounds_inflight_and_held_bytes() {
    let g = grid();
    let opts = ServeOptions::default();
    let src = source(&g, opts.clone(), Some(on(2, 64 << 20)), None);
    let stats = src.prefetch_stats().unwrap();
    get(&src, tile(0, 0)).unwrap();
    settle(stats);
    assert_eq!(n(&stats.started), 2);
    assert_eq!(n(&stats.skipped), 6);

    let one_tile = g.tiles[&tile(0, 0)].len();
    let budget = PrefetchBudget::new(16, one_tile);
    let src = source(
        &g,
        ServeOptions::default(),
        Some(PrefetchConfig {
            radius: 1,
            budget: budget.clone(),
        }),
        None,
    );
    let stats = src.prefetch_stats().unwrap();
    get(&src, tile(0, 0)).unwrap();
    settle(stats);
    assert_eq!(n(&stats.started), 8);
    assert!(budget.held_bytes() <= one_tile, "{}", budget.held_bytes());
    assert!(n(&stats.evicted) >= 6, "{}", n(&stats.evicted));
    // evicted tiles are fetched by the request, correctly
    for id in ring1() {
        assert_eq!(get(&src, id).unwrap().unwrap(), g.tiles[&id]);
    }
    drop(src);
    assert_eq!(budget.held_bytes(), 0);
}

#[test]
fn tiles_are_identical_with_and_without_prefetch() {
    let g = grid();
    let with = source(&g, ServeOptions::default(), Some(on(16, 64 << 20)), None);
    let without = source(&g, ServeOptions::default(), None, None);
    let ids: Vec<GraphId> = g.tiles.keys().copied().collect();
    for &id in &ids {
        assert_eq!(get(&with, id).unwrap(), get(&without, id).unwrap(), "{id}");
    }
    let keys: Vec<TileKey> = ids.iter().map(|&i| TileKey::Graph(i)).collect();
    let a: Vec<_> = with
        .get_many(&keys)
        .into_iter()
        .map(|r| r.unwrap().unwrap())
        .collect();
    let b: Vec<_> = without
        .get_many(&keys)
        .into_iter()
        .map(|r| r.unwrap().unwrap())
        .collect();
    assert_eq!(a, b);
    // a tile outside the grid is absent either way and never prefetched
    let outside = tile(0, 3);
    assert_eq!(get(&with, outside).unwrap(), None);
    assert_eq!(get(&without, outside).unwrap(), None);
}

#[test]
fn local_copies_are_not_prefetched_and_hits_are_written_through() {
    let g = grid();
    let cache = tempfile::tempdir().unwrap();
    // one neighbour is already in the tile_dir
    write_tiles(
        cache.path(),
        &[(tile(0, 1), g.tiles[&tile(0, 1)].clone())]
            .into_iter()
            .collect(),
    );
    let opts = ServeOptions::default();
    let src = source(&g, opts.clone(), Some(on(16, 64 << 20)), Some(cache.path()));
    let stats = src.prefetch_stats().unwrap();
    get(&src, tile(0, 0)).unwrap();
    settle(stats);
    assert_eq!(n(&stats.started), 7);
    // prefetched tiles reach the tile_dir only once a request takes them
    let path = |id: GraphId| {
        cache.path().join(
            baldr::GraphTile::file_suffix(id, baldr::graph_tile::SUFFIX_NON_COMPRESSED, None)
                .unwrap(),
        )
    };
    assert!(!path(tile(1, 1)).exists());
    get(&src, tile(1, 1)).unwrap();
    assert_eq!(
        std::fs::read(path(tile(1, 1))).unwrap(),
        g.tiles[&tile(1, 1)]
    );
}
