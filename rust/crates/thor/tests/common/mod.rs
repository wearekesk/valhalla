//! Synthetic multi-tile graphs for thor tests, plus the test costings and the loki config of
//! `test::make_config`.
//!
//! Nodes and undirected edges are declared per graph; both directions are generated with
//! consistent `opp_index`, `localedgeidx`/`opp_local_idx`, `leaves_tile`, one edge info per
//! edge and tile (shape, names, way id) and optional predicted speeds, access and complex
//! restrictions, node transitions and admins. Edges are binned like `GraphTileBuilder::BinEdges`
//! + `AddBins` (no bounding circles) so loki can correlate locations on the tiles.
#![allow(
    dead_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::float_cmp,
    clippy::doc_markdown
)]

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graph_tile_header::{K_BIN_COUNT, VALHALLA_VERSION};
use baldr::predicted_speeds::{K_BUCKETS_PER_WEEK, compress_speed_buckets};
use baldr::{
    AccessRestriction, Admin, ComplexRestriction, DirectedEdge, EdgeInfoInner, GraphId, GraphTile,
    GraphTileHeader, K_ALL_ACCESS, NameInfo, NodeInfo, NodeTransition, RoadClass, TileHierarchy,
    Use,
};
use bytes::Bytes;
use config::Config;
use graph_reader::GraphReader;
use loki::worker::CostingFactory;
use midgard::PointLL;
use proto::costing::Type as CostingType;
use proto::{Costing, Options};
use sif::ModeCosting;
use sif::dynamic_cost::{DynamicCost, DynamicCostBase};
use sif::{Cost, CostPtr, EdgeLabel, TravelMode};

/// The local level.
pub const LEVEL: u32 = 2;

pub type EdgeFn = fn(&mut DirectedEdge, bool);

pub struct NodeSpec {
    pub tile: GraphId,
    pub ll: PointLL,
    pub density: u32,
    pub timezone: u32,
    pub drive_on_right: bool,
    /// node transitions to nodes on other levels
    pub transitions: Vec<usize>,
    /// sets node attributes (access, type, ...)
    pub attrs: Option<fn(&mut NodeInfo)>,
}

pub type EdgeMod = Box<dyn Fn(&mut DirectedEdge)>;

/// A complex restriction: directed edges given as (edge spec, a -> b direction).
pub struct ComplexSpec {
    pub from: (usize, bool),
    pub to: (usize, bool),
    pub vias: Vec<(usize, bool)>,
    /// sets type, modes, time domain, probability
    pub attrs: fn(&mut ComplexRestriction),
}

pub struct EdgeSpec {
    pub a: usize,
    pub b: usize,
    pub length: f64,
    /// sets attributes; the flag is true for the a -> b direction
    pub attrs: EdgeFn,
    /// generate b -> a too
    pub both: bool,
    /// a constant predicted speed (kph) for both directions
    pub predicted: Option<f32>,
    /// `None` names the edge "e<spec>"
    pub names: Option<Vec<String>>,
    /// intermediate shape points in the direction a -> b
    pub via: Vec<PointLL>,
}

pub fn plain(_: &mut DirectedEdge, _: bool) {}

pub fn drivable(de: &mut DirectedEdge, _: bool) {
    de.set_forwardaccess(u32::from(K_ALL_ACCESS));
    de.set_reverseaccess(u32::from(K_ALL_ACCESS));
    de.set_speed(50);
}

/// A two-way residential road open to every mode.
pub fn residential(de: &mut DirectedEdge, _: bool) {
    de.set_forwardaccess(u32::from(K_ALL_ACCESS));
    de.set_reverseaccess(u32::from(K_ALL_ACCESS));
    de.set_classification(RoadClass::Residential);
    de.set_use(Use::Road);
}

#[derive(Default)]
pub struct GraphSpec {
    pub nodes: Vec<NodeSpec>,
    pub edges: Vec<EdgeSpec>,
    /// per directed edge modifiers applied after `attrs`
    pub edge_mods: Vec<((usize, bool), EdgeMod)>,
    /// access restrictions of directed edges (the edge index is filled in)
    pub access: Vec<((usize, bool), AccessRestriction)>,
    pub complex: Vec<ComplexSpec>,
}

/// Admin records (country text, state text, country iso, state iso) of a tile.
pub type AdminList<'a> = (GraphId, Vec<(&'a str, &'a str, &'a str, &'a str)>);

/// One directed edge before serialization.
struct DirEdge {
    from: usize,
    to: usize,
    spec: usize,
    forward_dir: bool,
}

#[derive(Default)]
struct TileData {
    base: PointLL,
    nodes: Vec<NodeInfo>,
    transitions: Vec<NodeTransition>,
    edges: Vec<DirectedEdge>,
    /// the stored shape of each directed edge, in edge info order
    shapes: Vec<Vec<PointLL>>,
    edgeinfo: Vec<u8>,
    textlist: Vec<u8>,
    predicted: Vec<(usize, [i16; 200])>,
    access: Vec<AccessRestriction>,
    admins: Vec<Admin>,
    bins: Vec<Vec<GraphId>>,
}

