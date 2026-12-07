//! Port of test/multimodal_astar.cc, plus synthetic-graph tests of `MultimodalAStar` and
//! `MultiModalPathAlgorithm`.
//!
//! The C++ fixture tests run the loki/thor/odin workers and compare maneuvers. Until those
//! workers exist, the paris_bss/utrecht tests correlate with loki's `Search` and run the path
//! algorithm directly: they check the travel mode sequence and that the expected street names
//! appear in order along the path; the BSS maneuver types/refs and the shape need odin.
#![allow(
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::unreadable_literal,
    clippy::many_single_char_names,
    clippy::doc_markdown
)]

mod common;

use std::path::Path;
use std::sync::Arc;

use baldr::{DirectedEdge, GraphId, NodeInfo, NodeType, RoadClass, Use};
use graph_reader::GraphReader;
use proto::{Location, Options};
use sif::{CostFactory, ModeCosting, TravelMode, Warnings};
use thor::multimodal::MultiModalPathAlgorithm;
use thor::multimodal_astar::MultimodalAStar;
use thor::pathalgorithm::{PathAlgorithm, PathInfo};

fn foot(de: &mut DirectedEdge, _: bool) {
    de.set_forwardaccess(u32::from(baldr::K_PEDESTRIAN_ACCESS));
    de.set_reverseaccess(u32::from(baldr::K_PEDESTRIAN_ACCESS));
    de.set_use(Use::Footway);
    de.set_classification(RoadClass::ServiceOther);
    de.set_speed(5);
}

fn bike(de: &mut DirectedEdge, _: bool) {
    de.set_forwardaccess(u32::from(baldr::K_BICYCLE_ACCESS));
    de.set_reverseaccess(u32::from(baldr::K_BICYCLE_ACCESS));
    de.set_use(Use::Cycleway);
    de.set_classification(RoadClass::ServiceOther);
    de.set_speed(20);
}

fn car(de: &mut DirectedEdge, _: bool) {
    de.set_forwardaccess(u32::from(baldr::K_AUTO_ACCESS));
    de.set_reverseaccess(u32::from(baldr::K_AUTO_ACCESS));
    de.set_use(Use::Road);
    de.set_classification(RoadClass::Residential);
    de.set_speed(50);
}

fn bike_share(n: &mut NodeInfo) {
    n.set_type(NodeType::BikeShare);
    n.set_access(u32::from(baldr::K_ALL_ACCESS));
}

fn parking(n: &mut NodeInfo) {
    n.set_type(NodeType::Parking);
    n.set_access(u32::from(baldr::K_ALL_ACCESS));
}

fn open_node(n: &mut NodeInfo) {
    n.set_access(u32::from(baldr::K_ALL_ACCESS));
}

/// Sets `localedgeidx` / `opp_local_idx` of every directed edge as mjolnir does (the edge's
/// position among the outbound edges of its start node), so u-turns are recognized.
fn set_local_indices(spec: &mut common::GraphSpec) {
    // directed edges in the builder's order: per spec a -> b, then b -> a
    let mut directed: Vec<(usize, bool, usize, usize)> = Vec::new();
    for (k, e) in spec.edges.iter().enumerate() {
        directed.push((k, true, e.a, e.b));
        if e.both {
            directed.push((k, false, e.b, e.a));
        }
    }
    let local = |k: usize, fwd: bool| -> u32 {
        let from = directed.iter().find(|d| d.0 == k && d.1 == fwd).unwrap().2;
        directed
            .iter()
            .filter(|d| d.2 == from)
            .position(|d| d.0 == k && d.1 == fwd)
            .unwrap() as u32
    };
    let mut mods = Vec::new();
    for &(k, fwd, _, _) in &directed {
        let own = local(k, fwd);
        let opp = if directed.iter().any(|d| d.0 == k && d.1 != fwd) {
            local(k, !fwd)
        } else {
            0
        };
        mods.push((k, fwd, own, opp));
    }
    for (k, fwd, own, opp) in mods {
        spec.modify(k, fwd, move |de| {
            de.set_localedgeidx(own);
            de.set_opp_local_idx(opp);
        });
    }
}

