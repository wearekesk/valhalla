//! `tilediff <a> <b>`: per-tile byte equality of two tilesets (directories or tar extracts) and,
//! for differing tiles, the first differing section, struct and field. Also prints a structural
//! summary of both sides (node/edge counts, road class and use histograms, edge length).

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_lines
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use baldr::bitfield::{FieldInfo, field_layout, get_bits};
use baldr::{
    AccessRestriction, Admin, DirectedEdge, DirectedEdgeExt, DiscretizedBoundingCircle, GraphId,
    GraphTile, GraphTileHeader, LaneConnectivity, NodeInfo, NodeTransition, Sign, TransitDeparture,
    TransitRoute, TransitSchedule, TransitStop, TurnLanes,
};

use crate::Result;
use crate::tiles::{load, parse};

struct Section {
    name: &'static str,
    range: std::ops::Range<usize>,
    elem: usize,
    fields: &'static [FieldInfo],
}

fn sections(t: &GraphTile) -> Vec<Section> {
    fn sec<T>(name: &'static str, start: usize, s: &[T], fields: &'static [FieldInfo]) -> Section {
        let b = (s.as_ptr() as usize).saturating_sub(start);
        Section {
            name,
            range: if s.is_empty() {
                0..0
            } else {
                b..b + std::mem::size_of_val(s)
            },
            elem: std::mem::size_of::<T>(),
            fields,
        }
    }
    let start = t.bytes().as_ptr() as usize;
    let raw = |name: &'static str, s: &[u8]| {
        let b = (s.as_ptr() as usize).saturating_sub(start);
        Section {
            name,
            range: if s.is_empty() { 0..0 } else { b..b + s.len() },
            elem: 1,
            fields: &[],
        }
    };
    let mut v = vec![
        Section {
            name: "header",
            range: 0..272,
            elem: 272,
            fields: GraphTileHeader::BITFIELDS,
        },
        sec("nodes", start, t.nodes(), NodeInfo::BITFIELDS),
        sec(
            "transitions",
            start,
            t.transitions(),
            NodeTransition::BITFIELDS,
        ),
        sec(
            "directededges",
            start,
            t.directed_edges(),
            DirectedEdge::BITFIELDS,
        ),
        sec::<DirectedEdgeExt>("directededges_ext", start, t.ext_directed_edges(), &[]),
        sec(
            "access_restrictions",
            start,
            t.access_restrictions(),
            AccessRestriction::BITFIELDS,
        ),
        sec(
            "transit_departures",
            start,
            t.transit_departures(),
            TransitDeparture::BITFIELDS,
        ),
        sec(
            "transit_stops",
            start,
            t.transit_stops(),
            TransitStop::BITFIELDS,
        ),
        sec(
            "transit_routes",
            start,
            t.transit_routes(),
            TransitRoute::BITFIELDS,
        ),
        sec(
            "transit_schedules",
            start,
            t.transit_schedules(),
            TransitSchedule::BITFIELDS,
        ),
        sec("signs", start, t.signs(), Sign::BITFIELDS),
        sec("turnlanes", start, t.turnlanes(), TurnLanes::BITFIELDS),
        sec::<Admin>("admins", start, t.admins(), &[]),
        sec::<GraphId>("edge_bins", start, t.edge_bins(), &[]),
        sec(
            "bounding_circles",
            start,
            t.bounding_circles(),
            DiscretizedBoundingCircle::BITFIELDS,
        ),
        raw(
            "complex_restrictions_forward",
            t.complex_restriction_bytes(true),
        ),
        raw(
            "complex_restrictions_reverse",
            t.complex_restriction_bytes(false),
        ),
        raw("edgeinfo", t.edgeinfo_bytes()),
        raw("textlist", t.textlist()),
        sec(
            "lane_connectivity",
            start,
            t.lane_connectivity(),
            LaneConnectivity::BITFIELDS,
        ),
        sec::<u32>(
            "predicted_speed_offsets",
            start,
            t.predicted_speed_offsets(),
            &[],
        ),
        sec::<i16>(
            "predicted_speed_profiles",
            start,
            t.predicted_speed_profiles(),
            &[],
        ),
    ];
    v.retain(|s| !s.range.is_empty());
    v.sort_by_key(|s| s.range.start);
    v
}