fn shape_length(shape: &[PointLL]) -> f64 {
    shape.windows(2).map(|w| w[0].distance(&w[1])).sum()
}

impl GraphSpec {
    pub fn node(&mut self, tile: GraphId, lng: f64, lat: f64) -> usize {
        self.nodes.push(NodeSpec {
            tile: tile.tile_base(),
            ll: PointLL::new(lng, lat),
            density: 0,
            timezone: 0,
            drive_on_right: false,
            transitions: Vec::new(),
            attrs: None,
        });
        self.nodes.len() - 1
    }

    /// A right-hand traffic node in the local tile containing `ll`.
    pub fn point(&mut self, ll: PointLL) -> usize {
        let n = self.node(tile_at(ll.lng(), ll.lat(), LEVEL as u8), ll.lng(), ll.lat());
        self.nodes[n].drive_on_right = true;
        n
    }

    /// A graph of right-hand traffic local nodes.
    pub fn from_points(points: &[PointLL]) -> Self {
        let mut spec = Self::default();
        for p in points {
            spec.point(*p);
        }
        spec
    }

    /// Modifies the directed edge of spec `k` in direction a -> b (`forward`) or back.
    pub fn modify(&mut self, k: usize, forward: bool, f: impl Fn(&mut DirectedEdge) + 'static) {
        self.edge_mods.push(((k, forward), Box::new(f)));
    }

    /// A one-directional edge a -> b.
    pub fn oneway(&mut self, a: usize, b: usize, length: u32, attrs: EdgeFn) -> usize {
        self.push_edge(a, b, f64::from(length), attrs, false)
    }

    pub fn edge(&mut self, a: usize, b: usize, length: u32) -> usize {
        self.edge_with(a, b, length, drivable)
    }

    pub fn edge_with(&mut self, a: usize, b: usize, length: u32, attrs: EdgeFn) -> usize {
        self.push_edge(a, b, f64::from(length), attrs, true)
    }

    /// Both directions of a `residential` road as long as its shape; an empty name leaves the
    /// edge unnamed.
    pub fn road(&mut self, a: usize, b: usize, name: &str) -> usize {
        let length = shape_length(&[self.nodes[a].ll, self.nodes[b].ll]);
        let k = self.push_edge(a, b, length, residential, true);
        self.edges[k].names = Some(if name.is_empty() {
            Vec::new()
        } else {
            vec![name.to_string()]
        });
        k
    }

    fn push_edge(&mut self, a: usize, b: usize, length: f64, attrs: EdgeFn, both: bool) -> usize {
        self.edges.push(EdgeSpec {
            a,
            b,
            length,
            attrs,
            both,
            predicted: None,
            names: None,
            via: Vec::new(),
        });
        self.edges.len() - 1
    }

    /// The `GraphId` of node `n`.
    pub fn node_id(&self, n: usize) -> GraphId {
        let tile = self.nodes[n].tile;
        let idx = self.nodes[..n].iter().filter(|x| x.tile == tile).count();
        GraphId::new(tile.tileid(), tile.level(), idx as u32)
    }

    fn directed(&self) -> Vec<DirEdge> {
        let mut out = Vec::new();
        for (k, e) in self.edges.iter().enumerate() {
            out.push(DirEdge {
                from: e.a,
                to: e.b,
                spec: k,
                forward_dir: true,
            });
            if e.both {
                out.push(DirEdge {
                    from: e.b,
                    to: e.a,
                    spec: k,
                    forward_dir: false,
                });
            }
        }
        out
    }

    /// Outbound directed edges of each node, in declaration order.
    fn outbound(&self) -> Vec<Vec<DirEdge>> {
        let mut per: Vec<Vec<DirEdge>> = (0..self.nodes.len()).map(|_| Vec::new()).collect();
        for d in self.directed() {
            per[d.from].push(d);
        }
        per
    }

    /// The `GraphId` of the directed edge of spec `k` in direction a -> b (`forward`) or back.
    pub fn edge_id(&self, k: usize, forward: bool) -> GraphId {
        let e = &self.edges[k];
        let from = if forward { e.a } else { e.b };
        let per = self.outbound();
        let tile = self.nodes[from].tile;
        let mut index = 0u32;
        for (n, node) in self.nodes.iter().enumerate() {
            if node.tile != tile {
                continue;
            }
            for d in &per[n] {
                if n == from && d.spec == k && d.forward_dir == forward {
                    return GraphId::new(tile.tileid(), tile.level(), index);
                }
                index += 1;
            }
        }
        panic!("no such edge")
    }

    /// The shape of spec `k` in direction a -> b.
    fn shape(&self, k: usize) -> Vec<PointLL> {
        let e = &self.edges[k];
        let mut shape = vec![self.nodes[e.a].ll];
        shape.extend(e.via.iter().copied());
        shape.push(self.nodes[e.b].ll);
        shape
    }

    /// Serializes every tile.
    pub fn build(&self) -> BTreeMap<GraphId, Vec<u8>> {
        self.build_with_admins(&[])
    }

