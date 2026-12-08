//! `ObjectTarSource`: the remote-tar protocol over `object_store` range GETs.

use std::path::PathBuf;
use std::sync::Arc;

use object_store::{GetOptions, GetRange, ObjectStore};
use tracing::{info, warn};

use crate::failures::FailedDownloads;
use crate::integrity;
use crate::remote_tar::{self, RangeBody, RangeFetcher, RemoteIndex};
use crate::tileset::TilesetGuard;
use crate::{
    AsyncTileSource, BoxFuture, GraphId, SourceInfo, SourceKind, StoreError, TileBytes, TileKey,
};

/// Range access to one tar object.
pub struct ObjectRangeFetcher {
    store: Arc<dyn ObjectStore>,
    path: object_store::path::Path,
    location: String,
}

impl ObjectRangeFetcher {
    #[must_use]
    pub fn new(store: Arc<dyn ObjectStore>, key: &str) -> Self {
        let location = format!("{store}/{key}");
        Self {
            store,
            path: object_store::path::Path::from(key),
            location,
        }
    }
}

fn map_err(e: object_store::Error, loc: &str) -> StoreError {
    match e {
        object_store::Error::Precondition { .. } => StoreError::TilesetChanged,
        object_store::Error::NotFound { .. } => StoreError::Http {
            code: 404,
            url: loc.to_string(),
        },
        other => {
            let msg = other.to_string();
            // object_store has already retried; surface the HTTP status when it is in the message
            let code = ["416", "403", "401", "429", "500", "502", "503", "504"]
                .into_iter()
                .find(|c| msg.contains(c))
                .and_then(|c| c.parse().ok())
                .unwrap_or(0);
            warn!("object store request to {loc} failed: {msg}");
            StoreError::Http {
                code,
                url: loc.to_string(),
            }
        }
    }
}

impl RangeFetcher for ObjectRangeFetcher {
    fn fetch(
        &self,
        offset: u64,
        size: u64,
        if_match: Option<String>,
    ) -> BoxFuture<'_, Result<RangeBody, StoreError>> {
        Box::pin(async move {
            let opts = GetOptions {
                range: Some(GetRange::Bounded(offset..offset + size)),
                if_match: if_match.clone(),
                ..GetOptions::default()
            };
            let r = self
                .store
                .get_opts(&self.path, opts)
                .await
                .map_err(|e| map_err(e, &self.location))?;
            if let (Some(want), Some(got)) = (&if_match, &r.meta.e_tag)
                && want != got
            {
                return Err(StoreError::TilesetChanged);
            }
            let etag = r.meta.e_tag.clone();
            let total = Some(r.meta.size);
            let range = r.range.clone();
            if range.start != offset || range.end != offset + size {
                return Err(StoreError::Integrity(format!(
                    "returned range {range:?} does not match the requested {offset}+{size} from {}",
                    self.location
                )));
            }
            let body = r.bytes().await.map_err(|e| map_err(e, &self.location))?;
            if body.len() as u64 != size {
                return Err(StoreError::Integrity(format!(
                    "range response has {} bytes, expected {size} from {}",
                    body.len(),
                    self.location
                )));
            }
            Ok(RangeBody { body, etag, total })
        })
    }

    fn location(&self) -> String {
        self.location.clone()
    }
}

#[derive(Debug, Clone)]
pub struct ObjectTarOptions {
    /// object key of the tar, e.g. `tiles/<build_id>/tiles.tar`
    pub key: String,
    /// where `index-<etag>.bin` is persisted
    pub index_cache_dir: Option<PathBuf>,
    pub verify_build_id: bool,
}

pub struct ObjectTarSource {
    fetcher: ObjectRangeFetcher,
    index: Arc<RemoteIndex>,
    guard: TilesetGuard,
    failed: FailedDownloads,
}

impl std::fmt::Debug for ObjectTarSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectTarSource")
            .field("location", &self.fetcher.location)
            .finish_non_exhaustive()
    }
}

