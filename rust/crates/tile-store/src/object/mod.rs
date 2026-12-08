//! Object storage (`mjolnir.tile_store`): S3, R2, GCS, Azure via `object_store`, serving a
//! `valhalla_build_extract` tar with the same remote-tar protocol as `HttpSource`.

#[cfg(feature = "object-store")]
pub mod source;

#[cfg(feature = "object-store")]
use std::sync::Arc;
use std::time::Duration;

#[cfg(feature = "object-store")]
use object_store::ObjectStore;

use crate::StoreError;

#[cfg(feature = "object-store")]
pub use source::{ObjectRangeFetcher, ObjectTarOptions, ObjectTarSource};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreType {
    S3,
    R2,
    Gcs,
    Azure,
}

impl StoreType {
    /// # Errors
    /// Unknown type name.
    pub fn parse(s: &str) -> Result<Self, StoreError> {
        match s.to_ascii_lowercase().as_str() {
            "s3" => Ok(Self::S3),
            "r2" => Ok(Self::R2),
            "gcs" | "gcp" => Ok(Self::Gcs),
            "azure" => Ok(Self::Azure),
            other => Err(StoreError::Config(format!(
                "unknown mjolnir.tile_store.type '{other}'"
            ))),
        }
    }
}

/// Where credentials come from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Credentials {
    /// `AWS_*` / `GOOGLE_*` / `AZURE_*` environment variables (`object_store` `from_env`)
    #[default]
    Env,
    /// `~/.aws/credentials` (or `AWS_SHARED_CREDENTIALS_FILE`) profile; S3/R2 only
    Profile(String),
    /// explicit key pair (S3/R2: access key id + secret; Azure: account + access key)
    Explicit {
        access_key_id: String,
        secret_access_key: String,
        session_token: Option<String>,
    },
    /// GCS service account JSON file
    ServiceAccountPath(String),
    /// no credentials (public buckets)
    Anonymous,
}

/// Connection settings for one bucket.
#[derive(Debug, Clone, Default)]
pub struct ObjectStoreConfig {
    pub store_type: Option<StoreType>,
    pub bucket: String,
    pub endpoint: Option<String>,
    pub region: Option<String>,
    pub credentials: Credentials,
    pub allow_http: bool,
    pub connect_timeout: Option<Duration>,
    /// per request including `object_store`'s internal retries
    pub total_timeout: Option<Duration>,
    pub max_retries: Option<usize>,
    pub user_agent: Option<String>,
}

#[cfg(feature = "object-store")]
#[cfg_attr(
    not(any(feature = "s3", feature = "gcs", feature = "azure")),
    allow(dead_code)
)]
fn os_err(e: &object_store::Error) -> StoreError {
    StoreError::Config(e.to_string())
}

/// Reads `[profile]` keys from an AWS shared credentials file.
#[cfg(feature = "s3")]
fn read_aws_profile(profile: &str) -> Result<(String, String, Option<String>), StoreError> {
    let path = std::env::var("AWS_SHARED_CREDENTIALS_FILE")
        .map(std::path::PathBuf::from)
        .or_else(|_| {
            std::env::var("HOME").map(|h| std::path::Path::new(&h).join(".aws").join("credentials"))
        });
    let path =
        path.map_err(|_| StoreError::Config("cannot locate the AWS credentials file".into()))?;
    let text = std::fs::read_to_string(&path)
        .map_err(|e| StoreError::io(path.display().to_string(), e))?;
    let mut in_section = false;
    let (mut id, mut secret, mut token) = (None, None, None);
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            let name = line[1..line.len() - 1].trim();
            in_section = name == profile || name == format!("profile {profile}");
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim().to_string();
            match k.trim() {
                "aws_access_key_id" => id = Some(v),
                "aws_secret_access_key" => secret = Some(v),
                "aws_session_token" => token = Some(v),
                _ => {}
            }
        }
    }
    match (id, secret) {
        (Some(i), Some(s)) => Ok((i, s, token)),
        _ => Err(StoreError::Config(format!(
            "profile '{profile}' not found in {}",
            path.display()
        ))),
    }
}

/// [`build_store`] once per process, configuration and IO runtime, so reader rebuilds keep the
/// store's warm connection pool (its pooled connections are driven by the runtime that opened
/// them).
///
/// # Errors
/// See [`build_store`].
#[cfg(feature = "object-store")]
pub fn shared_store(
    cfg: &ObjectStoreConfig,
    rt: &crate::blocking::IoRuntime,
) -> Result<Arc<dyn ObjectStore>, StoreError> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    type Key = (tokio::runtime::Id, String);
    static STORES: OnceLock<Mutex<HashMap<Key, Arc<dyn ObjectStore>>>> = OnceLock::new();
    let key = (rt.handle().id(), format!("{cfg:?}"));
    let mut stores = STORES
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(s) = stores.get(&key) {
        return Ok(s.clone());
    }
    let s = build_store(cfg)?;
    stores.insert(key, s.clone());
    Ok(s)
}

