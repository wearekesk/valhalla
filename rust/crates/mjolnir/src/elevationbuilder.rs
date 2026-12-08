//! Port of `src/mjolnir/elevationbuilder.cc`: node elevations, encoded edge elevation, weighted
//! grades and max slopes. Bridges, tunnels and ferries get node heights interpolated between
//! the surrounding ground nodes and no encoded elevation of their own.
//!
//! Every tile's output depends only on the graph and the elevation data, so tiles are processed
//! in parallel in any order (C++ shuffles them randomly).

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap, HashMap};
use std::path::Path;

use baldr::graphconstants::Use;
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo};
use graph_reader::GraphReader;
use midgard::PointLL;
use rayon::prelude::*;
use skadi::Sample;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::GraphTileBuilder;
use crate::util::{BuildStats, Counter};

const POSTING_INTERVAL: f64 = 60.0;
const K_MINIMUM_INTERVAL: f64 = 10.0;
const K_MAX_INTERPOLATION_NODES: usize = 250;

fn err(e: impl std::fmt::Display) -> MjolnirError {
    MjolnirError::Runtime(e.to_string())
}

/// `encode_edge_elevation`.
fn encode_edge_elevation(sample: &Sample, shape: &[PointLL], length: u32, wayid: u64) -> Vec<i8> {
    let n = midgard::elevation_encoding::encoded_elevation_count(length) + 2;
    let resampled = midgard::util::uniform_resample_spherical_polyline(shape, f64::from(length), n);
    let heights = sample.get_all(resampled.iter().copied());
    let mut error = false;
    let encoded = midgard::elevation_encoding::encode_elevation(&heights, &mut error);
    if error {
        let mut diff = 0.0f64;
        for i in 1..heights.len() {
            let d = (heights[i] - heights[i - 1]).abs();
            diff = if d < diff { diff } else { d };
        }
        tracing::debug!("edge elevation wayid = {wayid} exceeds difference with {diff} meters.");
        BuildStats::get().increment(Counter::ExceededElevationDiff);
    }
    encoded
}

/// Bridges, tunnels and ferries get no elevation of their own.
fn is_interpolated(edge: &DirectedEdge) -> bool {
    edge.bridge()
        || edge.tunnel()
        || edge.use_type() == Use::Ferry
        || edge.use_type() == Use::RailFerry
}

/// The smallest id among the node and its siblings on other hierarchy levels.
fn canonical_id(tile: &GraphTile, node: &NodeInfo, mut node_id: GraphId) -> Result<GraphId> {
    for t in tile.node_transitions(node)? {
        node_id = node_id.min(t.endnode());
    }
    Ok(node_id)
}

struct GEdge {
    end_index: u32,
    length: u32,
}

struct GNode {
    id: GraphId,
    outer: bool,
    height: f64,
    edges: Vec<GEdge>,
}

struct InterpolationGraph {
    nodes: Vec<GNode>,
    too_large: bool,
}

fn get_tile(reader: &GraphReader, id: GraphId) -> Result<graph_reader::GraphTilePtr> {
    reader
        .get_graph_tile(id)
        .ok_or_else(|| MjolnirError::Runtime(format!("Failed to get tile {}", id.tile_base())))
}

