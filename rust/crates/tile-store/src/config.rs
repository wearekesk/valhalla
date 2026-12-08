//! `mjolnir.*` tile storage settings and source resolution with the C++ precedence:
//! a usable `tile_extract` wins with no fallthrough on misses; otherwise the new
//! `mjolnir.tile_store` object; otherwise `tile_dir` (`.gph`, then `.gph.gz`) backed by
//! `tile_url` with write-through into `tile_dir`. `traffic_extract` is attached to every source.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tracing::{error, warn};

#[cfg(any(feature = "http", feature = "object-store"))]
use crate::blocking::BlockingAdapter;
use crate::blocking::IoRuntime;
use crate::cache::{CacheConfig, DEFAULT_MAX_CACHE_SIZE};
#[cfg(feature = "http")]
use crate::http::{HttpConfig, HttpSource, HttpSourceOptions};
use crate::layered::ChainSource;
#[cfg(feature = "object-store")]
use crate::layered::{LayeredOptions, LayeredSource};
use crate::object::{Credentials, ObjectStoreConfig, StoreType};
#[cfg(feature = "object-store")]
use crate::object::{ObjectTarOptions, ObjectTarSource};
use crate::prefetch;
#[cfg(any(feature = "http", feature = "object-store"))]
use crate::prefetch::{PrefetchBudget, PrefetchConfig};
use crate::tar::{TarSource, TrafficTarSource};
use crate::{DirSource, StoreError, TileSource};

/// Dotted lookup with `boost::ptree-style` coercion (numbers and bools may be strings).
fn lookup<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |cur, k| cur.get(k))
}

fn get_str(v: &Value, path: &str) -> Option<String> {
    match lookup(v, path)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn get_bool(v: &Value, path: &str) -> Result<Option<bool>, StoreError> {
    match lookup(v, path) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(Value::Number(n)) => Ok(Some(n.as_f64() != Some(0.0))),
        Some(Value::String(s)) => match s.trim() {
            "true" | "1" => Ok(Some(true)),
            "false" | "0" => Ok(Some(false)),
            other => Err(StoreError::Config(format!(
                "mjolnir.{path}: '{other}' is not a bool"
            ))),
        },
        Some(other) => Err(StoreError::Config(format!(
            "mjolnir.{path}: {other} is not a bool"
        ))),
    }
}

fn get_u64(v: &Value, path: &str) -> Result<Option<u64>, StoreError> {
    match lookup(v, path) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_u64().map(Some).ok_or_else(|| {
            StoreError::Config(format!("mjolnir.{path}: {n} is not an unsigned integer"))
        }),
        Some(Value::String(s)) => s.trim().parse().map(Some).map_err(|_| {
            StoreError::Config(format!("mjolnir.{path}: '{s}' is not an unsigned integer"))
        }),
        Some(other) => Err(StoreError::Config(format!(
            "mjolnir.{path}: {other} is not an unsigned integer"
        ))),
    }
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

/// `mjolnir.tile_store`.
#[derive(Debug, Clone, Default)]
pub struct TileStoreConfig {
    pub store: ObjectStoreConfig,
    /// object key of the tar
    pub key: String,
    pub local_cache_dir: Option<PathBuf>,
    pub local_cache_max_bytes: u64,
    pub memory_cache_max_bytes: u64,
    pub verify_build_id: bool,
}