fn field_at(fields: &'static [FieldInfo], byte: usize) -> Option<&'static str> {
    field_layout(fields)
        .into_iter()
        .find_map(|(name, off, size, shift, width)| {
            let lo = off * 8 + shift as usize;
            let hi = lo + width as usize;
            (byte * 8 < hi && (byte + 1) * 8 > lo && byte >= off && byte < off + size)
                .then_some(name)
        })
}

/// Section, element index and field containing byte `off` of tile `t`.
pub fn locate(t: &GraphTile, off: usize) -> String {
    for s in sections(t) {
        if s.range.contains(&off) {
            let rel = off - s.range.start;
            let (idx, within) = (rel / s.elem, rel % s.elem);
            return match field_at(s.fields, within) {
                Some(f) if s.elem > 1 => format!("{}[{idx}].{f}", s.name),
                _ if s.elem > 1 => format!("{}[{idx}] byte {within}", s.name),
                _ => format!("{} byte {rel}", s.name),
            };
        }
    }
    "padding".into()
}

fn read_word(bytes: &[u8], off: usize, size: usize) -> u64 {
    let mut w = [0u8; 8];
    w[..size].copy_from_slice(&bytes[off..off + size]);
    u64::from_le_bytes(w)
}

/// Field-level differences between two equally sized structs.
fn diff_struct(fields: &'static [FieldInfo], a: &[u8], b: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut covered = vec![false; a.len()];
    for (name, off, size, shift, width) in field_layout(fields) {
        covered[off..off + size].fill(true);
        let (x, y) = (
            get_bits(read_word(a, off, size), shift, width),
            get_bits(read_word(b, off, size), shift, width),
        );
        if x != y {
            out.push(format!("{name}: {x} vs {y}"));
        }
    }
    for i in 0..a.len() {
        if !covered[i] && a[i] != b[i] {
            out.push(format!("byte {i}: {} vs {}", a[i], b[i]));
        }
    }
    out
}

fn diff_tile(a: &GraphTile, b: &GraphTile) -> Vec<String> {
    let (sa, sb) = (sections(a), sections(b));
    let (ba, bb) = (a.bytes(), b.bytes());
    let mut out = Vec::new();
    let hd = diff_struct(GraphTileHeader::BITFIELDS, &ba[..272], &bb[..272]);
    if !hd.is_empty() {
        out.push(format!("header: {}", hd.join(", ")));
    }
    let names: BTreeSet<&str> = sa
        .iter()
        .chain(&sb)
        .map(|s| s.name)
        .filter(|n| *n != "header")
        .collect();
    let order: Vec<&str> = sa
        .iter()
        .chain(&sb)
        .map(|s| s.name)
        .filter(|n| names.contains(n))
        .collect();
    let mut seen = BTreeSet::new();
    for name in order {
        if !seen.insert(name) {
            continue;
        }
        let (x, y) = (
            sa.iter().find(|s| s.name == name),
            sb.iter().find(|s| s.name == name),
        );
        let (rx, ry) = (
            x.map_or(&[][..], |s| &ba[s.range.clone()]),
            y.map_or(&[][..], |s| &bb[s.range.clone()]),
        );
        if rx == ry {
            continue;
        }
        let s = x.or(y).expect("section on one side");
        let mut line = format!("{name}: {} vs {} bytes", rx.len(), ry.len());
        if let Some(first) = rx.iter().zip(ry).position(|(p, q)| p != q) {
            let idx = first / s.elem;
            if s.elem > 1 {
                let r = idx * s.elem..(idx + 1) * s.elem;
                let d = diff_struct(s.fields, &rx[r.clone()], &ry[r]);
                let _ = write!(line, "; first difference in [{idx}]: {}", d.join(", "));
            } else {
                let _ = write!(line, "; first difference at byte {first}");
            }
            let ndiff = rx
                .chunks(s.elem)
                .zip(ry.chunks(s.elem))
                .filter(|(p, q)| p != q)
                .count();
            let _ = write!(line, " ({ndiff} differing elements)");
        }
        out.push(line);
    }
    out
}

#[derive(Default)]
struct Summary {
    tiles: usize,
    nodes: usize,
    edges: usize,
    shortcuts: usize,
    length_m: u64,
    class: BTreeMap<u32, usize>,
    uses: BTreeMap<u8, usize>,
    names: usize,
    signs: usize,
    restrictions: usize,
}

fn summarize(t: &GraphTile, s: &mut Summary) {
    s.tiles += 1;
    s.nodes += t.nodes().len();
    s.edges += t.directed_edges().len();
    s.signs += t.signs().len();
    s.restrictions += t.access_restrictions().len();
    for e in t.directed_edges() {
        if e.is_shortcut() {
            s.shortcuts += 1;
            continue;
        }
        s.length_m += u64::from(e.length());
        *s.class.entry(e.classification().0.into()).or_default() += 1;
        *s.uses.entry(e.use_type().0).or_default() += 1;
        if e.forward() {
            s.names += t
                .edgeinfo(e)
                .ok()
                .and_then(|ei| ei.get_names().ok())
                .map_or(0, |v| v.len());
        }
    }
}

fn print_summaries(per_level: &BTreeMap<u32, (Summary, Summary)>) {
    println!("structural summary (a vs b; length, class and use counts exclude shortcuts):");
    for (level, (a, b)) in per_level {
        println!("  level {level}: tiles {} vs {}", a.tiles, b.tiles);
        println!(
            "    nodes {} vs {}, edges {} vs {}, shortcuts {} vs {}",
            a.nodes, b.nodes, a.edges, b.edges, a.shortcuts, b.shortcuts
        );
        println!(
            "    edge length {:.1} km vs {:.1} km",
            a.length_m as f64 / 1000.0,
            b.length_m as f64 / 1000.0
        );
        println!(
            "    names (forward edges) {} vs {}, signs {} vs {}, access restrictions {} vs {}",
            a.names, b.names, a.signs, b.signs, a.restrictions, b.restrictions
        );
        let keys: BTreeSet<u32> = a.class.keys().chain(b.class.keys()).copied().collect();
        let row: Vec<String> = keys
            .iter()
            .map(|k| {
                format!(
                    "{k}:{}/{}",
                    a.class.get(k).unwrap_or(&0),
                    b.class.get(k).unwrap_or(&0)
                )
            })
            .collect();
        println!("    road class a/b {}", row.join(" "));
        let keys: BTreeSet<u8> = a.uses.keys().chain(b.uses.keys()).copied().collect();
        let row: Vec<String> = keys
            .iter()
            .map(|k| {
                format!(
                    "{k}:{}/{}",
                    a.uses.get(k).unwrap_or(&0),
                    b.uses.get(k).unwrap_or(&0)
                )
            })
            .collect();
        println!("    use a/b {}", row.join(" "));
    }
}

pub fn run(args: &[String]) -> Result<()> {
    if args.first().is_some_and(|a| a == "--edges") {
        return run_edges(&args[1..]);
    }
    let [a, b] = args else {
        return Err("usage: cargo xtask tilediff <a: tile_dir|tar> <b: tile_dir|tar>".into());
    };
    let (ra, rb) = (load(Path::new(a))?, load(Path::new(b))?);
    let ids: BTreeSet<GraphId> = ra.keys().chain(rb.keys()).copied().collect();
    let (mut same, mut differ, mut only_a, mut only_b) = (0, 0, 0, 0);
    let mut per_level: BTreeMap<u32, (Summary, Summary)> = BTreeMap::new();
    for id in ids {
        let (x, y) = (ra.get(&id), rb.get(&id));
        let tx = x.map(|r| parse(id, r)).transpose()?;
        let ty = y.map(|r| parse(id, r)).transpose()?;
        let lv = per_level.entry(id.level()).or_default();
        if let Some(t) = &tx {
            summarize(t, &mut lv.0);
        }
        if let Some(t) = &ty {
            summarize(t, &mut lv.1);
        }
        match (x, y, tx, ty) {
            (Some(x), Some(y), Some(tx), Some(ty)) => {
                if x.bytes == y.bytes {
                    same += 1;
                    println!("{id}: identical");
                } else {
                    differ += 1;
                    let first = x
                        .bytes
                        .iter()
                        .zip(&y.bytes)
                        .position(|(p, q)| p != q)
                        .unwrap_or(x.bytes.len().min(y.bytes.len()));
                    println!(
                        "{id}: differs ({} vs {} bytes), first at byte {first} ({})",
                        x.bytes.len(),
                        y.bytes.len(),
                        locate(&tx, first)
                    );
                    for line in diff_tile(&tx, &ty) {
                        println!("    {line}");
                    }
                }
            }
            (Some(_), None, ..) => {
                only_a += 1;
                println!("{id}: only in a");
            }
            _ => {
                only_b += 1;
                println!("{id}: only in b");
            }
        }
    }
    print_summaries(&per_level);
    println!("{same} identical, {differ} differing, {only_a} only in a, {only_b} only in b");
    Ok(())
}

type EdgeKey = (u32, u64, (i64, i64), (i64, i64), u32, bool);

struct EdgeRec {
    edge: DirectedEdge,
    node: NodeInfo,
    /// Way id and length of every edge leaving the start node, in tile order.
    layout: Vec<(u64, u32)>,
    names: Vec<String>,
    tags: usize,
    speed_limit: u32,
    id: GraphId,
}

fn fixed(p: midgard::PointLL) -> (i64, i64) {
    (
        (p.lat() * 1e6).round() as i64,
        (p.lng() * 1e6).round() as i64,
    )
}

/// Every edge keyed by level, way id, start and end point, length and shortcut flag. Keys that
/// occur more than once are dropped since they cannot be matched unambiguously.
fn edge_index(tiles: &BTreeMap<GraphId, GraphTile>) -> BTreeMap<EdgeKey, EdgeRec> {
    let mut out: BTreeMap<EdgeKey, Option<EdgeRec>> = BTreeMap::new();
    for (tid, t) in tiles {
        for (i, n) in t.nodes().iter().enumerate() {
            let Ok(edges) = t.node_edges(i) else { continue };
            let layout: Vec<(u64, u32)> = edges
                .iter()
                .map(|e| (t.edgeinfo(e).map_or(0, |ei| ei.wayid()), e.length()))
                .collect();
            for (k, e) in edges.iter().enumerate() {
                let Ok(ei) = t.edgeinfo(e) else { continue };
                let Ok(shape) = ei.shape() else { continue };
                if shape.len() < 2 {
                    continue;
                }
                let (first, last) = if e.forward() {
                    (shape[0], shape[shape.len() - 1])
                } else {
                    (shape[shape.len() - 1], shape[0])
                };
                let key = (
                    tid.level(),
                    ei.wayid(),
                    fixed(first),
                    fixed(last),
                    e.length(),
                    e.is_shortcut(),
                );
                let rec = EdgeRec {
                    edge: *e,
                    node: *n,
                    layout: layout.clone(),
                    names: ei.get_names().unwrap_or_default(),
                    tags: ei.get_tags().map_or(0, |v| v.len()),
                    speed_limit: ei.speed_limit(),
                    id: GraphId::new(tid.tileid(), tid.level(), n.edge_index() + k as u32),
                };
                out.entry(key)
                    .and_modify(|v| *v = None)
                    .or_insert(Some(rec));
            }
        }
    }
    out.into_iter()
        .filter_map(|(k, v)| v.map(|r| (k, r)))
        .collect()
}

fn bitfield_values(fields: &'static [FieldInfo], bytes: &[u8]) -> Vec<(&'static str, u64)> {
    field_layout(fields)
        .into_iter()
        .map(|(name, off, size, shift, width)| {
            (name, get_bits(read_word(bytes, off, size), shift, width))
        })
        .collect()
}

/// Fields holding tile-local ids, indices or positions, which differ whenever the data around
/// them does.
const ID_FIELDS: &[&str] = &[
    "endnode_bits",
    "opp_index",
    "edgeinfo_offset",
    "localedgeidx",
    "opp_local_idx",
    "edge_index",
    "transition_index",
    "lat_offset",
    "lat_offset7",
    "lon_offset",
    "lon_offset7",
    "admin_index",
];

/// `tilediff --edges <a> <b>`: matches edges of two tilesets by way id and geometry and counts,
/// per field, how many matched edges disagree. Fields that depend on neighbouring edges are also
/// counted separately for edges whose start node has the same edges in the same order.
pub fn run_edges(args: &[String]) -> Result<()> {
    let [a, b] = args else {
        return Err("usage: cargo xtask tilediff --edges <a> <b>".into());
    };
    let parse_all = |p: &str| -> Result<BTreeMap<GraphId, GraphTile>> {
        load(Path::new(p))?
            .iter()
            .map(|(id, r)| parse(*id, r).map(|t| (*id, t)))
            .collect()
    };
    let (ta, tb) = (parse_all(a)?, parse_all(b)?);
    let (ea, eb) = (edge_index(&ta), edge_index(&tb));
    let matched: Vec<(u64, &EdgeRec, &EdgeRec)> = ea
        .iter()
        .filter_map(|(k, x)| eb.get(k).map(|y| (k.1, x, y)))
        .collect();
    println!(
        "edges keyed: a {}, b {}, matched {}",
        ea.len(),
        eb.len(),
        matched.len()
    );
    let mut fields: BTreeMap<String, (usize, usize, Vec<String>)> = BTreeMap::new();
    let mut note = |name: String, stable: bool, ex: String| {
        let e = fields.entry(name).or_default();
        e.0 += 1;
        if stable {
            e.1 += 1;
            if e.2.len() < 4 {
                e.2.push(ex);
            }
        }
    };
    for (way, x, y) in &matched {
        let stable = x.layout == y.layout;
        let ex = |v1: &dyn std::fmt::Debug, v2: &dyn std::fmt::Debug| {
            format!("{} / {} (way {way}): {v1:?} vs {v2:?}", x.id, y.id)
        };
        let ve = bitfield_values(DirectedEdge::BITFIELDS, bytemuck::bytes_of(&x.edge));
        let we = bitfield_values(DirectedEdge::BITFIELDS, bytemuck::bytes_of(&y.edge));
        for ((n, v), (_, w)) in ve.iter().zip(&we) {
            if v != w && !ID_FIELDS.contains(n) {
                let kind = if x.edge.is_shortcut() {
                    "shortcut"
                } else {
                    "edge"
                };
                note(format!("L{} {kind}.{n}", x.id.level()), stable, ex(v, w));
            }
        }
        let vn = bitfield_values(NodeInfo::BITFIELDS, bytemuck::bytes_of(&x.node));
        let wn = bitfield_values(NodeInfo::BITFIELDS, bytemuck::bytes_of(&y.node));
        for ((n, v), (_, w)) in vn.iter().zip(&wn) {
            if v != w && !ID_FIELDS.contains(n) {
                note(format!("startnode.{n}"), stable, ex(v, w));
            }
        }
        if x.names != y.names {
            note("edgeinfo.names".into(), stable, ex(&x.names, &y.names));
        }
        if x.tags != y.tags {
            note(
                "edgeinfo.tagged_value_count".into(),
                stable,
                ex(&x.tags, &y.tags),
            );
        }
        if x.speed_limit != y.speed_limit {
            note(
                "edgeinfo.speed_limit".into(),
                stable,
                ex(&x.speed_limit, &y.speed_limit),
            );
        }
    }
    println!("field mismatches over matched edges (all / with the same start-node edge layout):");
    for (name, (n, stable, examples)) in &fields {
        println!("  {name}: {n} / {stable}");
        for e in examples {
            println!("      {e}");
        }
    }
    Ok(())
}
