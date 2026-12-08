//! Tile reading helpers shared by the build stages: `GraphTile::GetSigns` / `admininfo` with
//! byte-exact text, a shared bounded tile cache over a tile directory, `GetTileSet` for a
//! directory, and libstdc++'s `std::hash<std::string>`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{PoisonError, RwLock};

use baldr::edge_info::{K_LINGUISTIC_HEADER_SIZE, LinguisticTextHeader};
use baldr::sign::SignType;
use baldr::{AdminInfo, DirectedEdge, GraphId, GraphTile};

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::read_tile;

/// A sign as returned by `GraphTile::GetSigns`, with its text as raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSign {
    pub sign_type: SignType,
    pub is_route_num: bool,
    pub tagged: bool,
    pub text: Vec<u8>,
}

fn c_str(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

/// `GraphTile::GetSigns(idx, signs_on_node)`.
pub fn get_signs(tile: &GraphTile, idx: u32, signs_on_node: bool) -> Result<Vec<RawSign>> {
    let signs = tile.signs();
    let textlist = tile.textlist();
    let mut out = Vec::new();
    let start = signs.partition_point(|s| s.index() < idx);
    for s in signs[start..].iter().take_while(|s| s.index() == idx) {
        let off = s.text_offset() as usize;
        if off >= textlist.len() {
            return Err(MjolnirError::Runtime(
                "GetSigns: offset exceeds size of text list".into(),
            ));
        }
        let text = &textlist[off..];
        let is_linguistic = s.sign_type() == SignType::Linguistic;
        let is_node_sign_type =
            s.sign_type() == SignType::JunctionName || s.sign_type() == SignType::TollName;
        let wanted = ((is_node_sign_type || (is_linguistic && s.is_route_num_type()))
            && signs_on_node)
            || (((!is_node_sign_type && !is_linguistic)
                || (is_linguistic && !s.is_route_num_type()))
                && !signs_on_node);
        if !wanted {
            continue;
        }
        let sign_text = if is_linguistic {
            let mut t = Vec::new();
            let mut p = 0usize;
            while p < text.len() && text[p] != 0 {
                let header = LinguisticTextHeader::read(&text[p..]);
                let len = usize::from(header.length());
                let body = (p + K_LINGUISTIC_HEADER_SIZE).min(text.len());
                t.extend_from_slice(&header.stored_bytes());
                t.extend_from_slice(&text[body..(body + len).min(text.len())]);
                p += len + K_LINGUISTIC_HEADER_SIZE;
            }
            t
        } else {
            c_str(text).to_vec()
        };
        out.push(RawSign {
            sign_type: s.sign_type(),
            is_route_num: s.is_route_num_type(),
            tagged: s.tagged(),
            text: sign_text,
        });
    }
    if out.is_empty() {
        tracing::error!("No signs found for idx = {idx}");
    }
    Ok(out)
}

/// `GraphTile::admininfo(idx)`.
pub fn admininfo(tile: &GraphTile, idx: usize) -> Result<AdminInfo> {
    let admin = tile
        .admins()
        .get(idx)
        .ok_or_else(|| MjolnirError::Runtime("GraphTile AdminInfo index out of bounds".into()))?;
    let textlist = tile.textlist();
    let text = |o: u32| {
        String::from_utf8_lossy(c_str(textlist.get(o as usize..).unwrap_or(&[]))).into_owned()
    };
    Ok(AdminInfo::new(
        &text(admin.country_offset()),
        &text(admin.state_offset()),
        &admin.country_iso(),
        &admin.state_iso(),
    ))
}

/// `GraphTile::GetName(offset)` as raw bytes.
pub fn get_name_bytes(tile: &GraphTile, offset: u32) -> Result<Vec<u8>> {
    let textlist = tile.textlist();
    if (offset as usize) < textlist.len() {
        Ok(c_str(&textlist[offset as usize..]).to_vec())
    } else {
        Err(MjolnirError::Runtime(
            "GetName: offset exceeds size of text list".into(),
        ))
    }
}

/// The name lists an edge info is copied with: `GetNames()`, `GetTaggedValues()`,
/// `GetLinguisticTaggedValues()` and `GetTypes()`, names as raw bytes.
pub struct EdgeInfoNames {
    pub names: Vec<Vec<u8>>,
    pub tagged_values: Vec<Vec<u8>>,
    pub linguistics: Vec<Vec<u8>>,
    pub types: u16,
}

pub fn edge_info_names(tile: &GraphTile, edge: &DirectedEdge) -> Result<EdgeInfoNames> {
    let ei = tile.edgeinfo(edge)?;
    let textlist = tile.textlist();
    let mut names = Vec::new();
    for i in 0..ei.name_count() {
        let ni = ei.get_name_info(i as u8)?;
        if ni.tagged() {
            continue;
        }
        let off = ni.name_offset() as usize;
        if off >= textlist.len() {
            return Err(MjolnirError::Runtime(
                "GetNames: offset exceeds size of text list".into(),
            ));
        }
        names.push(c_str(&textlist[off..]).to_vec());
    }
    Ok(EdgeInfoNames {
        names,
        tagged_values: ei.get_tagged_values()?,
        linguistics: ei.get_linguistic_tagged_values()?,
        types: ei.get_types(),
    })
}

/// `GraphReader::GetTileSet(level)` for a tile directory, sorted by id.
#[allow(clippy::case_sensitive_file_extension_comparisons)]
pub fn list_tiles(tile_dir: &Path, level: u8) -> Vec<GraphId> {
    let mut out = Vec::new();
    let root = tile_dir.join(level.to_string());
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Some(rel) = p.strip_prefix(tile_dir).ok().and_then(Path::to_str) {
                let rel = rel.replace('\\', "/");
                let is_tile = rel.ends_with(".gph") || rel.ends_with(".gph.gz");
                if is_tile
                    && let Ok(id) = GraphId::from_tile_path(&format!("/{rel}"))
                    && id.level() == u32::from(level)
                {
                    out.push(id);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The `mjolnir.tile_dir` of a full config.
pub fn tile_dir_from_config(pt: &config::Config) -> Result<PathBuf> {
    Ok(PathBuf::from(pt.get::<String>("mjolnir.tile_dir")?))
}

/// `mjolnir.concurrency`, defaulting to the hardware concurrency, at least 1.
pub fn concurrency_from_config(pt: &config::Config) -> usize {
    let hw = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    (pt.get_or::<u32>("mjolnir.concurrency", hw as u32) as usize).max(1)
}

/// Reads tiles from a tile directory and keeps them until more than `max_bytes` are held, then
/// starts over. Shared by worker threads. Stages that rewrite tiles they also read must stage
/// their output (see [`stage_path`]), so a re-read after eviction still sees the input tile.
#[derive(Debug)]
pub struct TileCache {
    tile_dir: PathBuf,
    tiles: RwLock<HashMap<GraphId, Option<GraphTile>>>,
    bytes: AtomicUsize,
    max_bytes: usize,
}

impl TileCache {
    pub fn new(tile_dir: impl Into<PathBuf>) -> Self {
        Self::with_budget(tile_dir, usize::MAX)
    }

    pub fn with_budget(tile_dir: impl Into<PathBuf>, max_bytes: usize) -> Self {
        Self {
            tile_dir: tile_dir.into(),
            tiles: RwLock::new(HashMap::new()),
            bytes: AtomicUsize::new(0),
            max_bytes,
        }
    }

    pub fn tile_dir(&self) -> &Path {
        &self.tile_dir
    }

    /// `GraphReader::GetGraphTile(id)` (the tile containing `id`).
    pub fn get(&self, id: GraphId) -> Result<Option<GraphTile>> {
        let base = id.tile_base();
        if let Some(t) = self
            .tiles
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&base)
        {
            return Ok(t.clone());
        }
        let t = if id.is_valid() {
            read_tile(&self.tile_dir, base)?
        } else {
            None
        };
        if self.bytes.load(Ordering::Relaxed) > self.max_bytes {
            self.clear();
        }
        let mut tiles = self.tiles.write().unwrap_or_else(PoisonError::into_inner);
        let entry = tiles.entry(base).or_insert_with(|| {
            let size = t.as_ref().map_or(0, |t| t.bytes().len());
            self.bytes.fetch_add(size, Ordering::Relaxed);
            t
        });
        Ok(entry.clone())
    }

    /// `GraphReader::Clear()`.
    pub fn clear(&self) {
        self.tiles
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
        self.bytes.store(0, Ordering::Relaxed);
    }
}

/// One worker's view of a [`TileCache`]: tiles it already got are kept locally, so repeated
/// lookups skip the shared lock.
pub struct LocalTiles<'a> {
    shared: &'a TileCache,
    tiles: HashMap<GraphId, Option<GraphTile>>,
}

impl<'a> LocalTiles<'a> {
    pub fn new(shared: &'a TileCache) -> Self {
        Self {
            shared,
            tiles: HashMap::new(),
        }
    }

    pub fn tile_dir(&self) -> &Path {
        self.shared.tile_dir()
    }

    pub fn get(&mut self, id: GraphId) -> Result<Option<GraphTile>> {
        let base = id.tile_base();
        if let Some(t) = self.tiles.get(&base) {
            return Ok(t.clone());
        }
        let t = self.shared.get(base)?;
        self.tiles.insert(base, t.clone());
        Ok(t)
    }
}

/// `mjolnir.max_cache_size` (the C++ `GraphReader` cache budget), 1 GB by default.
pub fn cache_budget(pt: &config::Config) -> usize {
    pt.get_or::<usize>("mjolnir.max_cache_size", 1_000_000_000)
}

/// Where a stage that reads the tiles it rewrites writes `tile` until the whole stage is done.
pub fn stage_path(tile_dir: &Path, tile: GraphId, suffix: &str) -> Result<(PathBuf, PathBuf)> {
    let final_path = crate::graphtilebuilder::tile_path(tile_dir, tile)?;
    let mut staged = final_path.clone().into_os_string();
    staged.push(suffix);
    Ok((PathBuf::from(staged), final_path))
}

/// Moves staged tiles to their final paths.
pub fn commit_staged(staged: Vec<(PathBuf, PathBuf)>) -> Result<()> {
    for (from, to) in staged {
        std::fs::rename(&from, &to).map_err(|e| MjolnirError::io(to.display().to_string(), e))?;
    }
    Ok(())
}

/// libstdc++ `std::hash<std::string>` (`_Hash_bytes` with seed `0xc70f6907`).
pub fn std_hash_bytes(bytes: &[u8]) -> u64 {
    const MUL: u64 = (0xc6a4_a793u64 << 32) + 0x5bd1_e995;
    const SEED: u64 = 0xc70f_6907;
    let shift_mix = |v: u64| v ^ (v >> 47);
    let len = bytes.len();
    let aligned = len & !7;
    let mut hash = SEED ^ (len as u64).wrapping_mul(MUL);
    for chunk in bytes[..aligned].as_chunks::<8>().0 {
        let data = shift_mix(u64::from_le_bytes(*chunk).wrapping_mul(MUL)).wrapping_mul(MUL);
        hash ^= data;
        hash = hash.wrapping_mul(MUL);
    }
    if len & 7 != 0 {
        let mut data = 0u64;
        for &b in bytes[aligned..].iter().rev() {
            data = (data << 8) + u64::from(b);
        }
        hash ^= data;
        hash = hash.wrapping_mul(MUL);
    }
    hash = shift_mix(hash).wrapping_mul(MUL);
    shift_mix(hash)
}

/// `hasher(encoded_shape + std::to_string(wayid))` truncated to 32 bits: the edge info key used
/// when copying edges between tiles.
pub fn shape_way_key(encoded_shape: &[u8], wayid: u64) -> u32 {
    let mut s = encoded_shape.to_vec();
    s.extend_from_slice(wayid.to_string().as_bytes());
    std_hash_bytes(&s) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libstdcxx_string_hash() {
        // values from g++ (libstdc++) std::hash<std::string> on x86_64
        assert_eq!(std_hash_bytes(b""), 6142509188972423790);
        assert_eq!(std_hash_bytes(b"a"), 4993892634952068459);
    }
}
