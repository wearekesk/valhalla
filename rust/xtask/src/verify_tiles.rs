//! `verify-tiles <dir|tar>`: parses every tile with baldr, checks structural invariants (within
//! and across tiles), and byte round-trips each tile through mjolnir's `GraphTileBuilder`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::many_single_char_names,
    clippy::similar_names,
    clippy::too_many_lines
)]

use std::collections::BTreeMap;
use std::path::Path;

use baldr::graph_tile_header::K_BIN_COUNT;
use baldr::predicted_speeds::K_COEFFICIENT_COUNT;
use baldr::{DiscretizedBoundingCircle, GraphId, GraphTile, TileHierarchy, Use};
use mjolnir::graphtilebuilder::{GraphTileBuilder, empty_bins, tile_path};
use mjolnir::util::shapes_match;

use crate::Result;
use crate::tiles::{RawTile, load, parse};

const HEADER_SIZE: usize = 272;
const SHOW: usize = 5;

#[derive(Default)]
struct Failures(BTreeMap<&'static str, (usize, Vec<String>)>);

impl Failures {
    fn add(&mut self, kind: &'static str, detail: String) {
        let e = self.0.entry(kind).or_default();
        e.0 += 1;
        if e.1.len() < SHOW {
            e.1.push(detail);
        }
    }
    fn total(&self) -> usize {
        self.0.values().map(|v| v.0).sum()
    }
}

#[derive(Default)]
struct Stats {
    nodes: usize,
    edges: usize,
    shortcuts: usize,
    opp_checked: usize,
    opp_cross_tile: usize,
    opp_missing_tile: usize,
    names: usize,
    signs: usize,
    admins: usize,
    bins: usize,
    complex: usize,
    predicted_edges: usize,
}

fn tile_bbox(id: GraphId) -> Option<(f64, f64, f64, f64, f64)> {
    let tiling = TileHierarchy::get_tiling(id.level() as u8).ok()?;
    let base = tiling.base(id.tileid().cast_signed());
    let size = f64::from(tiling.tile_size());
    Some((
        base.lng(),
        base.lat(),
        base.lng() + size,
        base.lat() + size,
        size,
    ))
}

fn text_ok(tile: &GraphTile, offset: u32) -> bool {
    (offset as usize) < tile.textlist().len()
}

#[allow(clippy::too_many_lines)]
fn check_tile(
    id: GraphId,
    raw: &RawTile,
    tile: &GraphTile,
    all: &BTreeMap<GraphId, GraphTile>,
    f: &mut Failures,
    s: &mut Stats,
) {
    let src = &raw.source;
    let h = tile.header();
    if h.graphid() != id {
        f.add(
            "header graphid",
            format!("{src}: header {} vs path {id}", h.graphid()),
        );
    }
    if h.end_offset() as usize != raw.bytes.len() {
        f.add(
            "end_offset",
            format!("{src}: {} vs {}", h.end_offset(), raw.bytes.len()),
        );
    }
    let Some((minx, miny, maxx, maxy, size)) = tile_bbox(id) else {
        f.add("level", format!("{src}: unknown level {}", id.level()));
        return;
    };
    if (tile.base_ll().lng() - minx).abs() > 1e-5 || (tile.base_ll().lat() - miny).abs() > 1e-5 {
        f.add(
            "base_ll",
            format!("{src}: {:?} vs ({minx},{miny})", tile.base_ll()),
        );
    }
    let (nodes, edges) = (tile.nodes(), tile.directed_edges());
    s.nodes += nodes.len();
    s.edges += edges.len();
    s.admins += tile.admins().len();
    s.signs += tile.signs().len();

    let mut next_edge = 0u32;
    for (i, n) in nodes.iter().enumerate() {
        if n.edge_index() != next_edge {
            f.add(
                "node edge ranges contiguous",
                format!(
                    "{src} node {i}: edge_index {} expected {next_edge}",
                    n.edge_index()
                ),
            );
        }
        next_edge = n.edge_index() + n.edge_count();
        if next_edge as usize > edges.len() {
            f.add("node edge range in bounds", format!("{src} node {i}"));
        }
        let ll = n.latlng(tile.base_ll());
        if ll.lng() < minx - 1e-6
            || ll.lng() > maxx + 1e-6
            || ll.lat() < miny - 1e-6
            || ll.lat() > maxy + 1e-6
        {
            f.add("node inside tile", format!("{src} node {i}: {ll:?}"));
        }
        match tile.node_transitions(n) {
            Ok(ts) => {
                for t in ts {
                    let e = t.endnode();
                    let ok = all
                        .get(&e.tile_base())
                        .is_none_or(|o| (e.id() as usize) < o.nodes().len());
                    if !ok || e.level() == id.level() {
                        f.add("node transition target", format!("{src} node {i}: {e}"));
                    }
                }
            }
            Err(e) => f.add("node transitions in bounds", format!("{src} node {i}: {e}")),
        }
        if n.admin_index() as usize >= tile.admins().len().max(1) {
            f.add(
                "node admin index",
                format!("{src} node {i}: {}", n.admin_index()),
            );
        }
    }
    if next_edge as usize != edges.len() {
        f.add(
            "node edges cover all edges",
            format!("{src}: {next_edge} vs {}", edges.len()),
        );
    }

    for (i, n) in nodes.iter().enumerate() {
        let node_id = GraphId::new(id.tileid(), id.level(), i as u32);
        let node_ll = n.latlng(tile.base_ll());
        let Ok(node_edges) = tile.node_edges(i) else {
            continue;
        };
        for (k, e) in node_edges.iter().enumerate() {
            let idx = n.edge_index() as usize + k;
            let at = || format!("{src} edge {idx}");
            if e.is_shortcut() {
                s.shortcuts += 1;
            }
            if e.has_predicted_speed() {
                s.predicted_edges += 1;
            }
            let end = e.endnode();
            if !end.is_valid() || TileHierarchy::get_tiling(end.level() as u8).is_err() {
                f.add("endnode valid", format!("{}: {end}", at()));
                continue;
            }
            match tile.edgeinfo(e) {
                Err(err) => f.add("edgeinfo parses", format!("{}: {err}", at())),
                Ok(ei) => {
                    match ei.get_names() {
                        Ok(v) => s.names += v.len(),
                        Err(err) => f.add("edge names decode", format!("{}: {err}", at())),
                    }
                    if let Err(err) = ei.get_tags() {
                        f.add("edge tagged values decode", format!("{}: {err}", at()));
                    }
                    match ei.shape() {
                        Err(err) => f.add("shape decodes", format!("{}: {err}", at())),
                        Ok(shape) if shape.len() < 2 => f.add("shape has 2+ points", at()),
                        Ok(shape) => {
                            let out = shape.iter().any(|p| {
                                p.lng() < minx - size
                                    || p.lng() > maxx + size
                                    || p.lat() < miny - size
                                    || p.lat() > maxy + size
                            });
                            if out {
                                f.add("shape near tile", at());
                            }
                            let first = if e.forward() {
                                shape[0]
                            } else {
                                shape[shape.len() - 1]
                            };
                            let last = if e.forward() {
                                shape[shape.len() - 1]
                            } else {
                                shape[0]
                            };
                            let close = |a: midgard::PointLL, b: midgard::PointLL| {
                                (a.lng() - b.lng()).abs() < 2e-6 && (a.lat() - b.lat()).abs() < 2e-6
                            };
                            if !close(first, node_ll) {
                                f.add(
                                    "shape starts at node",
                                    format!("{}: {first:?} vs {node_ll:?}", at()),
                                );
                            }
                            if let Some(end_ll) =
                                all.get(&end.tile_base()).and_then(|t| t.node_ll(end).ok())
                                && !close(last, end_ll)
                            {
                                f.add(
                                    "shape ends at endnode",
                                    format!("{}: {last:?} vs {end_ll:?}", at()),
                                );
                            }
                        }
                    }
                }
            }

            let Some(et) = all.get(&end.tile_base()) else {
                s.opp_missing_tile += 1;
                continue;
            };
            let Ok(end_node) = et.node_by_id(end) else {
                f.add("endnode in range", format!("{}: {end}", at()));
                continue;
            };
            if end.tile_base() != id {
                s.opp_cross_tile += 1;
            }
            s.opp_checked += 1;
            // HierarchyBuilder: edge density is the mean of its end nodes' densities
            if !e.is_shortcut()
                && e.use_type() != Use::TransitConnection
                && e.density() != u32::midpoint(n.density(), end_node.density())
            {
                f.add(
                    "edge density is the mean of its node densities",
                    format!(
                        "{}: {} vs nodes {} and {}",
                        at(),
                        e.density(),
                        n.density(),
                        end_node.density()
                    ),
                );
            }
            if e.opp_index() >= end_node.edge_count() {
                f.add(
                    "opp_index in range",
                    format!("{}: {} >= {}", at(), e.opp_index(), end_node.edge_count()),
                );
                continue;
            }
            let opp = &et.directed_edges()[(end_node.edge_index() + e.opp_index()) as usize];
            if opp.endnode() != node_id {
                f.add(
                    "opp edge ends at start node",
                    format!("{}: opp ends at {} not {node_id}", at(), opp.endnode()),
                );
            } else if opp.opp_index() as usize != k {
                f.add(
                    "opp_index round-trips",
                    format!("{}: opp.opp_index {} vs {k}", at(), opp.opp_index()),
                );
            }
            if opp.length() != e.length() || opp.is_shortcut() != e.is_shortcut() {
                f.add("opp edge mirrors edge", at());
            }
            // GraphValidator's match: same way and either the same edge info record or the same
            // (possibly reversed) shape; shortcuts only compare shapes.
            if e.use_type() != Use::TransitConnection && !e.is_transit_line() {
                let (ei, oi) = (tile.edgeinfo(e), et.edgeinfo(opp));
                let ok = match (&ei, &oi) {
                    (Ok(a), Ok(b)) => {
                        let same_record =
                            end.tile_base() == id && opp.edgeinfo_offset() == e.edgeinfo_offset();
                        let same_shape = matches!((a.shape(), b.shape()), (Ok(x), Ok(y)) if shapes_match(&x, &y));
                        (e.is_shortcut() || a.wayid() == b.wayid())
                            && (same_shape || (!e.is_shortcut() && same_record))
                    }
                    _ => false,
                };
                if !ok {
                    f.add("opp edge has the same way and shape", at());
                }
            }
        }
    }

    for (i, ar) in tile.access_restrictions().iter().enumerate() {
        if ar.edgeindex() as usize >= edges.len() {
            f.add("access restriction edge index", format!("{src} #{i}"));
        }
    }
    for (i, sg) in tile.signs().iter().enumerate() {
        if !text_ok(tile, sg.text_offset()) {
            f.add(
                "sign text offset",
                format!("{src} #{i}: {}", sg.text_offset()),
            );
        }
        if sg.index() as usize >= edges.len().max(nodes.len()) {
            f.add("sign index", format!("{src} #{i}: {}", sg.index()));
        }
    }
    for (i, tl) in tile.turnlanes().iter().enumerate() {
        if !text_ok(tile, tl.text_offset()) || tl.edgeindex() as usize >= edges.len() {
            f.add("turn lanes offsets", format!("{src} #{i}"));
        }
    }
    for (i, a) in tile.admins().iter().enumerate() {
        if !text_ok(tile, a.country_offset()) || !text_ok(tile, a.state_offset()) {
            f.add("admin text offsets", format!("{src} #{i}"));
        } else if let Err(e) = tile.admininfo(i) {
            f.add("admin info", format!("{src} #{i}: {e}"));
        }
    }
    for (i, lc) in tile.lane_connectivity().iter().enumerate() {
        if lc.to() as usize >= edges.len() {
            f.add("lane connectivity edge", format!("{src} #{i}: {}", lc.to()));
        }
    }
    for st in tile.transit_stops() {
        if !text_ok(tile, st.name_offset()) {
            f.add("transit stop text offset", src.clone());
        }
    }

    for forward in [true, false] {
        let bytes = tile.complex_restriction_bytes(forward);
        let mut off = 0;
        while off < bytes.len() {
            let Some(r) = baldr::ComplexRestrictionRef::parse(&bytes[off..]) else {
                f.add(
                    "complex restrictions parse",
                    format!("{src} forward={forward} at {off}"),
                );
                break;
            };
            s.complex += 1;
            for gid in [r.from_graphid(), r.to_graphid()]
                .into_iter()
                .chain(r.vias())
            {
                let ok = all
                    .get(&gid.tile_base())
                    .is_none_or(|t| (gid.id() as usize) < t.directed_edges().len());
                if !gid.is_valid() || !ok {
                    f.add("complex restriction edge ids", format!("{src}: {gid}"));
                }
            }
            off += r.size_of();
        }
    }

    let mut total = 0usize;
    for b in 0..K_BIN_COUNT {
        match tile.get_bin(b) {
            Err(e) => f.add("edge bins in bounds", format!("{src} bin {b}: {e}")),
            Ok(bin) => {
                total += bin.len();
                for gid in bin {
                    let ok = all
                        .get(&gid.tile_base())
                        .is_none_or(|t| (gid.id() as usize) < t.directed_edges().len());
                    if !gid.is_valid() || !ok {
                        f.add("edge bin ids", format!("{src} bin {b}: {gid}"));
                    }
                }
                if h.has_bounding_circles()
                    && tile.get_bounding_circles(b).map(<[_]>::len).ok() != Some(bin.len())
                {
                    f.add("bounding circles per bin", format!("{src} bin {b}"));
                }
            }
        }
    }
    s.bins += total;

    if h.predictedspeeds_count() > 0 {
        let offsets = tile.predicted_speed_offsets();
        let profiles = tile.predicted_speed_profiles();
        for (i, e) in edges.iter().enumerate() {
            if e.has_predicted_speed()
                && offsets[i] as usize + K_COEFFICIENT_COUNT as usize > profiles.len()
            {
                f.add(
                    "predicted speed offset",
                    format!("{src} edge {i}: {}", offsets[i]),
                );
            }
        }
    }
}

/// `StoreTileData`, then `AddBins` with the tile's own bins and circles, then predicted speeds
/// through `AddPredictedSpeed`/`UpdatePredictedSpeeds`: the same writers the C++ build pipeline
/// runs, in the same order.
fn rebuild(id: GraphId, raw: &RawTile, tile: &GraphTile, work: &Path) -> Result<Vec<u8>> {
    let err = |e: mjolnir::MjolnirError| format!("{}: {e}", raw.source);
    let input = work.join("in");
    let out = work.join("out");
    let _ = std::fs::remove_dir_all(work);
    let in_path = tile_path(&input, id).map_err(err)?;
    std::fs::create_dir_all(in_path.parent().unwrap_or(&input)).map_err(|e| e.to_string())?;
    std::fs::write(&in_path, &raw.bytes).map_err(|e| e.to_string())?;

    let out_path = tile_path(&out, id).map_err(err)?;
    // StoreTileData keeps the header's bin and predicted speed offsets but writes neither (C++
    // adds them afterwards), so start from a header without them like the build pipeline does.
    let mut builder = GraphTileBuilder::new(&input, id, true, true).map_err(err)?;
    builder
        .header_builder_mut()
        .set_edge_bin_offsets(&[0; K_BIN_COUNT]);
    builder.header_builder_mut().set_bounding_circle_offset(0);
    builder.header_builder_mut().set_predictedspeeds_count(0);
    builder.header_builder_mut().set_predictedspeeds_offset(0);
    builder.store_tile_data_to(&out_path).map_err(err)?;

    let h = tile.header();
    let has_bins = (0..K_BIN_COUNT).any(|b| tile.get_bin(b).is_ok_and(|v| !v.is_empty()));
    if has_bins {
        let stored = parse(
            id,
            &RawTile {
                source: raw.source.clone(),
                bytes: std::fs::read(&out_path).map_err(|e| e.to_string())?,
            },
        )?;
        let mut bins = empty_bins();
        for (b, bin) in bins.iter_mut().enumerate() {
            let ids = tile.get_bin(b).map_err(|e| e.to_string())?;
            let circles = tile.get_bounding_circles(b).map_err(|e| e.to_string())?;
            for (j, gid) in ids.iter().enumerate() {
                bin.push((
                    *gid,
                    circles
                        .get(j)
                        .copied()
                        .unwrap_or_else(DiscretizedBoundingCircle::default),
                ));
            }
        }
        GraphTileBuilder::add_bins(&out, &stored, &bins, h.has_bounding_circles()).map_err(err)?;
    }

    if h.predictedspeeds_count() > 0 {
        let mut b = GraphTileBuilder::new(&out, id, false, true).map_err(err)?;
        let edges = tile.directed_edges();
        let offsets = tile.predicted_speed_offsets();
        let profiles = tile.predicted_speed_profiles();
        let n = K_COEFFICIENT_COUNT as usize;
        for (i, e) in edges.iter().enumerate() {
            if e.has_predicted_speed() {
                let o = offsets[i] as usize;
                let coefs: [i16; K_COEFFICIENT_COUNT as usize] = profiles[o..o + n]
                    .try_into()
                    .map_err(|_| format!("{}: profile {i}", raw.source))?;
                b.add_predicted_speed(i as u32, &coefs, edges.len())
                    .map_err(err)?;
            }
        }
        b.update_predicted_speeds(edges).map_err(err)?;
    }
    std::fs::read(&out_path).map_err(|e| e.to_string())
}

/// Each `AddBins` call pads the tile end to 8 bytes after appending 4-byte bounding circles, so a
/// tile built with several calls can carry zero bytes past its last section that one call over
/// the final bins does not write. `a` is the original, `b` the rebuilt tile, checksums zeroed.
fn trailing_padding_only(a: &[u8], b: &[u8]) -> bool {
    const END_OFFSET: std::ops::Range<usize> = 224..228;
    let n = b.len();
    a.len() > n
        && a[n..].iter().all(|&x| x == 0)
        && a[HEADER_SIZE..n] == b[HEADER_SIZE..]
        && a[..END_OFFSET.start] == b[..END_OFFSET.start]
        && a[END_OFFSET.end..HEADER_SIZE] == b[END_OFFSET.end..HEADER_SIZE]
}

pub fn run(args: &[String]) -> Result<()> {
    let (input, keep) = match args {
        [input] => (input, None),
        [input, flag, dir] if flag == "--keep" => (input, Some(Path::new(dir))),
        _ => {
            return Err(
                "usage: cargo xtask verify-tiles <tile_dir|tiles.tar> [--keep <rebuilt_dir>]"
                    .into(),
            );
        }
    };
    let raws = load(Path::new(input))?;
    let mut f = Failures::default();
    let mut s = Stats::default();
    let mut parsed = BTreeMap::new();
    let mut versions: BTreeMap<String, usize> = BTreeMap::new();
    for (id, raw) in &raws {
        match parse(*id, raw) {
            Ok(t) => {
                *versions
                    .entry(t.header().version().to_string())
                    .or_default() += 1;
                parsed.insert(*id, t);
            }
            Err(e) => f.add("tile parses", e),
        }
    }
    for (id, t) in &parsed {
        check_tile(*id, &raws[id], t, &parsed, &mut f, &mut s);
    }

    let work = tempfile::tempdir().map_err(|e| e.to_string())?;
    let (mut identical, mut checksum_only, mut padding_only) = (0, 0, 0);
    for (id, t) in &parsed {
        let raw = &raws[id];
        let rebuilt = rebuild(*id, raw, t, work.path());
        if let (Some(dir), Ok(bytes)) = (keep, &rebuilt) {
            let path = tile_path(dir, *id).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(path.parent().unwrap_or(dir)).map_err(|e| e.to_string())?;
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        }
        match rebuilt {
            Err(e) => f.add("round-trip rebuild", e),
            Ok(bytes) if bytes == raw.bytes => identical += 1,
            Ok(bytes) => {
                let mut a = raw.bytes.clone();
                let mut b = bytes.clone();
                if a.len() >= HEADER_SIZE && b.len() >= HEADER_SIZE {
                    a[88..96].fill(0);
                    b[88..96].fill(0);
                }
                if a == b {
                    checksum_only += 1;
                } else if trailing_padding_only(&a, &b) {
                    padding_only += 1;
                } else {
                    let first = a
                        .iter()
                        .zip(&b)
                        .position(|(x, y)| x != y)
                        .unwrap_or(a.len().min(b.len()));
                    f.add(
                        "round-trip identical bytes",
                        format!(
                            "{}: len {} vs {}, first difference at byte {first} ({})",
                            raw.source,
                            raw.bytes.len(),
                            bytes.len(),
                            crate::tilediff::locate(t, first)
                        ),
                    );
                }
            }
        }
    }

    println!("tiles: {} ({} parsed)", raws.len(), parsed.len());
    for (v, n) in &versions {
        println!("  version {v:?}: {n} tiles");
    }
    println!(
        "nodes {}, edges {} ({} shortcuts, {} with predicted speeds), names {}, signs {}, admins {}, bin entries {}, complex restrictions {}",
        s.nodes,
        s.edges,
        s.shortcuts,
        s.predicted_edges,
        s.names,
        s.signs,
        s.admins,
        s.bins,
        s.complex
    );
    println!(
        "opp_index checked {} ({} across tiles), {} edges end in tiles outside the input",
        s.opp_checked, s.opp_cross_tile, s.opp_missing_tile
    );
    println!(
        "round-trip: {identical} byte-identical, {checksum_only} identical except the header checksum, \
         {padding_only} identical except trailing AddBins padding"
    );
    if f.total() == 0 {
        println!("OK: no invariant violations");
        return Ok(());
    }
    for (kind, (n, examples)) in &f.0 {
        println!("FAIL {kind}: {n}");
        for e in examples {
            println!("    {e}");
        }
    }
    Err(format!("{} invariant violations", f.total()))
}