impl InterpolationGraph {
    fn build(reader: &GraphReader, start: GraphId, sample: &Sample) -> Result<Self> {
        let mut g = Self {
            nodes: Vec::new(),
            too_large: false,
        };
        let mut index_by_id: HashMap<GraphId, u32> = HashMap::new();
        index_by_id.insert(start, 0);
        g.nodes.push(GNode {
            id: start,
            outer: false,
            height: 0.0,
            edges: Vec::new(),
        });
        let mut node_index = 0usize;
        while node_index < g.nodes.len() {
            if node_index == K_MAX_INTERPOLATION_NODES {
                g.too_large = true;
                return Ok(g);
            }
            let mut outer = false;
            let mut next_edges: Vec<(GraphId, u32)> = Vec::new();
            let mut scan = |tile: &GraphTile, node: &NodeInfo| -> Result<()> {
                let mut i = 0;
                while i < node.edge_count() && !outer {
                    let edge = tile.directededge((node.edge_index() + i) as usize)?;
                    i += 1;
                    if edge.is_shortcut() {
                        continue;
                    }
                    if is_interpolated(edge) {
                        next_edges.push((edge.endnode(), edge.length()));
                    } else {
                        outer = true;
                    }
                }
                Ok(())
            };
            let node_id = g.nodes[node_index].id;
            let tile = get_tile(reader, node_id)?;
            let node = *tile.node(node_id.id() as usize)?;
            scan(&tile, &node)?;
            for t in tile.node_transitions(&node)? {
                let other = t.endnode();
                let ot = get_tile(reader, other)?;
                scan(&ot, ot.node(other.id() as usize)?)?;
            }
            if outer {
                g.nodes[node_index].outer = true;
                g.nodes[node_index].height = sample.get(&tile.node_ll(node_id)?);
                node_index += 1;
                continue;
            }
            for (end_node_id, length) in next_edges {
                let end_tile = get_tile(reader, end_node_id)?;
                let id = canonical_id(
                    &end_tile,
                    end_tile.node(end_node_id.id() as usize)?,
                    end_node_id,
                )?;
                let next = g.nodes.len() as u32;
                let end_index = *index_by_id.entry(id).or_insert(next);
                if end_index == next {
                    g.nodes.push(GNode {
                        id,
                        outer: false,
                        height: 0.0,
                        edges: Vec::new(),
                    });
                }
                g.nodes[node_index].edges.push(GEdge { end_index, length });
                g.nodes[end_index as usize].edges.push(GEdge {
                    end_index: node_index as u32,
                    length,
                });
            }
            node_index += 1;
        }
        Ok(g)
    }

    fn interpolate(&self, heights: &mut HashMap<GraphId, Option<f64>>) {
        let n = self.nodes.len();
        let mut weight_sum = vec![0.0f64; n];
        let mut weighted_height_sum = vec![0.0f64; n];
        let mut distance = vec![u32::MAX; n];
        for (outer_index, outer_node) in self.nodes.iter().enumerate() {
            if !outer_node.outer || outer_node.height == skadi::get_no_data_value() {
                continue;
            }
            distance.fill(u32::MAX);
            let mut queue: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();
            distance[outer_index] = 0;
            queue.push(Reverse((0, outer_index as u32)));
            while let Some(Reverse((path_length, node_index))) = queue.pop() {
                let ni = node_index as usize;
                if path_length > distance[ni] || (ni != outer_index && self.nodes[ni].outer) {
                    continue;
                }
                if path_length != 0 {
                    weighted_height_sum[ni] += outer_node.height / f64::from(path_length);
                    weight_sum[ni] += 1.0 / f64::from(path_length);
                }
                for e in &self.nodes[ni].edges {
                    let next = path_length.wrapping_add(e.length);
                    if next < distance[e.end_index as usize] {
                        distance[e.end_index as usize] = next;
                        queue.push(Reverse((next, e.end_index)));
                    }
                }
            }
        }
        for (i, node) in self.nodes.iter().enumerate() {
            if !node.outer {
                heights.insert(
                    node.id,
                    (weight_sum[i] > 0.0).then(|| weighted_height_sum[i] / weight_sum[i]),
                );
            }
        }
    }
}

type CacheEntry = (u32, u32, f32, f32, f32, f32);