/// Request options parsed like the worker does for `costing` and `costing_options`.
fn options_for(request: &serde_json::Value) -> Options {
    let mut options = Options::default();
    let costing = request["costing"].as_str().unwrap();
    options.costing_type = sif::costing_enum_parse(costing).unwrap() as i32;
    let mut warnings = Warnings::new();
    sif::parse_costing_options(request, "/costing_options", &mut options, &mut warnings).unwrap();
    options
}

fn mode_costing(options: &Options) -> (ModeCosting, TravelMode) {
    CostFactory::new(Arc::new(baldr::time_domain::TzConditionalEvaluator))
        .create_mode_costing(options)
        .unwrap()
}

/// The unique consecutive travel modes along a path.
fn modes(path: &[PathInfo]) -> Vec<TravelMode> {
    let mut m: Vec<TravelMode> = path.iter().map(|p| p.mode).collect();
    m.dedup();
    m
}

// ---------------------------------------------------------------------------------------------
// fixture tests (paris_bss, utrecht)
// ---------------------------------------------------------------------------------------------

fn fixture_dir(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../../test/data/{name}"))
}

fn reader_for_dir(dir: &Path) -> GraphReader {
    GraphReader::new(&common::dir_config(dir)).unwrap()
}

/// An in-memory loki reader over every tile of a reader.
fn loki_reader(reader: &GraphReader) -> loki::graph::TileMapReader {
    let mut tiles = std::collections::HashMap::new();
    for id in reader.get_tile_set() {
        if let Some(t) = reader.get_graph_tile(id) {
            tiles.insert(id.tile_base(), t);
        }
    }
    loki::graph::TileMapReader { tiles }
}

fn fixture_location(lat: f64, lon: f64) -> Location {
    Location {
        ll: Some(common::latlng(lon, lat)),
        // loki.service_defaults with the test's radius of 10
        has_radius: Some(proto::location::HasRadius::Radius(10)),
        has_minimum_reachability: Some(
            proto::location::HasMinimumReachability::MinimumReachability(50),
        ),
        has_search_cutoff: Some(proto::location::HasSearchCutoff::SearchCutoff(35000)),
        has_node_snap_tolerance: Some(proto::location::HasNodeSnapTolerance::NodeSnapTolerance(5)),
        ..Default::default()
    }
}

struct FixtureRoute {
    reader: GraphReader,
    path: Vec<PathInfo>,
    origin: Location,
}

/// Correlates the request's two locations with loki and runs the multimodal A*.
fn fixture_route(fixture: &str, request: &str) -> FixtureRoute {
    let request: serde_json::Value = serde_json::from_str(request).unwrap();
    let dir = fixture_dir(fixture);
    assert!(dir.exists(), "fixture {} is missing", dir.display());
    let reader = reader_for_dir(&dir);
    let options = options_for(&request);
    let (mc, mode) = mode_costing(&options);
    let mut locations: Vec<Location> = request["locations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| fixture_location(l["lat"].as_f64().unwrap(), l["lon"].as_f64().unwrap()))
        .collect();
    let mut search = loki::search::Search::new(Arc::new(loki_reader(&reader)));
    search
        .search(&mut locations, mc[mode.0 as usize].as_ref())
        .unwrap();
    let mut dest = locations.pop().unwrap();
    let mut origin = locations.pop().unwrap();
    let mut astar = MultimodalAStar::default();
    let paths = astar
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 1, "Should have 1 leg");
    FixtureRoute {
        reader,
        path: paths.into_iter().next().unwrap(),
        origin,
    }
}

/// The expected street names appear in order along the path's edge names.
fn assert_route_names(r: &FixtureRoute, expected_route: &[&str]) {
    let names: Vec<String> = r
        .path
        .iter()
        .filter_map(|p| r.reader.edgeinfo_names(p.edgeid).ok())
        .map(|n| n.join(" "))
        .collect();
    let mut it = names.iter();
    for e in expected_route {
        assert!(
            it.any(|n| n == e),
            "The route is incorrect: {e} not found in order in {names:?}"
        );
    }
}

