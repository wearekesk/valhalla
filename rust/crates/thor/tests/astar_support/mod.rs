//! Helpers for the `test/astar.cc` port: the `make_tile` graph rebuilt with `tests/common`,
//! costing and hierarchy limit setup, loki correlation and a minimal `ParseApi` + route tester
//! for the fixture tests.
#![allow(dead_code, clippy::cast_possible_truncation, clippy::cast_sign_loss)]

use std::collections::HashMap;
use std::sync::Arc;

use baldr::{
    ComplexRestriction, DirectedEdge, GraphId, K_AUTO_ACCESS, RestrictionType, RoadClass,
    TileHierarchy,
};
use graph_reader::{GraphReader, TileEdge};
use midgard::PointLL;
use proto::costing::Type;
use proto::{Api, Location, Options};
use sif::{CostFactory, ModeCosting, TravelMode, parse_costing_options};
use thor::worker::{ThorWorker, check_hierarchy_limits, parse_hierarchy_limits_from_config};

use crate::common::{self, ComplexSpec, Fixture, GraphSpec};

/// meters of one character of the C++ ASCII maps (`gridsize`)
const GRID: f64 = 666.0;

fn deg() -> f64 {
    GRID / 111_320.0
}

fn grid_ll(origin: (f64, f64), col: f64, row: f64) -> (f64, f64) {
    (origin.0 + col * deg(), origin.1 - row * deg())
}

fn motorway(de: &mut DirectedEdge, _: bool) {
    common::drivable(de, true);
    de.set_classification(RoadClass::Motorway);
    de.set_speed(100);
    // make_tile sets these on every edge
    de.set_free_flow_speed(100);
    de.set_constrained_flow_speed(10);
}

fn residential(de: &mut DirectedEdge, _: bool) {
    common::drivable(de, true);
    de.set_classification(RoadClass::Residential);
    de.set_speed(30);
    de.set_free_flow_speed(100);
    de.set_constrained_flow_speed(10);
}

fn no_right_turn(cr: &mut ComplexRestriction) {
    cr.set_type(RestrictionType::NoRightTurn);
    cr.set_modes(K_AUTO_ACCESS);
}

/// The three maps of `make_tile`, in one level 2 tile (`2/000/519/120`):
///
/// ```text
///    a1------------2b        e4--------5f       h---V----i--------j
///    |              |        \         /        |        |        |
///    |              |         \       /         6        7        |
///    |              3          \     /          |        |        |
///    c--------------d            g              k        l8-------m
///                                               |
///                                               n
/// ```
///
/// with a no-right-turn restriction k -> h -> i -> l.
pub struct AstarTile {
    pub spec: GraphSpec,
    /// node name -> node index
    pub nodes: HashMap<&'static str, usize>,
    /// way name -> edge spec
    pub ways: HashMap<&'static str, usize>,
    /// marker name -> point
    pub points: HashMap<&'static str, PointLL>,
}

impl AstarTile {
    /// The way name of directed edge `id`.
    pub fn way_name(&self, id: GraphId) -> &'static str {
        for (name, &k) in &self.ways {
            if self.spec.edge_id(k, true) == id || self.spec.edge_id(k, false) == id {
                return name;
            }
        }
        panic!("no way for {id}")
    }

    /// `gurka::findEdge(reader, nodes, way, end_node)`: the directed edge of `way` that ends at
    /// `end_node`, its opposing edge id and both edges.
    pub fn find_edge(
        &self,
        reader: &GraphReader,
        way: &str,
        end_node: &str,
    ) -> (GraphId, TileEdge, GraphId, TileEdge) {
        let k = self.ways[way];
        let end = self.nodes[end_node];
        let forward = self.spec.edges[k].b == end;
        let id = self.spec.edge_id(k, forward);
        let opp = self.spec.edge_id(k, !forward);
        (
            id,
            reader.directededge(id, &mut None).unwrap(),
            opp,
            reader.directededge(opp, &mut None).unwrap(),
        )
    }
}