#[allow(clippy::too_many_lines)]
fn add_elevations_to_single_tile(
    reader: &GraphReader,
    sample: &Sample,
    tile_id: GraphId,
) -> Result<()> {
    let mut tb = GraphTileBuilder::new(reader.tile_dir(), tile_id, true, true)?;
    let base = tb
        .tile()
        .cloned()
        .ok_or_else(|| MjolnirError::Runtime(format!("No tile {tile_id}")))?;
    tb.header_builder_mut().set_has_elevation(true);
    let base_ll = base.header().base_ll();
    let nodecount = base.header().nodecount() as usize;

    let mut inner_nodes = Vec::new();
    for i in 0..nodecount {
        let ni = tb.node_builder(i)?;
        let ll = ni.latlng(base_ll);
        ni.set_elevation(sample.get(&ll) as f32);
        let ni = *ni;
        let mut inner = true;
        for j in 0..ni.edge_count() {
            if !is_interpolated(tb.directededge_at((ni.edge_index() + j) as usize)?) {
                inner = false;
                break;
            }
        }
        if inner {
            inner_nodes.push(i);
        }
    }

    let mut inner_heights: HashMap<GraphId, Option<f64>> = HashMap::new();
    for i in inner_nodes {
        let ni = *tb.node_builder(i)?;
        let cid = canonical_id(
            &base,
            &ni,
            GraphId::new(tile_id.tileid(), tile_id.level(), i as u32),
        )?;
        if !inner_heights.contains_key(&cid) {
            let graph = InterpolationGraph::build(reader, cid, sample)?;
            if graph.too_large {
                for n in &graph.nodes {
                    inner_heights.entry(n.id).or_insert(None);
                }
            } else {
                graph.interpolate(&mut inner_heights);
            }
        }
        let h = *inner_heights.entry(cid).or_insert(None);
        if let Some(h) = h {
            tb.node_builder(i)?.set_elevation(h as f32);
        }
    }

    let count = base.header().directededgecount() as usize;
    let mut cache: HashMap<u32, CacheEntry> = HashMap::with_capacity(2 * count);
    // std::multimap: by offset, then insertion (edge index) order
    let mut edge_info_offsets: BTreeSet<(u32, u32)> = BTreeSet::new();
    for i in 0..count {
        let o = tb.directededge_at(i)?.edgeinfo_offset() as u32;
        edge_info_offsets.insert((o, i as u32));
    }
    let mut new_offsets: HashMap<u32, u32> = HashMap::new();
    let mut ei_offset = 0u32;
    for &(_, idx) in &edge_info_offsets {
        let de = *tb.directededge_at(idx as usize)?;
        let edge_info_offset = de.edgeinfo_offset() as u32;
        let found = if let Some(f) = cache.get(&edge_info_offset) {
            *f
        } else {
            let info = base.edgeinfo(&de)?;
            let shape = info.shape()?;
            let length = de.length();
            let mut resampled =
                midgard::util::resample_spherical_polyline(&shape, POSTING_INTERVAL, false);
            resampled.push(shape[shape.len() - 1]);
            let mut heights = vec![0.0f64; resampled.len()];
            if is_interpolated(&de) {
                let h = sample.get_all([resampled[0], resampled[resampled.len() - 1]]);
                heights[0] = h[0];
                let dh = ((h[1] - heights[0]) / heights.len() as f64) as f32;
                for k in 1..heights.len() {
                    heights[k] = heights[k - 1] + f64::from(dh);
                }
            } else {
                heights = sample.get_all(resampled.iter().copied());
            }
            let grades = skadi::weighted_grade(&heights, POSTING_INTERVAL);
            let (forward_grades, reverse_grades) = if f64::from(length) < K_MINIMUM_INTERVAL {
                ((0.0, 0.0, 0.0, grades.3), (0.0, 0.0, 0.0, grades.3))
            } else {
                heights.reverse();
                (grades, skadi::weighted_grade(&heights, POSTING_INTERVAL))
            };
            let mean_elevation = forward_grades.3 as f32;
            let forward_grade = (forward_grades.0 * 0.6 + 6.5) as u32;
            let reverse_grade = (reverse_grades.0 * 0.6 + 6.5) as u32;
            let entry: CacheEntry = (
                forward_grade,
                reverse_grade,
                forward_grades.1 as f32,
                forward_grades.2 as f32,
                reverse_grades.1 as f32,
                reverse_grades.2 as f32,
            );
            cache.insert(edge_info_offset, entry);
            new_offsets.insert(edge_info_offset, ei_offset);
            let encoded = if !de.is_shortcut() && !is_interpolated(&de) {
                encode_edge_elevation(sample, &shape, length, info.wayid())
            } else {
                Vec::new()
            };
            ei_offset += tb.set_elevation(edge_info_offset, mean_elevation, encoded);
            entry
        };
        let forward = de.forward();
        let mut max_up = if forward { found.2 } else { found.4 };
        let mut max_down = if forward { found.3 } else { found.5 };
        let mut weighted_grade = if forward { found.0 } else { found.1 };
        if is_interpolated(&de) {
            weighted_grade = weighted_grade.clamp(4, 8);
            max_up = max_up.min(3.0);
            max_down = max_down.max(-3.0);
        }
        let e = tb.directededge_builder(idx as usize)?;
        e.set_weighted_grade(weighted_grade);
        e.set_max_up_slope(max_up);
        e.set_max_down_slope(max_down);
    }

    for i in 0..count {
        let e = tb.directededge_builder(i)?;
        let o = e.edgeinfo_offset() as u32;
        if let Some(&n) = new_offsets.get(&o) {
            e.set_edgeinfo_offset(n)?;
        } else {
            tracing::error!("Could not find edge info offset in the map");
        }
    }
    tb.store_tile_data()?;
    if reader.over_committed() {
        reader.trim();
    }
    Ok(())
}