/// A general case
#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_with_mode_changes() {
    let request = r#"{"locations":[{"lat":48.864655,"lon":2.361374},{"lat":48.859608,"lon":2.36117}],"costing":"bikeshare",
       "costing_options":{"pedestrian":{"bss_rent_cost":0,"bss_rent_penalty":0},
                          "bicycle"   :{"bss_return_cost":0,"bss_return_penalty":0}}}"#;
    let r = fixture_route("paris_bss_tiles", request);
    assert_eq!(
        modes(&r.path),
        vec![
            TravelMode::Pedestrian,
            TravelMode::Bicycle,
            TravelMode::Pedestrian
        ]
    );
    assert_route_names(
        &r,
        &[
            "Rue Gabriel Vicaire",
            "Rue Perrée",
            "Rue Perrée",
            "Rue Caffarelli",
            "Rue de Bretagne",
            "Rue de Turenne",
            "Rue du Parc Royal",
            "Place de Thorigny",
            "Rue de la Perle",
            "Rue de la Perle",
        ],
    );
    // odin: maneuvers 2/9 are RentBikeAtBikeShare (ref 3006) / ReturnBikeAtBikeShare (ref 3008)
}

/// A large bss rent/return penalty: the bike share stations are avoided
#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_bss_mode_without_mode_changes() {
    let request = r#"{"locations":[{"lat":48.865020,"lon":2.369113},{"lat":48.859782,"lon":2.36101}],
       "costing":"bikeshare",
       "costing_options":{"pedestrian":{"bss_rent_cost":0,"bss_rent_penalty":1800},
                          "bicycle"   :{"bss_return_cost":0,"bss_return_penalty":1800}}}"#;
    let r = fixture_route("paris_bss_tiles", request);
    assert_eq!(modes(&r.path), vec![TravelMode::Pedestrian]);
    // the departure is still projected on the bss connection
    assert_route_names(
        &r,
        &[
            "Rue du Grand Prieuré",
            "Rue de Crussol",
            "Rue Amelot",
            "Place Pasdeloup",
            "Boulevard du Temple",
            "Rue des Filles du Calvaire",
            "Rue de Turenne",
            "Rue Vieille du Temple",
            "Rue de la Perle",
        ],
    );
}

/// A large bss rent/return cost: the bike share stations are avoided
#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_bss_mode_without_mode_changes_2() {
    let request = r#"{"locations":[{"lat":48.865020,"lon":2.369113},{"lat":48.859782,"lon":2.36101}],
       "costing":"bikeshare",
       "costing_options":{"pedestrian":{"bss_rent_cost":1800,"bss_rent_penalty":0},
                          "bicycle"   :{"bss_return_cost":1800,"bss_return_penalty":0}}}"#;
    let r = fixture_route("paris_bss_tiles", request);
    assert_eq!(modes(&r.path), vec![TravelMode::Pedestrian]);
    assert_route_names(
        &r,
        &[
            "Rue du Grand Prieuré",
            "Rue de Crussol",
            "Rue Amelot",
            "Place Pasdeloup",
            "Boulevard du Temple",
            "Rue des Filles du Calvaire",
            "Rue de Turenne",
            "Rue Vieille du Temple",
            "Rue de la Perle",
        ],
    );
}

/// The bss connection edges respect the forward/reverse access
#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_with_mode_changes_2() {
    let request = r#"{"locations":[{"lat":48.8601411,"lon":2.3716413},{"lat":48.8594916,"lon":2.3602581}],"costing":"bikeshare",
       "costing_options":{"pedestrian":{"bss_rent_cost":0,"bss_rent_penalty":0},
                          "bicycle"   :{"bss_return_cost":0,"bss_return_penalty":0}}}"#;
    let r = fixture_route("paris_bss_tiles", request);
    assert_eq!(
        modes(&r.path),
        vec![
            TravelMode::Pedestrian,
            TravelMode::Bicycle,
            TravelMode::Pedestrian
        ]
    );
    assert_route_names(
        &r,
        &[
            "Rue Pelée",
            "Rue Pelée",
            "Rue Alphonse Baudin",
            "Rue Saint-Sébastien",
            "Boulevard Beaumarchais",
            "Rue du Pont aux Choux",
            "Rue de Turenne",
            "Rue du Parc Royal",
            "Place de Thorigny",
            "Rue de la Perle",
            "Rue de la Perle",
            "Rue Vieille du Temple",
        ],
    );
    // odin: maneuvers 1/10 are RentBikeAtBikeShare (ref 11103) / ReturnBikeAtBikeShare (3008)
}

