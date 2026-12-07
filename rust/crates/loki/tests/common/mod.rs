//! A small synthetic tile writer for loki tests: nodes and directed edges on the local level,
//! written like `GraphTileBuilder` + `GraphValidator` (opposing indices, shared edge infos,
//! `BinEdges` binning without bounding circles).

#![allow(dead_code, clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_possible_wrap)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use baldr::graph_tile_header::{K_BIN_COUNT, VALHALLA_VERSION};
use baldr::{
    DirectedEdge, EdgeInfoInner, GraphId, GraphTile, GraphTileHeader, K_ALL_ACCESS, NameInfo, NodeInfo, RoadClass, Use,
};
use bytes::Bytes;
use loki::geo::{PointLL, Tiles, distance, ll};
use baldr::LimitedGraphReader;
use loki::graph::TileMapReader;
use proto::Costing;
use sif::dynamic_cost::{DynamicCost, DynamicCostBase};
use sif::{Cost, CostPtr, EdgeLabel, TravelMode};

pub const LEVEL: u32 = 2;

#[derive(Clone, Debug)]
pub struct EdgeSpec {
    pub from: usize,
    pub to: usize,
    pub names: Vec<String>,
    pub classification: RoadClass,
    pub use_: Use,
    pub access: u32,
    /// intermediate shape points in the direction from -> to
    pub via: Vec<PointLL>,
}

impl EdgeSpec {
    pub fn new(from: usize, to: usize) -> Self {
        Self {
            from,
            to,
            names: Vec::new(),
            classification: RoadClass::Residential,
            use_: Use::Road,
            access: u32::from(K_ALL_ACCESS),
            via: Vec::new(),
        }
    }

    pub fn named(mut self, name: &str) -> Self {
        self.names.push(name.to_string());
        self
    }

    pub fn access(mut self, access: u32) -> Self {
        self.access = access;
        self
    }
}

#[derive(Clone, Debug, Default)]
pub struct GraphSpec {
    pub nodes: Vec<PointLL>,
    pub edges: Vec<EdgeSpec>,
}

impl GraphSpec {
    /// Adds both directions of a road between two nodes.
    pub fn road(&mut self, a: usize, b: usize, name: &str) {
        let mut ab = EdgeSpec::new(a, b);
        let mut ba = EdgeSpec::new(b, a);
        if !name.is_empty() {
            ab = ab.named(name);
            ba = ba.named(name);
        }
        self.edges.push(ab);
        self.edges.push(ba);
    }
}

fn round_coord(v: f64) -> i32 {
    (v * 1e6).round() as i32
}

fn varint(out: &mut Vec<u8>, mut n: u32) {
    while n > 0x7f {
        out.push((0x80 | (n & 0x7f)) as u8);
        n >>= 7;
    }
    out.push(n as u8);
}

fn zigzag(v: i32) -> u32 {
    ((v << 1) ^ (v >> 31)) as u32
}

/// shape7 at 1e-6
pub fn encode7(points: &[PointLL]) -> Vec<u8> {
    let mut out = Vec::new();
    let (mut last_lat, mut last_lon) = (0i32, 0i32);
    for p in points {
        let lat = round_coord(p.lat());
        let lon = round_coord(p.lng());
        varint(&mut out, zigzag(lat.wrapping_sub(last_lat)));
        varint(&mut out, zigzag(lon.wrapping_sub(last_lon)));
        last_lat = lat;
        last_lon = lon;
    }
    out
}

/// The coordinate after a shape7 round trip.
pub fn quantize(p: PointLL) -> PointLL {
    ll(f64::from(round_coord(p.lng())) * 1e-6, f64::from(round_coord(p.lat())) * 1e-6)
}

struct TileData {
    nodes: Vec<NodeInfo>,
    edges: Vec<DirectedEdge>,
    edgeinfo: Vec<u8>,
    textlist: Vec<u8>,
    bins: Vec<Vec<GraphId>>,
    shapes: Vec<Vec<PointLL>>,
}