#[cfg(feature = "object-store")]
#[allow(clippy::many_single_char_names, clippy::too_many_lines)]
#[cfg_attr(
    not(any(feature = "s3", feature = "gcs", feature = "azure")),
    allow(unused_variables, unused_assignments, unused_mut)
)]
/// Builds the `ObjectStore` (ring signing, rustls + ring TLS).
///
/// # Errors
/// Missing settings or builder failures.
pub fn build_store(cfg: &ObjectStoreConfig) -> Result<Arc<dyn ObjectStore>, StoreError> {
    crate::tls::ensure_crypto_provider();
    let st = cfg
        .store_type
        .ok_or_else(|| StoreError::Config("mjolnir.tile_store.type is required".into()))?;
    if cfg.bucket.is_empty() {
        return Err(StoreError::Config(
            "mjolnir.tile_store.bucket is required".into(),
        ));
    }
    let mut opts = object_store::ClientOptions::new()
        .with_allow_http(cfg.allow_http)
        .with_connect_timeout(cfg.connect_timeout.unwrap_or(Duration::from_secs(5)))
        .with_timeout(cfg.total_timeout.unwrap_or(Duration::from_secs(30)));
    if let Some(ua) = &cfg.user_agent
        && let Ok(v) = reqwest::header::HeaderValue::from_str(ua)
    {
        opts = opts.with_user_agent(v);
    }
    let retry = object_store::RetryConfig {
        max_retries: cfg.max_retries.unwrap_or(2),
        retry_timeout: cfg.total_timeout.unwrap_or(Duration::from_secs(30)),
        ..object_store::RetryConfig::default()
    };
    match st {
        #[cfg(feature = "s3")]
        StoreType::S3 | StoreType::R2 => {
            let mut b = match cfg.credentials {
                Credentials::Env => object_store::aws::AmazonS3Builder::from_env(),
                _ => object_store::aws::AmazonS3Builder::new(),
            }
            .with_bucket_name(&cfg.bucket)
            .with_client_options(opts)
            .with_retry(retry);
            let region = cfg
                .region
                .clone()
                .or_else(|| (st == StoreType::R2).then(|| "auto".to_string()));
            if let Some(r) = region {
                b = b.with_region(r);
            }
            if let Some(e) = &cfg.endpoint {
                b = b.with_endpoint(e).with_virtual_hosted_style_request(false);
            } else if st == StoreType::R2 {
                return Err(StoreError::Config("r2 needs mjolnir.tile_store.endpoint (https://<account>.r2.cloudflarestorage.com)".into()));
            }
            match &cfg.credentials {
                Credentials::Explicit {
                    access_key_id,
                    secret_access_key,
                    session_token,
                } => {
                    b = b
                        .with_access_key_id(access_key_id)
                        .with_secret_access_key(secret_access_key);
                    if let Some(t) = session_token {
                        b = b.with_token(t);
                    }
                }
                Credentials::Profile(p) => {
                    let (i, s, t) = read_aws_profile(p)?;
                    b = b.with_access_key_id(i).with_secret_access_key(s);
                    if let Some(t) = t {
                        b = b.with_token(t);
                    }
                }
                Credentials::Anonymous => b = b.with_skip_signature(true),
                Credentials::Env | Credentials::ServiceAccountPath(_) => {}
            }
            Ok(Arc::new(b.build().map_err(|e| os_err(&e))?))
        }
        #[cfg(feature = "gcs")]
        StoreType::Gcs => {
            let mut b = match cfg.credentials {
                Credentials::Env => object_store::gcp::GoogleCloudStorageBuilder::from_env(),
                _ => object_store::gcp::GoogleCloudStorageBuilder::new(),
            }
            .with_bucket_name(&cfg.bucket)
            .with_client_options(opts)
            .with_retry(retry);
            match &cfg.credentials {
                Credentials::ServiceAccountPath(p) => b = b.with_service_account_path(p),
                Credentials::Env | Credentials::Anonymous => {}
                Credentials::Explicit { .. } | Credentials::Profile(_) => {
                    return Err(StoreError::Config(
                        "gcs credentials must be env or a service_account_path".into(),
                    ));
                }
            }
            Ok(Arc::new(b.build().map_err(|e| os_err(&e))?))
        }
        #[cfg(feature = "azure")]
        StoreType::Azure => {
            let mut b = match cfg.credentials {
                Credentials::Env => object_store::azure::MicrosoftAzureBuilder::from_env(),
                _ => object_store::azure::MicrosoftAzureBuilder::new(),
            }
            .with_container_name(&cfg.bucket)
            .with_client_options(opts)
            .with_retry(retry);
            if let Some(e) = &cfg.endpoint {
                b = b.with_endpoint(e.clone());
            }
            match &cfg.credentials {
                Credentials::Explicit {
                    access_key_id,
                    secret_access_key,
                    ..
                } => {
                    b = b
                        .with_account(access_key_id)
                        .with_access_key(secret_access_key);
                }
                Credentials::Anonymous => b = b.with_skip_signature(true),
                Credentials::Env => {}
                Credentials::Profile(_) | Credentials::ServiceAccountPath(_) => {
                    return Err(StoreError::Config(
                        "azure credentials must be env or explicit".into(),
                    ));
                }
            }
            Ok(Arc::new(b.build().map_err(|e| os_err(&e))?))
        }
        #[allow(unreachable_patterns)]
        other => Err(StoreError::Config(format!(
            "mjolnir.tile_store.type {other:?} needs tile-store built with its cargo feature (s3, gcs or azure)"
        ))),
    }
}
