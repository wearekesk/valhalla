//! Cache semantics (PLAN §4.4 concurrency): single-flight under 64 threads, LRU eviction under the
//! byte budget, flat never evicting, Trim/Clear/OverCommitted, and an `ArcSwap` tileset reload.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use arc_swap::ArcSwap;
use tile_store_backends::cache::{CacheConfig, CacheKind, LruControl, TileCache};
use tile_store_backends::provisional::{GraphId, StoreError};

fn cfg(kind: CacheKind, max: usize) -> CacheConfig {
    CacheConfig {
        kind,
        max_cache_size: max,
        global_synchronized: false,
    }
}

fn id(i: u32) -> GraphId {
    GraphId::new(i, 2, 0)
}

#[test]
fn single_flight_under_64_threads() {
    for kind in [
        CacheKind::Flat,
        CacheKind::Simple,
        CacheKind::Lru(LruControl::Soft),
    ] {
        let cache = Arc::new(TileCache::<Arc<Vec<u8>>>::new(cfg(kind, 1 << 20)));
        let loads = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(std::sync::Barrier::new(64));
        let handles: Vec<_> = (0..64)
            .map(|_| {
                let (cache, loads, barrier) = (cache.clone(), loads.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    cache
                        .get_or_load(
                            id(7),
                            |v| v.len(),
                            || {
                                loads.fetch_add(1, Ordering::SeqCst);
                                std::thread::sleep(Duration::from_millis(50));
                                Ok(Some(Arc::new(vec![1u8; 100])))
                            },
                        )
                        .unwrap()
                        .unwrap()
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(loads.load(Ordering::SeqCst), 1, "{kind:?}");
        assert!(results.iter().all(|r| Arc::ptr_eq(r, &results[0])));
    }
}

#[test]
fn errors_and_misses_are_shared_but_not_cached() {
    let cache = Arc::new(TileCache::<Arc<Vec<u8>>>::new(cfg(
        CacheKind::Flat,
        1 << 20,
    )));
    let loads = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(std::sync::Barrier::new(16));
    let handles: Vec<_> = (0..16)
        .map(|_| {
            let (cache, loads, barrier) = (cache.clone(), loads.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                cache.get_or_load(
                    id(1),
                    |v| v.len(),
                    || {
                        loads.fetch_add(1, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(50));
                        Err(StoreError::Http {
                            code: 503,
                            url: "u".into(),
                        })
                    },
                )
            })
        })
        .collect();
    for h in handles {
        assert!(matches!(
            h.join().unwrap(),
            Err(StoreError::Http { code: 503, .. })
        ));
    }
    assert_eq!(loads.load(Ordering::SeqCst), 1);
    // nothing negative-cached: the next call loads again
    let v = cache
        .get_or_load(id(1), |v| v.len(), || Ok(Some(Arc::new(vec![2u8; 3]))))
        .unwrap();
    assert_eq!(v.unwrap().len(), 3);
    assert!(
        cache
            .get_or_load(id(2), |v| v.len(), || Ok(None))
            .unwrap()
            .is_none()
    );
    assert!(!cache.contains(id(2)));
}

#[test]
fn lru_hard_evicts_least_recently_used_under_budget() {
    let cache = TileCache::<u32>::new(cfg(CacheKind::Lru(LruControl::Hard), 1000));
    for i in 0..5 {
        cache.put(id(i), i, 250).unwrap();
        // touch tile 0 so it stays hot
        assert_eq!(cache.get(id(0)), Some(0));
    }
    assert!(cache.size() <= 1000, "{}", cache.size());
    assert!(!cache.over_committed());
    assert!(cache.contains(id(0)));
    assert!(
        !cache.contains(id(1)),
        "least recently used tile must be evicted"
    );
    assert!(cache.contains(id(4)));
    // C++ throws for a tile bigger than the whole cache
    assert!(cache.put(id(9), 9, 1001).is_err());
}

#[test]
fn lru_soft_trims_between_requests() {
    let cache = TileCache::<u32>::new(cfg(CacheKind::Lru(LruControl::Soft), 1000));
    for i in 0..8 {
        cache.put(id(i), i, 250).unwrap();
    }
    cache.trim();
    assert!(!cache.over_committed());
    assert!(cache.size() <= 1000);
    assert!(cache.entry_count() <= 4);
    cache.clear();
    assert_eq!(cache.size(), 0);
    assert_eq!(cache.entry_count(), 0);
}

#[test]
fn flat_never_evicts_and_trim_clears() {
    let cache = TileCache::<u32>::new(cfg(CacheKind::Flat, 1000));
    for i in 0..10 {
        cache.put(id(i), i, 250).unwrap();
    }
    // over budget but nothing evicted
    assert!(cache.over_committed());
    assert_eq!(cache.entry_count(), 10);
    assert!((0..10).all(|i| cache.get(id(i)) == Some(i)));
    // first value wins, like a single-flight insert
    assert_eq!(cache.put(id(0), 99, 1).unwrap(), 0);
    // every level, including transit, maps to its own slot
    for (l, max) in [(0u32, 4049u32), (1, 64799), (2, 1_036_799), (3, 1_036_799)] {
        cache.put(GraphId::new(max, l, 0), l + 100, 1).unwrap();
        assert_eq!(cache.get(GraphId::new(max, l, 0)), Some(l + 100));
    }
    // out-of-range ids are not cached (C++ indexes out of bounds)
    cache.put(GraphId::new(4050, 0, 0), 1, 1).unwrap();
    assert_eq!(cache.get(GraphId::new(4050, 0, 0)), None);
    cache.trim();
    assert_eq!(cache.entry_count(), 0);
    assert!(!cache.over_committed());
}

#[test]
fn simple_cache_trim_clears() {
    let cache = TileCache::<u32>::new(cfg(CacheKind::Simple, 100));
    cache.put(id(1), 1, 80).unwrap();
    cache.put(id(2), 2, 80).unwrap();
    assert!(cache.over_committed());
    cache.trim();
    assert_eq!(cache.get(id(1)), None);
    assert_eq!(cache.size(), 0);
}

#[test]
fn arc_swap_reload_during_load() {
    // readers hold an Arc of the tileset they started with; a reload never mixes tilesets
    struct Tileset {
        build: u16,
        cache: TileCache<u16>,
    }
    let current = Arc::new(ArcSwap::from_pointee(Tileset {
        build: 1,
        cache: TileCache::new(cfg(CacheKind::Flat, 1 << 20)),
    }));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let readers: Vec<_> = (0..8)
        .map(|t| {
            let (current, stop) = (current.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut n = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let ts = current.load_full();
                    for i in 0..50 {
                        let v = ts
                            .cache
                            .get_or_load(id(i * 8 + t), |_| 1, || Ok(Some(ts.build)))
                            .unwrap()
                            .unwrap();
                        assert_eq!(v, ts.build, "mixed tileset");
                    }
                    n += 1;
                }
                n
            })
        })
        .collect();
    for b in 2..20 {
        std::thread::sleep(Duration::from_millis(5));
        current.store(Arc::new(Tileset {
            build: b,
            cache: TileCache::new(cfg(CacheKind::Flat, 1 << 20)),
        }));
    }
    stop.store(true, Ordering::Relaxed);
    for r in readers {
        assert!(r.join().unwrap() > 0);
    }
}

#[test]
fn factory_flags_like_cpp() {
    assert_eq!(
        CacheConfig::from_flags(5, false, false, false, false).kind,
        CacheKind::Flat
    );
    assert_eq!(
        CacheConfig::from_flags(5, false, false, true, false).kind,
        CacheKind::Simple
    );
    assert_eq!(
        CacheConfig::from_flags(5, true, false, true, false).kind,
        CacheKind::Lru(LruControl::Soft)
    );
    assert_eq!(
        CacheConfig::from_flags(5, true, true, false, true).kind,
        CacheKind::Lru(LruControl::Hard)
    );
    assert_eq!(
        CacheConfig::from_flags(5, false, false, true, true).kind,
        CacheKind::Flat
    );
}
