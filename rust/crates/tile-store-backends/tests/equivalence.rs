//! The same tile set served by Dir, Tar, HTTP ({tilePath} and remote tar, local axum server),
//! `object_store` `InMemory` and a `LayeredSource` returns identical bytes; plus `mjolnir.*` resolution
//! precedence and the layered memory/disk cache.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{BUILD_ID, fixture, make_tile, missing_id, plain_url, serve, tar_url};
use object_store::memory::InMemory;
use object_store::{ObjectStoreExt, PutPayload};
use serde_json::json;
use tile_store_backends::blocking::{BlockingAdapter, IoRuntime};
use tile_store_backends::config::{MjolnirStorageConfig, Resolved, resolve};
use tile_store_backends::http::{HttpSource, HttpSourceOptions};
use tile_store_backends::layered::{LayeredOptions, LayeredSource};
use tile_store_backends::object::{ObjectTarOptions, ObjectTarSource};
use tile_store_backends::provisional::{
    DirSource, GraphId, SourceInfo, StoreError, TileBytes, TileKey, TileSource,
};
use tile_store_backends::tar::TarSource;

fn http(url: String) -> Arc<dyn TileSource> {
    let rt = IoRuntime::shared();
    let src = rt
        .run(HttpSource::connect(HttpSourceOptions {
            tile_url: url,
            verify_build_id: true,
            ..HttpSourceOptions::default()
        }))
        .unwrap();
    Arc::new(BlockingAdapter::new(Arc::new(src), rt))
}

#[test]
fn all_backends_return_identical_bytes() {
    let f = fixture();
    let base = serve(&f.tile_dir, &f.tar, None);
    let rt = IoRuntime::shared();
    let mem = Arc::new(InMemory::new());
    let bytes = std::fs::read(&f.tar).unwrap();
    let m2 = mem.clone();
    rt.run(async move {
        m2.put(&"eq/tiles.tar".into(), PutPayload::from(bytes))
            .await
            .unwrap()
    });
    let obj = rt
        .run(ObjectTarSource::connect(
            mem,
            ObjectTarOptions {
                key: "eq/tiles.tar".into(),
                index_cache_dir: None,
                verify_build_id: true,
            },
        ))
        .unwrap();
    let obj: Arc<dyn TileSource> = Arc::new(BlockingAdapter::new(Arc::new(obj), rt));
    let cache = tempfile::tempdir().unwrap();
    let layered: Arc<dyn TileSource> = Arc::new(LayeredSource::new(
        obj.clone(),
        &LayeredOptions {
            local_cache_dir: Some(cache.path().to_path_buf()),
            ..LayeredOptions::default()
        },
    ));

    let backends: Vec<(&str, Arc<dyn TileSource>)> = vec![
        ("dir", Arc::new(DirSource::new(&f.tile_dir))),
        (
            "tar",
            Arc::new(TarSource::open(&f.tar, None, false).unwrap().unwrap()),
        ),
        ("http", http(plain_url(&base))),
        ("http-tar", http(tar_url(&base))),
        ("object", obj),
        ("layered", layered),
    ];
    let mut keys: Vec<TileKey> = f.tiles.keys().map(|i| TileKey::Graph(*i)).collect();
    keys.push(TileKey::Graph(missing_id()));
    let reference: Vec<Option<TileBytes>> = backends[0]
        .1
        .get_many(&keys)
        .into_iter()
        .map(Result::unwrap)
        .collect();
    assert_eq!(reference.iter().flatten().count(), f.tiles.len());
    for (name, b) in &backends {
        // twice: cold and warm paths must agree
        for _ in 0..2 {
            let got: Vec<Option<TileBytes>> =
                b.get_many(&keys).into_iter().map(Result::unwrap).collect();
            assert_eq!(got, reference, "{name}");
        }
        if let Some(list) = b.list(None) {
            assert_eq!(list, f.tiles.keys().copied().collect::<Vec<_>>(), "{name}");
        }
    }
}

struct Counting {
    inner: Arc<dyn TileSource>,
    hits: AtomicUsize,
}

impl TileSource for Counting {
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError> {
        self.hits.fetch_add(1, Ordering::SeqCst);
        self.inner.get(key)
    }
    fn tileset_id(&self) -> Option<u16> {
        Some(BUILD_ID)
    }
    fn describe(&self) -> SourceInfo {
        self.inner.describe()
    }
}

#[test]
fn layered_memory_then_disk_then_remote() {
    let f = fixture();
    let remote = Arc::new(Counting {
        inner: Arc::new(TarSource::open(&f.tar, None, false).unwrap().unwrap()),
        hits: AtomicUsize::new(0),
    });
    let cache = tempfile::tempdir().unwrap();
    let opts = LayeredOptions {
        local_cache_dir: Some(cache.path().to_path_buf()),
        ..LayeredOptions::default()
    };
    let ids: Vec<GraphId> = f.tiles.keys().copied().collect();
    {
        let l = LayeredSource::new(remote.clone(), &opts);
        for id in &ids {
            l.get(TileKey::Graph(*id)).unwrap().unwrap();
            l.get(TileKey::Graph(*id)).unwrap().unwrap();
        }
        assert_eq!(
            remote.hits.load(Ordering::SeqCst),
            ids.len(),
            "second read is a memory hit"
        );
        assert!(l.disk_bytes() > 0);
        assert!(
            cache
                .path()
                .join(BUILD_ID.to_string())
                .join("2/000/818/660.gph")
                .exists()
        );
    }
    // a restarted process hits the disk layer
    let l = LayeredSource::new(remote.clone(), &opts);
    for id in &ids {
        assert_eq!(
            &l.get(TileKey::Graph(*id)).unwrap().unwrap()[..],
            &f.tiles[id][..]
        );
    }
    assert_eq!(remote.hits.load(Ordering::SeqCst), ids.len());
    // a corrupt cached file is dropped and fetched again
    let p = cache
        .path()
        .join(BUILD_ID.to_string())
        .join("2/000/818/660.gph");
    std::fs::write(&p, b"garbage").unwrap();
    let l = LayeredSource::new(
        remote.clone(),
        &LayeredOptions {
            memory_max_bytes: 0,
            ..opts.clone()
        },
    );
    let id = GraphId::new(818_660, 2, 0);
    assert_eq!(
        &l.get(TileKey::Graph(id)).unwrap().unwrap()[..],
        &f.tiles[&id][..]
    );
    assert_eq!(remote.hits.load(Ordering::SeqCst), ids.len() + 1);
    // misses pass through and are not cached
    assert!(l.get(TileKey::Graph(missing_id())).unwrap().is_none());
}

