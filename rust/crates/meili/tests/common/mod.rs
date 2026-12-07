//! Synthetic local-level graphs for meili tests (adapted from loki's test writer): nodes and
//! two-way roads, written like `GraphTileBuilder` + `GraphValidator` (opposing indices, shared
//! edge infos, `BinEdges` binning) and served by an in-memory `GraphReader`.

#![allow(
    dead_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::doc_markdown
)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use baldr::graph_tile_header::{K_BIN_COUNT, VALHALLA_VERSION};
use baldr::{
    DirectedEdge, EdgeInfoInner, GraphId, GraphTile, GraphTileHeader, K_ALL_ACCESS, NameInfo,
    NodeInfo, RoadClass, TileHierarchy, Use,
};
use bytes::Bytes;
use graph_reader::GraphReader;
use midgard::PointLL;

pub const LEVEL: u32 = 2;

fn tiles() -> &'static midgard::Tiles<PointLL> {
    &TileHierarchy::levels().last().expect("levels").tiles
}

#[derive(Clone, Debug, Default)]
pub struct GraphSpec {
    pub nodes: Vec<PointLL>,
    /// directed edges (from, to)
    pub edges: Vec<(usize, usize)>,
}

impl GraphSpec {
    pub fn node(&mut self, lng: f64, lat: f64) -> usize {
        self.nodes.push(PointLL::new(lng, lat));
        self.nodes.len() - 1
    }