pub fn tile_id() -> GraphId {
    TileHierarchy::get_graph_id(&PointLL::new(0.125, 0.125), 2)
}

pub fn astar_tile() -> AstarTile {
    let t = tile_id();
    let mut spec = GraphSpec::default();
    let mut nodes = HashMap::new();
    let mut points = HashMap::new();
    let mut node = |spec: &mut GraphSpec, name: &'static str, origin, col, row| {
        let (lng, lat) = grid_ll(origin, col, row);
        nodes.insert(name, spec.node(t, lng, lat));
        points.insert(name, PointLL::new(lng, lat));
    };
    let m1 = (0.005, 0.20);
    node(&mut spec, "a", m1, 3.0, 0.0);
    node(&mut spec, "b", m1, 18.0, 0.0);
    node(&mut spec, "c", m1, 3.0, 6.0);
    node(&mut spec, "d", m1, 18.0, 6.0);
    let m2 = (0.12, 0.20);
    node(&mut spec, "e", m2, 4.0, 0.0);
    node(&mut spec, "f", m2, 15.0, 0.0);
    node(&mut spec, "g", m2, 9.0, 5.0);
    let m3 = (0.12, 0.13);
    node(&mut spec, "h", m3, 3.0, 0.0);
    node(&mut spec, "i", m3, 12.0, 0.0);
    node(&mut spec, "j", m3, 21.0, 0.0);
    node(&mut spec, "k", m3, 3.0, 6.0);
    node(&mut spec, "l", m3, 12.0, 6.0);
    node(&mut spec, "m", m3, 21.0, 6.0);
    node(&mut spec, "n", m3, 3.0, 10.0);
    // markers
    let mut marker = |name: &'static str, origin, col, row| {
        let (lng, lat) = grid_ll(origin, col, row);
        points.insert(name, PointLL::new(lng, lat));
    };
    marker("1", m1, 4.0, 0.0);
    marker("2", m1, 17.0, 0.0);
    marker("3", m1, 18.0, 5.0);
    marker("4", m2, 5.0, 0.0);
    marker("5", m2, 14.0, 0.0);
    marker("V", m3, 7.0, 0.0);
    marker("6", m3, 3.0, 3.0);
    marker("7", m3, 12.0, 3.0);
    marker("8", m3, 13.0, 6.0);

    let mut ways = HashMap::new();
    let ll = |spec: &GraphSpec, n: usize| spec.nodes[n].ll;
    let mut way = |spec: &mut GraphSpec, name: &'static str, attrs: common::EdgeFn| {
        let mut chars = name.chars();
        let a: &'static str = node_name(chars.next().unwrap());
        let b: &'static str = node_name(chars.next().unwrap());
        let (na, nb) = (nodes[a], nodes[b]);
        let length = ll(spec, na).distance(&ll(spec, nb)).round() as u32;
        ways.insert(name, spec.edge_with(na, nb, length, attrs));
    };
    for w in ["ab", "bd", "ac", "dc"] {
        way(&mut spec, w, motorway);
    }
    for w in ["ef", "eg", "fg"] {
        way(&mut spec, w, residential);
    }
    for w in ["kh", "hi", "ij", "lm", "mj", "il", "nk"] {
        way(&mut spec, w, motorway);
    }

    // no_right_turn from kh via hi to il: the forward search sees it on i -> l (keyed by its to
    // edge), the reverse search on h -> k (keyed by its from edge, vias and to opposing)
    let (kh, hi, il) = (ways["kh"], ways["hi"], ways["il"]);
    spec.modify(il, true, |de| {
        de.set_end_restriction(u32::from(K_AUTO_ACCESS));
    });
    spec.modify(kh, false, |de| {
        de.set_start_restriction(u32::from(K_AUTO_ACCESS));
    });
    for k in [kh, hi, il] {
        for dir in [true, false] {
            spec.modify(k, dir, |de| de.set_complex_restriction(true));
        }
    }
    spec.complex.push(ComplexSpec {
        from: (kh, true),
        to: (il, true),
        vias: vec![(hi, true)],
        attrs: no_right_turn,
    });
    spec.complex.push(ComplexSpec {
        from: (kh, false),
        to: (il, false),
        vias: vec![(hi, false)],
        attrs: no_right_turn,
    });

    AstarTile {
        spec,
        nodes,
        ways,
        points,
    }
}