/// Single-mode costings must not depart on a bss connection edge: the C++ routes with
/// bidirectional A* and compares maneuvers; here the correlated origin edges are checked.
fn assert_no_bss_departure(costing: &str) {
    let request = format!(
        r#"{{"locations":[{{"lat":48.859895,"lon":2.3610976338}},{{"lat":48.86271911,"lon":2.367111146}}],"costing":"{costing}"}}"#
    );
    let request: serde_json::Value = serde_json::from_str(&request).unwrap();
    let dir = fixture_dir("paris_bss_tiles");
    assert!(dir.exists(), "fixture {} is missing", dir.display());
    let reader = reader_for_dir(&dir);
    let options = options_for(&request);
    let (mc, mode) = mode_costing(&options);
    let mut locations = vec![
        fixture_location(48.859895, 2.3610976338),
        fixture_location(48.86271911, 2.367111146),
    ];
    let mut search = loki::search::Search::new(Arc::new(loki_reader(&reader)));
    search
        .search(&mut locations, mc[mode.0 as usize].as_ref())
        .unwrap();
    for pe in thor::pathalgorithm::correlated_edges(&locations[0]) {
        let de = reader
            .directededge(GraphId::from_value(pe.graph_id), &mut None)
            .unwrap();
        assert!(!de.bss_connection(), "departure on a bss connection edge");
    }
}

#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_pedestrian() {
    // expected route: Rue de la Perle, Rue Vieille du Temple, Rue Froissart, Rue Commines,
    // Rue Amelot (pedestrian only)
    assert_no_bss_departure("pedestrian");
}

#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_bicycle() {
    // expected route: Rue de la Perle, Rue des Archives, Rue de Bretagne, Rue Commines,
    // Rue Amelot (bicycle only)
    assert_no_bss_departure("bicycle");
}

#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_auto() {
    // expected route: Rue de la Perle, Rue des Archives, Rue de Bretagne, Rue Commines,
    // Rue Amelot (drive only)
    assert_no_bss_departure("auto");
}

#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_truck() {
    // expected route: Rue de la Perle, Rue des Archives, Rue Pastourelle, Rue de Turenne,
    // Rue Commines, Rue Amelot (drive only)
    assert_no_bss_departure("truck");
}

/// The bike share station sits between a cycle lane and a pedestrian way; the bike can be
/// returned there and the walk continued on the pedestrian way.
#[test]
#[ignore = "needs paris_bss fixture (xtask fixtures)"]
fn astar_bss_test_bss_connections_on_pedestrian_and_bicycle() {
    let request = r#"{"locations":[{"lat":48.864218,"lon":2.362034},{"lat":48.869068,"lon":2.362151}],"costing":"bikeshare"}"#;
    let r = fixture_route("paris_bss_tiles", request);
    assert_eq!(
        modes(&r.path),
        vec![
            TravelMode::Pedestrian,
            TravelMode::Bicycle,
            TravelMode::Pedestrian
        ]
    );
    assert_route_names(
        &r,
        &[
            "Rue Perrée",
            "Rue Perrée",
            "Rue Perrée",
            "Rue Eugène Spuller",
            "Rue Béranger",
            "Rue du Temple",
            "Place de la République",
            "Place de la République",
            "Boulevard de Magenta",
            "Rue du Château d'Eau",
            "Rue du Château d'Eau",
        ],
    );
    assert!(!r.origin.date_time.contains("current"));
    // odin: maneuvers 2/11 rent (ref 3006) / return (ref 10011); expected leg shape:
    // e~le|A_ldoCyD~IoAtCkArC]z@kBpEeAsAdArAjBqE\{@jAsCad@ai@yAgBo@iCuF_Ua@_B[uAyQgz@i@cCwAt@mg@bXyt@b`@yCvAyBqH{EgLiCvEoD|G{\`r@wFqHoPqTy@gAyAkBe@o@i@q@{D_CeB{@wCfC{XfVt@jCjA~Dn@xB?lBcA|BV\f@r@wBlE
}

fn assert_cleared_capacity(astar: &mut MultimodalAStar) {
    astar.clear();
    if astar.base().clear_reserved_memory {
        assert_eq!(astar.edgelabels_capacity(), 0);
    } else {
        assert!(astar.edgelabels_capacity() <= astar.base().max_reserved_labels_count as usize);
    }
}

