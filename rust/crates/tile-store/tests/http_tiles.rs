//! Port of `test/http_tiles.cc` at the byte level, against a local static server that behaves like
//! `test/tile_server.cc` (plain tiles with optional gzip, a ranged tar, basic auth).

mod common;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{BUILD_ID, Fixture, fixture, missing_id, plain_url, serve, tar_url};
use tile_store::blocking::{BlockingAdapter, IoRuntime};
use tile_store::http::{HttpConfig, HttpSource, HttpSourceOptions};
use tile_store::{StoreError, TileKey, TileSource, interrupt};

const USER_PW: &str = "abcd:1234";

fn connect(
    url: &str,
    tile_dir: Option<&Path>,
    gz: bool,
    user_pw: &str,
) -> Result<BlockingAdapter<HttpSource>, StoreError> {
    let rt = IoRuntime::shared();
    let opts = HttpSourceOptions {
        tile_url: url.to_string(),
        gzipped: gz,
        http: HttpConfig {
            user_agent: "MapboxNavigationNative".into(),
            user_pw: user_pw.into(),
            ..HttpConfig::default()
        },
        tile_dir: tile_dir.map(Path::to_path_buf),
        index_cache_dir: None,
        verify_build_id: true,
    };
    let src = rt.run(HttpSource::connect(opts))?;
    Ok(BlockingAdapter::new(Arc::new(src), rt))
}

fn check_all(src: &dyn TileSource, f: &Fixture) {
    for (id, t) in &f.tiles {
        let got = src.get(TileKey::Graph(*id)).unwrap().unwrap();
        assert_eq!(&got[..], &t[..], "{id}");
    }
    assert!(src.get(TileKey::Graph(missing_id())).unwrap().is_none());
    assert_eq!(src.tileset_id(), Some(BUILD_ID));
}

fn server(f: &Fixture) -> String {
    serve(&f.tile_dir, &f.tar, Some(USER_PW))
}

#[test]
fn tar_tiles_no_cache() {
    let f = fixture();
    let base = server(&f);
    let src = connect(&tar_url(&base), None, false, "").unwrap();
    assert!(src.inner().is_tar());
    assert_eq!(src.list(None).unwrap().len(), f.tiles.len());
    assert_eq!(src.contains(TileKey::Graph(missing_id())), Some(false));
    check_all(&src, &f);
}

#[test]
fn no_cache_no_gz() {
    let f = fixture();
    let base = server(&f);
    let src = connect(&plain_url(&base), None, false, "").unwrap();
    check_all(&src, &f);
    // the 404 is remembered and survives clearing retryable failures
    assert_eq!(src.inner().failed_downloads().get(missing_id()), Some(404));
    src.inner().clear_retryable_failures();
    assert_eq!(src.inner().failed_downloads().get(missing_id()), Some(404));
}

#[test]
fn no_cache_gz() {
    let f = fixture();
    let base = server(&f);
    let src = connect(&plain_url(&base), None, true, "").unwrap();
    check_all(&src, &f);
}

fn cached_files(dir: &Path, suffix: &str) -> usize {
    tile_store::tar::writer::list_dir_tiles(dir).map_or(0, |v| v.len())
        + if suffix == ".gph.gz" {
            count_ext(dir, "gz")
        } else {
            0
        }
}

fn count_ext(dir: &Path, ext: &str) -> usize {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == ext) {
                n += 1;
            }
        }
    }
    n
}

fn check_id_txt(cache: &Path, url: &str) {
    let text = std::fs::read_to_string(cache.join("id.txt")).unwrap();
    assert_eq!(text, format!("{url}\n{BUILD_ID}\n"));
}

#[test]
fn tar_cache() {
    let f = fixture();
    let base = server(&f);
    let cache = f.path("url_tile_cache");
    let src = connect(&tar_url(&base), Some(&cache), false, "").unwrap();
    check_all(&src, &f);
    assert_eq!(cached_files(&cache, ".gph"), f.tiles.len());
    check_id_txt(&cache, &tar_url(&base));
    // a restart reuses id.txt
    let again = connect(&tar_url(&base), Some(&cache), false, "").unwrap();
    assert_eq!(again.tileset_id(), Some(BUILD_ID));
}