impl TileStoreConfig {
    fn parse(v: &Value) -> Result<Self, StoreError> {
        let p = |k: &str| format!("tile_store.{k}");
        let store_type =
            StoreType::parse(&get_str(v, &p("type")).ok_or_else(|| {
                StoreError::Config("mjolnir.tile_store.type is required".into())
            })?)?;
        let credentials = match lookup(v, &p("credentials")) {
            None | Some(Value::Null) => Credentials::Env,
            Some(Value::String(s)) => match s.as_str() {
                "env" => Credentials::Env,
                "profile" => Credentials::Profile(
                    non_empty(get_str(v, &p("profile")))
                        .or_else(|| std::env::var("AWS_PROFILE").ok())
                        .unwrap_or_else(|| "default".into()),
                ),
                "anonymous" | "none" => Credentials::Anonymous,
                other => {
                    return Err(StoreError::Config(format!(
                        "mjolnir.tile_store.credentials: unknown '{other}'"
                    )));
                }
            },
            Some(obj @ Value::Object(_)) => {
                if let Some(sa) = get_str(obj, "service_account_path") {
                    Credentials::ServiceAccountPath(sa)
                } else {
                    Credentials::Explicit {
                        access_key_id: get_str(obj, "access_key_id")
                            .or_else(|| get_str(obj, "account"))
                            .ok_or_else(|| {
                                StoreError::Config(
                                    "mjolnir.tile_store.credentials.access_key_id is required"
                                        .into(),
                                )
                            })?,
                        secret_access_key: get_str(obj, "secret_access_key")
                            .or_else(|| get_str(obj, "access_key"))
                            .ok_or_else(|| {
                                StoreError::Config(
                                    "mjolnir.tile_store.credentials.secret_access_key is required"
                                        .into(),
                                )
                            })?,
                        session_token: get_str(obj, "session_token"),
                    }
                }
            }
            Some(other) => {
                return Err(StoreError::Config(format!(
                    "mjolnir.tile_store.credentials: unexpected {other}"
                )));
            }
        };
        let total_timeout = get_u64(v, &p("total_timeout_ms"))?.map(Duration::from_millis);
        Ok(Self {
            store: ObjectStoreConfig {
                store_type: Some(store_type),
                bucket: get_str(v, &p("bucket")).unwrap_or_default(),
                endpoint: non_empty(get_str(v, &p("endpoint"))),
                region: non_empty(get_str(v, &p("region"))),
                credentials,
                allow_http: get_bool(v, &p("allow_http"))?.unwrap_or(false),
                connect_timeout: Some(Duration::from_secs(5)),
                total_timeout,
                max_retries: get_u64(v, &p("max_retries"))?.and_then(|n| usize::try_from(n).ok()),
                user_agent: non_empty(get_str(v, "user_agent")),
            },
            key: get_str(v, &p("key"))
                .ok_or_else(|| StoreError::Config("mjolnir.tile_store.key is required".into()))?,
            local_cache_dir: non_empty(get_str(v, &p("local_cache_dir"))).map(PathBuf::from),
            local_cache_max_bytes: get_u64(v, &p("local_cache_max_bytes"))?.unwrap_or(10 << 30),
            memory_cache_max_bytes: get_u64(v, &p("memory_cache_max_bytes"))?.unwrap_or(256 << 20),
            verify_build_id: get_bool(v, &p("verify_build_id"))?.unwrap_or(true),
        })
    }
}

/// Every `mjolnir.*` key tile storage reads.
#[derive(Debug, Clone, Default)]
pub struct MjolnirStorageConfig {
    pub tile_dir: Option<PathBuf>,
    pub tile_extract: Option<PathBuf>,
    pub traffic_extract: Option<PathBuf>,
    pub tile_url: Option<String>,
    pub tile_url_gz: bool,
    pub tile_url_user_pw: String,
    pub user_agent: String,
    /// None = key absent (Rust default 64; C++ defaults to 1 per `GraphReader`)
    pub max_concurrent_reader_users: Option<usize>,
    pub cache: CacheConfig,
    pub scan_tar: bool,
    pub tile_store: Option<TileStoreConfig>,
    pub prefetch: PrefetchSettings,
}

/// `mjolnir.tile_store.prefetch_*`, used by remote sources only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrefetchSettings {
    /// rings of same-level neighbours fetched on a tile's first touch (None = 1 for remote)
    pub neighbors: Option<u32>,
    /// concurrent prefetch GETs per process
    pub max_inflight: usize,
    /// prefetched tiles not yet taken by a request, per process
    pub max_bytes: usize,
}