pub fn build(spec: &GraphSpec) -> TileMapReader {
    let tiles = Tiles::local();
    // renumber nodes into tiles
    let mut tile_nodes: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut node_ids = Vec::new();
    for (i, n) in spec.nodes.iter().enumerate() {
        let tile = tiles.tile_id(n) as u32;
        let v = tile_nodes.entry(tile).or_default();
        node_ids.push(GraphId::new(tile, LEVEL, v.len() as u32));
        v.push(i);
    }
    // sort edges by begin node then end node
    let mut edges: Vec<(GraphId, GraphId, &EdgeSpec)> =
        spec.edges.iter().map(|e| (node_ids[e.from], node_ids[e.to], e)).collect();
    edges.sort_by(|a, b| GraphId::cache_cmp(&a.0, &b.0).then(GraphId::cache_cmp(&a.1, &b.1)));

    let mut data: BTreeMap<u32, TileData> = BTreeMap::new();
    for (&tile, nodes) in &tile_nodes {
        let base = tiles.base(tile as i32);
        let base = ll(f64::from(base.lng() as f32), f64::from(base.lat() as f32));
        let mut infos = Vec::new();
        for &n in nodes {
            let mut ni = NodeInfo::default();
            ni.set_latlng(base, spec.nodes[n]);
            ni.set_access(u32::from(K_ALL_ACCESS));
            ni.set_drive_on_right(true);
            infos.push(ni);
        }
        data.insert(
            tile,
            TileData {
                nodes: infos,
                edges: Vec::new(),
                edgeinfo: Vec::new(),
                textlist: vec![0],
                bins: vec![Vec::new(); K_BIN_COUNT],
                shapes: Vec::new(),
            },
        );
    }

    // edges leaving each node, in order
    let mut out_edges: HashMap<GraphId, Vec<usize>> = HashMap::new();
    for (k, e) in edges.iter().enumerate() {
        out_edges.entry(e.0).or_default().push(k);
    }
    let mut edge_ids = vec![GraphId::INVALID; edges.len()];
    let mut edge_infos: HashMap<(u32, usize), u32> = HashMap::new();
    for (k, (a, b, e)) in edges.iter().enumerate() {
        let t = data.get_mut(&a.tileid()).expect("tile");
        let idx = t.edges.len() as u32;
        edge_ids[k] = GraphId::new(a.tileid(), LEVEL, idx);
        let node = &mut t.nodes[a.id() as usize];
        if node.edge_count() == 0 {
            node.set_edge_index(idx).expect("edge index");
        }
        node.set_edge_count(node.edge_count() + 1);

        let mut shape = vec![spec.nodes[e.from]];
        shape.extend(e.via.iter().copied());
        shape.push(spec.nodes[e.to]);
        let forward = a < b;
        let mut stored = shape.clone();
        if !forward {
            stored.reverse();
        }
        let len: f64 = shape.windows(2).map(|w| distance(&w[0], &w[1])).sum();

        // the opposing edge: same nodes reversed, local index at the end node
        let opp_k = out_edges[b].iter().copied().find(|&j| edges[j].1 == *a).expect("opposing edge");
        let opp_local = out_edges[b].iter().position(|&j| j == opp_k).expect("local index") as u32;
        let pair = (a.tileid(), k.min(opp_k));
        let offset = if let Some(&o) = edge_infos.get(&pair) {
            o
        } else {
            let o = t.edgeinfo.len() as u32;
            let mut inner = EdgeInfoInner::default();
            inner.set_wayid(k.min(opp_k) as u32 + 1);
            inner.set_name_count(e.names.len() as u32);
            let encoded = encode7(&stored);
            inner.set_encoded_shape_size(encoded.len() as u32);
            t.edgeinfo.extend_from_slice(bytemuck::bytes_of(&inner));
            for name in &e.names {
                let off = t.textlist.len() as u32;
                t.textlist.extend_from_slice(name.as_bytes());
                t.textlist.push(0);
                t.edgeinfo.extend_from_slice(bytemuck::bytes_of(&NameInfo::new(off, 0, false, false)));
            }
            t.edgeinfo.extend_from_slice(&encoded);
            while t.edgeinfo.len() % 4 != 0 {
                t.edgeinfo.push(0);
            }
            edge_infos.insert(pair, o);
            o
        };

        let mut de = DirectedEdge::default();
        de.set_endnode(*b);
        de.set_opp_index(opp_local);
        de.set_forward(forward);
        de.set_leaves_tile(a.tile_base() != b.tile_base());
        de.set_length(len.max(1.0)).expect("length");
        de.set_edgeinfo_offset(offset).expect("edgeinfo offset");
        de.set_forwardaccess(e.access);
        de.set_reverseaccess(edges[opp_k].2.access);
        de.set_classification(e.classification);
        de.set_use(e.use_);
        t.edges.push(de);
        t.shapes.push(stored);
    }

    // BinEdges + AddBins (tweeners appended after the local edges)
    let mut tweeners: BTreeMap<u32, Vec<Vec<GraphId>>> = BTreeMap::new();
    for (&tile, t) in &mut data {
        let mut seen = HashSet::new();
        for (idx, de) in t.edges.iter().enumerate() {
            let shape = &t.shapes[idx];
            let shape: Vec<PointLL> = shape.iter().map(|p| quantize(*p)).collect();
            let start_id = tiles.tile_id(if de.forward() { &shape[0] } else { &shape[shape.len() - 1] });
            let end_id = tiles.tile_id(if de.forward() { &shape[shape.len() - 1] } else { &shape[0] });
            let intermediate = start_id < end_id;
            if start_id == end_id && !seen.insert(de.edgeinfo_offset()) {
                continue;
            }
            let edge_id = GraphId::new(tile, LEVEL, idx as u32);
            let mut inter: Vec<(i32, Vec<u16>)> =
                tiles.intersect(&shape).into_iter().map(|(k, v)| (k, v.into_iter().collect())).collect();
            inter.sort();
            for (tid, mut bins) in inter {
                bins.sort_unstable();
                let originating = tid == start_id;
                let terminating = tid == end_id;
                let loop_back = tid != start_id && tid != end_id && start_id == end_id;
                if originating || (intermediate && !terminating) || loop_back {
                    for bin in bins {
                        if originating {
                            t.bins[bin as usize].push(edge_id);
                        } else {
                            tweeners.entry(tid as u32).or_insert_with(|| vec![Vec::new(); K_BIN_COUNT])[bin as usize]
                                .push(edge_id);
                        }
                    }
                }
            }
        }
    }
    for (tid, bins) in tweeners {
        if let Some(t) = data.get_mut(&tid) {
            for (i, b) in bins.into_iter().enumerate() {
                t.bins[i].extend(b);
            }
        }
    }

    let mut reader_tiles = Vec::new();
    for (tile, t) in data {
        let id = GraphId::new(tile, LEVEL, 0);
        let mut h = GraphTileHeader::default();
        h.set_graphid(id);
        let base = tiles.base(tile as i32);
        h.set_base_ll(base);
        h.set_version(VALHALLA_VERSION);
        h.set_nodecount(t.nodes.len() as u32);
        h.set_directededgecount(t.edges.len() as u32);
        let mut offsets = [0u32; K_BIN_COUNT];
        let mut acc = 0u32;
        let mut bins_flat = Vec::new();
        for (i, b) in t.bins.iter().enumerate() {
            acc += b.len() as u32;
            offsets[i] = acc;
            bins_flat.extend_from_slice(b);
        }
        h.set_edge_bin_offsets(&offsets);
        let mut buf = vec![0u8; 272];
        buf.extend_from_slice(bytemuck::cast_slice(&t.nodes));
        buf.extend_from_slice(bytemuck::cast_slice(&t.edges));
        buf.extend_from_slice(bytemuck::cast_slice(&bins_flat));
        let restrictions = buf.len() as u32;
        h.set_complex_restriction_forward_offset(restrictions);
        h.set_complex_restriction_reverse_offset(restrictions);
        h.set_edgeinfo_offset(restrictions);
        buf.extend_from_slice(&t.edgeinfo);
        h.set_textlist_offset(buf.len() as u32);
        buf.extend_from_slice(&t.textlist);
        while buf.len() % 8 != 0 {
            buf.push(0);
        }
        h.set_lane_connectivity_offset(buf.len() as u32);
        h.set_end_offset(buf.len() as u32);
        buf[..272].copy_from_slice(bytemuck::bytes_of(&h));
        reader_tiles.push(GraphTile::new(id, Bytes::from(buf)).expect("valid tile"));
    }
    TileMapReader::new(reader_tiles)
}

