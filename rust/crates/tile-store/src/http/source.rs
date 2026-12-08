//! `HttpSource`: `mjolnir.tile_url` in `{tilePath}` mode or remote-tar mode, with the C++
//! `GraphTile::CacheTileURL` behaviour (validate before cache, build id / id.txt check,
//! tmp+rename write-through into `tile_dir`, `failed_downloads_`).

use std::path::PathBuf;
use std::sync::Arc;

use tracing::{info, warn};

use crate::failures::FailedDownloads;
use crate::http::client::{HttpClient, HttpConfig, HttpRequest, parse_content_range};
use crate::integrity;
use crate::remote_tar::{self, RangeBody, RangeFetcher, RemoteIndex};
use crate::tilepath::{TILE_PATH_PATTERN, hgt_file_name, make_single_point_url};
use crate::tileset::{IdTxt, TilesetGuard};
use crate::{
    AsyncTileSource, BoxFuture, GraphId, SourceInfo, SourceKind, StoreError, TileBytes, TileKey,
    file_suffix,
};
use baldr::graph_tile::{SUFFIX_COMPRESSED, SUFFIX_NON_COMPRESSED};

/// Range access to a tar served over HTTP.
pub struct HttpRangeFetcher {
    client: Arc<HttpClient>,
    url: String,
}

impl HttpRangeFetcher {
    #[must_use]
    pub fn new(client: Arc<HttpClient>, url: String) -> Self {
        Self { client, url }
    }
}

impl RangeFetcher for HttpRangeFetcher {
    fn fetch(
        &self,
        offset: u64,
        size: u64,
        if_match: Option<String>,
    ) -> BoxFuture<'_, Result<RangeBody, StoreError>> {
        Box::pin(async move {
            let req = HttpRequest {
                url: &self.url,
                range: Some((offset, size)),
                accept_gzip: false,
                if_match: if_match.as_deref(),
            };
            let r = match self.client.get(&req).await {
                Ok(r) => r,
                Err(StoreError::Http { code: 412, .. }) => return Err(StoreError::TilesetChanged),
                Err(e) => return Err(e),
            };
            if let (Some(want), Some(got)) = (&if_match, &r.etag)
                && want != got
            {
                return Err(StoreError::TilesetChanged);
            }
            let total = match r.status {
                206 => {
                    let cr = r.content_range.as_deref().ok_or_else(|| {
                        StoreError::Integrity(format!(
                            "206 without Content-Range from {}",
                            self.url
                        ))
                    })?;
                    let (a, b, t) = parse_content_range(cr).ok_or_else(|| {
                        StoreError::Integrity(format!(
                            "unparsable Content-Range '{cr}' from {}",
                            self.url
                        ))
                    })?;
                    if a != offset || b + 1 != offset + size {
                        return Err(StoreError::Integrity(format!(
                            "Content-Range '{cr}' does not match the requested {offset}+{size} from {}",
                            self.url
                        )));
                    }
                    t
                }
                // a server ignoring Range is only acceptable when the whole object is the range
                200 if offset == 0 && r.body.len() as u64 == size => Some(size),
                code => {
                    return Err(StoreError::Integrity(format!(
                        "HTTP {code} instead of 206 for a range request to {}",
                        self.url
                    )));
                }
            };
            if r.body.len() as u64 != size {
                return Err(StoreError::Integrity(format!(
                    "range response has {} bytes, expected {size} from {}",
                    r.body.len(),
                    self.url
                )));
            }
            Ok(RangeBody {
                body: r.body,
                etag: r.etag,
                total,
            })
        })
    }

    fn location(&self) -> String {
        self.url.clone()
    }
}

/// Options for [`HttpSource::connect`].
#[derive(Debug, Clone, Default)]
pub struct HttpSourceOptions {
    pub tile_url: String,
    /// `mjolnir.tile_url_gz`: ask for gzip and keep `.gph.gz` files in the cache dir
    pub gzipped: bool,
    pub http: HttpConfig,
    /// `mjolnir.tile_dir` write-through cache (with `id.txt`)
    pub tile_dir: Option<PathBuf>,
    /// where the remote tar index is persisted (defaults to `tile_dir`)
    pub index_cache_dir: Option<PathBuf>,
    /// fail with 446 when a tile's build id differs from the tileset's
    pub verify_build_id: bool,
}

enum Mode {
    Plain,
    Tar {
        fetcher: HttpRangeFetcher,
        index: Arc<RemoteIndex>,
    },
}

pub struct HttpSource {
    client: Arc<HttpClient>,
    url: String,
    gzipped: bool,
    tile_dir: Option<PathBuf>,
    mode: Mode,
    guard: TilesetGuard,
    failed: FailedDownloads,
}

impl std::fmt::Debug for HttpSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpSource")
            .field("url", &self.url)
            .field("tar", &self.is_tar())
            .finish_non_exhaustive()
    }
}

