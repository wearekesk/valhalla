//! Object store backend: remote-tar protocol over `object_store` (`InMemory`), `ETag` changes, the
//! persisted index, upload + latest.json, `MinIO` via testcontainers and an env-gated R2 run.

mod common;

use std::sync::Arc;

use common::{BUILD_ID, fixture, missing_id};
use object_store::memory::InMemory;
use object_store::path::Path as ObjPath;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};
use tile_store::blocking::{BlockingAdapter, IoRuntime};
use tile_store::object::{
    Credentials, ObjectStoreConfig, ObjectTarOptions, ObjectTarSource, StoreType, build_store,
};
use tile_store::remote_tar::forget_index;
use tile_store::upload::{latest_key, upload_tileset};
use tile_store::{AsyncTileSource, StoreError, TileKey, TileSource};

async fn put(store: &InMemory, key: &str, data: Vec<u8>) {
    store
        .put(&ObjPath::from(key), PutPayload::from(data))
        .await
        .unwrap();
}

fn opts(key: &str, cache: Option<&std::path::Path>) -> ObjectTarOptions {
    ObjectTarOptions {
        key: key.into(),
        index_cache_dir: cache.map(std::path::Path::to_path_buf),
        verify_build_id: true,
    }
}

#[tokio::test]
async fn serves_tiles_from_an_in_memory_tar() {
    let f = fixture();
    let store = Arc::new(InMemory::new());
    put(&store, "a/tiles.tar", std::fs::read(&f.tar).unwrap()).await;
    let src = ObjectTarSource::connect(store.clone(), opts("a/tiles.tar", None))
        .await
        .unwrap();
    assert_eq!(src.tileset_id(), Some(BUILD_ID));
    assert_eq!(src.describe().tile_count, Some(f.tiles.len()));
    for (id, t) in &f.tiles {
        assert_eq!(
            &src.get(TileKey::Graph(*id)).await.unwrap().unwrap()[..],
            &t[..]
        );
    }
    assert!(
        src.get(TileKey::Graph(missing_id()))
            .await
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        src.get(TileKey::Traffic(missing_id())).await,
        Err(StoreError::Unsupported(_))
    ));
}

#[tokio::test]
async fn etag_change_mid_session_is_446() {
    let f = fixture();
    let store = Arc::new(InMemory::new());
    let bytes = std::fs::read(&f.tar).unwrap();
    put(&store, "b/tiles.tar", bytes.clone()).await;
    let src = ObjectTarSource::connect(store.clone(), opts("b/tiles.tar", None))
        .await
        .unwrap();
    let id = *f.tiles.keys().next().unwrap();
    assert!(src.get(TileKey::Graph(id)).await.unwrap().is_some());
    // same bytes, new object version → new ETag
    put(&store, "b/tiles.tar", bytes).await;
    let e = src.get(TileKey::Graph(id)).await.unwrap_err();
    assert!(matches!(e, StoreError::TilesetChanged), "{e}");
}

#[tokio::test]
async fn index_is_persisted_by_etag_and_reused() {
    let f = fixture();
    let cache = tempfile::tempdir().unwrap();
    let store = Arc::new(InMemory::new());
    put(&store, "c/tiles.tar", std::fs::read(&f.tar).unwrap()).await;
    let src = ObjectTarSource::connect(store.clone(), opts("c/tiles.tar", Some(cache.path())))
        .await
        .unwrap();
    let etag = src.index().etag.clone().unwrap();
    let files: Vec<_> = std::fs::read_dir(cache.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().into_string().unwrap())
        .collect();
    assert_eq!(files.len(), 1);
    assert!(
        files[0].starts_with("index-")
            && std::path::Path::new(&files[0])
                .extension()
                .is_some_and(|e| e == "bin")
    );
    let index_file = cache.path().join(&files[0]);

    // the same process reuses the loaded index without touching the cache file
    let again = ObjectTarSource::connect(store.clone(), opts("c/tiles.tar", Some(cache.path())))
        .await
        .unwrap();
    assert_eq!(again.index().etag.as_deref(), Some(etag.as_str()));

    // a new process (registry cleared) reads the persisted copy: prove it by blanking a record
    let mut idx = std::fs::read(&index_file).unwrap();
    let n = idx.len();
    let last = tile_store::tar::parse_index(&idx)[n / 16 - 1].0;
    idx[n - 16..].fill(0);
    std::fs::write(&index_file, idx).unwrap();
    forget_index(&src.describe().location);
    let fresh = ObjectTarSource::connect(store.clone(), opts("c/tiles.tar", Some(cache.path())))
        .await
        .unwrap();
    assert_eq!(fresh.contains(TileKey::Graph(last)), Some(false));
}

#[tokio::test]
async fn upload_then_serve_latest() {
    let f = fixture();
    let store: Arc<dyn ObjectStore> = Arc::new(InMemory::new());
    let res = upload_tileset(store.clone(), "valhalla/", &f.tar)
        .await
        .unwrap();
    assert_eq!(res.build_id, BUILD_ID);
    assert_eq!(res.key, format!("valhalla/{BUILD_ID}/tiles.tar"));
    assert_eq!(res.size, std::fs::metadata(&f.tar).unwrap().len());
    assert_eq!(
        latest_key(store.as_ref(), "valhalla").await.unwrap(),
        res.key
    );
    let uploaded = store
        .get(&ObjPath::from(res.key.as_str()))
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(uploaded.as_ref(), std::fs::read(&f.tar).unwrap().as_slice());
    let src = ObjectTarSource::connect(store, opts(&res.key, None))
        .await
        .unwrap();
    for (id, t) in &f.tiles {
        assert_eq!(
            &src.get(TileKey::Graph(*id)).await.unwrap().unwrap()[..],
            &t[..]
        );
    }
}

