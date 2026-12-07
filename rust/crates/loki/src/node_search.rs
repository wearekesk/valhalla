//! Port of `valhalla/loki/node_search.h` and `src/loki/node_search.cc`: the nodes and edges
//! of the local level inside a bounding box.

use std::collections::{HashMap, HashSet};

use baldr::{DirectedEdge, GraphId, NodeInfo};

use graph_reader::{GraphReader, GraphTilePtr};
use midgard::{AABB2, PointLL, Tiles};

/// `tile_cache`: remembers the last tile looked up.
struct TileCache<'a> {
    reader: &'a GraphReader,
    last_tile_id: GraphId,
    tile: Option<GraphTilePtr>,
}

impl<'a> TileCache<'a> {
    fn new(reader: &'a GraphReader) -> Self {
        Self {
            reader,
            last_tile_id: GraphId::INVALID,
            tile: None,
        }
    }

    fn lookup(&mut self, id: GraphId) -> &mut Self {
        let id_base = id.tile_base();
        if self.last_tile_id != id_base {
            self.last_tile_id = id_base;
            self.tile = self.reader.get_graph_tile(id_base);
        }
        self
    }

    fn exists(&self) -> bool {
        self.tile.is_some()
    }

    fn node(&self, id: GraphId) -> Option<NodeInfo> {
        self.tile.as_ref()?.node(id.id() as usize).ok().copied()
    }

    fn node_ll(&self, id: GraphId) -> Option<PointLL> {
        let t = self.tile.as_ref()?;
        Some(t.node(id.id() as usize).ok()?.latlng(t.header().base_ll()))
    }

    fn edge(&self, id: GraphId) -> Option<DirectedEdge> {
        self.tile
            .as_ref()?
            .directededge(id.id() as usize)
            .ok()
            .copied()
    }
}

/// The bounding box of the bin containing `pt` (with the C++ float arithmetic).
fn bin_bbox(tiles: &Tiles<PointLL>, pt: &PointLL) -> AABB2<PointLL> {
    let tile_id = tiles.tile_id(pt);
    let tile_box = tiles.tile_bounds_id(tile_id);
    let nsubdivisions = i32::from(tiles.nsubdivisions());
    let row_delta = (f64::from(nsubdivisions) / tile_box.width()) as f32;
    let col_delta = (f64::from(nsubdivisions) / tile_box.height()) as f32;

    let sub_row = ((pt.lng() - tile_box.minx()) * f64::from(row_delta)) as i32;
    let sub_col = ((pt.lat() - tile_box.miny()) * f64::from(col_delta)) as i32;

    AABB2::new(
        tile_box.minx() + f64::from(sub_row as f32 * row_delta),
        tile_box.miny() + f64::from(sub_col as f32 * col_delta),
        tile_box.minx() + f64::from((sub_row + 1) as f32 * row_delta),
        tile_box.miny() + f64::from((sub_col + 1) as f32 * col_delta),
    )
}

fn expand_bbox_across_boundaries(
    bbox: &AABB2<PointLL>,
    tiles: &Tiles<PointLL>,
) -> Vec<AABB2<PointLL>> {
    let tolerance = f64::from(f32::EPSILON * 180.0);

    let mut minx = bbox.minx();
    let mut miny = bbox.miny();
    let mut maxx = bbox.maxx();
    let mut maxy = bbox.maxy();

    let ll_bin_pt = bin_bbox(tiles, &bbox.minpt()).minpt();
    if (ll_bin_pt.lng() - minx).abs() < tolerance {
        minx = ll_bin_pt.lng() - tolerance;
    }
    if (ll_bin_pt.lat() - miny).abs() < tolerance {
        miny = ll_bin_pt.lat() - tolerance;
    }

    let ur_bin_pt = bin_bbox(tiles, &bbox.maxpt()).maxpt();
    if (ur_bin_pt.lng() - maxx).abs() < tolerance {
        maxx = ur_bin_pt.lng() + tolerance;
    }
    if (ur_bin_pt.lat() - maxy).abs() < tolerance {
        maxy = ur_bin_pt.lat() + tolerance;
    }

    if miny < -90.0 {
        miny = -90.0;
    }
    if maxy > 90.0 {
        maxy = 90.0;
    }

    let mut boxes = Vec::new();
    if minx + 360.0 < maxx {
        minx = -180.0;
        maxx = 180.0;
    } else if minx < -180.0 {
        boxes.push(AABB2::new(minx + 360.0, miny, 180.0, maxy));
        minx = -180.0;
    } else if maxx > 180.0 {
        boxes.push(AABB2::new(-180.0, miny, maxx - 360.0, maxy));
        maxx = 180.0;
    }
    boxes.push(AABB2::new(minx, miny, maxx, maxy));
    boxes
}

fn merge_intersections(
    boxes: &[AABB2<PointLL>],
    tiles: &Tiles<PointLL>,
) -> HashMap<i32, HashSet<u16>> {
    let mut result: HashMap<i32, HashSet<u16>> = HashMap::new();
    for b in boxes {
        for (tile, bins) in tiles.intersect_box(b) {
            result.entry(tile).or_default().extend(bins);
        }
    }
    result
}

/// level, then tile, then id
#[allow(clippy::trivially_copy_pass_by_ref)]
fn sort_by_tile(a: &GraphId, b: &GraphId) -> std::cmp::Ordering {
    GraphId::cache_cmp(a, b)
}