impl Default for PrefetchSettings {
    fn default() -> Self {
        Self {
            neighbors: None,
            max_inflight: prefetch::DEFAULT_MAX_INFLIGHT,
            max_bytes: prefetch::DEFAULT_MAX_BYTES,
        }
    }
}

impl MjolnirStorageConfig {
    /// Parses the `mjolnir` object (what C++ passes as `pt.get_child("mjolnir")`).
    ///
    /// # Errors
    /// Values of the wrong type or an incomplete `tile_store`.
    pub fn from_json(mjolnir: &Value) -> Result<Self, StoreError> {
        let size = |k| get_u64(mjolnir, k).map(|o| o.and_then(|n| usize::try_from(n).ok()));
        let flag = |k| get_bool(mjolnir, k).map(|o| o.unwrap_or(false));
        Ok(Self {
            tile_dir: non_empty(get_str(mjolnir, "tile_dir")).map(PathBuf::from),
            // C++ only checks presence for tile_extract/traffic_extract; an empty string fails to open
            tile_extract: get_str(mjolnir, "tile_extract").map(PathBuf::from),
            traffic_extract: get_str(mjolnir, "traffic_extract").map(PathBuf::from),
            tile_url: non_empty(get_str(mjolnir, "tile_url")),
            tile_url_gz: flag("tile_url_gz")?,
            tile_url_user_pw: get_str(mjolnir, "tile_url_user_pw").unwrap_or_default(),
            user_agent: get_str(mjolnir, "user_agent").unwrap_or_default(),
            max_concurrent_reader_users: size("max_concurrent_reader_users")?,
            cache: CacheConfig::from_flags(
                size("max_cache_size")?.unwrap_or(DEFAULT_MAX_CACHE_SIZE),
                flag("use_lru_mem_cache")?,
                flag("lru_mem_cache_hard_control")?,
                flag("use_simple_mem_cache")?,
                flag("global_synchronized_cache")?,
            ),
            scan_tar: flag("data_processing.scan_tar")?,
            tile_store: match lookup(mjolnir, "tile_store") {
                None | Some(Value::Null) => None,
                // prefetch tuning alone also applies to `tile_url`
                Some(Value::Object(m)) if m.keys().all(|k| k.starts_with("prefetch_")) => None,
                Some(_) => Some(TileStoreConfig::parse(mjolnir)?),
            },
            prefetch: PrefetchSettings {
                neighbors: get_u64(mjolnir, "tile_store.prefetch_neighbors")?
                    .map(|n| u32::try_from(n).unwrap_or(u32::MAX)),
                max_inflight: size("tile_store.prefetch_max_inflight")?
                    .unwrap_or(prefetch::DEFAULT_MAX_INFLIGHT),
                max_bytes: size("tile_store.prefetch_max_bytes")?
                    .unwrap_or(prefetch::DEFAULT_MAX_BYTES),
            },
        })
    }

    /// The prefetch setup of a remote source (`indexed`: one that knows which tiles exist).
    /// Prefetch GETs have their own concurrency limit and do not take
    /// `max_concurrent_reader_users` slots from requests.
    #[cfg(any(feature = "http", feature = "object-store"))]
    fn remote_prefetch(&self, indexed: bool) -> PrefetchConfig {
        let s = &self.prefetch;
        PrefetchConfig {
            radius: if indexed && s.max_inflight > 0 {
                s.neighbors.unwrap_or(1)
            } else {
                0
            },
            budget: PrefetchBudget::shared(s.max_inflight, s.max_bytes),
        }
    }

    #[cfg(feature = "http")]
    fn http_config(&self) -> HttpConfig {
        HttpConfig {
            user_agent: self.user_agent.clone(),
            user_pw: self.tile_url_user_pw.clone(),
            max_concurrent: self.max_concurrent_reader_users.unwrap_or(64),
            ..HttpConfig::default()
        }
    }
}

