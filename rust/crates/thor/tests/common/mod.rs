//! Synthetic multi-tile graphs: nodes and undirected edges are declared per graph, both
//! directions are generated with consistent `opp_index`, `leaves_tile`, edge info (shape and
//! one name) and optional predicted speeds, then serialized as real tiles.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::float_cmp
)]
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::graph_tile_header::VALHALLA_VERSION;
use baldr::predicted_speeds::{K_BUCKETS_PER_WEEK, compress_speed_buckets};
use baldr::{
    AccessRestriction, ComplexRestriction, DirectedEdge, EdgeInfoInner, GraphId, GraphTile,
    GraphTileHeader, NameInfo, NodeInfo, NodeTransition, TileHierarchy,
};
use midgard::PointLL;

pub type EdgeFn = fn(&mut DirectedEdge, bool);

pub struct NodeSpec {
    pub tile: GraphId,
    pub ll: PointLL,
    pub density: u32,
    pub timezone: u32,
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
    pub length: u32,
    /// sets attributes; the flag is true for the a -> b direction
    pub attrs: EdgeFn,
    /// generate b -> a too
    pub both: bool,
    /// a constant predicted speed (kph) for both directions
    pub predicted: Option<f32>,
}

pub fn plain(_: &mut DirectedEdge, _: bool) {}