/// The node `i` of the spec as stored (7 digit lat/lon offsets).
pub fn node_id(reader: &TileMapReader, p: &PointLL) -> GraphId {
    let tile = Tiles::local().tile_id(p) as u32;
    let t = reader.get_graph_tile(GraphId::new(tile, LEVEL, 0)).expect("tile");
    let base = t.header().base_ll();
    for (i, n) in t.nodes().iter().enumerate() {
        let q = n.latlng(base);
        if (q.lng() - p.lng()).abs() < 1e-6 && (q.lat() - p.lat()).abs() < 1e-6 {
            return GraphId::new(tile, LEVEL, i as u32);
        }
    }
    panic!("no node at {p:?}");
}

/// A costing that allows everything a car could use, through the base `DynamicCost` behaviour.
pub struct TestCost {
    base: DynamicCostBase,
}

impl TestCost {
    pub fn new(access_mask: u32) -> Self {
        let costing = Costing::default();
        let evaluator: Arc<dyn baldr::ConditionalEvaluator> = Arc::new(baldr::TzConditionalEvaluator);
        Self { base: DynamicCostBase::new(&costing, TravelMode::Drive, access_mask, false, evaluator) }
    }

    pub fn ptr(access_mask: u32) -> CostPtr {
        Arc::new(Self::new(access_mask))
    }
}

