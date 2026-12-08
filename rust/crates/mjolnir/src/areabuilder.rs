//! Port of `src/mjolnir/areabuilder.cc` (`BuildStage::BuildAreas`): routable traversals along the
//! medial axis of pedestrian areas, connected to the footways entering them.
//!
//! The C++ uses GEOS (polygonize, densify, Voronoi diagram, prepared contains/covers, distance,
//! area). There is no pure Rust GEOS, so [`geom`] provides the same operations: a planar graph
//! polygonizer with GEOS `Polygonize_valid` semantics, the GEOS densifier, the Voronoi edges of a
//! Delaunay triangulation (`spade`), and exact segment / point predicates. Vertices of the
//! Voronoi diagram are keyed at millimetre precision like the C++, but circumcentres computed
//! without GEOS' double-double arithmetic can differ in the last bits, so the generated
//! traversals are geometrically equivalent rather than guaranteed bit-identical. Areas are
//! visited in ascending id order; C++ iterates an `unordered_map`, so the synthetic way and node
//! ids it hands out depend on libstdc++ hashing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use baldr::graphconstants::{K_PEDESTRIAN_ACCESS, K_WHEELCHAIR_ACCESS, RoadClass, Use};
use midgard::util::AzimuthalEquidistant;
use midgard::{Point2d, PointLL, Polyline2};

use crate::error::Result;
use crate::osmdata::{OSMData, OSMWayNode};
use crate::osmnode::OSMNode;
use crate::osmway::OSMWay;
use crate::seq::Sequence;
use crate::util::{BuildStats, Counter};

const K_MIN_AREA_SQUARE_METERS: f64 = 100.0;
const K_DENSIFY_TOLERANCE_METERS: f64 = 4.0;
const K_SIMPLIFY_TOLERANCE_METERS: f64 = 1.5;
const K_ENTRANCE_TOLERANCE_METERS: f64 = 0.01;
const K_TRAVERSAL_SPEED_KPH: f32 = 12.0;
const K_ENTRANCE_GROUPING_METERS: f64 = 3.0;

/// GEOS-equivalent planar geometry used by the area builder.
pub mod geom {
    use std::collections::{BTreeMap, HashMap};

    pub type Pt = (f64, f64);

    fn cross(o: Pt, a: Pt, b: Pt) -> f64 {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    }

    fn dist(a: Pt, b: Pt) -> f64 {
        ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
    }

    /// Signed area of a closed ring (first == last), positive when counter-clockwise.
    pub fn signed_area(ring: &[Pt]) -> f64 {
        let mut s = 0.0;
        for w in ring.windows(2) {
            s += w[0].0 * w[1].1 - w[1].0 * w[0].1;
        }
        s / 2.0
    }

    #[derive(Debug, Clone, PartialEq)]
    pub struct Polygon {
        /// Closed rings.
        pub shell: Vec<Pt>,
        pub holes: Vec<Vec<Pt>>,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Location {
        Interior,
        Boundary,
        Exterior,
    }

    fn on_segment(p: Pt, a: Pt, b: Pt) -> bool {
        cross(a, b, p) == 0.0
            && p.0 >= a.0.min(b.0)
            && p.0 <= a.0.max(b.0)
            && p.1 >= a.1.min(b.1)
            && p.1 <= a.1.max(b.1)
    }

    fn ring_location(ring: &[Pt], p: Pt) -> Location {
        let mut inside = false;
        for w in ring.windows(2) {
            let (a, b) = (w[0], w[1]);
            if on_segment(p, a, b) {
                return Location::Boundary;
            }
            if (a.1 > p.1) != (b.1 > p.1) {
                let x = a.0 + (p.1 - a.1) * (b.0 - a.0) / (b.1 - a.1);
                if p.0 < x {
                    inside = !inside;
                }
            }
        }
        if inside {
            Location::Interior
        } else {
            Location::Exterior
        }
    }

    impl Polygon {
        pub fn area(&self) -> f64 {
            signed_area(&self.shell).abs()
                - self.holes.iter().map(|h| signed_area(h).abs()).sum::<f64>()
        }

        fn rings(&self) -> impl Iterator<Item = &Vec<Pt>> {
            std::iter::once(&self.shell).chain(self.holes.iter())
        }