pub fn drivable(de: &mut DirectedEdge, _: bool) {
    de.set_forwardaccess(u32::from(baldr::K_ALL_ACCESS));
    de.set_reverseaccess(u32::from(baldr::K_ALL_ACCESS));
    de.set_speed(50);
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

/// One directed edge before serialization.
struct DirEdge {
    from: usize,
    to: usize,
    spec: usize,
    forward_dir: bool,
}

impl GraphSpec {
    pub fn node(&mut self, tile: GraphId, lng: f64, lat: f64) -> usize {
        self.nodes.push(NodeSpec {
            tile: tile.tile_base(),
            ll: PointLL::new(lng, lat),
            density: 0,
            timezone: 0,
            transitions: Vec::new(),
            attrs: None,
        });
        self.nodes.len() - 1
    }

    /// Modifies the directed edge of spec `k` in direction a -> b (`forward`) or back.
    pub fn modify(&mut self, k: usize, forward: bool, f: impl Fn(&mut DirectedEdge) + 'static) {
        self.edge_mods.push(((k, forward), Box::new(f)));
    }

    /// A one-directional edge a -> b.
    pub fn oneway(&mut self, a: usize, b: usize, length: u32, attrs: EdgeFn) -> usize {
        self.edges.push(EdgeSpec {
            a,
            b,
            length,
            attrs,
            both: false,
            predicted: None,
        });
        self.edges.len() - 1
    }

    pub fn edge(&mut self, a: usize, b: usize, length: u32) -> usize {
        self.edge_with(a, b, length, drivable)
    }

    pub fn edge_with(&mut self, a: usize, b: usize, length: u32, attrs: EdgeFn) -> usize {
        self.edges.push(EdgeSpec {
            a,
            b,
            length,
            attrs,
            both: true,
            predicted: None,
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

    /// Serializes every tile.
    pub fn build(&self) -> BTreeMap<GraphId, Vec<u8>> {
        let per = self.outbound();
        let mut tiles: Vec<GraphId> = self.nodes.iter().map(|n| n.tile).collect();
        tiles.sort_unstable();
        tiles.dedup();
        tiles
            .into_iter()
            .map(|t| (t, self.build_tile(t, &per)))
            .collect()
    }

    fn build_tile(&self, tile: GraphId, per: &[Vec<DirEdge>]) -> Vec<u8> {
        let base = TileHierarchy::get_graph_id_bounding_box(&tile)
            .unwrap()
            .minpt();
        let mut nodes = Vec::new();
        let mut transitions = Vec::new();
        let mut edges: Vec<DirectedEdge> = Vec::new();
        let mut edgeinfo: Vec<u8> = Vec::new();
        let mut textlist: Vec<u8> = vec![0];
        let mut predicted: Vec<(usize, [i16; 200])> = Vec::new();
        let mut access: Vec<AccessRestriction> = Vec::new();

        for (n, spec) in self.nodes.iter().enumerate() {
            if spec.tile != tile {
                continue;
            }
            let mut ni = NodeInfo::default();
            ni.set_latlng(base, spec.ll);
            ni.set_edge_index(edges.len() as u32).unwrap();
            ni.set_edge_count(per[n].len() as u32);
            ni.set_density(spec.density);
            ni.set_timezone(spec.timezone).unwrap();
            ni.set_transition_index(transitions.len() as u32);
            ni.set_transition_count(spec.transitions.len() as u32);
            ni.set_access(u32::from(baldr::K_ALL_ACCESS));
            if let Some(f) = spec.attrs {
                f(&mut ni);
            }
            for &t in &spec.transitions {
                let other = self.node_id(t);
                transitions.push(NodeTransition::new(other, other.level() < tile.level()));
            }
            nodes.push(ni);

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
                de.set_length(f64::from(e.length)).unwrap();
                de.set_forward(true);
                de.set_edgeinfo_offset(edgeinfo.len() as u32).unwrap();
                (e.attrs)(&mut de, d.forward_dir);
                for ((k, fwd), f) in &self.edge_mods {
                    if *k == d.spec && *fwd == d.forward_dir {
                        f(&mut de);
                    }
                }
                for ((k, fwd), r) in &self.access {
                    if *k == d.spec && *fwd == d.forward_dir {
                        let mut r = *r;
                        r.set_edgeindex(edges.len() as u32);
                        access.push(r);
                        de.set_access_restriction(de.access_restriction() as u32 | r.modes());
                    }
                }
                if let Some(p) = e.predicted {
                    de.set_has_predicted_speed(true);
                    predicted.push((
                        edges.len(),
                        compress_speed_buckets(&vec![p; K_BUCKETS_PER_WEEK as usize]),
                    ));
                }

                // one edge info per directed edge: its shape and the name "e<spec>"
                let name_offset = textlist.len() as u32;
                textlist.extend_from_slice(format!("e{}", d.spec).as_bytes());
                textlist.push(0);
                let shape = midgard::encoded::encode7_default(&[spec.ll, self.nodes[d.to].ll]);
                let mut inner = EdgeInfoInner::default();
                inner.set_wayid(1000 + d.spec as u32);
                inner.set_name_count(1);
                inner.set_encoded_shape_size(shape.len() as u32);
                edgeinfo.extend_from_slice(bytemuck::bytes_of(&inner));
                edgeinfo.extend_from_slice(bytemuck::bytes_of(&NameInfo::new(
                    name_offset,
                    0,
                    false,
                    false,
                )));
                edgeinfo.extend_from_slice(&shape);
                while !edgeinfo.len().is_multiple_of(4) {
                    edgeinfo.push(0);
                }
                edges.push(de);
            }
        }
        while !textlist.len().is_multiple_of(8) {
            textlist.push(0);
        }
        while !edgeinfo.len().is_multiple_of(8) {
            edgeinfo.push(0);
        }

        let mut h = GraphTileHeader::default();
        h.set_graphid(tile);
        h.set_base_ll(base);
        h.set_version(VALHALLA_VERSION);
        h.set_nodecount(nodes.len() as u32);
        h.set_directededgecount(edges.len() as u32);
        h.set_transitioncount(transitions.len() as u32);
        access.sort_by_key(AccessRestriction::edgeindex);
        h.set_access_restriction_count(access.len() as u32);
        let (cr_fwd, cr_rev) = self.complex_bytes(tile);
        let body_start = 272
            + nodes.len() * 32
            + transitions.len() * 8
            + edges.len() * 48
            + access.len() * 16;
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
        if !predicted.is_empty() {
            h.set_predictedspeeds_offset(lc);
            h.set_predictedspeeds_count(predicted.len() as u32);
            let mut offsets = vec![0u32; edges.len()];
            let mut profiles: Vec<i16> = Vec::new();
            for (k, (edge, coefs)) in predicted.iter().enumerate() {
                offsets[*edge] = (k * 200) as u32;
                profiles.extend_from_slice(coefs);
            }
            tail.extend_from_slice(bytemuck::cast_slice(&offsets));
            tail.extend_from_slice(bytemuck::cast_slice(&profiles));
        }
        let end = lc + tail.len() as u32;
        h.set_end_offset(end);

        let mut buf = bytemuck::bytes_of(&h).to_vec();
        buf.extend_from_slice(bytemuck::cast_slice(&nodes));
        buf.extend_from_slice(bytemuck::cast_slice(&transitions));
        buf.extend_from_slice(bytemuck::cast_slice(&edges));
        buf.extend_from_slice(bytemuck::cast_slice(&access));
        buf.extend_from_slice(&cr_fwd);
        buf.extend_from_slice(&cr_rev);
        buf.extend_from_slice(&edgeinfo);
        buf.extend_from_slice(&textlist);
        buf.extend_from_slice(&tail);
        assert_eq!(buf.len(), end as usize);
        GraphTile::new(tile, bytes::Bytes::from(buf.clone()))
            .expect("synthetic tile must be valid");
        buf
    }
}

impl GraphSpec {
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
pub fn spec_path_edge(spec: &GraphSpec, k: usize, forward: bool, percent_along: f64) -> proto::PathEdge {
    let e = &spec.edges[k];
    let (a, b) = if forward { (e.a, e.b) } else { (e.b, e.a) };
    path_edge(
        spec.edge_id(k, forward),
        percent_along,
        spec.nodes[a].ll,
        spec.nodes[b].ll,
    )
}