    /// Serializes every tile, with admin records in the given tiles.
    pub fn build_with_admins(&self, admins: &[AdminList]) -> BTreeMap<GraphId, Vec<u8>> {
        let per = self.outbound();
        let mut tile_ids: Vec<GraphId> = self.nodes.iter().map(|n| n.tile).collect();
        tile_ids.sort_unstable();
        tile_ids.dedup();
        let mut data: BTreeMap<GraphId, TileData> = tile_ids
            .into_iter()
            .map(|t| (t, self.tile_data(t, &per)))
            .collect();
        for (tile, list) in admins {
            let t = data.get_mut(tile).expect("admin tile");
            for (ct, st, ci, si) in list {
                let c = add_text(&mut t.textlist, ct);
                let s = add_text(&mut t.textlist, st);
                t.admins.push(Admin::new(c, s, ci, si));
            }
        }
        bin_edges(&mut data);
        data.iter()
            .map(|(&tile, t)| (tile, self.serialize(tile, t)))
            .collect()
    }

    /// An in-memory reader over every tile.
    pub fn reader(&self) -> GraphReader {
        let tiles = self
            .build()
            .into_iter()
            .map(|(id, buf)| (id, Bytes::from(buf)));
        GraphReader::in_memory(tiles).expect("in-memory reader")
    }

    fn tile_data(&self, tile: GraphId, per: &[Vec<DirEdge>]) -> TileData {
        let bbox_base = TileHierarchy::get_graph_id_bounding_box(&tile)
            .unwrap()
            .minpt();
        // the header keeps the base as floats
        let base = PointLL::new(
            f64::from(bbox_base.lng() as f32),
            f64::from(bbox_base.lat() as f32),
        );
        let mut t = TileData {
            base,
            textlist: vec![0],
            bins: vec![Vec::new(); K_BIN_COUNT],
            ..Default::default()
        };
        let mut edge_infos: BTreeMap<usize, u32> = BTreeMap::new();

        for (n, spec) in self.nodes.iter().enumerate() {
            if spec.tile != tile {
                continue;
            }
            let mut ni = NodeInfo::default();
            ni.set_latlng(base, spec.ll);
            ni.set_edge_index(t.edges.len() as u32).unwrap();
            ni.set_edge_count(per[n].len() as u32);
            ni.set_density(spec.density);
            ni.set_timezone(spec.timezone).unwrap();
            ni.set_transition_index(t.transitions.len() as u32);
            ni.set_transition_count(spec.transitions.len() as u32);
            ni.set_access(u32::from(K_ALL_ACCESS));
            ni.set_drive_on_right(spec.drive_on_right);
            if let Some(f) = spec.attrs {
                f(&mut ni);
            }
            for &tr in &spec.transitions {
                let other = self.node_id(tr);
                t.transitions
                    .push(NodeTransition::new(other, other.level() < tile.level()));
            }
            t.nodes.push(ni);

            for (local, d) in per[n].iter().enumerate() {
                let e = &self.edges[d.spec];
                let mut de = DirectedEdge::default();
                let end = self.node_id(d.to);
                de.set_endnode(end);
                de.set_leaves_tile(end.tile_base() != tile);
                let opp = per[d.to]
                    .iter()
                    .position(|r| r.spec == d.spec && r.forward_dir != d.forward_dir)
                    .unwrap_or(0);
                de.set_opp_index(opp as u32);
                de.set_localedgeidx(local as u32);
                de.set_opp_local_idx(opp as u32);
                de.set_length(e.length).unwrap();
                // the edge info shape runs a -> b
                de.set_forward(d.forward_dir);
                let shape = self.shape(d.spec);
                let offset = *edge_infos
                    .entry(d.spec)
                    .or_insert_with(|| self.add_edge_info(&mut t, d.spec, &shape));
                de.set_edgeinfo_offset(offset).unwrap();
                (e.attrs)(&mut de, d.forward_dir);
                for ((k, fwd), f) in &self.edge_mods {
                    if *k == d.spec && *fwd == d.forward_dir {
                        f(&mut de);
                    }
                }
                for ((k, fwd), r) in &self.access {
                    if *k == d.spec && *fwd == d.forward_dir {
                        let mut r = *r;
                        r.set_edgeindex(t.edges.len() as u32);
                        t.access.push(r);
                        de.set_access_restriction(de.access_restriction() as u32 | r.modes());
                    }
                }
                if let Some(p) = e.predicted {
                    de.set_has_predicted_speed(true);
                    t.predicted.push((
                        t.edges.len(),
                        compress_speed_buckets(&vec![p; K_BUCKETS_PER_WEEK as usize]),
                    ));
                }
                t.edges.push(de);
                t.shapes.push(shape);
            }
        }
        t.access.sort_by_key(AccessRestriction::edgeindex);
        t
    }