        pub fn locate(&self, p: Pt) -> Location {
            match ring_location(&self.shell, p) {
                Location::Exterior => Location::Exterior,
                Location::Boundary => Location::Boundary,
                Location::Interior => {
                    for h in &self.holes {
                        match ring_location(h, p) {
                            Location::Interior => return Location::Exterior,
                            Location::Boundary => return Location::Boundary,
                            Location::Exterior => {}
                        }
                    }
                    Location::Interior
                }
            }
        }

        /// `GEOSContains(polygon, point)`.
        pub fn contains_point(&self, p: Pt) -> bool {
            self.locate(p) == Location::Interior
        }

        /// Locations along the segment between the points where it meets the boundary.
        fn segment_pieces(&self, a: Pt, b: Pt) -> Vec<Location> {
            let mut ts = vec![0.0, 1.0];
            let d = (b.0 - a.0, b.1 - a.1);
            let len2 = d.0 * d.0 + d.1 * d.1;
            let param = |p: Pt| {
                if len2 == 0.0 {
                    0.0
                } else {
                    ((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / len2
                }
            };
            for ring in self.rings() {
                for w in ring.windows(2) {
                    let (c, e) = (w[0], w[1]);
                    for p in [c, e] {
                        if on_segment(p, a, b) {
                            ts.push(param(p));
                        }
                    }
                    let d1 = cross(a, b, c);
                    let d2 = cross(a, b, e);
                    let d3 = cross(c, e, a);
                    let d4 = cross(c, e, b);
                    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
                        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
                    {
                        let t = d3 / (d3 - d4);
                        ts.push(t);
                    }
                }
            }
            ts.retain(|t| (0.0..=1.0).contains(t));
            ts.sort_by(f64::total_cmp);
            ts.dedup();
            let mut out = vec![self.locate(a), self.locate(b)];
            for w in ts.windows(2) {
                let t = (w[0] + w[1]) / 2.0;
                out.push(self.locate((a.0 + d.0 * t, a.1 + d.1 * t)));
            }
            out
        }

        /// `GEOSPreparedCovers(polygon, segment)`: no point of the segment is outside.
        pub fn covers_segment(&self, a: Pt, b: Pt) -> bool {
            !self.segment_pieces(a, b).contains(&Location::Exterior)
        }

        /// `GEOSPreparedContains(polygon, linestring)`: covered, and not entirely on the boundary.
        pub fn contains_linestring(&self, line: &[Pt]) -> bool {
            let mut interior = false;
            for w in line.windows(2) {
                let pieces = self.segment_pieces(w[0], w[1]);
                if pieces.contains(&Location::Exterior) {
                    return false;
                }
                interior |= pieces.contains(&Location::Interior);
            }
            interior
        }

        /// `GEOSDistance(polygon, point)`.
        pub fn distance_to_point(&self, p: Pt) -> f64 {
            if self.locate(p) != Location::Exterior {
                return 0.0;
            }
            let mut best = f64::MAX;
            for ring in self.rings() {
                for w in ring.windows(2) {
                    best = best.min(point_segment_distance(p, w[0], w[1]));
                }
            }
            best
        }
    }

    fn point_segment_distance(p: Pt, a: Pt, b: Pt) -> f64 {
        let d = (b.0 - a.0, b.1 - a.1);
        let len2 = d.0 * d.0 + d.1 * d.1;
        if len2 == 0.0 {
            return dist(p, a);
        }
        let t = (((p.0 - a.0) * d.0 + (p.1 - a.1) * d.1) / len2).clamp(0.0, 1.0);
        dist(p, (a.0 + t * d.0, a.1 + t * d.1))
    }

    /// GEOS `Densifier`: splits every segment into equal parts no longer than `tolerance`.
    pub fn densify(line: &[Pt], tolerance: f64) -> Vec<Pt> {
        let mut out: Vec<Pt> = Vec::new();
        let push = |p: Pt, out: &mut Vec<Pt>| {
            if out.last() != Some(&p) {
                out.push(p);
            }
        };
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            push(a, &mut out);
            let len = dist(a, b);
            let count = (len / tolerance).ceil() as usize;
            if count > 1 {
                let seg_len = len / count as f64;
                for j in 1..count {
                    let frac = (j as f64 * seg_len) / len;
                    push(
                        (a.0 + frac * (b.0 - a.0), a.1 + frac * (b.1 - a.1)),
                        &mut out,
                    );
                }
            }
        }
        if let Some(&l) = line.last() {
            push(l, &mut out);
        }
        out
    }

