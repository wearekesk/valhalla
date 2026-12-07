//! Remote-tar protocol shared by `HttpSource` (tar mode) and `ObjectTarSource`, ported from
//! `GraphReader::load_remote_tar_offsets`: range-GET the first 512-byte header and check it is a
//! valid `index.bin`, range-GET the index, then range-GET each tile. The index is loaded once per
//! process per location and persisted to `<cache_dir>/index-<etag>.bin`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use bytes::Bytes;
use tracing::{info, warn};

use crate::header;
use crate::provisional::{BoxFuture, GraphId, StoreError, TileBytes};
use crate::tar::reader::{BLOCK, Header, INDEX_FILE, parse_index};

/// One validated range body.
#[derive(Debug, Clone)]
pub struct RangeBody {
    pub body: Bytes,
    pub etag: Option<String>,
    /// total object size when the server reported it
    pub total: Option<u64>,
}

/// Byte-range access to one remote tar object. Implementations must return exactly `size` bytes
/// (checking `Content-Range` where available), map a failed `If-Match` precondition or a changed
/// `ETag` to `TilesetChanged`, and report 404s as `Http { code: 404 }`.
pub trait RangeFetcher: Send + Sync + 'static {
    fn fetch(
        &self,
        offset: u64,
        size: u64,
        if_match: Option<String>,
    ) -> BoxFuture<'_, Result<RangeBody, StoreError>>;
    fn location(&self) -> String;
}

/// The parsed `index.bin` of a remote tar.
#[derive(Debug)]
pub struct RemoteIndex {
    pub entries: HashMap<GraphId, (u64, u32)>,
    pub etag: Option<String>,
    pub total: Option<u64>,
    /// build id of the lowest tile in the index, if it could be probed
    pub build_id: Option<u16>,
    pub dropped_entries: usize,
}

impl RemoteIndex {
    #[must_use]
    pub fn sorted_ids(&self, level: Option<u8>) -> Vec<GraphId> {
        let mut v: Vec<GraphId> = self
            .entries
            .keys()
            .copied()
            .filter(|id| level.is_none_or(|l| id.level() == u32::from(l)))
            .collect();
        v.sort_unstable();
        v
    }
}

fn registry() -> &'static Mutex<HashMap<String, Arc<RemoteIndex>>> {
    static R: OnceLock<Mutex<HashMap<String, Arc<RemoteIndex>>>> = OnceLock::new();
    R.get_or_init(Mutex::default)
}

/// Drops the process-wide cached index for `location` (config reload to a new tileset object).
pub fn forget_index(location: &str) {
    registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(location);
}

fn sanitize_etag(etag: &str) -> String {
    etag.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn index_cache_path(dir: &Path, etag: &str) -> PathBuf {
    dir.join(format!("index-{}.bin", sanitize_etag(etag)))
}

/// Writes `data` to `path` through a temporary file and rename (`filesystem_utils::save`).
pub(crate) fn save_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = crate::tar::writer::tmp_path(path);
    if let Err(e) = std::fs::write(&tmp, data).and_then(|()| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Loads the index once per process for `fetcher.location()`.
///
/// # Errors
/// Transport failures, an invalid first header, a first entry that is not `index.bin`, or an
/// empty index (same messages as C++).
pub async fn load_index_shared(
    fetcher: &dyn RangeFetcher,
    cache_dir: Option<&Path>,
    probe_build_id: bool,
) -> Result<Arc<RemoteIndex>, StoreError> {
    let loc = fetcher.location();
    if let Some(ix) = registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&loc)
    {
        return Ok(ix.clone());
    }
    let ix = Arc::new(load_index(fetcher, cache_dir, probe_build_id).await?);
    let mut reg = registry()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    Ok(reg.entry(loc).or_insert(ix).clone())
}

/// Loads the index without the process-wide registry.
///
/// # Errors
/// See [`load_index_shared`].
pub async fn load_index(
    fetcher: &dyn RangeFetcher,
    cache_dir: Option<&Path>,
    probe_build_id: bool,
) -> Result<RemoteIndex, StoreError> {
    let url = fetcher.location();
    let first = fetcher.fetch(0, BLOCK as u64, None).await?;
    let h = Header(&first.body);
    if first.body.len() != BLOCK || !h.verify() {
        return Err(StoreError::Integrity(format!(
            "The first file's tar header is not valid at {url}"
        )));
    }
    if h.name() != INDEX_FILE {
        return Err(StoreError::Integrity(format!(
            "The first file in the remote tar needs to be 'index.bin' at {url}"
        )));
    }
    let size = h.file_size();
    let etag = first.etag.clone();

    let cached = match (cache_dir, &etag) {
        (Some(dir), Some(tag)) => std::fs::read(index_cache_path(dir, tag))
            .ok()
            .filter(|b| b.len() as u64 == size),
        _ => None,
    };
    let body = if let Some(b) = cached {
        info!("Loaded remote tar index for {url} from the local cache");
        Bytes::from(b)
    } else {
        let resp = fetcher.fetch(BLOCK as u64, size, etag.clone()).await?;
        if let (Some(dir), Some(tag)) = (cache_dir, &etag)
            && let Err(e) = save_atomic(&index_cache_path(dir, tag), &resp.body)
        {
            warn!("failed to persist the remote tar index: {e}");
        }
        resp.body
    };

    let mut entries = HashMap::new();
    let mut dropped = 0;
    for (id, off, sz) in parse_index(&body) {
        if first
            .total
            .is_some_and(|t| off.saturating_add(u64::from(sz)) > t)
        {
            dropped += 1;
            continue;
        }
        entries.insert(id, (off, sz));
    }
    if dropped > 0 {
        warn!("{dropped} index entries point past the end of {url}");
    }
    if entries.is_empty() {
        return Err(StoreError::Integrity(format!(
            "The 'index.bin' doesn't contain any data at {url}"
        )));
    }

    let mut index = RemoteIndex {
        entries,
        etag,
        total: first.total,
        build_id: None,
        dropped_entries: dropped,
    };
    if probe_build_id
        && let Some(&(off, sz)) = index
            .entries
            .iter()
            .min_by_key(|(id, _)| **id)
            .map(|(_, v)| v)
    {
        let n = u64::from(sz).min(header::GRAPH_TILE_HEADER_SIZE as u64);
        match fetcher.fetch(off, n, index.etag.clone()).await {
            Ok(r) => index.build_id = header::build_id(&r.body),
            Err(StoreError::TilesetChanged) => return Err(StoreError::TilesetChanged),
            Err(e) => warn!("could not probe the tileset build id at {url}: {e}"),
        }
    }
    Ok(index)
}

/// Fetches one tile's bytes per the index. `Ok(None)` when the index does not list it.
///
/// # Errors
/// Whatever the fetcher reports.
pub async fn fetch_tile(
    fetcher: &dyn RangeFetcher,
    index: &RemoteIndex,
    id: GraphId,
) -> Result<Option<TileBytes>, StoreError> {
    let Some(&(off, size)) = index.entries.get(&id.tile_base()) else {
        return Ok(None);
    };
    let r = fetcher
        .fetch(off, u64::from(size), index.etag.clone())
        .await?;
    Ok(Some(r.body))
}