#[test]
fn astar_bss_test_clear_reserved_memory() {
    let mut config = config::Config::default();
    config.put("clear_reserved_memory", &true).unwrap();
    let mut astar = MultimodalAStar::new(&config);
    assert!(astar.base().clear_reserved_memory);
    assert_cleared_capacity(&mut astar);
}

#[test]
fn astar_bss_test_max_reserved_labels_count() {
    let mut config = config::Config::default();
    config
        .put("max_reserved_labels_count_astar", &10u32)
        .unwrap();
    let mut astar = MultimodalAStar::new(&config);
    assert_eq!(astar.base().max_reserved_labels_count, 10);
    assert_cleared_capacity(&mut astar);
}

#[test]
#[ignore = "needs utrecht fixture (xtask fixtures)"]
fn standalone_utrecht_multi_modal_astar() {
    let request = r#"{"locations": [{"lat": 52.105031, "lon": 5.077844}, {"lat": 52.0942903,
      "lon": 5.1300778}], "costing": "auto_pedestrian", "format": "pbf"}"#;
    let r = fixture_route("utrecht_tiles", request);
    assert_eq!(r.path.first().unwrap().mode, TravelMode::Drive);
    assert_eq!(r.path.last().unwrap().mode, TravelMode::Pedestrian);
}

// ---------------------------------------------------------------------------------------------
// synthetic graphs
// ---------------------------------------------------------------------------------------------

/// ```text
///   s --foot-- a --foot-- b(bss) ====bike==== c(bss) --foot-- d --foot-- e
///               \                                            /
///                x -----------------foot------------------ y   (a long walk around)
/// ```
struct BssGraph {
    spec: common::GraphSpec,
    sa: usize,
    ab: usize,
    bc: usize,
    cd: usize,
    de: usize,
    ax: usize,
}

fn bss_graph() -> BssGraph {
    let t = common::tile_at(5.1, 52.1, 2);
    let mut spec = common::GraphSpec::default();
    let s = spec.node(t, 5.095, 52.100);
    let a = spec.node(t, 5.100, 52.100);
    let b = spec.node(t, 5.105, 52.100);
    let c = spec.node(t, 5.150, 52.100);
    let d = spec.node(t, 5.155, 52.100);
    let e = spec.node(t, 5.160, 52.100);
    let x = spec.node(t, 5.100, 52.110);
    let y = spec.node(t, 5.155, 52.110);
    spec.nodes[b].attrs = Some(bike_share);
    spec.nodes[c].attrs = Some(bike_share);
    for n in [s, a, d, e, x, y] {
        spec.nodes[n].attrs = Some(open_node);
    }
    let sa = spec.edge_with(s, a, 340, foot);
    let ab = spec.edge_with(a, b, 340, foot);
    let bc = spec.edge_with(b, c, 3080, bike);
    let cd = spec.edge_with(c, d, 340, foot);
    let de = spec.edge_with(d, e, 340, foot);
    let ax = spec.edge_with(a, x, 1110, foot);
    spec.edge_with(x, y, 3770, foot);
    spec.edge_with(y, d, 1110, foot);
    set_local_indices(&mut spec);
    BssGraph {
        spec,
        sa,
        ab,
        bc,
        cd,
        de,
        ax,
    }
}

fn bikeshare_options(json: &str) -> Options {
    options_for(&serde_json::from_str(json).unwrap())
}

#[test]
fn synthetic_bikeshare_rents_and_returns_a_bike() {
    let g = bss_graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"bikeshare"}"#);
    let (mc, mode) = mode_costing(&options);
    assert_eq!(mode, TravelMode::Pedestrian);

    let mut origin = common::location(vec![common::spec_path_edge(&g.spec, g.sa, true, 0.1)]);
    let mut dest = common::location(vec![common::spec_path_edge(&g.spec, g.de, true, 0.9)]);
    let mut astar = MultimodalAStar::default();
    let paths = astar
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 1);
    let path = &paths[0];
    let ids: Vec<GraphId> = path.iter().map(|p| p.edgeid).collect();
    assert_eq!(
        ids,
        vec![
            g.spec.edge_id(g.sa, true),
            g.spec.edge_id(g.ab, true),
            g.spec.edge_id(g.bc, true),
            g.spec.edge_id(g.cd, true),
            g.spec.edge_id(g.de, true)
        ]
    );
    assert_eq!(
        modes(path),
        vec![
            TravelMode::Pedestrian,
            TravelMode::Bicycle,
            TravelMode::Pedestrian
        ]
    );
    // elapsed cost grows along the path
    assert!(
        path.windows(2)
            .all(|w| w[0].elapsed_cost.cost <= w[1].elapsed_cost.cost)
    );
    assert_eq!(astar.name(), "multimodal_a*");
    assert!(!astar.has_ferry());

    // the search can be reused after clearing
    astar.clear();
    let again = astar
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(again, paths);
}