    /// The finite edges of the Voronoi diagram of `sites` (GEOS `VoronoiDiagram`, edges only).
    pub fn voronoi_edges(sites: &[Pt]) -> Vec<(Pt, Pt)> {
        use spade::{DelaunayTriangulation, Point2, Triangulation};
        let mut dt: DelaunayTriangulation<Point2<f64>> = DelaunayTriangulation::new();
        let mut uniq: Vec<Pt> = sites.to_vec();
        uniq.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        uniq.dedup();
        for p in uniq {
            // duplicate or degenerate sites are skipped, like the GEOS unique-coordinate pass
            let _ = dt.insert(Point2::new(p.0, p.1));
        }
        let mut out = Vec::new();
        for e in dt.undirected_voronoi_edges() {
            let [v0, v1] = e.vertices();
            if let (
                spade::handles::VoronoiVertex::Inner(f0),
                spade::handles::VoronoiVertex::Inner(f1),
            ) = (v0, v1)
            {
                let (c0, c1) = (f0.circumcenter(), f1.circumcenter());
                if (c0.x, c0.y) != (c1.x, c1.y) {
                    out.push(((c0.x, c0.y), (c1.x, c1.y)));
                }
            }
        }
        out
    }

    /// One input line as an edge of the polygonizer graph.
    struct GEdge {
        pts: Vec<Pt>,
        alive: bool,
    }

    fn key(p: Pt) -> (u64, u64) {
        (p.0.to_bits(), p.1.to_bits())
    }

