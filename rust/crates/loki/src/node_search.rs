// Node-level and edge-level spatial search in the routing graph.
//
// Ported from `valhalla/loki/node_search.h` + `src/loki/node_search.cc`.
//
// These functions answer: "which nodes/edges lie within a bounding box?"
// They walk the 5×5 spatial bin index per tile, expanding the bbox across
// tile/bin boundaries to avoid missing edges whose opposite node falls
// in a neighbouring bin.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};

use baldr::{DirectedEdge, GraphId, GraphReader, GraphTilePtr};
use midgard::{PointLL, Tiles, AABB2};

// ── Tile cache ────────────────────────────────────────────────────────────

struct TileCache {
    reader: std::rc::Rc<RefCell<GraphReader>>,
    last_tile_id: Cell<Option<GraphId>>,
    tile: RefCell<Option<GraphTilePtr>>,
}

impl TileCache {
    fn new(reader: std::rc::Rc<RefCell<GraphReader>>) -> Self {
        Self {
            reader,
            last_tile_id: Cell::new(None),
            tile: RefCell::new(None),
        }
    }

    fn lookup(&self, id: GraphId) {
        let id_base = id.tile_base();
        if self.last_tile_id.get() != Some(id_base) {
            *self.tile.borrow_mut() = self.reader.borrow_mut().get_graph_tile(&id_base);
            self.last_tile_id.set(Some(id_base));
        }
    }

    fn tile(&self) -> std::cell::Ref<'_, Option<GraphTilePtr>> {
        self.tile.borrow()
    }

    fn exists(&self) -> bool {
        self.tile.borrow().is_some()
    }

    fn tile_id(&self) -> Option<GraphId> {
        self.last_tile_id.get()
    }
}

// ── Expand bbox across boundaries ─────────────────────────────────────────

fn expand_bbox_across_boundaries(bbox: &AABB2<f64>, tiles: &Tiles<PointLL>) -> Vec<AABB2<f64>> {
    const TOLERANCE: f64 = f64::EPSILON * 180.0;

    let mut minx = bbox.minx();
    let mut miny = bbox.miny();
    let mut maxx = bbox.maxx();
    let mut maxy = bbox.maxy();

    // Clamp latitude
    if miny < -90.0 {
        miny = -90.0;
    }
    if maxy > 90.0 {
        maxy = 90.0;
    }

    let mut boxes = Vec::new();

    // Handle antimeridian wrapping
    if minx + 360.0 < maxx {
        boxes.push(AABB2::from_bounds(-180.0, -90.0, 180.0, 90.0));
    } else if minx < -180.0 {
        boxes.push(AABB2::from_bounds(minx + 360.0, miny, 180.0, maxy));
        minx = -180.0;
    } else if maxx > 180.0 {
        boxes.push(AABB2::from_bounds(-180.0, miny, maxx - 360.0, maxy));
        maxx = 180.0;
    }

    boxes.push(AABB2::from_bounds(minx, miny, maxx, maxy));

    boxes
}

// ── Merge intersections ───────────────────────────────────────────────────

fn merge_intersections(boxes: &[AABB2<f64>], tiles: &Tiles<PointLL>) -> HashMap<i32, HashSet<u16>> {
    let mut result: HashMap<i32, HashSet<u16>> = HashMap::new();

    for box_ in boxes {
        for tile_idx in tiles.tile_list_for_bbox(box_) {
            result.entry(tile_idx as i32).or_default().extend(0..25);
        }
    }

    result
}

// ── Node collector ────────────────────────────────────────────────────────

struct NodeCollector<'a> {
    cache: &'a TileCache,
    nodes: &'a mut Vec<GraphId>,
    tweeners: VecDeque<GraphId>,
    opposite_edges: Vec<(GraphId, u32)>,
    backfill_nodes: VecDeque<GraphId>,
}

impl<'a> NodeCollector<'a> {
    fn new(cache: &'a TileCache, nodes: &'a mut Vec<GraphId>) -> Self {
        Self {
            cache,
            nodes,
            tweeners: VecDeque::new(),
            opposite_edges: Vec::new(),
            backfill_nodes: VecDeque::new(),
        }
    }

    fn add_node(&mut self, node_id: GraphId) {
        let tile_id = self.cache.tile_id();
        match tile_id {
            Some(tid) if node_id.tile_base() == tid => {
                if let Some(tile_rc) = &*self.cache.tile() {
                    if tile_rc.get_node_ll(node_id.id()).is_some() {
                        self.nodes.push(node_id);
                    }
                }
            }
            _ => {
                self.backfill_nodes.push_back(node_id);
            }
        }
    }