#[test]
fn synthetic_bikeshare_walks_when_renting_is_expensive() {
    let g = bss_graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(
        r#"{"costing":"bikeshare","costing_options":{"pedestrian":{"bss_rent_cost":0,"bss_rent_penalty":30000},
            "bicycle":{"bss_return_cost":0,"bss_return_penalty":30000}}}"#,
    );
    let (mc, mode) = mode_costing(&options);
    let mut origin = common::location(vec![common::spec_path_edge(&g.spec, g.sa, true, 0.1)]);
    let mut dest = common::location(vec![common::spec_path_edge(&g.spec, g.de, true, 0.9)]);
    let mut astar = MultimodalAStar::default();
    let paths = astar
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 1);
    assert_eq!(modes(&paths[0]), vec![TravelMode::Pedestrian]);
    assert_eq!(paths[0][1].edgeid, g.spec.edge_id(g.ax, true));
}

#[test]
fn synthetic_bikeshare_pedestrian_only_path() {
    let g = bss_graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"bikeshare"}"#);
    let (mc, mode) = mode_costing(&options);
    // origin and destination on the same footway: a trivial walk
    let mut origin = common::location(vec![common::spec_path_edge(&g.spec, g.ab, true, 0.2)]);
    let mut dest = common::location(vec![common::spec_path_edge(&g.spec, g.ab, true, 0.7)]);
    let mut astar = MultimodalAStar::default();
    let paths = astar
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 1);
    assert_eq!(paths[0].len(), 1);
    assert_eq!(paths[0][0].edgeid, g.spec.edge_id(g.ab, true));
    assert_eq!(paths[0][0].mode, TravelMode::Pedestrian);
}

#[test]
fn synthetic_auto_pedestrian_parks_and_walks() {
    let t = common::tile_at(5.1, 52.1, 2);
    let mut spec = common::GraphSpec::default();
    let a = spec.node(t, 5.100, 52.100);
    let p = spec.node(t, 5.120, 52.100);
    let d = spec.node(t, 5.121, 52.100);
    spec.nodes[a].attrs = Some(open_node);
    spec.nodes[p].attrs = Some(parking);
    spec.nodes[d].attrs = Some(open_node);
    let ap = spec.edge_with(a, p, 1370, car);
    let pd = spec.edge_with(p, d, 70, foot);
    set_local_indices(&mut spec);
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"auto_pedestrian"}"#);
    let (mc, mode) = mode_costing(&options);
    assert_eq!(mode, TravelMode::Drive);
    let mut origin = common::location(vec![common::spec_path_edge(&spec, ap, true, 0.0)]);
    let mut dest = common::location(vec![common::spec_path_edge(&spec, pd, true, 0.5)]);
    let mut astar = MultimodalAStar::default();
    let paths = astar
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 1);
    assert_eq!(
        modes(&paths[0]),
        vec![TravelMode::Drive, TravelMode::Pedestrian]
    );
}

#[test]
fn synthetic_multimodal_astar_rejects_other_costings() {
    let g = bss_graph();
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"pedestrian"}"#);
    let (mc, mode) = mode_costing(&options);
    let mut origin = common::location(vec![common::spec_path_edge(&g.spec, g.ab, true, 0.1)]);
    let mut dest = common::location(vec![common::spec_path_edge(&g.spec, g.cd, true, 0.9)]);
    let err = MultimodalAStar::default()
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap_err();
    assert_eq!(
        err.message,
        "Costing not handled by this algorithm: pedestrian"
    );
}