/// `ElevationBuilder::Build(config)`: adds elevation to every tile.
pub fn build(config: &config::Config) -> Result<()> {
    build_tiles(config, Vec::new())
}

/// `ElevationBuilder::Build(config, tile_ids)`: adds elevation to the given tiles (all tiles when
/// empty). Does nothing when `additional_data.elevation` is missing.
pub fn build_tiles(config: &config::Config, mut tile_ids: Vec<GraphId>) -> Result<()> {
    let elevation: Option<String> = config.get_optional("additional_data.elevation");
    let Some(_elevation) = elevation.filter(|e| Path::new(e).exists()) else {
        tracing::warn!("Elevation storage directory does not exist");
        return Ok(());
    };
    let sample = Sample::from_config(config.as_value());
    let nthreads = crate::util::concurrency(config);
    let mjolnir = config.get_child("mjolnir")?;
    let reader = GraphReader::new(&mjolnir).map_err(err)?;
    if tile_ids.is_empty() {
        tile_ids = reader.get_tile_set();
    }
    tracing::info!(
        "Adding elevation to {} tiles with {nthreads} threads...",
        tile_ids.len()
    );
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(nthreads)
        .build()
        .map_err(err)?;
    pool.install(|| {
        tile_ids
            .par_iter()
            .try_for_each(|&id| add_elevations_to_single_tile(&reader, &sample, id))
    })?;
    tracing::info!("Finished");
    Ok(())
}

/// `get_tile_ids` of `valhalla_add_elevation`: tile file paths (relative to `mjolnir.tile_dir`,
/// deduplicated) to graph ids, skipping tiles not in the tile directory.
pub fn add_elevation_tile_ids(config: &config::Config, tiles: &[String]) -> Result<Vec<GraphId>> {
    if tiles.is_empty() {
        return Ok(Vec::new());
    }
    let tile_dir: Option<String> = config.get_optional("mjolnir.tile_dir");
    let Some(tile_dir) = tile_dir.filter(|d| Path::new(d).exists()) else {
        tracing::warn!("Tile storage directory does not exist");
        return Ok(Vec::new());
    };
    let unique: std::collections::BTreeSet<&String> = tiles.iter().collect();
    let reader = GraphReader::new(&config.get_child("mjolnir")?).map_err(err)?;
    let mut out = Vec::new();
    for tile in unique {
        let id = GraphId::from_tile_path(&format!("{tile_dir}{tile}"))?;
        if !reader.does_tile_exist(GraphId::new(id.tileid(), id.level(), id.id())) {
            tracing::warn!("Provided tile doesn't belong to the tile directory from config file");
            continue;
        }
        out.push(id);
    }
    Ok(out)
}