    /// GEOS `Polygonize_valid`: the polygons formed by the (noded) lines, holes included, without
    /// polygons that only fill a hole of another one.
    pub fn polygonize_valid(lines: &[Vec<Pt>]) -> Vec<Polygon> {
        let mut edges: Vec<GEdge> = lines
            .iter()
            .filter_map(|l| {
                let mut pts = l.clone();
                pts.dedup();
                (pts.len() >= 2).then_some(GEdge { pts, alive: true })
            })
            .collect();
        loop {
            // remove dangles: edges with an endpoint used once
            loop {
                let mut degree: HashMap<(u64, u64), usize> = HashMap::new();
                for e in edges.iter().filter(|e| e.alive) {
                    *degree.entry(key(e.pts[0])).or_default() += 1;
                    *degree
                        .entry(key(*e.pts.last().unwrap_or(&e.pts[0])))
                        .or_default() += 1;
                }
                let mut changed = false;
                for e in edges.iter_mut().filter(|e| e.alive) {
                    let (s, t) = (key(e.pts[0]), key(e.pts[e.pts.len() - 1]));
                    if degree[&s] == 1 || degree[&t] == 1 {
                        e.alive = false;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            let faces = trace_faces(&edges);
            // cut edges have the same face on both sides
            let mut cut = false;
            let mut face_of: HashMap<(usize, bool), usize> = HashMap::new();
            for (fi, f) in faces.iter().enumerate() {
                for &de in &f.1 {
                    face_of.insert(de, fi);
                }
            }
            for (i, e) in edges.iter_mut().enumerate() {
                if e.alive && face_of.get(&(i, true)) == face_of.get(&(i, false)) {
                    e.alive = false;
                    cut = true;
                }
            }
            if !cut {
                return assemble(faces.into_iter().map(|f| f.0).collect());
            }
        }
    }

    /// Faces of the planar graph as closed rings (face on the left) with their directed edges.
    #[allow(clippy::type_complexity)]
    fn trace_faces(edges: &[GEdge]) -> Vec<(Vec<Pt>, Vec<(usize, bool)>)> {
        // directed edge (index, forward) leaving node, with its departure angle
        let mut out: BTreeMap<(u64, u64), Vec<(f64, usize, bool)>> = BTreeMap::new();
        let dir_pts = |i: usize, fwd: bool| -> Vec<Pt> {
            let mut p = edges[i].pts.clone();
            if !fwd {
                p.reverse();
            }
            p
        };
        for (i, e) in edges.iter().enumerate().filter(|(_, e)| e.alive) {
            for fwd in [true, false] {
                let p = dir_pts(i, fwd);
                let ang = (p[1].1 - p[0].1).atan2(p[1].0 - p[0].0);
                let _ = e;
                out.entry(key(p[0])).or_default().push((ang, i, fwd));
            }
        }
        for v in out.values_mut() {
            v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        }
        let mut used: HashMap<(usize, bool), bool> = HashMap::new();
        let mut faces = Vec::new();
        for (i, _) in edges.iter().enumerate().filter(|(_, e)| e.alive) {
            for fwd in [true, false] {
                if used.contains_key(&(i, fwd)) {
                    continue;
                }
                let mut ring: Vec<Pt> = Vec::new();
                let mut des = Vec::new();
                let mut cur = (i, fwd);
                loop {
                    used.insert(cur, true);
                    des.push(cur);
                    let p = dir_pts(cur.0, cur.1);
                    if ring.is_empty() {
                        ring.extend_from_slice(&p);
                    } else {
                        ring.extend_from_slice(&p[1..]);
                    }
                    // arriving at the end node: the reverse direction leaves it
                    let end = key(p[p.len() - 1]);
                    let outs = &out[&end];
                    let back = (cur.0, !cur.1);
                    let pos = outs.iter().position(|o| (o.1, o.2) == back).unwrap_or(0);
                    // next clockwise from the reverse edge keeps the face on the left
                    let next = if pos == 0 {
                        outs[outs.len() - 1]
                    } else {
                        outs[pos - 1]
                    };
                    cur = (next.1, next.2);
                    if cur == (i, fwd) || used.contains_key(&cur) {
                        break;
                    }
                }
                faces.push((ring, des));
            }
        }
        faces
    }

    fn assemble(rings: Vec<Vec<Pt>>) -> Vec<Polygon> {
        let mut shells: Vec<Polygon> = Vec::new();
        let mut holes: Vec<Vec<Pt>> = Vec::new();
        for r in rings {
            if r.len() < 4 {
                continue;
            }
            if signed_area(&r) > 0.0 {
                shells.push(Polygon {
                    shell: r,
                    holes: Vec::new(),
                });
            } else {
                holes.push(r);
            }
        }
        // assign each hole to the smallest shell strictly containing it
        for h in holes {
            let mut best: Option<(usize, f64)> = None;
            for (si, s) in shells.iter().enumerate() {
                let Some(&test) = h
                    .iter()
                    .find(|p| ring_location(&s.shell, **p) != Location::Boundary)
                else {
                    continue;
                };
                if ring_location(&s.shell, test) == Location::Interior {
                    let a = signed_area(&s.shell);
                    if best.is_none_or(|b| a < b.1) {
                        best = Some((si, a));
                    }
                }
            }
            if let Some((si, _)) = best {
                let mut h = h;
                h.reverse();
                shells[si].holes.push(h);
            }
        }
        // even/odd nesting: a shell inside a hole of another shell fills that hole
        let depth: Vec<usize> = shells
            .iter()
            .map(|s| {
                let p = s.shell[0];
                shells
                    .iter()
                    .filter(|o| {
                        !std::ptr::eq(*o, s) && ring_location(&o.shell, p) == Location::Interior
                    })
                    .count()
            })
            .collect();
        shells
            .into_iter()
            .zip(depth)
            .filter_map(|(s, d)| (d % 2 == 0).then_some(s))
            .collect()
    }
}

use geom::{Polygon, Pt};

fn p2(p: Point2d) -> Pt {
    (p.x(), p.y())
}

/// `GenerateMedialAxis`: densify, Voronoi edges inside the polygon, prune the branches toward the
/// corners and stitch the remaining segments into chains.
fn generate_medial_axis(polygon: &Polygon) -> Vec<Vec<Point2d>> {
    let mut sites = geom::densify(&polygon.shell, K_DENSIFY_TOLERANCE_METERS);
    for h in &polygon.holes {
        sites.extend(geom::densify(h, K_DENSIFY_TOLERANCE_METERS));
    }
    let medial: Vec<(Pt, Pt)> = geom::voronoi_edges(&sites)
        .into_iter()
        .filter(|(a, b)| polygon.contains_linestring(&[*a, *b]))
        .collect();

    let vkey = |x: f64, y: f64| ((x * 1000.0).round() as i64, (y * 1000.0).round() as i64);
    let mut vertex_ids: BTreeMap<(i64, i64), usize> = BTreeMap::new();
    let mut coords: Vec<Point2d> = Vec::new();
    let mut segments: Vec<(usize, usize)> = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for (a, b) in medial {
        let (k1, k2) = (vkey(a.0, a.1), vkey(b.0, b.1));
        if k1 == k2 {
            continue;
        }
        let mut id = |k: (i64, i64), p: Pt| -> usize {
            let n = vertex_ids.len();
            *vertex_ids.entry(k).or_insert_with(|| {
                coords.push(Point2d::new(p.0, p.1));
                n
            })
        };
        let v1 = id(k1, a);
        let v2 = id(k2, b);
        if seen.insert((v1.min(v2), v1.max(v2))) {
            segments.push((v1, v2));
        }
    }
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); coords.len()];
    for (s, &(a, b)) in segments.iter().enumerate() {
        incident[a].push(s);
        incident[b].push(s);
    }
    let important = |v: usize| incident[v].len() != 2;
    let mut removed = vec![false; segments.len()];
    for v in 0..incident.len() {
        if incident[v].len() != 1 {
            continue;
        }
        let (mut cv, mut cs) = (v, incident[v][0]);
        loop {
            removed[cs] = true;
            let seg = segments[cs];
            let nv = if seg.0 == cv { seg.1 } else { seg.0 };
            if important(nv) {
                break;
            }
            let Some(&ns) = incident[nv].iter().find(|&&s| s != cs) else {
                break;
            };
            if removed[ns] {
                break;
            }
            cv = nv;
            cs = ns;
        }
    }
    let mut used = vec![false; segments.len()];
    let mut chains: Vec<Vec<Point2d>> = Vec::new();
    let walk = |sv: usize, ss: usize, used: &mut Vec<bool>| -> Vec<Point2d> {
        let mut chain = vec![coords[sv]];
        let (mut cv, mut cs) = (sv, ss);
        loop {
            used[cs] = true;
            let seg = segments[cs];
            let nv = if seg.0 == cv { seg.1 } else { seg.0 };
            chain.push(coords[nv]);
            if important(nv) {
                break;
            }
            let Some(&ns) = incident[nv]
                .iter()
                .find(|&&s| s != cs && !removed[s] && !used[s])
            else {
                break;
            };
            cv = nv;
            cs = ns;
        }
        chain
    };
    #[allow(clippy::needless_range_loop)]
    for v in 0..incident.len() {
        if !important(v) {
            continue;
        }
        for &s in &incident[v] {
            if removed[s] || used[s] {
                continue;
            }
            chains.push(walk(v, s, &mut used));
        }
    }
    for s in 0..segments.len() {
        if removed[s] || used[s] {
            continue;
        }
        chains.push(walk(segments[s].0, s, &mut used));
    }
    chains
}

type TraversalLine = Vec<(u64, PointLL)>;

/// `materialise_traversals`: appends one footway per traversal line to the ways files.
fn materialise_traversals(
    lines: &[TraversalLine],
    entrance_ids: &HashSet<u64>,
    name_index: u32,
    next_way_id: &mut u64,
    ways: &mut Sequence<OSMWay>,
    way_nodes: &mut Sequence<OSMWayNode>,
) -> Result<()> {
    let mut use_count: HashMap<u64, u32> = HashMap::new();
    for line in lines {
        for (id, _) in line {
            *use_count.entry(*id).or_default() += 1;
        }
    }
    for line in lines {
        let way_index = ways.size() as u32;
        for (i, &(node_id, ll)) in line.iter().enumerate() {
            let mut n = OSMNode::new(node_id);
            n.set_latlng(ll.lng(), ll.lat());
            n.set_synthetic(!entrance_ids.contains(&node_id));
            n.set_access(u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS));
            n.set_intersection(i == 0 || i == line.len() - 1 || use_count[&node_id] > 1);
            way_nodes.push_back(OSMWayNode {
                node: n,
                way_index,
                way_shape_node_index: i as u32,
            })?;
        }
        let mut w = OSMWay::new(*next_way_id);
        *next_way_id += 1;
        w.set_node_count(line.len() as u32);
        w.set_road_class(RoadClass::ServiceOther);
        w.set_use(Use::Footway);
        w.set_speed(K_TRAVERSAL_SPEED_KPH);
        w.set_pedestrian_forward(true);
        w.set_pedestrian_backward(true);
        if name_index != 0 {
            w.set_name_index(name_index);
        }
        ways.push_back(w)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct WayVisit {
    way_id: u64,
    position: u32,
}

/// `AreaBuilder::BuildAreas`.
#[allow(clippy::too_many_lines)]
pub fn build_areas(
    _mjolnir_config: &config::Config,
    ways_file: &Path,
    way_nodes_file: &Path,
    osmdata: &mut OSMData,
) -> Result<()> {
    let mut way_to_relation: HashMap<u64, Vec<u64>> = HashMap::new();
    for (relation, member) in osmdata.area_relations.iter() {
        way_to_relation
            .entry(member.way_id)
            .or_default()
            .push(relation);
    }
    let mut ways: Sequence<OSMWay> = Sequence::open(&ways_file.to_string_lossy(), false)?;
    let mut way_nodes: Sequence<OSMWayNode> =
        Sequence::open(&way_nodes_file.to_string_lossy(), false)?;
    let mut skipped_entrances = 0usize;

    let mut area_ways: BTreeMap<u64, Vec<Vec<PointLL>>> = BTreeMap::new();
    let mut area_shared_nodes: HashMap<u64, Vec<(u64, PointLL)>> = HashMap::new();
    let mut area_name_indices: HashMap<u64, u32> = HashMap::new();
    let mut area_way_indices: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut pedestrian_node_ways: HashMap<u64, Vec<WayVisit>> = HashMap::new();
    let mut pedestrian_way_spans: HashMap<u64, (usize, usize)> = HashMap::new();
    let mut area_perimeter_nodes: HashSet<u64> = HashSet::new();

    let total = way_nodes.size();
    let mut cur = 0usize;
    while cur < total {
        let wn = way_nodes.get(cur);
        let way = ways.get(wn.way_index as usize);
        let first = cur;
        let last = first + way.node_count() as usize - wn.way_shape_node_index as usize - 1;
        if way.area() {
            let mut build_shape = |area_key: u64| {
                if way.name_index() != 0 {
                    area_name_indices.insert(area_key, way.name_index());
                }
                area_way_indices
                    .entry(area_key)
                    .or_default()
                    .push(wn.way_index as usize);
                let mut shape = Vec::new();
                for idx in first..=last {
                    let node = way_nodes.get(idx).node;
                    shape.push(node.latlng());
                    if node.intersection() {
                        area_shared_nodes
                            .entry(area_key)
                            .or_default()
                            .push((node.osmid_, node.latlng()));
                        area_perimeter_nodes.insert(node.osmid_);
                    }
                }
                area_ways.entry(area_key).or_default().push(shape);
            };
            match way_to_relation.get(&way.way_id()) {
                None => build_shape(way.way_id()),
                Some(rels) => {
                    for &r in rels {
                        build_shape(r);
                    }
                }
            }
        }
        cur = last + 1;
    }

    cur = 0;
    while cur < total {
        let wn = way_nodes.get(cur);
        let way = ways.get(wn.way_index as usize);
        let first = cur;
        let last = first + way.node_count() as usize - wn.way_shape_node_index as usize - 1;
        if !way.area() && (way.pedestrian_forward() || way.pedestrian_backward()) {
            let mut shares = false;
            for idx in first..=last {
                let node = way_nodes.get(idx).node;
                if node.intersection() && area_perimeter_nodes.contains(&node.osmid_) {
                    shares = true;
                    pedestrian_node_ways
                        .entry(node.osmid_)
                        .or_default()
                        .push(WayVisit {
                            way_id: way.way_id(),
                            position: (idx - first) as u32,
                        });
                }
            }
            if shares {
                pedestrian_way_spans.insert(way.way_id(), (first, last));
            }
        }
        cur = last + 1;
    }

    let mut next_way_id = osmdata.max_way_id + 1;
    let mut next_node_id = osmdata.max_node_id + 1;
    for (&area_id, shapes) in &area_ways {
        if shapes.is_empty() || shapes[0].is_empty() {
            continue;
        }
        let Some(shared) = area_shared_nodes.get(&area_id) else {
            continue;
        };
        let mut entrances: Vec<(u64, PointLL)> = Vec::new();
        let mut seen_entrances = HashSet::new();
        for &(id, ll) in shared {
            if pedestrian_node_ways.contains_key(&id) && seen_entrances.insert(id) {
                entrances.push((id, ll));
            }
        }
        if entrances.is_empty() {
            continue;
        }
        let mut way_hits: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
        for (id, _) in &entrances {
            if let Some(visits) = pedestrian_node_ways.get(id) {
                for v in visits {
                    way_hits.entry(v.way_id).or_default().push(v.position);
                }
            }
        }
        let mut crossing_candidates = Vec::new();
        for (way_id, positions) in &mut way_hits {
            if positions.len() < 2 {
                continue;
            }
            positions.sort_unstable();
            if positions.windows(2).any(|w| w[1] - w[0] > 1) {
                crossing_candidates.push(*way_id);
            }
        }
        let center = shapes[0][0];
        let projection = AzimuthalEquidistant::new(&center);
        let entrances_m: Vec<(u64, Point2d)> = entrances
            .iter()
            .map(|(id, ll)| (*id, projection.project(ll)))
            .collect();
        let lines: Vec<Vec<Pt>> = shapes
            .iter()
            .filter(|s| s.len() >= 2)
            .map(|s| s.iter().map(|ll| p2(projection.project(ll))).collect())
            .collect();
        if lines.is_empty() {
            BuildStats::get().increment(Counter::FailedPedestrianAreas);
            continue;
        }
        let final_polygons = geom::polygonize_valid(&lines);
        if final_polygons.is_empty() {
            BuildStats::get().increment(Counter::FailedPedestrianAreas);
        }
        let mut generated_any = false;
        let mut restore_perimeter = false;
        for poly in &final_polygons {
            if poly.area() < K_MIN_AREA_SQUARE_METERS {
                restore_perimeter = true;
                continue;
            }
            let mut poly_entrances: Vec<(u64, Point2d)> = entrances_m
                .iter()
                .filter(|(_, p)| poly.distance_to_point(p2(*p)) < K_ENTRANCE_TOLERANCE_METERS)
                .copied()
                .collect();
            if poly_entrances.is_empty() {
                continue;
            }
            let mut has_interior_paths = false;
            'cand: for c in &crossing_candidates {
                let Some(&(f, l)) = pedestrian_way_spans.get(c) else {
                    continue;
                };
                for idx in f..=l {
                    let p = projection.project(&way_nodes.get(idx).node.latlng());
                    if poly.contains_point(p2(p)) {
                        has_interior_paths = true;
                        break 'cand;
                    }
                }
            }
            if has_interior_paths {
                continue;
            }
            // group close entrances that see each other, keep the one closest to the centroid
            {
                let gd = K_ENTRANCE_GROUPING_METERS * K_ENTRANCE_GROUPING_METERS;
                let n = poly_entrances.len();
                let mut group_of: Vec<i32> = vec![-1; n];
                let mut num_groups = 0i32;
                for i in 0..n {
                    let mut j = 0;
                    while j < i && group_of[i] == -1 {
                        if poly_entrances[i].1.distance_squared(&poly_entrances[j].1) < gd
                            && poly.covers_segment(p2(poly_entrances[i].1), p2(poly_entrances[j].1))
                        {
                            group_of[i] = group_of[j];
                        }
                        j += 1;
                    }
                    if group_of[i] == -1 {
                        group_of[i] = num_groups;
                        num_groups += 1;
                    }
                }
                if (num_groups as usize) < n {
                    let g = num_groups as usize;
                    let (mut cx, mut cy, mut count) =
                        (vec![0.0f64; g], vec![0.0f64; g], vec![0i32; g]);
                    for i in 0..n {
                        let k = group_of[i] as usize;
                        cx[k] += poly_entrances[i].1.x();
                        cy[k] += poly_entrances[i].1.y();
                        count[k] += 1;
                    }
                    let mut rep = vec![usize::MAX; g];
                    let mut best = vec![f64::MAX; g];
                    for i in 0..n {
                        let k = group_of[i] as usize;
                        let centroid =
                            Point2d::new(cx[k] / f64::from(count[k]), cy[k] / f64::from(count[k]));
                        let d = poly_entrances[i].1.distance_squared(&centroid);
                        if d < best[k] {
                            best[k] = d;
                            rep[k] = i;
                        }
                    }
                    poly_entrances = rep.iter().map(|&r| poly_entrances[r]).collect();
                }
            }
            let mut medial_axis = generate_medial_axis(poly);
            let mut protected_points: HashMap<usize, HashSet<usize>> = HashMap::new();
            let original_chains = medial_axis.len();
            for &(entrance_id, entrance) in &poly_entrances {
                let mut candidates: Vec<(f64, usize, usize)> = Vec::new();
                for (c, chain) in medial_axis.iter().take(original_chains).enumerate() {
                    for (i, p) in chain.iter().enumerate() {
                        candidates.push((p.distance_squared(&entrance), c, i));
                    }
                }
                candidates
                    .sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
                let mut connected = false;
                for &(_, c, i) in &candidates {
                    let target = medial_axis[c][i];
                    if !poly.covers_segment(p2(entrance), p2(target)) {
                        continue;
                    }
                    protected_points.entry(c).or_default().insert(i);
                    medial_axis.push(vec![entrance, target]);
                    connected = true;
                    break;
                }
                if !connected {
                    tracing::debug!(
                        "Area entrance {entrance_id} could not see any medial axis vertex, skipping it"
                    );
                    skipped_entrances += 1;
                }
            }
            for (c, chain) in medial_axis.iter_mut().enumerate() {
                let keep = protected_points.get(&c).cloned().unwrap_or_default();
                Polyline2::<Point2d>::generalize_points(
                    chain,
                    K_SIMPLIFY_TOLERANCE_METERS,
                    &keep,
                    false,
                );
            }
            let rkey = |p: &Point2d| {
                (
                    (p.x() * 1000.0).round() as i64,
                    (p.y() * 1000.0).round() as i64,
                )
            };
            let mut point_ids: BTreeMap<(i64, i64), u64> = BTreeMap::new();
            for (id, p) in &poly_entrances {
                point_ids.entry(rkey(p)).or_insert(*id);
            }
            let mut traversal_lines: Vec<TraversalLine> = Vec::new();
            for chain in &medial_axis {
                if chain.len() < 2 {
                    continue;
                }
                let mut line = Vec::with_capacity(chain.len());
                for p in chain {
                    let id = *point_ids.entry(rkey(p)).or_insert_with(|| {
                        next_node_id += 1;
                        next_node_id - 1
                    });
                    line.push((id, projection.project_inverse(p)));
                }
                traversal_lines.push(line);
            }
            let entrance_ids: HashSet<u64> = poly_entrances.iter().map(|e| e.0).collect();
            let name_index = area_name_indices.get(&area_id).copied().unwrap_or(0);
            materialise_traversals(
                &traversal_lines,
                &entrance_ids,
                name_index,
                &mut next_way_id,
                &mut ways,
                &mut way_nodes,
            )?;
            BuildStats::get().increment_by(
                Counter::CountPedestrianAreaEdges,
                traversal_lines.len() as u32,
            );
            generated_any = true;
        }
        if generated_any {
            BuildStats::get().increment(Counter::CountPedestrianAreas);
        }
        if !generated_any
            && restore_perimeter
            && let Some(indices) = area_way_indices.get(&area_id)
        {
            {
                for &wi in indices {
                    let mut way = ways.get(wi);
                    way.set_area(false);
                    way.set_road_class(RoadClass::ServiceOther);
                    way.set_use(Use::Footway);
                    way.set_speed(K_TRAVERSAL_SPEED_KPH);
                    way.set_pedestrian_forward(true);
                    way.set_pedestrian_backward(true);
                    ways.set(wi, way);
                }
            }
        }
    }
    ways.flush()?;
    way_nodes.flush()?;
    tracing::info!(
        "{skipped_entrances} area entrances were skipped (could not connect to a medial axis vertex)"
    );
    Ok(())
}