/// Which backend won resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolved {
    Extract,
    ObjectStore,
    Dir,
    Url,
    DirAndUrl,
    Nothing,
}

/// Interrupt check for in-flight downloads (`tile_getter_t::interrupt_t`): returns true to abort.
pub type Interrupt = Arc<dyn Fn() -> bool + Send + Sync>;

/// The resolved source plus the handles a reader needs between requests.
#[derive(Clone)]
pub struct ResolvedStore {
    pub source: Arc<dyn TileSource>,
    pub resolved: Resolved,
    pub cache: CacheConfig,
    /// a `traffic_extract` with usable tiles is attached (`HasLiveTraffic`)
    pub has_traffic: bool,
    /// the `tile_extract` in use, when `resolved` is `Extract`
    pub extract_path: Option<PathBuf>,
    /// `tile_extract_t::checksum` (only computed with `data_processing.scan_tar`)
    pub extract_checksum: Option<u64>,
    #[cfg(feature = "http")]
    pub http: Option<Arc<HttpSource>>,
    #[cfg(feature = "object-store")]
    pub object: Option<Arc<ObjectTarSource>>,
}

impl std::fmt::Debug for ResolvedStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResolvedStore")
            .field("resolved", &self.resolved)
            .field("source", &self.source.describe())
            .finish_non_exhaustive()
    }
}

impl ResolvedStore {
    /// Wraps an arbitrary source, as C++ `GraphReader` accepts an injected `tile_getter_t`.
    #[must_use]
    pub fn from_source(
        source: Arc<dyn TileSource>,
        resolved: Resolved,
        cache: CacheConfig,
    ) -> Self {
        Self {
            source,
            resolved,
            cache,
            has_traffic: false,
            extract_path: None,
            extract_checksum: None,
            #[cfg(feature = "http")]
            http: None,
            #[cfg(feature = "object-store")]
            object: None,
        }
    }

    /// A `tile_url` source built by the caller (custom `HttpConfig`), optionally behind a
    /// `tile_dir`, like `resolve` would build it.
    #[cfg(feature = "http")]
    #[must_use]
    pub fn from_http(
        http: Arc<HttpSource>,
        rt: &Arc<IoRuntime>,
        tile_dir: Option<PathBuf>,
        cache: CacheConfig,
    ) -> Self {
        let remote: Arc<dyn TileSource> = Arc::new(BlockingAdapter::new(http.clone(), rt.clone()));
        let (source, resolved) = match tile_dir {
            Some(d) => (
                Arc::new(ChainSource::new(vec![Arc::new(DirSource::new(d)), remote]))
                    as Arc<dyn TileSource>,
                Resolved::DirAndUrl,
            ),
            None => (remote, Resolved::Url),
        };
        let mut r = Self::from_source(source, resolved, cache);
        r.http = Some(http);
        r
    }

    /// `GraphReader::SetInterrupt` for the calling thread's request (see [`crate::interrupt`]):
    /// remote transfers that thread starts abort once it returns true. Other requests sharing
    /// this store are unaffected.
    pub fn set_interrupt(&self, interrupt: Option<Interrupt>) {
        crate::interrupt::set_current(interrupt);
    }

    /// `GraphReader::ClearRetryableFailures` for whichever remote backend is active.
    pub fn clear_retryable_failures(&self) {
        #[cfg(feature = "http")]
        if let Some(h) = &self.http {
            h.clear_retryable_failures();
        }
        #[cfg(feature = "object-store")]
        if let Some(o) = &self.object {
            o.clear_retryable_failures();
        }
    }
}

fn with_traffic(
    cfg: &MjolnirStorageConfig,
    graph: Arc<dyn TileSource>,
) -> (Arc<dyn TileSource>, bool) {
    let Some(p) = &cfg.traffic_extract else {
        return (graph, false);
    };
    match TrafficTarSource::open(p) {
        Ok(Some(t)) => (Arc::new(ChainSource::new(vec![graph, Arc::new(t)])), true),
        Ok(None) => (graph, false),
        Err(e) => {
            warn!("{e}");
            warn!("Traffic tile extract could not be loaded");
            (graph, false)
        }
    }
}