/// `node_collector`: collects the nodes of the edges in the bins, deferring lookups in other
/// tiles so each tile is only loaded once at a time.
struct NodeCollector<'a> {
    bbox: AABB2<PointLL>,
    nodes: Vec<GraphId>,
    tweeners: Vec<GraphId>,
    opposite_edges: Vec<(GraphId, u32)>,
    backfill_nodes: Vec<GraphId>,
    _marker: std::marker::PhantomData<&'a ()>,
}

impl NodeCollector<'_> {
    fn push_node(&mut self, id: GraphId, ll: Option<PointLL>) {
        if let Some(ll) = ll
            && self.bbox.contains(&ll)
        {
            self.nodes.push(id);
        }
    }

    fn add_edge(&mut self, cache: &TileCache<'_>, edge_id: GraphId) {
        if edge_id.tile_base() == cache.last_tile_id {
            if let Some(edge) = cache.edge(edge_id) {
                self.add_node_with_opposite(cache, edge.endnode(), edge.opp_index());
            }
        } else {
            self.tweeners.push(edge_id);
        }
    }

    fn add_node_with_opposite(&mut self, cache: &TileCache<'_>, node_id: GraphId, opp_index: u32) {
        let tile_id = cache.last_tile_id;
        if node_id.tile_base() == tile_id {
            let Some(node) = cache.node(node_id) else {
                return;
            };
            self.push_node(node_id, cache.node_ll(node_id));
            if opp_index < node.edge_count() {
                let opp_id = GraphId::new(
                    tile_id.tileid(),
                    tile_id.level(),
                    node.edge_index() + opp_index,
                );
                if let Some(e) = cache.edge(opp_id) {
                    self.add_node(cache, e.endnode());
                }
            } else {
                tracing::error!("Opposing index >= node edge count!");
            }
        } else {
            self.opposite_edges.push((node_id, opp_index));
        }
    }

    fn add_node(&mut self, cache: &TileCache<'_>, node_id: GraphId) {
        if node_id.tile_base() == cache.last_tile_id {
            self.push_node(node_id, cache.node_ll(node_id));
        } else {
            self.backfill_nodes.push(node_id);
        }
    }

    fn finish(&mut self, cache: &mut TileCache<'_>) {
        let mut tweeners = std::mem::take(&mut self.tweeners);
        tweeners.sort_by(sort_by_tile);
        for tweener in tweeners {
            if cache.lookup(tweener).exists() {
                self.add_edge(cache, tweener);
            }
        }
        let mut opposite = std::mem::take(&mut self.opposite_edges);
        opposite.sort_by(|a, b| sort_by_tile(&a.0, &b.0).then(a.1.cmp(&b.1)));
        for (node_id, opp_index) in opposite {
            if cache.lookup(node_id).exists() {
                self.add_node_with_opposite(cache, node_id, opp_index);
            }
        }
        let mut backfill = std::mem::take(&mut self.backfill_nodes);
        backfill.sort_by(sort_by_tile);
        for node_id in backfill {
            if cache.lookup(node_id).exists() {
                self.add_node(cache, node_id);
            }
        }
    }
}

/// `nodes_in_bbox`: the nodes in the bounding box (half open, like `AABB2::Contains`).
pub fn nodes_in_bbox(bbox: &AABB2<PointLL>, reader: &GraphReader) -> Vec<GraphId> {
    let tiles = &crate::local_level().tiles;
    let bin_level = u32::from(crate::local_level().level);
    let expanded = expand_bbox_across_boundaries(bbox, tiles);
    let intersections = merge_intersections(&expanded, tiles);

    let mut cache = TileCache::new(reader);
    let mut collector = NodeCollector {
        bbox: *bbox,
        nodes: Vec::new(),
        tweeners: Vec::new(),
        opposite_edges: Vec::new(),
        backfill_nodes: Vec::new(),
        _marker: std::marker::PhantomData,
    };
    for (tile, bins) in &intersections {
        let tile_id = GraphId::new(*tile as u32, bin_level, 0);
        if !cache.lookup(tile_id).exists() {
            continue;
        }
        let Some(t) = cache.tile.clone() else {
            continue;
        };
        for &bin in bins {
            if let Ok(edges) = t.get_bin(bin as usize) {
                for &edge_id in edges {
                    collector.add_edge(&cache, edge_id);
                }
            }
        }
    }
    collector.finish(&mut cache);

    let mut nodes = collector.nodes;
    nodes.sort();
    nodes.dedup();
    nodes
}

/// `edges_in_bbox`: the edges binned in the bins the bounding box touches.
pub fn edges_in_bbox(bbox: &AABB2<PointLL>, reader: &GraphReader) -> Vec<GraphId> {
    let tiles = &crate::local_level().tiles;
    let bin_level = u32::from(crate::local_level().level);
    let expanded = expand_bbox_across_boundaries(bbox, tiles);
    let intersections = merge_intersections(&expanded, tiles);

    let mut cache = TileCache::new(reader);
    let mut edge_ids = Vec::new();
    for (tile, bins) in &intersections {
        let tile_id = GraphId::new(*tile as u32, bin_level, 0);
        if !cache.lookup(tile_id).exists() {
            continue;
        }
        let Some(t) = cache.tile.clone() else {
            continue;
        };
        for &bin in bins {
            if let Ok(edges) = t.get_bin(bin as usize) {
                edge_ids.extend_from_slice(edges);
            }
        }
    }
    edge_ids.sort_by(GraphId::cache_cmp);
    edge_ids.dedup();
    edge_ids
}
