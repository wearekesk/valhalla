//! Loading tilesets (a tile directory or a tar extract) for `verify-tiles` and `tilediff`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use baldr::{GraphId, GraphTile};
use bytes::Bytes;

use crate::Result;

/// One raw tile: where it came from and its (decompressed) bytes.
pub struct RawTile {
    pub source: String,
    pub bytes: Vec<u8>,
}

/// `2/000/762/486.gph[.gz]` (any prefix) to its tile id: the first all-digit component is the
/// level, the following ones concatenate to the tile index.
pub fn tile_id_of(path: &str) -> Option<GraphId> {
    let stem = path
        .strip_suffix(".gph.gz")
        .or_else(|| path.strip_suffix(".gph"))?;
    let parts: Vec<&str> = stem.split('/').collect();
    let n = parts
        .iter()
        .rev()
        .take_while(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        .count();
    if n < 2 {
        return None;
    }
    let digits = &parts[parts.len() - n..];
    let level: u32 = digits[0].parse().ok()?;
    let tileid: u32 = digits[1..].concat().parse().ok()?;
    GraphId::try_new(tileid, level, 0).ok()
}

fn gunzip(source: &str, data: Vec<u8>) -> Result<Vec<u8>> {
    if Path::new(source)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"))
    {
        baldr::graph_tile::decompress(&data).map_err(|e| format!("{source}: {e}"))
    } else {
        Ok(data)
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for e in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        if p.is_dir() {
            walk(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

fn octal(field: &[u8]) -> Option<u64> {
    let s = std::str::from_utf8(field)
        .ok()?
        .trim_matches(|c: char| c == '\0' || c == ' ');
    if s.is_empty() {
        Some(0)
    } else {
        u64::from_str_radix(s, 8).ok()
    }
}

fn tar_entries(path: &Path) -> Result<Vec<(String, Vec<u8>)>> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos + 512 <= data.len() {
        let h = &data[pos..pos + 512];
        if h.iter().all(|&b| b == 0) {
            break;
        }
        let cstr = |f: &[u8]| {
            String::from_utf8_lossy(&f[..f.iter().position(|&b| b == 0).unwrap_or(f.len())])
                .into_owned()
        };
        let mut name = cstr(&h[0..100]);
        if &h[257..262] == b"ustar" {
            let prefix = cstr(&h[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        let size = octal(&h[124..136])
            .and_then(|s| usize::try_from(s).ok())
            .ok_or_else(|| format!("{}: bad tar size at {pos}", path.display()))?;
        let body = pos + 512;
        if body + size > data.len() {
            return Err(format!("{}: truncated tar entry {name}", path.display()));
        }
        if matches!(h[156], b'0' | 0) {
            out.push((name, data[body..body + size].to_vec()));
        }
        pos = body + size.div_ceil(512) * 512;
    }
    Ok(out)
}

/// Every graph tile of a tile directory or tar extract, keyed by tile id.
pub fn load(input: &Path) -> Result<BTreeMap<GraphId, RawTile>> {
    let entries: Vec<(String, Vec<u8>)> = if input.is_dir() {
        let mut files = Vec::new();
        walk(input, &mut files)?;
        files
            .into_iter()
            .filter(|p| tile_id_of(&p.to_string_lossy()).is_some())
            .map(|p| {
                let rel = p
                    .strip_prefix(input)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .into_owned();
                std::fs::read(&p)
                    .map(|d| (rel, d))
                    .map_err(|e| format!("{}: {e}", p.display()))
            })
            .collect::<Result<_>>()?
    } else {
        tar_entries(input)?
    };
    let mut tiles = BTreeMap::new();
    for (name, data) in entries {
        let Some(id) = tile_id_of(&name) else {
            continue;
        };
        let bytes = gunzip(&name, data)?;
        if tiles
            .insert(
                id,
                RawTile {
                    source: name.clone(),
                    bytes,
                },
            )
            .is_some()
        {
            return Err(format!(
                "{}: tile {id} appears twice ({name})",
                input.display()
            ));
        }
    }
    if tiles.is_empty() {
        return Err(format!("{}: no graph tiles found", input.display()));
    }
    Ok(tiles)
}

pub fn parse(id: GraphId, raw: &RawTile) -> Result<GraphTile> {
    GraphTile::new(id, Bytes::from(raw.bytes.clone())).map_err(|e| format!("{}: {e}", raw.source))
}