impl HttpSource {
    /// Builds the source; in tar mode this loads the remote index (once per process).
    ///
    /// # Errors
    /// Bad config, `id.txt` URL mismatch, or remote index failures (C++ throws in the
    /// `GraphReader` constructor for the same cases).
    pub async fn connect(opts: HttpSourceOptions) -> Result<Self, StoreError> {
        let client = Arc::new(HttpClient::new(opts.http.clone())?);
        let (id_txt, stored) = match &opts.tile_dir {
            Some(dir) => {
                let (t, id) = IdTxt::open(dir, &opts.tile_url)?;
                (Some(t), id)
            }
            None => (None, None),
        };
        let guard = TilesetGuard::new(id_txt, stored, opts.verify_build_id);
        let is_tar = !opts.tile_url.contains(TILE_PATH_PATTERN);
        let mode = if is_tar {
            let fetcher = HttpRangeFetcher::new(client.clone(), opts.tile_url.clone());
            let cache = opts.index_cache_dir.as_deref().or(opts.tile_dir.as_deref());
            let index =
                remote_tar::load_index_shared(&fetcher, cache, opts.verify_build_id).await?;
            if let Some(b) = index.build_id {
                guard.learn(b);
            }
            info!(
                "Remote tar index loaded from {} with {} tiles",
                opts.tile_url,
                index.entries.len()
            );
            Mode::Tar { fetcher, index }
        } else {
            Mode::Plain
        };
        Ok(Self {
            client,
            url: opts.tile_url,
            gzipped: opts.gzipped,
            tile_dir: opts.tile_dir,
            mode,
            guard,
            failed: FailedDownloads::default(),
        })
    }

    #[must_use]
    pub fn is_tar(&self) -> bool {
        matches!(self.mode, Mode::Tar { .. })
    }

    #[must_use]
    pub fn failed_downloads(&self) -> &FailedDownloads {
        &self.failed
    }

    /// `GraphReader::ClearRetryableFailures`, to be called after each request.
    pub fn clear_retryable_failures(&self) {
        self.failed.clear_retryable();
    }

    /// `tile_getter_t::gzipped`: tiles are requested gzipped.
    #[must_use]
    pub fn gzipped(&self) -> bool {
        self.gzipped
    }

    #[must_use]
    pub fn index(&self) -> Option<&RemoteIndex> {
        match &self.mode {
            Mode::Tar { index, .. } => Some(index),
            Mode::Plain => None,
        }
    }

    /// Downloads a tile body (undecoded).
    async fn download(&self, id: GraphId) -> Result<Option<TileBytes>, StoreError> {
        match &self.mode {
            Mode::Tar { fetcher, index } => remote_tar::fetch_tile(fetcher, index, id).await,
            Mode::Plain => {
                let fname = file_suffix(id, SUFFIX_NON_COMPRESSED)?;
                let url = make_single_point_url(&self.url, &fname, "");
                let r = self
                    .client
                    .get(&HttpRequest {
                        url: &url,
                        range: None,
                        accept_gzip: true,
                        if_match: None,
                    })
                    .await?;
                Ok(Some(r.body))
            }
        }
    }

    fn store(&self, id: GraphId, raw: &TileBytes, decoded: &TileBytes) {
        let Some(dir) = &self.tile_dir else { return };
        let (data, suffix) = if self.gzipped && integrity::is_gzip(raw) {
            (raw, SUFFIX_COMPRESSED)
        } else {
            (decoded, SUFFIX_NON_COMPRESSED)
        };
        let Ok(rel) = file_suffix(id, suffix) else {
            return;
        };
        let path = dir.join(rel);
        if let Err(e) = remote_tar::save_atomic(&path, data) {
            tracing::error!("Failed to cache tile {}: {e}", path.display());
        }
    }