impl DynamicCost for TestCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn allowed(
        &self,
        edge: &DirectedEdge,
        _pred: &EdgeLabel,
        tile: &GraphTile,
        edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        self.allowed_edge(edge, tile, edgeid, 0)
    }
    fn allowed_reverse(
        &self,
        _edge: &DirectedEdge,
        _pred: &EdgeLabel,
        opp_edge: &DirectedEdge,
        tile: &GraphTile,
        opp_edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        self.allowed_edge(opp_edge, tile, opp_edgeid, 0)
    }
    fn edge_cost_transit(&self, _edge: &DirectedEdge, _departure: Option<&baldr::TransitDeparture>, _curr_time: u32) -> Cost {
        Cost::new(0.0, 0.0)
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        _edgeid: GraphId,
        _tile: &GraphTile,
        _time_info: &baldr::TimeInfo,
        _flow_sources: &mut u8,
    ) -> Cost {
        Cost::new(edge.length() as f32, edge.length() as f32)
    }
    fn a_star_cost_factor(&self) -> f32 {
        1.0
    }
}

/// Every `.gph` tile below `dir`, as `GraphReader` would load them from `mjolnir.tile_dir`.
pub fn dir_reader(dir: &std::path::Path) -> TileMapReader {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "gph") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, &mut files);
    let tiles = files.into_iter().filter_map(|p| {
        let id = GraphId::from_tile_path(&p.to_string_lossy()).ok()?;
        let raw = std::fs::read(&p).ok()?;
        GraphTile::new(id, Bytes::from(raw)).ok()
    });
    TileMapReader::new(tiles)
}

/// `test/data/utrecht_tiles`, built by `xtask fixtures`.
pub fn utrecht_reader() -> TileMapReader {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../test/data/utrecht_tiles");
    assert!(dir.is_dir(), "missing fixture {}", dir.display());
    dir_reader(&dir)
}