    fn add_node_with_opposite(&mut self, node_id: GraphId, opp_index: u32) {
        let tile_id = self.cache.tile_id();
        match tile_id {
            Some(tid) if node_id.tile_base() == tid => {
                self.add_node(node_id);
                if opp_index > 0 {
                    let opp_id = GraphId::from_raw(
                        node_id.tile_base().value() | ((node_id.id() + opp_index) as u64),
                    );
                    self.add_node(opp_id);
                }
            }
            _ => {
                self.opposite_edges.push((node_id, opp_index));
            }
        }
    }

    fn add_edge(&mut self, edge_id: GraphId) {
        let tile_id = self.cache.tile_id();

        if let Some(tid) = tile_id {
            if edge_id.tile_base() == tid {
                if let Some(tile_rc) = &*self.cache.tile() {
                    if let Some(bytes) = tile_rc.directededge(edge_id.id()) {
                        let edge = DirectedEdge::from_bytes(bytes);
                        let endnode = edge.endnode();
                        let opp_idx = edge.opp_index();
                        self.add_node_with_opposite(endnode, opp_idx);
                    }
                }
            } else {
                self.tweeners.push_back(edge_id);
            }
        }
    }

    fn finish(&mut self) {
        // Process tweeners (cross-tile edges).
        let mut sorted: Vec<GraphId> = self.tweeners.drain(..).collect();
        sorted.sort();
        for tweener in sorted {
            self.cache.lookup(tweener);
            if self.cache.exists() {
                self.add_edge(tweener);
            }
        }

        // Process opposite edges (start-node resolution).
        self.opposite_edges.sort_by_key(|(id, _)| id.value());
        let opposite_edges: Vec<(GraphId, u32)> = self.opposite_edges.drain(..).collect();
        for (node_id, opp_idx) in opposite_edges {
            self.cache.lookup(node_id);
            if self.cache.exists() {
                self.add_node_with_opposite(node_id, opp_idx);
            }
        }

        // Process backfill nodes (nodes in different tiles).
        let mut sorted: Vec<GraphId> = self.backfill_nodes.drain(..).collect();
        sorted.sort();
        for node_id in sorted {
            self.cache.lookup(node_id);
            if self.cache.exists() {
                self.add_node(node_id);
            }
        }
    }
}

// ── Public API ────────────────────────────────────────────────────────────

pub fn nodes_in_bbox(
    bbox: &AABB2<f64>,
    reader: &std::rc::Rc<std::cell::RefCell<GraphReader>>,
) -> Vec<GraphId> {
    let mut nodes = Vec::new();
    let tiles = make_tiles();
    let expanded = expand_bbox_across_boundaries(bbox, &tiles);
    let intersections = merge_intersections(&expanded, &tiles);

    let rc_reader = std::rc::Rc::clone(reader);
    let cache = TileCache::new(rc_reader);
    let mut collector = NodeCollector::new(&cache, &mut nodes);

    for (tile_idx, bin_ids) in intersections {
        let tile_id = GraphId::from_raw(tile_idx as u64);
        cache.lookup(tile_id);
        if !cache.exists() {
            continue;
        }

        if let Some(tile_rc) = &*cache.tile() {
            for &bin_id in &bin_ids {
                for &edge_id_raw in tile_rc.get_bin(bin_id as usize) {
                    let edge_id = GraphId::from_raw(edge_id_raw as u64);
                    collector.add_edge(edge_id);
                }
            }
        }
    }

    collector.finish();

    nodes.sort();
    nodes.dedup();
    nodes
}

/// Find all directed edge GraphIds whose bin falls within the given bounding box.
pub fn edges_in_bbox(
    bbox: &AABB2<f64>,
    reader: &std::rc::Rc<std::cell::RefCell<GraphReader>>,
) -> Vec<GraphId> {
    let mut edge_ids = Vec::new();

    let tiles = make_tiles();
    let expanded = expand_bbox_across_boundaries(bbox, &tiles);
    let intersections = merge_intersections(&expanded, &tiles);

    let rc_reader = std::rc::Rc::clone(reader);
    let cache = TileCache::new(rc_reader);

    for (tile_idx, bin_ids) in intersections {
        let tile_id = GraphId::from_raw(tile_idx as u64);
        cache.lookup(tile_id);
        if !cache.exists() {
            continue;
        }

        if let Some(tile_rc) = &*cache.tile() {
            for &bin_id in &bin_ids {
                for &edge_id_raw in tile_rc.get_bin(bin_id as usize) {
                    edge_ids.push(GraphId::from_raw(edge_id_raw as u64));
                }
            }
        }
    }

    edge_ids.sort();
    edge_ids.dedup();
    edge_ids
}

// ── Helpers ───────────────────────────────────────────────────────────────

pub(crate) fn make_tiles() -> Tiles<PointLL> {
    let bounds = AABB2::from_bounds(-180.0, -90.0, 180.0, 90.0);
    Tiles::new(bounds, 0.25, true)
}