/// A walking network without transit stops.
fn walk_graph() -> (common::GraphSpec, usize, usize, usize) {
    let t = common::tile_at(5.1, 52.1, 2);
    let mut spec = common::GraphSpec::default();
    let a = spec.node(t, 5.100, 52.100);
    let b = spec.node(t, 5.110, 52.100);
    let c = spec.node(t, 5.120, 52.100);
    let d = spec.node(t, 5.160, 52.100);
    for n in [a, b, c, d] {
        spec.nodes[n].attrs = Some(open_node);
    }
    let ab = spec.edge_with(a, b, 685, foot);
    let bc = spec.edge_with(b, c, 685, foot);
    let cd = spec.edge_with(c, d, 2740, foot);
    set_local_indices(&mut spec);
    (spec, ab, bc, cd)
}

#[test]
fn synthetic_transit_walks_without_transit_nearby() {
    let (spec, ab, bc, _) = walk_graph();
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"multimodal"}"#);
    let (mut mc, mode) = mode_costing(&options);
    assert_eq!(mode, TravelMode::Pedestrian);
    let mut origin = common::location(vec![common::spec_path_edge(&spec, ab, true, 0.1)]);
    origin.date_time = "2024-06-03T08:00".to_string();
    let mut dest = common::location(vec![common::spec_path_edge(&spec, bc, true, 0.9)]);

    let mut mm = MultiModalPathAlgorithm::default();
    let paths = mm
        .get_best_path_mut(&mut origin, &mut dest, &reader, &mut mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 1);
    let ids: Vec<GraphId> = paths[0].iter().map(|p| p.edgeid).collect();
    assert_eq!(ids, vec![spec.edge_id(ab, true), spec.edge_id(bc, true)]);
    assert_eq!(modes(&paths[0]), vec![TravelMode::Pedestrian]);
    assert!(paths[0].iter().all(|p| p.trip_id == 0));
    assert_eq!(mm.name(), "Multimodal");

    // the shared-costing entry point finds the same walk
    mm.clear();
    let shared = mm
        .get_best_path(&mut origin, &mut dest, &reader, &mc, mode, &options)
        .unwrap();
    assert_eq!(shared, paths);
}

#[test]
fn synthetic_transit_needs_a_date_time() {
    let (spec, ab, bc, _) = walk_graph();
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"multimodal"}"#);
    let (mut mc, mode) = mode_costing(&options);
    let mut origin = common::location(vec![common::spec_path_edge(&spec, ab, true, 0.1)]);
    let mut dest = common::location(vec![common::spec_path_edge(&spec, bc, true, 0.9)]);
    let paths = MultiModalPathAlgorithm::default()
        .get_best_path_mut(&mut origin, &mut dest, &reader, &mut mc, mode, &options)
        .unwrap();
    assert_eq!(paths.len(), 0);
}

#[test]
fn synthetic_transit_far_without_transit_is_error_440() {
    let (spec, ab, _, cd) = walk_graph();
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"multimodal"}"#);
    let (mut mc, mode) = mode_costing(&options);
    let mut origin = common::location(vec![common::spec_path_edge(&spec, ab, true, 0.0)]);
    origin.date_time = "2024-06-03T08:00".to_string();
    let mut dest = common::location(vec![common::spec_path_edge(&spec, cd, true, 1.0)]);
    let err = MultiModalPathAlgorithm::default()
        .get_best_path_mut(&mut origin, &mut dest, &reader, &mut mc, mode, &options)
        .unwrap_err();
    assert_eq!(err.code, 440);
}

#[test]
fn synthetic_transit_requires_unique_costings() {
    let (spec, ab, bc, _) = walk_graph();
    let fx = common::write_fixture(&spec);
    let reader = common::reader(&fx);
    let options = bikeshare_options(r#"{"costing":"multimodal"}"#);
    let (mut mc, mode) = mode_costing(&options);
    let _keep = mc[TravelMode::PublicTransit.0 as usize].clone();
    let mut origin = common::location(vec![common::spec_path_edge(&spec, ab, true, 0.1)]);
    origin.date_time = "2024-06-03T08:00".to_string();
    let mut dest = common::location(vec![common::spec_path_edge(&spec, bc, true, 0.9)]);
    assert!(
        MultiModalPathAlgorithm::default()
            .get_best_path_mut(&mut origin, &mut dest, &reader, &mut mc, mode, &options)
            .is_err()
    );
    // the transit costing is put back
    assert!(mc[TravelMode::PublicTransit.0 as usize].is_some());
}