    #[tracing::instrument(
        level = "debug",
        name = "tile_fetch",
        skip(self),
        fields(source = "http")
    )]
    async fn get_graph(&self, id: GraphId) -> Result<Option<TileBytes>, StoreError> {
        let base = id.tile_base();
        if !crate::valid_graph_id(id) {
            return Ok(None);
        }
        if let Some(code) = self.failed.get(base) {
            return if code == 404 {
                Ok(None)
            } else {
                Err(StoreError::Http {
                    code,
                    url: self.url.clone(),
                })
            };
        }
        if let Mode::Tar { index, .. } = &self.mode
            && !index.entries.contains_key(&base)
        {
            return Ok(None);
        }
        info!("Downloading tile {base} from {}", self.url);
        self.fetch_graph(base, true).await
    }

    /// Downloads and validates `base`. A request (`real`) records failures and writes the tile
    /// through to `tile_dir`; a prefetch does neither.
    async fn fetch_graph(
        &self,
        base: GraphId,
        real: bool,
    ) -> Result<Option<TileBytes>, StoreError> {
        // an invalid body is evicted and fetched once more before failing
        let mut last_err = None;
        for _ in 0..2 {
            let raw = match self.download(base).await {
                Ok(Some(raw)) => raw,
                Ok(None) => return Ok(None),
                Err(StoreError::Http { code, url }) => {
                    if !real {
                        return Err(StoreError::Http { code, url });
                    }
                    warn!(
                        "Failed to download tile {base} from {} with HTTP status {code}",
                        self.url
                    );
                    self.failed.record(base, code);
                    return if code == 404 {
                        Ok(None)
                    } else {
                        Err(StoreError::Http { code, url })
                    };
                }
                Err(StoreError::Integrity(m)) => {
                    warn!("Downloaded tile {base} is invalid: {m}");
                    last_err = Some(StoreError::Integrity(m));
                    continue;
                }
                Err(e) => return Err(e),
            };
            match integrity::decode_graph_tile(raw.clone()) {
                Ok(tile) => {
                    self.guard.check(&tile)?;
                    if real {
                        self.store(base, &raw, &tile);
                    }
                    return Ok(Some(tile));
                }
                Err(e) => {
                    warn!("Downloaded tile {base} is invalid: {e}");
                    last_err = Some(e);
                }
            }
        }
        // C++ records the (successful) status of an invalid body, which is not retryable
        if real {
            self.failed
                .record(base, if self.is_tar() { 206 } else { 200 });
        }
        Err(last_err.unwrap_or_else(|| StoreError::Integrity(format!("invalid tile {base}"))))
    }

    async fn get_elevation(&self, lat: i16, lon: i16) -> Result<Option<TileBytes>, StoreError> {
        if self.is_tar() {
            return Err(StoreError::Unsupported(
                "elevation from a remote tile tar".into(),
            ));
        }
        let name = hgt_file_name(lat, lon);
        let url = make_single_point_url(&self.url, &name[1..], "");
        match self
            .client
            .get(&HttpRequest {
                url: &url,
                range: None,
                accept_gzip: false,
                if_match: None,
            })
            .await
        {
            Ok(r) => {
                if let Some(dir) = &self.tile_dir {
                    let _ = remote_tar::save_atomic(&dir.join(&name[1..]), &r.body);
                }
                Ok(Some(r.body))
            }
            Err(StoreError::Http { code: 404, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl AsyncTileSource for HttpSource {
    fn get(&self, key: TileKey) -> BoxFuture<'_, Result<Option<TileBytes>, StoreError>> {
        Box::pin(async move {
            match key {
                TileKey::Graph(id) => self.get_graph(id).await,
                TileKey::Elevation { lat, lon } => self.get_elevation(lat, lon).await,
                TileKey::Traffic(_) => Err(StoreError::Unsupported("traffic over HTTP".into())),
            }
        })
    }

    /// Remote-tar tiles only (the index says which exist), and not with a gzipped `tile_dir`
    /// write-through, which needs the raw download.
    fn prefetchable(&self, key: TileKey) -> bool {
        let (TileKey::Graph(id), Mode::Tar { index, .. }) = (key, &self.mode) else {
            return false;
        };
        let base = id.tile_base();
        if !crate::valid_graph_id(id)
            || !index.entries.contains_key(&base)
            || self.failed.get(base).is_some()
        {
            return false;
        }
        match &self.tile_dir {
            None => true,
            Some(_) if self.gzipped => false,
            Some(dir) => [SUFFIX_NON_COMPRESSED, SUFFIX_COMPRESSED]
                .iter()
                .all(|s| file_suffix(base, s).is_ok_and(|rel| !dir.join(rel).is_file())),
        }
    }

    fn prefetch(&self, key: TileKey) -> BoxFuture<'_, Result<Option<TileBytes>, StoreError>> {
        Box::pin(async move {
            match key {
                TileKey::Graph(id) => self.fetch_graph(id.tile_base(), false).await,
                _ => Err(StoreError::Unsupported(format!("prefetch of {key:?}"))),
            }
        })
    }

    fn adopt(&self, key: TileKey, tile: &TileBytes) {
        if let TileKey::Graph(id) = key {
            self.store(id.tile_base(), tile, tile);
        }
    }

    fn contains(&self, key: TileKey) -> Option<bool> {
        match (key, &self.mode) {
            (TileKey::Graph(id), Mode::Tar { index, .. }) => {
                Some(index.entries.contains_key(&id.tile_base()))
            }
            _ => None,
        }
    }

    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>> {
        self.index().map(|ix| ix.sorted_ids(level))
    }

    fn tileset_id(&self) -> Option<u16> {
        self.guard.tileset_id()
    }

    fn describe(&self) -> SourceInfo {
        SourceInfo {
            kind: SourceKind::Http,
            location: self.url.clone(),
            tile_count: self.index().map(|ix| ix.entries.len()),
            tileset_id: self.guard.tileset_id(),
        }
    }
}