fn node_name(c: char) -> &'static str {
    match c {
        'a' => "a",
        'b' => "b",
        'c' => "c",
        'd' => "d",
        'e' => "e",
        'f' => "f",
        'g' => "g",
        'h' => "h",
        'i' => "i",
        'j' => "j",
        'k' => "k",
        'l' => "l",
        'm' => "m",
        'n' => "n",
        _ => panic!("unknown node {c}"),
    }
}

/// `make_tile` + `get_graph_reader`: the tile written to disk and a reader over it, checked to
/// hold the expected 28 directed edges.
pub fn make_tile(g: &AstarTile) -> (Fixture, GraphReader) {
    let fx = common::write_fixture(&g.spec);
    let reader = common::reader(&fx);
    let tile = reader
        .get_graph_tile(tile_id())
        .expect("Unable to load test tile!");
    assert_eq!(
        tile.header().directededgecount(),
        28,
        "test-tiles does not contain expected number of edges"
    );
    assert!(
        reader
            .get_graph_tile(GraphId::new(tile_id().tileid(), 2, 0))
            .is_some()
    );
    (fx, reader)
}

/// `create_costing_options` + `CreateModeCosting`.
pub fn mode_costing(
    costing: Type,
    costing_options: &serde_json::Value,
) -> (Options, ModeCosting, TravelMode) {
    let mut options = Options {
        costing_type: costing as i32,
        ..Default::default()
    };
    let doc = serde_json::json!({ "costing_options": costing_options });
    let mut warnings = Vec::new();
    parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings).unwrap();
    let (mc, mode) = CostFactory::default()
        .create_mode_costing(&options)
        .unwrap();
    (options, mc, mode)
}

/// `set_hierarchy_limits(cost, bdir)`: the defaults the worker applies (from an empty config).
pub fn set_hierarchy_limits(mc: &mut ModeCosting, mode: TravelMode, algorithm: &str) {
    let config = config::Config::default();
    let hl_config = parse_hierarchy_limits_from_config(&config, algorithm, true);
    let cost = Arc::get_mut(mc[mode.0 as usize].as_mut().unwrap()).unwrap();
    let mut limits = cost.base().hierarchy_limits().to_vec();
    check_hierarchy_limits(
        &mut limits,
        cost,
        &proto::costing::Options::default(),
        &hl_config,
        false,
        true,
    );
    cost.base_mut().set_hierarchy_limits(limits);
}

/// `locations_from_ll` + `loki_worker.locate(request)` on `test::make_config` with the
/// reader's tile dir, for a request carrying `options`' costing.
pub fn locate(reader: &GraphReader, points: &[PointLL], options: &Options) -> Vec<Location> {
    let mut conf = common::test_make_config("", &[], &[]);
    conf.put("mjolnir.tile_dir", reader.tile_dir()).unwrap();
    conf.put("mjolnir.id_table_size", "1000").unwrap();
    let shared = Arc::new(GraphReader::new(&conf.get_child("mjolnir").unwrap()).unwrap());
    let deps = loki::worker::LokiDeps::from_config(&conf, &shared, None);
    let mut loki = loki::worker::LokiWorker::new(&conf, shared, deps).unwrap();
    let mut options = options.clone();
    options.locations = points
        .iter()
        .map(|p| Location {
            ll: Some(common::latlng(p.lng(), p.lat())),
            ..Default::default()
        })
        .collect();
    let mut api = Api {
        options: Some(options),
        ..Default::default()
    };
    loki.locate(&mut api).unwrap();
    loki.cleanup();
    api.options.unwrap().locations
}