/// Builds the tile source for `cfg`.
///
/// # Errors
/// Remote setup failures (index load, `id.txt` URL mismatch, bad `tile_store`).
pub fn resolve(
    cfg: &MjolnirStorageConfig,
    rt: &Arc<IoRuntime>,
) -> Result<ResolvedStore, StoreError> {
    let done = |(source, has_traffic): (Arc<dyn TileSource>, bool), resolved| {
        let mut r = ResolvedStore::from_source(source, resolved, cfg.cache);
        r.has_traffic = has_traffic;
        r
    };

    if let Some(extract) = &cfg.tile_extract {
        match TarSource::open(extract, cfg.traffic_extract.as_deref(), cfg.scan_tar) {
            Ok(Some(t)) => {
                let has_traffic = t.has_traffic();
                let checksum = t.checksum();
                let mut r = done((Arc::new(t), has_traffic), Resolved::Extract);
                r.extract_path = Some(extract.clone());
                r.extract_checksum = checksum;
                return Ok(r);
            }
            Ok(None) => {}
            Err(e) => {
                error!("{e}");
                warn!("Tile extract could not be loaded");
            }
        }
    }

    #[cfg(not(feature = "object-store"))]
    if cfg.tile_store.is_some() {
        return Err(StoreError::Config(
            "mjolnir.tile_store needs tile-store built with the s3, gcs or azure feature".into(),
        ));
    }
    #[cfg(feature = "object-store")]
    if let Some(ts) = &cfg.tile_store {
        let store = crate::object::shared_store(&ts.store, rt)?;
        let opts = ObjectTarOptions {
            key: ts.key.clone(),
            index_cache_dir: ts.local_cache_dir.clone(),
            verify_build_id: ts.verify_build_id,
        };
        let src = Arc::new(rt.run(ObjectTarSource::connect(store, opts))?);
        let remote: Arc<dyn TileSource> = Arc::new(
            BlockingAdapter::new(src.clone(), rt.clone()).with_prefetch(&cfg.remote_prefetch(true)),
        );
        let layered: Arc<dyn TileSource> = Arc::new(LayeredSource::new(
            remote,
            &LayeredOptions {
                memory_max_bytes: ts.memory_cache_max_bytes,
                local_cache_dir: ts.local_cache_dir.as_ref().map(|d| d.join("tiles")),
                local_cache_max_bytes: ts.local_cache_max_bytes,
            },
        ));
        let mut r = done(with_traffic(cfg, layered), Resolved::ObjectStore);
        r.object = Some(src);
        return Ok(r);
    }

    let dir = cfg
        .tile_dir
        .as_ref()
        .map(|d| Arc::new(DirSource::new(d.clone())) as Arc<dyn TileSource>);
    let Some(url) = &cfg.tile_url else {
        return Ok(if let Some(d) = dir {
            done(with_traffic(cfg, d), Resolved::Dir)
        } else {
            warn!("no tile_extract, tile_store, tile_dir or tile_url configured");
            done(
                with_traffic(cfg, Arc::new(ChainSource::new(Vec::new()))),
                Resolved::Nothing,
            )
        });
    };
    #[cfg(not(feature = "http"))]
    {
        let _ = (url, rt);
        Err(StoreError::Config(
            "mjolnir.tile_url needs tile-store built with the http feature".into(),
        ))
    }
    #[cfg(feature = "http")]
    {
        let opts = HttpSourceOptions {
            tile_url: url.clone(),
            gzipped: cfg.tile_url_gz,
            http: cfg.http_config(),
            tile_dir: cfg.tile_dir.clone(),
            index_cache_dir: None,
            verify_build_id: true,
        };
        let http = Arc::new(rt.run(HttpSource::connect(opts))?);
        let remote: Arc<dyn TileSource> = Arc::new(
            BlockingAdapter::new(http.clone(), rt.clone())
                .with_prefetch(&cfg.remote_prefetch(http.is_tar())),
        );
        let (graph, resolved) = match dir {
            Some(d) => (
                Arc::new(ChainSource::new(vec![d, remote])) as Arc<dyn TileSource>,
                Resolved::DirAndUrl,
            ),
            None => (remote, Resolved::Url),
        };
        let mut r = done(with_traffic(cfg, graph), resolved);
        r.http = Some(http);
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{CacheKind, LruControl};
    use serde_json::json;

    #[test]
    fn parses_all_keys_with_ptree_coercion() {
        let v = json!({
            "tile_dir": "/t", "tile_extract": "/t/tiles.tar", "traffic_extract": "/t/traffic.tar",
            "tile_url": "http://x/{tilePath}", "tile_url_gz": "true", "tile_url_user_pw": "a:b",
            "user_agent": "ua", "max_concurrent_reader_users": "3", "max_cache_size": 1000,
            "use_lru_mem_cache": true, "lru_mem_cache_hard_control": "1", "use_simple_mem_cache": false,
            "global_synchronized_cache": false, "data_processing": {"scan_tar": true},
            "tile_store": {"type": "r2", "bucket": "b", "key": "v/1/tiles.tar", "endpoint": "https://acc.r2.cloudflarestorage.com",
                "credentials": {"access_key_id": "id", "secret_access_key": "secret"}, "local_cache_dir": "/c",
                "local_cache_max_bytes": 5, "total_timeout_ms": 1500}
        });
        let c = MjolnirStorageConfig::from_json(&v).unwrap();
        assert_eq!(c.tile_dir, Some(PathBuf::from("/t")));
        assert!(c.tile_url_gz && c.scan_tar);
        assert_eq!(c.max_concurrent_reader_users, Some(3));
        assert_eq!(c.cache.kind, CacheKind::Lru(LruControl::Hard));
        assert_eq!(c.cache.max_cache_size, 1000);
        let ts = c.tile_store.unwrap();
        assert_eq!(ts.store.store_type, Some(StoreType::R2));
        assert_eq!(ts.key, "v/1/tiles.tar");
        assert_eq!(ts.local_cache_max_bytes, 5);
        assert_eq!(ts.store.total_timeout, Some(Duration::from_millis(1500)));
        assert!(matches!(ts.store.credentials, Credentials::Explicit { .. }));

        let d = MjolnirStorageConfig::from_json(&json!({})).unwrap();
        assert_eq!(d.cache.kind, CacheKind::Flat);
        assert_eq!(d.cache.max_cache_size, DEFAULT_MAX_CACHE_SIZE);
        let simple =
            MjolnirStorageConfig::from_json(&json!({"use_simple_mem_cache": true})).unwrap();
        assert_eq!(simple.cache.kind, CacheKind::Simple);
        let global = MjolnirStorageConfig::from_json(
            &json!({"use_simple_mem_cache": true, "global_synchronized_cache": true}),
        )
        .unwrap();
        assert_eq!(global.cache.kind, CacheKind::Flat);
        assert!(MjolnirStorageConfig::from_json(&json!({"use_lru_mem_cache": "maybe"})).is_err());
        assert!(MjolnirStorageConfig::from_json(&json!({"tile_store": {"type": "ftp"}})).is_err());

        assert_eq!(d.prefetch, PrefetchSettings::default());
        // prefetch tuning alone does not ask for an object store
        let p = MjolnirStorageConfig::from_json(&json!({"tile_store": {
            "prefetch_neighbors": 0, "prefetch_max_inflight": "4", "prefetch_max_bytes": 1000}}))
        .unwrap();
        assert!(p.tile_store.is_none());
        assert_eq!(
            p.prefetch,
            PrefetchSettings {
                neighbors: Some(0),
                max_inflight: 4,
                max_bytes: 1000
            }
        );
    }
}