#[test]
fn layered_disk_budget_evicts() {
    let f = fixture();
    let remote: Arc<dyn TileSource> =
        Arc::new(TarSource::open(&f.tar, None, false).unwrap().unwrap());
    let cache = tempfile::tempdir().unwrap();
    let budget = 3000;
    let l = LayeredSource::new(
        remote,
        &LayeredOptions {
            memory_max_bytes: 0,
            local_cache_dir: Some(cache.path().to_path_buf()),
            local_cache_max_bytes: budget,
        },
    );
    for id in f.tiles.keys() {
        l.get(TileKey::Graph(*id)).unwrap().unwrap();
        assert!(l.disk_bytes() <= budget);
    }
    assert!(l.disk_bytes() > 0);
}

#[test]
fn layered_single_flight() {
    let f = fixture();
    let remote = Arc::new(Counting {
        inner: Arc::new(TarSource::open(&f.tar, None, false).unwrap().unwrap()),
        hits: AtomicUsize::new(0),
    });
    let l = Arc::new(LayeredSource::new(
        remote.clone(),
        &LayeredOptions::default(),
    ));
    let id = *f.tiles.keys().next().unwrap();
    std::thread::scope(|s| {
        for _ in 0..64 {
            let l = l.clone();
            s.spawn(move || l.get(TileKey::Graph(id)).unwrap().unwrap());
        }
    });
    assert_eq!(remote.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn resolution_extract_wins_without_fallthrough() {
    let f = fixture();
    // a tile that only exists in tile_dir
    let extra = GraphId::new(5, 1, 0);
    let p = f.tile_dir.join("1/000/005.gph");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, make_tile(extra, BUILD_ID, 10)).unwrap();
    let rt = IoRuntime::shared();
    let cfg =
        MjolnirStorageConfig::from_json(&json!({"tile_dir": f.tile_dir, "tile_extract": f.tar}))
            .unwrap();
    let r = resolve(&cfg, &rt).unwrap();
    assert_eq!(r.resolved, Resolved::Extract);
    assert!(r.source.get(TileKey::Graph(extra)).unwrap().is_none());

    // an unusable extract falls back to tile_dir like C++
    let zeros = f.path("zeros.tar");
    std::fs::write(&zeros, vec![0u8; 1024]).unwrap();
    let cfg =
        MjolnirStorageConfig::from_json(&json!({"tile_dir": f.tile_dir, "tile_extract": zeros}))
            .unwrap();
    let r = resolve(&cfg, &rt).unwrap();
    assert_eq!(r.resolved, Resolved::Dir);
    assert!(r.source.get(TileKey::Graph(extra)).unwrap().is_some());
    let missing = MjolnirStorageConfig::from_json(
        &json!({"tile_dir": f.tile_dir, "tile_extract": f.path("nope.tar")}),
    )
    .unwrap();
    assert_eq!(resolve(&missing, &rt).unwrap().resolved, Resolved::Dir);
    assert_eq!(
        resolve(&MjolnirStorageConfig::default(), &rt)
            .unwrap()
            .resolved,
        Resolved::Nothing
    );
}

#[test]
fn resolution_dir_backed_by_url_with_traffic() {
    let f = fixture();
    let base = serve(&f.tile_dir, &f.tar, None);
    let traffic = f.path("traffic.tar");
    tile_store_backends::tar::build_traffic_extract(&f.tar, &traffic).unwrap();
    let cache = f.path("cache");
    let rt = IoRuntime::shared();
    let cfg = MjolnirStorageConfig::from_json(&json!({
        "tile_dir": cache, "tile_url": plain_url(&base), "traffic_extract": traffic, "user_agent": "t"
    }))
    .unwrap();
    let r = resolve(&cfg, &rt).unwrap();
    assert_eq!(r.resolved, Resolved::DirAndUrl);
    let id = *f.tiles.keys().next().unwrap();
    assert_eq!(
        &r.source.get(TileKey::Graph(id)).unwrap().unwrap()[..],
        &f.tiles[&id][..]
    );
    // written through into tile_dir as an individual file
    assert!(
        cache
            .join(tile_store_backends::provisional::file_suffix(id, ".gph").unwrap())
            .exists()
    );
    assert!(r.source.get(TileKey::Traffic(id)).unwrap().is_some());
    assert!(
        r.source
            .get(TileKey::Graph(missing_id()))
            .unwrap()
            .is_none()
    );
    r.clear_retryable_failures();
    assert_eq!(
        r.http
            .as_ref()
            .unwrap()
            .failed_downloads()
            .get(missing_id()),
        Some(404)
    );
}