/// `loki_worker.locate(request)` on a synthetic graph: the synthetic tiles carry no edge bins
/// for loki's search, so points (which lie on the straight edges by construction) are
/// projected onto every directed edge. A point at a node correlates to the node's outbound
/// (percent 0, begin node) and inbound (percent 1, end node) edges, as loki snaps to nodes.
pub fn locate_spec(spec: &GraphSpec, points: &[PointLL]) -> Vec<Location> {
    points
        .iter()
        .map(|&p| {
            let mut edges = Vec::new();
            for (k, e) in spec.edges.iter().enumerate() {
                let dirs: &[bool] = if e.both { &[true, false] } else { &[true] };
                for &forward in dirs {
                    let (a, b) = if forward { (e.a, e.b) } else { (e.b, e.a) };
                    let (pa, pb) = (spec.nodes[a].ll, spec.nodes[b].ll);
                    let (dx, dy) = (pb.lng() - pa.lng(), pb.lat() - pa.lat());
                    let t = (((p.lng() - pa.lng()) * dx + (p.lat() - pa.lat()) * dy)
                        / (dx * dx + dy * dy))
                        .clamp(0.0, 1.0);
                    let proj = PointLL::new(pa.lng() + t * dx, pa.lat() + t * dy);
                    if proj.distance(&p) < 1.0 {
                        let t = if t < 1e-9 {
                            0.0
                        } else if t > 1.0 - 1e-9 {
                            1.0
                        } else {
                            t
                        };
                        edges.push(common::path_edge(spec.edge_id(k, forward), t, pa, pb));
                    }
                }
            }
            let mut loc = common::location(edges);
            loc.ll = Some(common::latlng(p.lng(), p.lat()));
            loc
        })
        .collect()
}

/// `test/data/<name>`.
pub fn fixture_dir(name: &str) -> std::path::PathBuf {
    std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            std::path::PathBuf::from,
        )
        .join("test/data")
        .join(name)
}

/// `test::make_config(tile_dir)`.
pub fn make_config(tile_dir: &std::path::Path) -> config::Config {
    common::test_make_config(tile_dir.to_str().unwrap(), &[], &[])
}

/// `route_tester`: `ParseApi`, loki route, thor route and odin narrate on a config.
pub struct RouteTester {
    pub reader: Arc<GraphReader>,
    pub loki: loki::worker::LokiWorker,
    pub thor: ThorWorker,
    pub odin: odin::OdinWorker,
}

impl RouteTester {
    pub fn new(conf: &config::Config) -> Self {
        let reader = Arc::new(GraphReader::new(&conf.get_child("mjolnir").unwrap()).unwrap());
        let deps = loki::worker::LokiDeps::from_config(
            conf,
            &reader,
            Some(Arc::new(thor::route_matcher::ThorRouteMatcher)),
        );
        let loki = loki::worker::LokiWorker::new(conf, Arc::clone(&reader), deps).unwrap();
        let thor = ThorWorker::new(conf, Some(Arc::clone(&reader))).unwrap();
        let odin = odin::OdinWorker::new(conf);
        Self {
            reader,
            loki,
            thor,
            odin,
        }
    }

    pub fn test(&mut self, request: &str) -> Result<Api, errors::ValhallaError> {
        let mut api = Api::default();
        if let Err(e) = worker::parse_api(request, proto::options::Action::Route, &mut api) {
            panic!("{e}");
        }
        let r = self
            .loki
            .route(&mut api)
            .and_then(|()| self.thor.route(&mut api))
            .and_then(|()| self.odin.narrate(&mut api));
        self.loki.cleanup();
        self.thor.cleanup();
        r.map(|()| api)
    }
}

/// The street names of every maneuver of the first route, each maneuver's names joined by
/// spaces, as the C++ tests collect them.
pub fn maneuver_names(api: &Api) -> Vec<String> {
    api.directions.as_ref().unwrap().routes[0]
        .legs
        .iter()
        .flat_map(|leg| &leg.maneuver)
        .map(|m| {
            m.street_name
                .iter()
                .map(|n| n.value.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// The number of maneuvers of the first leg of the first route.
pub fn maneuver_count(api: &Api) -> usize {
    api.directions.as_ref().unwrap().routes[0].legs[0]
        .maneuver
        .len()
}