impl ObjectTarSource {
    /// Loads (or reuses) the index of `opts.key`.
    ///
    /// # Errors
    /// Index failures as in `HttpSource` tar mode.
    pub async fn connect(
        store: Arc<dyn ObjectStore>,
        opts: ObjectTarOptions,
    ) -> Result<Self, StoreError> {
        let fetcher = ObjectRangeFetcher::new(store, &opts.key);
        let index = remote_tar::load_index_shared(
            &fetcher,
            opts.index_cache_dir.as_deref(),
            opts.verify_build_id,
        )
        .await?;
        info!(
            "Remote tar index loaded from {} with {} tiles",
            fetcher.location,
            index.entries.len()
        );
        let guard = TilesetGuard::new(None, index.build_id.map(u64::from), opts.verify_build_id);
        Ok(Self {
            fetcher,
            index,
            guard,
            failed: FailedDownloads::default(),
        })
    }

    #[must_use]
    pub fn index(&self) -> &RemoteIndex {
        &self.index
    }

    #[must_use]
    pub fn failed_downloads(&self) -> &FailedDownloads {
        &self.failed
    }

    pub fn clear_retryable_failures(&self) {
        self.failed.clear_retryable();
    }

    #[tracing::instrument(
        level = "debug",
        name = "tile_fetch",
        skip(self),
        fields(source = "object_store")
    )]
    async fn get_graph(&self, id: GraphId) -> Result<Option<TileBytes>, StoreError> {
        let base = id.tile_base();
        if !crate::valid_graph_id(id) || !self.index.entries.contains_key(&base) {
            return Ok(None);
        }
        if let Some(code) = self.failed.get(base) {
            return Err(StoreError::Http {
                code,
                url: self.fetcher.location.clone(),
            });
        }
        self.fetch_graph(base, true).await
    }

    /// Fetches and validates `base`; only a request (`real`) records failures.
    async fn fetch_graph(
        &self,
        base: GraphId,
        real: bool,
    ) -> Result<Option<TileBytes>, StoreError> {
        let mut last = None;
        for _ in 0..2 {
            match remote_tar::fetch_tile(&self.fetcher, &self.index, base).await {
                Ok(Some(raw)) => match integrity::decode_graph_tile(raw) {
                    Ok(tile) => {
                        self.guard.check(&tile)?;
                        return Ok(Some(tile));
                    }
                    Err(e) => last = Some(e),
                },
                Ok(None) => return Ok(None),
                Err(StoreError::Integrity(m)) => last = Some(StoreError::Integrity(m)),
                Err(StoreError::Http { code, url }) => {
                    if real {
                        self.failed.record(base, code);
                    }
                    return Err(StoreError::Http { code, url });
                }
                Err(e) => return Err(e),
            }
        }
        if real {
            self.failed.record(base, 206);
        }
        Err(last.unwrap_or_else(|| StoreError::Integrity(format!("invalid tile {base}"))))
    }
}

impl AsyncTileSource for ObjectTarSource {
    fn get(&self, key: TileKey) -> BoxFuture<'_, Result<Option<TileBytes>, StoreError>> {
        Box::pin(async move {
            match key {
                TileKey::Graph(id) => self.get_graph(id).await,
                _ => Err(StoreError::Unsupported(
                    "only graph tiles are served from a tile tar".into(),
                )),
            }
        })
    }

    fn prefetchable(&self, key: TileKey) -> bool {
        let TileKey::Graph(id) = key else {
            return false;
        };
        let base = id.tile_base();
        crate::valid_graph_id(id)
            && self.index.entries.contains_key(&base)
            && self.failed.get(base).is_none()
    }

    fn prefetch(&self, key: TileKey) -> BoxFuture<'_, Result<Option<TileBytes>, StoreError>> {
        Box::pin(async move {
            match key {
                TileKey::Graph(id) => self.fetch_graph(id.tile_base(), false).await,
                _ => Err(StoreError::Unsupported(format!("prefetch of {key:?}"))),
            }
        })
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        match key {
            TileKey::Graph(id) => Some(self.index.entries.contains_key(&id.tile_base())),
            _ => None,
        }
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        Some(self.index.sorted_ids(level))
    }

    fn tileset_id(&self) -> Option<u16> {
        self.guard.tileset_id()
    }

    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::ObjectTar,
            location: self.fetcher.location.clone(),
            tile_count: Some(self.index.entries.len()),
            tileset_id: self.guard.tileset_id(),
        }
    }
}