    /// Appends the edge info of spec `k`: way id 1000 + k, its names and shape.
    fn add_edge_info(&self, t: &mut TileData, k: usize, shape: &[PointLL]) -> u32 {
        let offset = t.edgeinfo.len() as u32;
        let names = self.edges[k]
            .names
            .clone()
            .unwrap_or_else(|| vec![format!("e{k}")]);
        let encoded = midgard::encoded::encode7_default(shape);
        let mut inner = EdgeInfoInner::default();
        inner.set_wayid(1000 + k as u32);
        inner.set_name_count(names.len() as u32);
        inner.set_encoded_shape_size(encoded.len() as u32);
        t.edgeinfo.extend_from_slice(bytemuck::bytes_of(&inner));
        for name in &names {
            let off = add_text(&mut t.textlist, name);
            t.edgeinfo
                .extend_from_slice(bytemuck::bytes_of(&NameInfo::new(off, 0, false, false)));
        }
        t.edgeinfo.extend_from_slice(&encoded);
        while !t.edgeinfo.len().is_multiple_of(4) {
            t.edgeinfo.push(0);
        }
        offset
    }

    fn serialize(&self, tile: GraphId, t: &TileData) -> Vec<u8> {
        let mut edgeinfo = t.edgeinfo.clone();
        let mut textlist = t.textlist.clone();
        while !textlist.len().is_multiple_of(8) {
            textlist.push(0);
        }
        while !edgeinfo.len().is_multiple_of(8) {
            edgeinfo.push(0);
        }
        let mut offsets = [0u32; K_BIN_COUNT];
        let mut acc = 0u32;
        let mut bins_flat = Vec::new();
        for (i, b) in t.bins.iter().enumerate() {
            acc += b.len() as u32;
            offsets[i] = acc;
            bins_flat.extend_from_slice(b);
        }

        let mut h = GraphTileHeader::default();
        h.set_graphid(tile);
        h.set_base_ll(t.base);
        h.set_version(VALHALLA_VERSION);
        h.set_nodecount(t.nodes.len() as u32);
        h.set_directededgecount(t.edges.len() as u32);
        h.set_transitioncount(t.transitions.len() as u32);
        h.set_access_restriction_count(t.access.len() as u32);
        h.set_admincount(t.admins.len() as u32);
        h.set_edge_bin_offsets(&offsets);
        let (cr_fwd, cr_rev) = self.complex_bytes(tile);
        let body_start = 272
            + t.nodes.len() * 32
            + t.transitions.len() * 8
            + t.edges.len() * 48
            + t.access.len() * 16
            + t.admins.len() * std::mem::size_of::<Admin>()
            + bins_flat.len() * 8;
        let crf = body_start as u32;
        h.set_complex_restriction_forward_offset(crf);
        let crr = crf + cr_fwd.len() as u32;
        h.set_complex_restriction_reverse_offset(crr);
        let ei = crr + cr_rev.len() as u32;
        h.set_edgeinfo_offset(ei);
        let tl = ei + edgeinfo.len() as u32;
        h.set_textlist_offset(tl);
        let lc = tl + textlist.len() as u32;
        h.set_lane_connectivity_offset(lc);
        let mut tail: Vec<u8> = Vec::new();
        if !t.predicted.is_empty() {
            h.set_predictedspeeds_offset(lc);
            h.set_predictedspeeds_count(t.predicted.len() as u32);
            let mut offsets = vec![0u32; t.edges.len()];
            let mut profiles: Vec<i16> = Vec::new();
            for (k, (edge, coefs)) in t.predicted.iter().enumerate() {
                offsets[*edge] = (k * 200) as u32;
                profiles.extend_from_slice(coefs);
            }
            tail.extend_from_slice(bytemuck::cast_slice(&offsets));
            tail.extend_from_slice(bytemuck::cast_slice(&profiles));
        }
        let end = lc + tail.len() as u32;
        h.set_end_offset(end);

        let mut buf = bytemuck::bytes_of(&h).to_vec();
        buf.extend_from_slice(bytemuck::cast_slice(&t.nodes));
        buf.extend_from_slice(bytemuck::cast_slice(&t.transitions));
        buf.extend_from_slice(bytemuck::cast_slice(&t.edges));
        buf.extend_from_slice(bytemuck::cast_slice(&t.access));
        buf.extend_from_slice(bytemuck::cast_slice(&t.admins));
        buf.extend_from_slice(bytemuck::cast_slice(&bins_flat));
        buf.extend_from_slice(&cr_fwd);
        buf.extend_from_slice(&cr_rev);
        buf.extend_from_slice(&edgeinfo);
        buf.extend_from_slice(&textlist);
        buf.extend_from_slice(&tail);
        assert_eq!(buf.len(), end as usize);
        GraphTile::new(tile, Bytes::from(buf.clone())).expect("synthetic tile must be valid");
        buf
    }

    /// Complex restrictions of a tile: forward ones are stored with their `to` edge, reverse
    /// ones with their `from` edge (as mjolnir does).
    fn complex_bytes(&self, tile: GraphId) -> (Vec<u8>, Vec<u8>) {
        let mut fwd = Vec::new();
        let mut rev = Vec::new();
        for c in &self.complex {
            let from = self.edge_id(c.from.0, c.from.1);
            let to = self.edge_id(c.to.0, c.to.1);
            let mut cr = ComplexRestriction::default();
            cr.set_from_id(from);
            cr.set_to_id(to);
            cr.set_via_count(c.vias.len() as u8);
            (c.attrs)(&mut cr);
            let mut bytes = bytemuck::bytes_of(&cr).to_vec();
            for v in &c.vias {
                bytes.extend_from_slice(bytemuck::bytes_of(&self.edge_id(v.0, v.1)));
            }
            if to.tile_base() == tile {
                fwd.extend_from_slice(&bytes);
            }
            if from.tile_base() == tile {
                rev.extend_from_slice(&bytes);
            }
        }
        (fwd, rev)
    }
}