#[test]
fn store_config_validation() {
    let base = ObjectStoreConfig {
        store_type: Some(StoreType::R2),
        bucket: "b".into(),
        ..ObjectStoreConfig::default()
    };
    assert!(build_store(&base).is_err(), "r2 needs an endpoint");
    let r2 = ObjectStoreConfig {
        endpoint: Some("https://acct.r2.cloudflarestorage.com".into()),
        credentials: Credentials::Explicit {
            access_key_id: "k".into(),
            secret_access_key: "s".into(),
            session_token: None,
        },
        ..base.clone()
    };
    build_store(&r2).unwrap();
    assert!(
        build_store(&ObjectStoreConfig {
            bucket: String::new(),
            ..r2
        })
        .is_err()
    );
    let gcs = ObjectStoreConfig {
        store_type: Some(StoreType::Gcs),
        credentials: Credentials::Profile("x".into()),
        ..base
    };
    assert!(build_store(&gcs).is_err());
}

fn s3_tileset_roundtrip(cfg: &ObjectStoreConfig, prefix: &str) {
    let f = fixture();
    let rt = IoRuntime::shared();
    let store = build_store(cfg).unwrap();
    let tar = f.tar.clone();
    let p = prefix.to_string();
    let s2 = store.clone();
    let up = rt
        .run(async move { upload_tileset(s2, &p, &tar).await })
        .unwrap();
    let key = up.key.clone();
    let src = rt
        .run(async move {
            ObjectTarSource::connect(
                store,
                ObjectTarOptions {
                    key,
                    index_cache_dir: None,
                    verify_build_id: true,
                },
            )
            .await
        })
        .unwrap();
    let src = BlockingAdapter::new(Arc::new(src), rt);
    assert_eq!(src.tileset_id(), Some(BUILD_ID));
    let keys: Vec<TileKey> = f.tiles.keys().map(|i| TileKey::Graph(*i)).collect();
    for ((_, t), got) in f.tiles.iter().zip(src.get_many(&keys)) {
        assert_eq!(&got.unwrap().unwrap()[..], &t[..]);
    }
}

/// Starts its own `MinIO` container, or uses the one at `VALHALLA_MINIO_ENDPOINT` (minioadmin
/// credentials, bucket `tiles` already created) as CI does.
#[test]
#[ignore = "requires docker or VALHALLA_MINIO_ENDPOINT"]
fn minio_s3_api() {
    use testcontainers::core::{IntoContainerPort, WaitFor};
    use testcontainers::runners::SyncRunner;
    use testcontainers::{GenericImage, ImageExt};
    let mut _container = None;
    let endpoint = if let Ok(endpoint) = std::env::var("VALHALLA_MINIO_ENDPOINT") {
        endpoint
    } else {
        let container = GenericImage::new("minio/minio", "RELEASE.2025-04-22T22-12-26Z")
            .with_exposed_port(9000.tcp())
            .with_wait_for(WaitFor::message_on_either_std("API:"))
            .with_entrypoint("sh")
            .with_cmd(["-c", "mkdir -p /data/tiles && exec minio server /data"])
            .with_env_var("MINIO_ROOT_USER", "minioadmin")
            .with_env_var("MINIO_ROOT_PASSWORD", "minioadmin")
            .start()
            .unwrap();
        let port = container.get_host_port_ipv4(9000).unwrap();
        _container = Some(container);
        format!("http://127.0.0.1:{port}")
    };
    let cfg = ObjectStoreConfig {
        store_type: Some(StoreType::S3),
        bucket: "tiles".into(),
        endpoint: Some(endpoint),
        region: Some("us-east-1".into()),
        credentials: Credentials::Explicit {
            access_key_id: "minioadmin".into(),
            secret_access_key: "minioadmin".into(),
            session_token: None,
        },
        allow_http: true,
        ..ObjectStoreConfig::default()
    };
    s3_tileset_roundtrip(&cfg, "valhalla");
}

#[test]
#[ignore = "requires VALHALLA_R2_TEST_{ENDPOINT,BUCKET,ACCESS_KEY_ID,SECRET_ACCESS_KEY}"]
fn r2_bucket() {
    let var = |k: &str| std::env::var(format!("VALHALLA_R2_TEST_{k}")).ok();
    let (Some(endpoint), Some(bucket), Some(id), Some(secret)) = (
        var("ENDPOINT"),
        var("BUCKET"),
        var("ACCESS_KEY_ID"),
        var("SECRET_ACCESS_KEY"),
    ) else {
        panic!("VALHALLA_R2_TEST_* variables are not set");
    };
    let cfg = ObjectStoreConfig {
        store_type: Some(StoreType::R2),
        bucket,
        endpoint: Some(endpoint),
        credentials: Credentials::Explicit {
            access_key_id: id,
            secret_access_key: secret,
            session_token: None,
        },
        ..ObjectStoreConfig::default()
    };
    s3_tileset_roundtrip(&cfg, &var("PREFIX").unwrap_or_else(|| "valhalla-ci".into()));
}