    /// Both directions of a road.
    pub fn road(&mut self, a: usize, b: usize) {
        self.edges.push((a, b));
        self.edges.push((b, a));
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

pub fn quantize(p: PointLL) -> PointLL {
    PointLL::new(
        f64::from(round_coord(p.lng())) * 1e-6,
        f64::from(round_coord(p.lat())) * 1e-6,
    )
}

struct TileData {
    nodes: Vec<NodeInfo>,
    edges: Vec<DirectedEdge>,
    edgeinfo: Vec<u8>,
    textlist: Vec<u8>,
    bins: Vec<Vec<GraphId>>,
    shapes: Vec<Vec<PointLL>>,
}

/// The built graph: the reader plus the ids of nodes and directed edges by spec index.
pub struct Graph {
    pub reader: Arc<GraphReader>,
    pub node_ids: Vec<GraphId>,
    /// `(from, to) -> edge id`
    pub edge_ids: HashMap<(usize, usize), GraphId>,
}

impl Graph {
    pub fn edge(&self, a: usize, b: usize) -> GraphId {
        self.edge_ids[&(a, b)]
    }
}

pub fn build(spec: &GraphSpec) -> Graph {
    let tiles = tiles();
    let mut tile_nodes: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut node_ids = Vec::new();
    for n in &spec.nodes {
        let tile = tiles.tile_id(n) as u32;
        let v = tile_nodes.entry(tile).or_default();
        node_ids.push(GraphId::new(tile, LEVEL, v.len() as u32));
        v.push(node_ids.len() - 1);
    }
    let mut edges: Vec<(GraphId, GraphId, usize, usize)> = spec
        .edges
        .iter()
        .map(|&(a, b)| (node_ids[a], node_ids[b], a, b))
        .collect();
    edges.sort_by(|a, b| GraphId::cache_cmp(&a.0, &b.0).then(GraphId::cache_cmp(&a.1, &b.1)));

    let mut data: BTreeMap<u32, TileData> = BTreeMap::new();
    for (&tile, nodes) in &tile_nodes {
        let base = tiles.base(tile as i32);
        let base = PointLL::new(f64::from(base.lng() as f32), f64::from(base.lat() as f32));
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

    let mut out_edges: HashMap<GraphId, Vec<usize>> = HashMap::new();
    for (k, e) in edges.iter().enumerate() {
        out_edges.entry(e.0).or_default().push(k);
    }
    let mut edge_ids = HashMap::new();
    let mut edge_infos: HashMap<(u32, usize), u32> = HashMap::new();
    for (k, &(a, b, from, to)) in edges.iter().enumerate() {
        let t = data.get_mut(&a.tileid()).expect("tile");
        let idx = t.edges.len() as u32;
        edge_ids.insert((from, to), GraphId::new(a.tileid(), LEVEL, idx));
        let node = &mut t.nodes[a.id() as usize];
        if node.edge_count() == 0 {
            node.set_edge_index(idx).expect("edge index");
        }
        let local_idx = node.edge_count();
        node.set_edge_count(node.edge_count() + 1);

        let shape = vec![spec.nodes[from], spec.nodes[to]];
        let forward = a < b;
        let mut stored = shape.clone();
        if !forward {
            stored.reverse();
        }
        let len: f64 = shape.windows(2).map(|w| w[0].distance(&w[1])).sum();

        let opp_k = out_edges[&b]
            .iter()
            .copied()
            .find(|&j| edges[j].1 == a)
            .expect("opposing edge");
        let opp_local = out_edges[&b]
            .iter()
            .position(|&j| j == opp_k)
            .expect("local index") as u32;
        let pair = (a.tileid(), k.min(opp_k));
        let offset = if let Some(&o) = edge_infos.get(&pair) {
            o
        } else {
            let o = t.edgeinfo.len() as u32;
            let mut inner = EdgeInfoInner::default();
            inner.set_wayid(k.min(opp_k) as u32 + 1);
            inner.set_name_count(1);
            let encoded = encode7(&stored);
            inner.set_encoded_shape_size(encoded.len() as u32);
            t.edgeinfo.extend_from_slice(bytemuck::bytes_of(&inner));
            let off = t.textlist.len() as u32;
            t.textlist
                .extend_from_slice(format!("road {}", k.min(opp_k)).as_bytes());
            t.textlist.push(0);
            t.edgeinfo
                .extend_from_slice(bytemuck::bytes_of(&NameInfo::new(off, 0, false, false)));
            t.edgeinfo.extend_from_slice(&encoded);
            while !t.edgeinfo.len().is_multiple_of(4) {
                t.edgeinfo.push(0);
            }
            edge_infos.insert(pair, o);
            o
        };

        let mut de = DirectedEdge::default();
        de.set_endnode(b);
        de.set_opp_index(opp_local);
        de.set_forward(forward);
        de.set_leaves_tile(a.tile_base() != b.tile_base());
        de.set_length(len.max(1.0)).expect("length");
        de.set_edgeinfo_offset(offset).expect("edgeinfo offset");
        de.set_forwardaccess(u32::from(K_ALL_ACCESS));
        de.set_reverseaccess(u32::from(K_ALL_ACCESS));
        de.set_classification(RoadClass::Residential);
        de.set_use(Use::Road);
        de.set_speed(36);
        de.set_localedgeidx(local_idx);
        de.set_opp_local_idx(opp_local);
        t.edges.push(de);
        t.shapes.push(stored);
    }

    // BinEdges + AddBins
    let mut tweeners: BTreeMap<u32, Vec<Vec<GraphId>>> = BTreeMap::new();
    for (&tile, t) in &mut data {
        let mut seen = HashSet::new();
        for (idx, de) in t.edges.iter().enumerate() {
            let shape: Vec<PointLL> = t.shapes[idx].iter().map(|p| quantize(*p)).collect();
            let start_id = tiles.tile_id(if de.forward() {
                &shape[0]
            } else {
                &shape[shape.len() - 1]
            });
            let end_id = tiles.tile_id(if de.forward() {
                &shape[shape.len() - 1]
            } else {
                &shape[0]
            });
            let intermediate = start_id < end_id;
            if start_id == end_id && !seen.insert(de.edgeinfo_offset()) {
                continue;
            }
            let edge_id = GraphId::new(tile, LEVEL, idx as u32);
            let mut inter: Vec<(i32, Vec<u16>)> = tiles
                .intersect(&shape)
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().collect()))
                .collect();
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
                            tweeners
                                .entry(tid as u32)
                                .or_insert_with(|| vec![Vec::new(); K_BIN_COUNT])
                                [bin as usize]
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
        h.set_base_ll(tiles.base(tile as i32));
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
        while !buf.len().is_multiple_of(8) {
            buf.push(0);
        }
        h.set_lane_connectivity_offset(buf.len() as u32);
        h.set_end_offset(buf.len() as u32);
        buf[..272].copy_from_slice(bytemuck::bytes_of(&h));
        let buf = Bytes::from(buf);
        GraphTile::new(id, buf.clone()).expect("valid tile");
        reader_tiles.push((id, buf));
    }
    Graph {
        reader: Arc::new(GraphReader::in_memory(reader_tiles).expect("in-memory reader")),
        node_ids,
        edge_ids,
    }
}

/// The `meili` section of `test::make_config`.
pub fn meili_config() -> serde_json::Value {
    serde_json::json!({
        "auto": {"search_radius": 50, "turn_penalty_factor": 200},
        "bicycle": {"turn_penalty_factor": 140},
        "customizable": [
            "mode", "search_radius", "turn_penalty_factor", "gps_accuracy",
            "interpolation_distance", "sigma_z", "beta", "max_route_distance_factor",
            "max_route_time_factor"
        ],
        "default": {
            "beta": 3, "breakage_distance": 2000, "geometry": false, "gps_accuracy": 5.0,
            "interpolation_distance": 10, "max_route_distance_factor": 5,
            "max_route_time_factor": 5, "max_search_radius": 100, "route": true,
            "search_radius": 50, "sigma_z": 4.07, "turn_penalty_factor": 0
        },
        "grid": {"cache_size": 100_240, "size": 500},
        "logging": {"color": false, "type": "std_out"},
        "mode": "auto",
        "multimodal": {"turn_penalty_factor": 70},
        "pedestrian": {"search_radius": 50, "turn_penalty_factor": 100},
        "service": {"proxy": "ipc:///tmp/meili"},
        "verbose": false
    })
}

/// `test::make_config(tile_dir)`: only the sections meili reads.
pub fn make_config(tile_dir: &str) -> config::Config {
    config::Config::from_value(serde_json::json!({
        "meili": meili_config(),
        "mjolnir": {"tile_dir": tile_dir, "concurrency": 1}
    }))
    .expect("config")
}

/// Request options with parsed default costing options (`create_costing_options`).
pub fn costing_options(costing: proto::costing::Type, options: &mut proto::Options) {
    options.costing_type = costing as i32;
    let doc = serde_json::json!({});
    let mut warnings = Vec::new();
    sif::parse_costing_options(&doc, "/costing_options", options, &mut warnings)
        .expect("costing options");
}