fn add_text(textlist: &mut Vec<u8>, s: &str) -> u32 {
    let off = textlist.len() as u32;
    textlist.extend_from_slice(s.as_bytes());
    textlist.push(0);
    off
}

/// The coordinate after a shape7 round trip.
pub fn quantize(p: PointLL) -> PointLL {
    let round = |v: f64| f64::from((v * 1e6).round() as i32) * 1e-6;
    PointLL::new(round(p.lng()), round(p.lat()))
}

/// `BinEdges` + `AddBins`: edges go to the bins of their start tile, and to the bins of the
/// other tiles they cross ("tweeners") after the local ones.
fn bin_edges(data: &mut BTreeMap<GraphId, TileData>) {
    let mut tweeners: BTreeMap<GraphId, Vec<Vec<GraphId>>> = BTreeMap::new();
    for (&tile, t) in data.iter_mut() {
        let tiles = TileHierarchy::get_tiling(tile.level() as u8).expect("level");
        let mut seen = HashSet::new();
        for (idx, de) in t.edges.iter().enumerate() {
            let shape: Vec<PointLL> = t.shapes[idx].iter().map(|p| quantize(*p)).collect();
            let (first, last) = (&shape[0], &shape[shape.len() - 1]);
            let start_id = tiles.tile_id(if de.forward() { first } else { last });
            let end_id = tiles.tile_id(if de.forward() { last } else { first });
            let intermediate = start_id < end_id;
            if start_id == end_id && !seen.insert(de.edgeinfo_offset()) {
                continue;
            }
            let edge_id = GraphId::new(tile.tileid(), tile.level(), idx as u32);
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
                                .entry(GraphId::new(tid as u32, tile.level(), 0))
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
}

/// The local node at `p` in a reader.
pub fn node_at(reader: &GraphReader, p: &PointLL) -> GraphId {
    let tile = loki::local_level().tiles.tile_id(p) as u32;
    let t = reader
        .get_graph_tile(GraphId::new(tile, LEVEL, 0))
        .expect("tile");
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
        let evaluator: Arc<dyn baldr::ConditionalEvaluator> =
            Arc::new(baldr::TzConditionalEvaluator);
        Self {
            base: DynamicCostBase::new(&costing, TravelMode::Drive, access_mask, false, evaluator),
        }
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
    fn edge_cost_transit(
        &self,
        _edge: &DirectedEdge,
        _departure: Option<&baldr::TransitDeparture>,
        _curr_time: u32,
    ) -> sif::Result<Cost> {
        Ok(Cost::new(0.0, 0.0))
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

pub fn write_tiles(dir: &Path, tiles: &BTreeMap<GraphId, Vec<u8>>) {
    for (id, data) in tiles {
        let p = dir.join(GraphTile::file_suffix(*id, SUFFIX_NON_COMPRESSED, None).unwrap());
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
}

/// The level 2 tile containing a point.
pub fn tile_at(lng: f64, lat: f64, level: u8) -> GraphId {
    TileHierarchy::get_graph_id(&PointLL::new(lng, lat), level)
}

/// The two-tile local graph used by most tests:
///
/// ```text
///          a3
///          |
///   a0 --- a1 --- a2 ==|== b0 --- b1      (| = boundary between tile A and tile B)
/// ```
pub struct TwoTiles {
    pub spec: GraphSpec,
    pub tile_a: GraphId,
    pub tile_b: GraphId,
    pub a0: usize,
    pub a1: usize,
    pub a2: usize,
    pub a3: usize,
    pub b0: usize,
    pub b1: usize,
    /// edge specs
    pub a0a1: usize,
    pub a1a2: usize,
    pub a1a3: usize,
    pub a2b0: usize,
    pub b0b1: usize,
}

pub fn two_tiles() -> TwoTiles {
    let tile_a = tile_at(5.1, 52.1, 2);
    let tile_b = tile_at(5.3, 52.1, 2);
    assert_ne!(tile_a, tile_b);
    let mut spec = GraphSpec::default();
    let a0 = spec.node(tile_a, 5.20, 52.10);
    let a1 = spec.node(tile_a, 5.22, 52.10);
    let a2 = spec.node(tile_a, 5.24, 52.10);
    let a3 = spec.node(tile_a, 5.22, 52.12);
    let b0 = spec.node(tile_b, 5.26, 52.10);
    let b1 = spec.node(tile_b, 5.28, 52.10);
    spec.nodes[a0].density = 3;
    spec.nodes[a1].density = 7;
    spec.nodes[a2].timezone = 12;
    spec.nodes[b0].timezone = 34;
    let a0a1 = spec.edge(a0, a1, 1370);
    let a1a2 = spec.edge(a1, a2, 1370);
    let a1a3 = spec.edge(a1, a3, 2220);
    let a2b0 = spec.edge(a2, b0, 1370);
    let b0b1 = spec.edge(b0, b1, 1370);
    TwoTiles {
        spec,
        tile_a,
        tile_b,
        a0,
        a1,
        a2,
        a3,
        b0,
        b1,
        a0a1,
        a1a2,
        a1a3,
        a2b0,
        b0b1,
    }
}

pub struct Fixture {
    pub tmp: tempfile::TempDir,
    pub tile_dir: PathBuf,
    pub tiles: BTreeMap<GraphId, Vec<u8>>,
}

pub fn write_fixture(spec: &GraphSpec) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let tile_dir = tmp.path().join("tiles");
    let tiles = spec.build();
    write_tiles(&tile_dir, &tiles);
    Fixture {
        tmp,
        tile_dir,
        tiles,
    }
}

pub fn config(v: serde_json::Value) -> config::Config {
    config::Config::from_value(v).unwrap()
}

pub fn dir_config(dir: &Path) -> config::Config {
    config(serde_json::json!({ "tile_dir": dir.to_str().unwrap() }))
}

/// A reader over a fixture's tile dir.
pub fn reader(fx: &Fixture) -> graph_reader::GraphReader {
    graph_reader::GraphReader::new(&dir_config(&fx.tile_dir)).unwrap()
}

/// A correlated path edge at `percent_along` of a directed edge whose shape runs `a` -> `b`.
pub fn path_edge(edge: GraphId, percent_along: f64, a: PointLL, b: PointLL) -> proto::PathEdge {
    let lng = a.lng() + (b.lng() - a.lng()) * percent_along;
    let lat = a.lat() + (b.lat() - a.lat()) * percent_along;
    proto::PathEdge {
        graph_id: edge.value,
        percent_along,
        ll: Some(latlng(lng, lat)),
        begin_node: percent_along == 0.0,
        end_node: percent_along == 1.0,
        ..Default::default()
    }
}

pub fn latlng(lng: f64, lat: f64) -> proto::LatLng {
    proto::LatLng {
        has_lat: Some(proto::lat_lng::HasLat::Lat(lat)),
        has_lng: Some(proto::lat_lng::HasLng::Lng(lng)),
    }
}

/// A location correlated to the given path edges.
pub fn location(edges: Vec<proto::PathEdge>) -> proto::Location {
    let ll = edges.first().and_then(|e| e.ll);
    proto::Location {
        ll,
        correlation: Some(proto::Correlation {
            edges,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// The path edge at `percent_along` of directed edge (`k`, `forward`) of `spec`.
pub fn spec_path_edge(
    spec: &GraphSpec,
    k: usize,
    forward: bool,
    percent_along: f64,
) -> proto::PathEdge {
    let e = &spec.edges[k];
    let (a, b) = if forward { (e.a, e.b) } else { (e.b, e.a) };
    path_edge(
        spec.edge_id(k, forward),
        percent_along,
        spec.nodes[a].ll,
        spec.nodes[b].ll,
    )
}

/// A reader over `mjolnir.tile_dir = dir`.
pub fn dir_reader(dir: &std::path::Path) -> GraphReader {
    GraphReader::from_json(&serde_json::json!({"tile_dir": dir.display().to_string()}))
        .expect("tile dir reader")
}

/// A reader without tiles.
pub fn empty_reader() -> GraphReader {
    GraphReader::in_memory([]).expect("in-memory reader")
}

/// `test/data/utrecht_tiles`, built by `xtask fixtures`.
pub fn utrecht_reader() -> GraphReader {
    let dir = std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            std::path::PathBuf::from,
        )
        .join("test/data/utrecht_tiles");
    assert!(dir.is_dir(), "missing fixture {}", dir.display());
    dir_reader(&dir)
}

/// The part of `ParseApi(json, Options::route, api)` these tests use: locations (lat, lon,
/// street, `minimum_reachability`; lon clamped into [-180, 180]), costing and
/// `costing_options`, `date_time` and `reverse_time_tracking`.
pub fn parse_route_request(request: &str) -> proto::Api {
    use proto::options::{Action, DateTimeType, ReverseTimeTracking};
    let doc: serde_json::Value = serde_json::from_str(request).unwrap();
    let costing = doc["costing"].as_str().unwrap();
    let mut options = Options {
        action: Action::Route as i32,
        costing_type: sif::costing_enum_parse(costing).unwrap() as i32,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    sif::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings).unwrap();
    for l in doc["locations"].as_array().unwrap() {
        let mut loc = proto::Location {
            ll: Some(latlng(
                midgard::util::circular_range_clamp(l["lon"].as_f64().unwrap(), -180.0, 180.0)
                    .unwrap(),
                l["lat"].as_f64().unwrap(),
            )),
            ..Default::default()
        };
        if let Some(s) = l["street"].as_str() {
            s.clone_into(&mut loc.street);
        }
        if let Some(r) = l["minimum_reachability"].as_u64() {
            loc.has_minimum_reachability =
                Some(proto::location::HasMinimumReachability::MinimumReachability(r as u32));
        }
        options.locations.push(loc);
    }
    for (i, loc) in options.locations.iter_mut().enumerate() {
        loc.correlation = Some(proto::Correlation {
            original_index: i as u32,
            ..Default::default()
        });
    }
    if let Some(dt) = doc.get("date_time") {
        let ty = dt["type"].as_i64().unwrap();
        let value = dt["value"].as_str().unwrap_or("current").to_string();
        let n = options.locations.len();
        match ty {
            0 => {
                options.date_time_type = DateTimeType::Current as i32;
                options.locations[0].date_time = "current".to_string();
            }
            1 => {
                options.date_time_type = DateTimeType::DepartAt as i32;
                options.locations[0].date_time = value;
            }
            2 => {
                options.date_time_type = DateTimeType::ArriveBy as i32;
                options.locations[n - 1].date_time = value;
            }
            _ => {
                options.date_time_type = DateTimeType::Invariant as i32;
                for l in &mut options.locations {
                    l.date_time.clone_from(&value);
                }
            }
        }
    }
    if doc["reverse_time_tracking"].as_str() == Some("disabled") {
        options.reverse_time_tracking = ReverseTimeTracking::RttDisabled as i32;
    }
    proto::Api {
        options: Some(options),
        ..Default::default()
    }
}

/// `test::make_config(path_prefix, overrides, removes)` of `test/test.cc`: every `%%` of the
/// defaults becomes `path_prefix`, overrides are `put` as ptree strings, removes erase a path.
pub fn test_make_config(path_prefix: &str, overrides: &[(&str, &str)], removes: &[&str]) -> Config {
    let defaults = include_str!("make_config.json").replace("%%", path_prefix);
    let mut pt = Config::from_value(serde_json::from_str(&defaults).expect("defaults")).unwrap();
    for (path, value) in overrides {
        pt.put(path, *value).expect("override");
    }
    let mut root = pt.into_value();
    for remove in removes {
        let parts: Vec<&str> = remove.split('.').collect();
        let mut node = &mut root;
        for (i, part) in parts.iter().enumerate() {
            let serde_json::Value::Object(m) = node else {
                break;
            };
            if i + 1 == parts.len() {
                m.remove(*part);
                break;
            }
            match m.get_mut(*part) {
                Some(child) => node = child,
                None => break,
            }
        }
    }
    Config::from_value(root).unwrap()
}

/// `test::make_config` with the loki_service overrides.
pub fn make_config(actions: &[&str]) -> Config {
    make_config_with(actions, "")
}

/// `make_config` with an MVT cache dir.
pub fn make_config_with(actions: &[&str], mvt_cache_dir: &str) -> Config {
    let actions: Vec<String> = actions.iter().map(|a| format!("\"{a}\"")).collect();
    let json = format!(
        r#"{{
      "mjolnir": {{"tile_dir": "", "concurrency": 1}},
      "additional_data": {{"elevation": ""}},
      "loki": {{
        "actions": [{}],
        "service_defaults": {{
          "heading_tolerance": 60,
          "minimum_reachability": 50,
          "node_snap_tolerance": 5,
          "radius": 0,
          "search_cutoff": 35000,
          "street_side_max_distance": 1000,
          "street_side_tolerance": 5,
          "mvt_min_zoom_road_class": [7, 7, 8, 10, 11, 11, 13, 14],
          "mvt_cache_min_zoom": 11,
          "mvt_cache_dir": "{}"
        }},
        "use_connectivity": true
      }},
      "meili": {{"default": {{"breakage_distance": 2000}}}},
      "service_limits": {{
        "auto": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "bicycle": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "bikeshare": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "auto_pedestrian": {{"max_distance": 500000.0, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "bus": {{"max_distance": 5000000.0, "max_locations": 50, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "centroid": {{"max_distance": 200000.0, "max_locations": 5}},
        "hierarchy_limits": {{"allow_modification": false}},
        "isochrone": {{"max_contours": 4, "max_distance": 25000.0, "max_locations": 1, "max_time_contour": 120, "max_distance_contour": 200}},
        "max_alternates": 2,
        "max_exclude_locations": 0,
        "max_exclude_polygons_length": 10000,
        "min_linear_cost_factor": 1,
        "max_linear_cost_edges": 50000,
        "max_radius": 200,
        "max_reachability": 100,
        "max_timedep_distance": 500000,
        "max_distance_disable_hierarchy_culling": 0,
        "motor_scooter": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "motorcycle": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "multimodal": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 0.0, "max_matrix_location_pairs": 0}},
        "pedestrian": {{"max_distance": 250000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500, "max_multimodal_walking_distance": 10000, "min_multimodal_walking_distance": 1}},
        "skadi": {{"max_shape": 100, "min_resample": 10.0}},
        "status": {{"allow_verbose": true}},
        "tile": {{"allow_verbose": true}},
        "taxi": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "trace": {{"max_alternates": 3, "max_alternates_shape": 100, "max_distance": 200000.0, "max_gps_accuracy": 100.0, "max_search_radius": 100.0, "max_shape": 16000}},
        "transit": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "truck": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}}
      }}
    }}"#,
        actions.join(","),
        mvt_cache_dir
    );
    Config::from_file_or_inline(&json).expect("config")
}

pub const ALL_ACTIONS: [&str; 13] = [
    "locate",
    "route",
    "height",
    "sources_to_targets",
    "optimized_route",
    "isochrone",
    "trace_route",
    "trace_attributes",
    "transit_available",
    "expansion",
    "centroid",
    "status",
    "tile",
];

/// Creates the test costing for any type, at the travel mode of the costing.
pub struct TestFactory;

impl CostingFactory for TestFactory {
    fn create_mode_costing(&self, options: &Options) -> Result<(ModeCosting, TravelMode), String> {
        let mode = match CostingType::try_from(options.costing_type) {
            Ok(CostingType::Pedestrian) => TravelMode::Pedestrian,
            Ok(CostingType::Bicycle) => TravelMode::Bicycle,
            Ok(CostingType::Transit) => TravelMode::PublicTransit,
            Ok(_) => TravelMode::Drive,
            Err(_) => return Err("No costing method found".to_string()),
        };
        let mut mc: ModeCosting = Default::default();
        mc[mode.0 as usize] = Some(self.create(CostingType::Auto)?);
        if options.costing_type == CostingType::AutoPedestrian as i32 {
            mc[TravelMode::Pedestrian.0 as usize] = Some(self.create(CostingType::Pedestrian)?);
        }
        Ok((mc, mode))
    }

    fn create(&self, _costing: CostingType) -> Result<CostPtr, String> {
        Ok(TestCost::ptr(u32::from(baldr::K_ALL_ACCESS)))
    }
}

/// `SimpleCost` of `test/matrix.cc`: edge cost `{length / 10, length}`, transitions `{5, 5}`,
/// no u-turns, a* factor 0.1.
pub struct SimpleCost {
    base: DynamicCostBase,
}

impl SimpleCost {
    pub fn ptr() -> CostPtr {
        let costing = Costing {
            r#type: CostingType::Auto as i32,
            ..Default::default()
        };
        let evaluator: Arc<dyn baldr::ConditionalEvaluator> =
            Arc::new(baldr::TzConditionalEvaluator);
        Arc::new(Self {
            base: DynamicCostBase::new(
                &costing,
                TravelMode::Drive,
                u32::from(baldr::K_AUTO_ACCESS),
                false,
                evaluator,
            ),
        })
    }
}

impl DynamicCost for SimpleCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn allowed(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        _tile: &GraphTile,
        edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        !(!self.is_accessible(edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || (pred.restrictions() & (1 << edge.localedgeidx())) != 0
            || edge.surface() == baldr::Surface::Impassable
            || self.base.is_user_avoid_edge(edgeid)
            || (!self.base.allow_destination_only && !pred.destonly() && edge.destonly()))
    }
    fn allowed_reverse(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        opp_edge: &DirectedEdge,
        _tile: &GraphTile,
        opp_edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        !(!self.is_accessible(opp_edge)
            || (!pred.deadend() && pred.opp_local_idx() == edge.localedgeidx())
            || (opp_edge.restrictions() & (1 << pred.opp_local_idx())) != 0
            || opp_edge.surface() == baldr::Surface::Impassable
            || self.base.is_user_avoid_edge(opp_edgeid)
            || (!self.base.allow_destination_only && !pred.destonly() && opp_edge.destonly()))
    }
    fn edge_cost_transit(
        &self,
        _edge: &DirectedEdge,
        _departure: Option<&baldr::TransitDeparture>,
        _curr_time: u32,
    ) -> sif::Result<Cost> {
        Err(sif::Error::Runtime(
            "We shouldnt be testing transit edges".into(),
        ))
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        _edgeid: GraphId,
        _tile: &GraphTile,
        _time_info: &baldr::TimeInfo,
        _flow_sources: &mut u8,
    ) -> Cost {
        let sec = edge.length() as f32;
        Cost::new(sec / 10.0, sec)
    }
    fn transition_cost(
        &self,
        _edge: &DirectedEdge,
        _node: &NodeInfo,
        _pred: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn baldr::LimitedGraphReader,
        _edge_destonly: bool,
    ) -> Cost {
        Cost::new(5.0, 5.0)
    }
    fn transition_cost_reverse(
        &self,
        _idx: u32,
        _node: &NodeInfo,
        _opp_edge: &DirectedEdge,
        _opp_pred_edge: &DirectedEdge,
        _pred_label: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn baldr::LimitedGraphReader,
        _has_measured_speed: bool,
        _internal_turn: sif::InternalTurn,
        _opp_edge_destonly: bool,
    ) -> Cost {
        Cost::new(5.0, 5.0)
    }
    fn a_star_cost_factor(&self) -> f32 {
        0.1
    }
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        _tile: &GraphTile,
        _edgeid: GraphId,
        _mask: u16,
    ) -> bool {
        let access_mask = if self.base.ignore_access {
            u32::from(baldr::K_ALL_ACCESS)
        } else {
            self.base.access_mask
        };
        let accessible = (edge.forwardaccess() & access_mask) != 0
            || (self.base.ignore_oneways && (edge.reverseaccess() & access_mask) != 0);
        !edge.is_shortcut() && accessible
    }
}
