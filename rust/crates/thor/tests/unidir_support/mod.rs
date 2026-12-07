//! Helpers for the unidirectional A* tests on top of `tests/common`.
#![allow(dead_code)]

use std::sync::Arc;

use baldr::{ConditionalEvaluator, GraphId, NodeInfo, TzConditionalEvaluator};
use graph_reader::GraphReader;
use proto::Options;
use proto::costing::Type;
use sif::{CostFactory, ModeCosting, TravelMode, parse_costing_options};
use thor::pathalgorithm::{PathAlgorithm, PathInfo};

use crate::common::{self, GraphSpec};

/// Sets `localedgeidx` / `opp_local_idx` of every directed edge as a tile builder would (the
/// position of the edge among its start node's outbound edges, and of its opposing edge).
pub fn fix_local_indices(spec: &mut GraphSpec) {
    // outbound directed edges per node in the order the builder writes them
    let mut per: Vec<Vec<(usize, bool)>> = vec![Vec::new(); spec.nodes.len()];
    for (k, e) in spec.edges.iter().enumerate() {
        per[e.a].push((k, true));
        if e.both {
            per[e.b].push((k, false));
        }
    }
    let mut mods = Vec::new();
    for (n, list) in per.iter().enumerate() {
        for (local, &(k, fwd)) in list.iter().enumerate() {
            let e = &spec.edges[k];
            let to = if fwd { e.b } else { e.a };
            debug_assert_eq!(n, if fwd { e.a } else { e.b });
            let opp_local = per[to]
                .iter()
                .position(|&(kk, ff)| kk == k && ff != fwd)
                .unwrap_or(0);
            mods.push((k, fwd, u32::try_from(local).unwrap(), u32::try_from(opp_local).unwrap()));
        }
    }
    for (k, fwd, local, opp_local) in mods {
        spec.modify(k, fwd, move |de| {
            de.set_localedgeidx(local);
            de.set_opp_local_idx(opp_local);
        });
    }
}

fn all_access(ni: &mut NodeInfo) {
    ni.set_access(u32::from(baldr::K_ALL_ACCESS));
}

/// Gives every node access for all modes.
pub fn open_nodes(spec: &mut GraphSpec) {
    for n in &mut spec.nodes {
        if n.attrs.is_none() {
            n.attrs = Some(all_access);
        }
    }
}

/// Never-active conditional evaluator.
pub struct NeverActive;
impl ConditionalEvaluator for NeverActive {
    fn is_conditional_active(&self, _: &baldr::ConditionalTime, _: u64, _: u32) -> bool {
        false
    }
}

/// Auto costing parsed from `costing_options.auto` (defaults for `null`).
pub fn auto_costing(auto_options: &serde_json::Value) -> (ModeCosting, TravelMode) {
    let doc = serde_json::json!({ "costing_options": { "auto": auto_options } });
    let mut options = Options {
        costing_type: Type::Auto as i32,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings).unwrap();
    CostFactory::new(Arc::new(TzConditionalEvaluator))
        .create_mode_costing(&options)
        .unwrap()
}

/// The directed edge ids of a path.
pub fn edge_ids(path: &[PathInfo]) -> Vec<GraphId> {
    path.iter().map(|p| p.edgeid).collect()
}

/// Runs `alg` between two locations and returns the (single) path, if any.
pub fn best_path(
    alg: &mut dyn PathAlgorithm,
    origin: &mut proto::Location,
    dest: &mut proto::Location,
    reader: &GraphReader,
    costing: &(ModeCosting, TravelMode),
) -> Option<Vec<PathInfo>> {
    let paths = alg
        .get_best_path(
            origin,
            dest,
            reader,
            &costing.0,
            costing.1,
            &Options::default(),
        )
        .unwrap();
    alg.clear();
    paths.into_iter().next()
}

/// `test/data/<name>` (built by `xtask fixtures`).
pub fn fixture_dir(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../test/data")
        .join(name)
}

/// The tiles below a fixture dir as a loki reader.
fn tile_map(dir: &std::path::Path) -> loki::graph::TileMapReader {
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
    loki::graph::TileMapReader::new(files.into_iter().filter_map(|p| {
        let id = GraphId::from_tile_path(&p.to_string_lossy()).ok()?;
        let raw = std::fs::read(&p).ok()?;
        baldr::GraphTile::new(id, bytes::Bytes::from(raw)).ok()
    }))
}

/// Maximum candidate scores by costing (`kMaxDistances`).
pub const K_MAX_DISTANCE_AUTO: f64 = 43200.0;
/// `kDistanceScale`
pub const K_DISTANCE_SCALE: f64 = 10.0;

/// `adjust_scores` of the C++ tests (the thor worker's `adjust_locations` for auto).
pub fn adjust_scores(location: &mut proto::Location) {
    let skip = location.skip_ranking_candidates;
    let corr = location.correlation.get_or_insert_with(Default::default);
    let mut min_score = f64::from(f32::MAX);
    for c in corr.edges.iter_mut().chain(corr.filtered_edges.iter_mut()) {
        if skip {
            c.distance = 0.0;
        } else {
            c.distance = c.distance * c.distance * K_DISTANCE_SCALE;
        }
        if min_score > c.distance {
            min_score = c.distance;
        }
    }
    for c in corr.edges.iter_mut().chain(corr.filtered_edges.iter_mut()) {
        c.distance -= min_score;
        if c.distance > K_MAX_DISTANCE_AUTO {
            c.distance = K_MAX_DISTANCE_AUTO;
        }
    }
}

/// A route request on a fixture tileset: the two locations correlated by loki (`loki.route`),
/// scores adjusted, and `date_time` (`type`, value) set as `ParseApi` does (depart-at on the
/// first location, arrive-by on the last). Returns the reader, locations and auto costing.
pub fn fixture_request(
    fixture: &str,
    locations: &[(f64, f64)],
    date_time: Option<(i32, &str)>,
) -> (GraphReader, Vec<proto::Location>, (ModeCosting, TravelMode)) {
    let dir = fixture_dir(fixture);
    assert!(dir.is_dir(), "missing fixture {}", dir.display());
    let costing = auto_costing(&serde_json::Value::Null);
    let mut locs: Vec<proto::Location> = locations
        .iter()
        .map(|&(lat, lon)| proto::Location {
            ll: Some(common::latlng(lon, lat)),
            ..Default::default()
        })
        .collect();
    if let Some((ty, value)) = date_time {
        let n = locs.len();
        let i = if ty == 2 { n - 1 } else { 0 };
        value.clone_into(&mut locs[i].date_time);
    }
    let mut search = loki::search::Search::new(Arc::new(tile_map(&dir)));
    let cost = costing.0[costing.1.0 as usize].clone().unwrap();
    search.search(&mut locs, Some(&cost)).unwrap();
    for l in &mut locs {
        adjust_scores(l);
    }
    let reader = GraphReader::new(&common::dir_config(&dir)).unwrap();
    (reader, locs, costing)
}

/// Location on directed edge (`k`, `forward`) of `spec` at `percent_along`; when the location
/// is in the middle of a two-way edge both directions are candidates, as loki would return.
pub fn loc(spec: &GraphSpec, k: usize, forward: bool, percent_along: f64) -> proto::Location {
    let mut edges = vec![common::spec_path_edge(spec, k, forward, percent_along)];
    if spec.edges[k].both {
        edges.push(common::spec_path_edge(spec, k, !forward, 1.0 - percent_along));
    }
    common::location(edges)
}