#[test]
fn cache_no_gz() {
    let f = fixture();
    let base = server(&f);
    let cache = f.path("url_tile_cache");
    let src = connect(&plain_url(&base), Some(&cache), false, "").unwrap();
    check_all(&src, &f);
    assert_eq!(cached_files(&cache, ".gph"), f.tiles.len());
    check_id_txt(&cache, &plain_url(&base));
}

#[test]
fn cache_gz() {
    let f = fixture();
    let base = server(&f);
    let cache = f.path("url_tile_cache");
    let src = connect(&plain_url(&base), Some(&cache), true, "").unwrap();
    check_all(&src, &f);
    // gz mode keeps the compressed bodies as .gph.gz like C++ store()
    assert_eq!(count_ext(&cache, "gz"), f.tiles.len());
    assert_eq!(count_ext(&cache, "gph"), 0);
}

#[test]
fn tar_cache_outdated_is_446_and_not_cached() {
    let f = fixture();
    let base = server(&f);
    let cache = f.path("url_tile_cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("id.txt"), format!("{}\n1234\n", tar_url(&base))).unwrap();
    let src = connect(&tar_url(&base), Some(&cache), false, "").unwrap();
    let id = *f.tiles.keys().next().unwrap();
    for _ in 0..2 {
        let e = src.get(TileKey::Graph(id)).unwrap_err();
        assert!(matches!(e, StoreError::TilesetChanged));
        assert_eq!(e.valhalla_code(), Some(446));
        assert!(
            e.to_string()
                .contains("Remote tar file has changed, service is unavailable")
        );
    }
    assert_eq!(cached_files(&cache, ".gph"), 0);
    assert!(src.inner().failed_downloads().get(id).is_none());
}

#[test]
fn id_txt_url_change_is_an_error() {
    let f = fixture();
    let base = server(&f);
    let cache = f.path("url_tile_cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join("id.txt"), "http://elsewhere/{tilePath}\n").unwrap();
    let e = connect(&plain_url(&base), Some(&cache), false, "").unwrap_err();
    assert!(
        e.to_string()
            .contains("Tile URL changed, configure a different mjolnir.tile_dir")
    );
    // a fresh dir gets id.txt with the URL only until the first tile arrives
    let fresh = f.path("fresh");
    let src = connect(&plain_url(&base), Some(&fresh), false, "").unwrap();
    assert_eq!(
        std::fs::read_to_string(fresh.join("id.txt")).unwrap(),
        format!("{}\n", plain_url(&base))
    );
    drop(src);
}

#[test]
fn tar_user_pw() {
    let f = fixture();
    let base = server(&f);
    let cache = f.path("url_tile_cache");
    let src = connect(&tar_url(&base), Some(&cache), false, USER_PW).unwrap();
    check_all(&src, &f);
    // wrong user:password → 401 while loading the index (C++ throws from the GraphReader ctor)
    tile_store::remote_tar::forget_index(&tar_url(&base));
    let e = connect(&tar_url(&base), None, false, "obviously:wrong").unwrap_err();
    assert!(e.to_string().contains("HTTP status 401"), "{e}");
    // plain mode: the tile request fails with 401, which is not retryable
    let plain = connect(&plain_url(&base), None, false, "obviously:wrong").unwrap();
    let id = *f.tiles.keys().next().unwrap();
    assert!(matches!(
        plain.get(TileKey::Graph(id)),
        Err(StoreError::Http { code: 401, .. })
    ));
    plain.inner().clear_retryable_failures();
    assert_eq!(plain.inner().failed_downloads().get(id), Some(401));
}

// test_curler_* / test_graphreader_multiple_threads
#[test]
fn concurrent_downloads() {
    let f = fixture();
    let base = server(&f);
    for (curlers, threads) in [(1usize, 1usize), (3, 2), (4, 4), (2, 5)] {
        let rt = IoRuntime::shared();
        let opts = HttpSourceOptions {
            tile_url: plain_url(&base),
            http: HttpConfig {
                max_concurrent: curlers,
                ..HttpConfig::default()
            },
            verify_build_id: true,
            ..HttpSourceOptions::default()
        };
        let src = Arc::new(BlockingAdapter::new(
            Arc::new(rt.run(HttpSource::connect(opts)).unwrap()),
            rt,
        ));
        let mut ids: Vec<_> = f.tiles.keys().copied().collect();
        ids.push(missing_id());
        std::thread::scope(|s| {
            for t in 0..threads {
                let src = src.clone();
                let ids = ids.clone();
                let f = &f;
                s.spawn(move || {
                    for (i, id) in ids.iter().cycle().take(8).enumerate() {
                        if i % threads != t {
                            continue;
                        }
                        match src.get(TileKey::Graph(*id)).unwrap() {
                            Some(b) => assert_eq!(&b[..], &f.tiles[id][..]),
                            None => assert_eq!(*id, missing_id()),
                        }
                    }
                });
            }
        });
        // get_many fetches concurrently and keeps order
        let keys: Vec<TileKey> = ids.iter().map(|i| TileKey::Graph(*i)).collect();
        let many = src.get_many(&keys);
        for (id, r) in ids.iter().zip(many) {
            assert_eq!(r.unwrap().map(|b| b.to_vec()), f.tiles.get(id).cloned());
        }
    }
}

#[test]
fn interrupt_aborts_transfer() {
    let f = fixture();
    let base = server(&f);
    let src = connect(&plain_url(&base), None, false, "").unwrap();
    let stop = Arc::new(AtomicBool::new(true));
    let s2 = stop.clone();
    interrupt::set_current(Some(Arc::new(move || s2.load(Ordering::Relaxed))));
    let id = *f.tiles.keys().next().unwrap();
    assert_interrupted(src.get(TileKey::Graph(id)));
    stop.store(false, Ordering::Relaxed);
    assert_eq!(
        &src.get(TileKey::Graph(id)).unwrap().unwrap()[..],
        &f.tiles[&id][..]
    );
    interrupt::set_current(None);
}

fn assert_interrupted(r: Result<Option<tile_store::TileBytes>, StoreError>) {
    match r {
        Err(StoreError::Io { source, .. }) => {
            assert_eq!(source.kind(), std::io::ErrorKind::Interrupted);
        }
        other => panic!("expected an interrupt, got {other:?}"),
    }
}

/// Two requests share one source: the one whose interrupt fires is cancelled, the other's
/// fetches (single and batched) complete while that interrupt is installed.
#[test]
fn interrupt_is_per_request() {
    let f = fixture();
    let base = server(&f);
    let src = Arc::new(connect(&plain_url(&base), None, false, "").unwrap());
    let ids: Vec<_> = f.tiles.keys().copied().collect();
    let keys: Vec<TileKey> = ids.iter().map(|i| TileKey::Graph(*i)).collect();
    let barrier = Arc::new(std::sync::Barrier::new(2));
    std::thread::scope(|s| {
        let cancelled = s.spawn(|| {
            interrupt::set_current(Some(Arc::new(|| true)));
            barrier.wait();
            for _ in 0..20 {
                assert_interrupted(src.get(keys[0]));
                for r in src.get_many(&keys) {
                    assert_interrupted(r);
                }
            }
            barrier.wait();
        });
        let healthy = s.spawn(|| {
            interrupt::set_current(Some(Arc::new(|| false)));
            barrier.wait();
            for _ in 0..20 {
                for (id, r) in ids.iter().zip(src.get_many(&keys)) {
                    assert_eq!(r.unwrap().map(|b| b.to_vec()), f.tiles.get(id).cloned());
                }
            }
            barrier.wait();
        });
        cancelled.join().unwrap();
        healthy.join().unwrap();
    });
    // a thread that installed nothing is never interrupted
    assert_eq!(
        &src.get(keys[0]).unwrap().unwrap()[..],
        &f.tiles[&ids[0]][..]
    );
}

#[test]
fn elevation_over_http() {
    let tmp = tempfile::tempdir().unwrap();
    let hgt = tmp.path().join("N40");
    std::fs::create_dir_all(&hgt).unwrap();
    std::fs::write(hgt.join("N40W074.hgt"), vec![1u8; 64]).unwrap();
    let base = serve(tmp.path(), &tmp.path().join("none.tar"), None);
    let src = connect(
        &format!("{base}/route-tile/v1/{{tilePath}}"),
        None,
        false,
        "",
    )
    .unwrap();
    let got = src
        .get(TileKey::Elevation { lat: 40, lon: -74 })
        .unwrap()
        .unwrap();
    assert_eq!(got.len(), 64);
    assert!(
        src.get(TileKey::Elevation { lat: 41, lon: -74 })
            .unwrap()
            .is_none()
    );
}
