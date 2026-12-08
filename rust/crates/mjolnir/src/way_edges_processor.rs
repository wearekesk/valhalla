//! Port of `src/mjolnir/way_edges_processor.cc` (`valhalla_ways_to_edges`).
//!
//! C++ keeps the ways in an `unordered_map`, so its file is in hash order; here ways are written
//! in ascending way id order (the edges of each way keep the tile walk order).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write;
use std::path::Path;

use baldr::GraphId;
use baldr::graphconstants::{K_AUTO_ACCESS, Use};
use graph_reader::GraphReader;

use crate::error::{MjolnirError, Result};

/// One edge of a way and whether it runs along the way's direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeAndDirection {
    pub forward: bool,
    pub edgeid: GraphId,
}

fn write_way_edges(ways_edges: &BTreeMap<u64, Vec<EdgeAndDirection>>, fname: &Path) -> Result<()> {
    let mut out = String::new();
    for (way, edges) in ways_edges {
        out.push_str(&way.to_string());
        for e in edges {
            let _ = write!(out, ",{},{}", u32::from(e.forward), e.edgeid.value);
        }
        out.push('\n');
    }
    let mut f = std::fs::File::create(fname)
        .map_err(|e| MjolnirError::io(fname.display().to_string(), e))?;
    f.write_all(out.as_bytes())
        .map_err(|e| MjolnirError::io(fname.display().to_string(), e))
}

/// `collect_way_edges`: way id → auto-accessible, non-shortcut, non-transit edges. Writes the
/// `way,fwd,edge,...` text file when `filename` is given.
pub fn collect_way_edges(
    reader: &GraphReader,
    filename: Option<&Path>,
) -> Result<BTreeMap<u64, Vec<EdgeAndDirection>>> {
    let mut ways_edges: BTreeMap<u64, Vec<EdgeAndDirection>> = BTreeMap::new();
    for tile_id in reader.get_tile_set() {
        if !reader.does_tile_exist(tile_id) {
            continue;
        }
        if reader.over_committed() {
            reader.trim();
        }
        let Some(tile) = reader.get_graph_tile(tile_id) else {
            continue;
        };
        let mut edge_id = tile_id;
        for edge in tile.directed_edges() {
            let id = edge_id;
            edge_id.increment();
            let u = edge.use_type();
            if edge.is_transit_line()
                || u == Use::TransitConnection
                || u == Use::EgressConnection
                || u == Use::PlatformConnection
                || edge.is_shortcut()
            {
                continue;
            }
            if edge.forwardaccess() & u32::from(K_AUTO_ACCESS) == 0 {
                continue;
            }
            let wayid = tile.edgeinfo(edge)?.wayid();
            ways_edges.entry(wayid).or_default().push(EdgeAndDirection {
                forward: edge.forward(),
                edgeid: id,
            });
        }
    }
    if let Some(f) = filename {
        write_way_edges(&ways_edges, f)?;
    }
    Ok(ways_edges)
}

/// `valhalla_ways_to_edges`: writes `<tile_dir>/way_edges.txt` and returns the number of ways.
pub fn ways_to_edges(config: &config::Config) -> Result<usize> {
    let reader = GraphReader::new(&config.get_child("mjolnir")?)
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let path = Path::new(&config.get::<String>("mjolnir.tile_dir")?).join("way_edges.txt");
    let ways = collect_way_edges(&reader, Some(&path))?;
    tracing::info!("Finished with {} ways.", ways.len());
    Ok(ways.len())
}
