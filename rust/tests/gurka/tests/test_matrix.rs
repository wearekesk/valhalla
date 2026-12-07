//! Port of `test/gurka/test_matrix.cc`.

#![allow(
    clippy::doc_markdown,
    clippy::float_cmp,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use baldr::predicted_speeds::K_BUCKETS_PER_WEEK;
use baldr::traffic_tile::{TrafficSpeed, TrafficTileHeader};
use baldr::{DirectedEdge, GraphId, GraphTile, NodeInfo, TimeInfo, TransitDeparture};
use graph_reader::GraphReader;
use gurka::detail::{map_to_coordinates, map_to_coordinates_default, to_lls};
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, buildtiles_with, do_action_matrix};
use loki::worker::{LokiDeps, LokiWorker};
use midgard::pointll::PointLL;
use proto::matrix::Algorithm;
use proto::options::Action;
use proto::{Api, Costing};
use serde_json::Value;
use sif::{Cost, CostPtr, DynamicCost, DynamicCostBase, EdgeLabel, ModeCosting, TravelMode};
use thor::costmatrix::CostMatrix;
use thor::dijkstras::DijkstrasReach;
use thor::matrixalgorithm::matrix_algo_to_string;
use thor::worker::{ThorWorker, check_hierarchy_limits, parse_hierarchy_limits_from_config};

type Opts = HashMap<String, String>;

fn opts(kvs: &[(&str, &str)]) -> Opts {
    kvs.iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn tz_path() -> String {
    test_utils::resolve("test/data/tz.sqlite")
}

/// `gurka::do_action(Options::sources_to_targets, map, sources, targets, costing, options,
/// nullptr, &res)`: the api and the json response.
fn matrix(
    map: &Map,
    sources: &[&str],
    targets: &[&str],
    costing: &str,
    options: &Opts,
) -> (Api, Value) {
    let mut res = String::new();
    let api = do_action_matrix(
        Action::SourcesToTargets,
        map,
        sources,
        targets,
        costing,
        options,
        None,
        Some(&mut res),
        None,
    );
    let doc = serde_json::from_str(&res).expect("json response");
    (api, doc)
}

fn warnings(api: &Api) -> &[proto::CodedDescription] {
    api.info.as_ref().map_or(&[][..], |i| &i.warnings[..])
}

fn m(api: &Api) -> &proto::Matrix {
    api.matrix.as_ref().expect("matrix")
}

fn update_traffic_on_edges(
    reader: &GraphReader,
    header: &TrafficTileHeader,
    index: u32,
    current: &mut TrafficSpeed,
    edge_name: &str,
    closure_map: &Map,
    speed: u32,
) {
    let front = &edge_name[..1];
    let back = &edge_name[edge_name.len() - 1..];
    for node in [front, back] {
        let tile_id = GraphId::from_value(header.tile_id);
        let edge = gurka::find_edge(reader, &closure_map.nodes, edge_name, node).0;
        if edge.tile_base() == tile_id && edge.id() == index {
            current.set_breakpoint1(255);
            current.set_overall_encoded_speed(speed >> 1);
            current.set_encoded_speed1(speed >> 1);
        }
    }
}

fn check_matrix_empty(result: &Value) {
    for origin_row in result["sources_to_targets"].as_array().unwrap() {
        for v in origin_row.as_array().unwrap() {
            for metric in ["distance", "time"] {
                assert!(v.get(metric).is_some());
                assert!(v[metric].is_null(), "Expected null, got {}", v[metric]);
            }
        }
    }
}

fn check_matrix(
    result: &Value,
    exp_times: &[f32],
    valid_traffic: bool,
    metric: &str,
    matrix_type: Algorithm,
) {
    let mut i = 0usize;
    for origin_row in result["sources_to_targets"].as_array().unwrap() {
        let origin_td = origin_row.as_array().unwrap();
        for v in origin_td {
            let msg = format!(
                "Problem at source {} and target {} (index {i}), {metric}",
                i / origin_td.len(),
                i % origin_td.len()
            );
            assert!(v.get(metric).is_some(), "{msg}");
            let actual = v[metric].as_f64().unwrap_or(f64::NAN) as f32;
            assert!(
                (actual - exp_times[i]).abs() <= 0.01,
                "{msg}: {actual} vs {}",
                exp_times[i]
            );
            if valid_traffic {
                assert!(v.get("date_time").is_some(), "{msg}");
                assert!(v["date_time"] != "", "{msg}");
            }
            i += 1;
        }
    }
    let algo = result["algorithm"].as_str().unwrap();
    assert_eq!(algo, matrix_algo_to_string(matrix_type));
}

fn build(
    layout: &NodeLayout,
    ways: &Ways,
    nodes: &Nodes,
    relations: &Relations,
    workdir: &str,
    options: &[(&str, &str)],
) -> Map {
    let mut config_options: Vec<(String, String)> =
        vec![("mjolnir.concurrency".into(), "1".into())];
    for (k, v) in options {
        config_options.push(((*k).to_owned(), (*v).to_owned()));
    }
    buildtiles_with(layout, ways, nodes, relations, workdir, config_options)
}

fn traffic_map() -> MutexGuard<'static, Map> {
    static SUITE: OnceLock<Mutex<Map>> = OnceLock::new();
    SUITE
        .get_or_init(|| {
            let gridsize = 100.0;
            let ascii_map = r"
      A-------1---B-----C-----D-----E-----F---2------G
    ";
            let ways = gurka::ways! {
                "AB" => {"highway" => "primary", "maxspeed" => "100"},
                "BC" => {"highway" => "primary", "maxspeed" => "100"},
                "CD" => {"highway" => "primary", "maxspeed" => "100"},
                "DE" => {"highway" => "primary", "maxspeed" => "100"},
                "EF" => {"highway" => "primary", "maxspeed" => "100"},
                "FG" => {"highway" => "primary", "maxspeed" => "100"},
            };
            let layout = map_to_coordinates_default(ascii_map, gridsize);
            let traffic = test_utils::resolve("test/data/matrix_traffic_time/traffic.tar");
            let tz = tz_path();
            // also turn on the reverse connection search; there's no real test for it
            let map = build(
                &layout,
                &ways,
                &Nodes::new(),
                &Relations::new(),
                "test/data/matrix_traffic_time",
                &[
                    ("service_limits.max_timedep_distance_matrix", "50000"),
                    ("mjolnir.traffic_extract", &traffic),
                    ("mjolnir.timezone", &tz),
                    ("thor.costmatrix_check_reverse_connection", "1"),
                    ("mjolnir.shortcuts", "0"),
                ],
            );

            test_utils::build_live_traffic_data_default(&map.config);
            test_utils::customize_live_traffic_data(&map.config, |reader, tile, index, current| {
                // update traffic speeds, set them to some low value
                for fwd in ways.keys() {
                    let rev: String = fwd.chars().rev().collect();
                    update_traffic_on_edges(reader, tile, index, current, fwd, &map, 4);
                    update_traffic_on_edges(reader, tile, index, current, &rev, &map, 4);
                }
            });
            Mutex::new(map)
        })
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A costing that records the time infos with which `EdgeCost` is first called for each edge.
struct SimpleCost {
    base: DynamicCostBase,
    time_infos: Mutex<Vec<TimeInfo>>,
    seen_edges: Mutex<HashSet<GraphId>>,
}

impl SimpleCost {
    fn new(options: &Costing) -> Self {
        let evaluator: Arc<dyn baldr::ConditionalEvaluator> =
            Arc::new(baldr::TzConditionalEvaluator);
        Self {
            base: DynamicCostBase::new(
                options,
                TravelMode::Drive,
                u32::from(baldr::K_AUTO_ACCESS),
                false,
                evaluator,
            ),
            time_infos: Mutex::new(Vec::new()),
            seen_edges: Mutex::new(HashSet::new()),
        }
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
        _departure: Option<&TransitDeparture>,
        _curr_time: u32,
    ) -> sif::Result<Cost> {
        Err(sif::Error::Runtime(
            "We shouldnt be testing transit edges".into(),
        ))
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        _tile: &GraphTile,
        time_info: &TimeInfo,
        _flow_sources: &mut u8,
    ) -> Cost {
        // only gather time infos for edges when they are first reached to make sure the time_info
        // objects are not from recosting, where we certainly have the correct time
        if self.seen_edges.lock().unwrap().insert(edgeid) {
            self.time_infos.lock().unwrap().push(*time_info);
        }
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

#[test]
fn matrix_traffic_test_matrix_no_traffic() {
    let map = traffic_map();
    // no traffic, so this is CostMatrix
    let (_, res_doc) = matrix(&map, &["1", "2"], &["1", "2"], "auto", &Opts::new());
    check_matrix(
        &res_doc,
        &[0.0, 115.0, 115.0, 0.0],
        false,
        "time",
        Algorithm::CostMatrix,
    );
}

#[test]
fn matrix_traffic_test_td_matrix_live_traffic() {
    let map = traffic_map();
    let options = opts(&[
        ("/date_time/type", "0"),
        ("/costing_options/auto/speed_types/0", "current"),
    ]);

    // forward tree
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1", "2"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 898.0, 898.0, 0.0],
        true,
        "time",
        Algorithm::TimeDistanceMatrix,
    );
    assert_eq!(warnings(&result).len(), 0);

    // forward search, date_time on the locations, 2nd location has pointless date_time
    let options = opts(&[
        ("/sources/0/date_time", "current"),
        ("/sources/1/date_time", "2016-07-03T08:06"),
        ("/costing_options/auto/speed_types/0", "current"),
    ]);
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1", "2"], "auto", &options);
    // the second origin can't respect time (no historical data)
    check_matrix(
        &res_doc,
        &[0.0, 898.0, 115.0, 0.0],
        false,
        "time",
        Algorithm::TimeDistanceMatrix,
    );
    assert_eq!(warnings(&result).len(), 0);

    let options = opts(&[
        ("/sources/0/date_time", "current"),
        ("/sources/1/date_time", "2016-07-03T08:06"),
        ("/costing_options/auto/speed_types/0", "current"),
        ("/prioritize_bidirectional", "1"),
    ]);
    let (_, res_doc) = matrix(&map, &["1", "2"], &["1", "2"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 898.0, 115.0, 0.0],
        false,
        "time",
        Algorithm::CostMatrix,
    );
}

#[test]
fn matrix_traffic_test_cost_matrix_live_traffic() {
    let map = traffic_map();
    let options = opts(&[
        ("/date_time/type", "0"),
        ("/costing_options/auto/speed_types/0", "current"),
        ("/prioritize_bidirectional", "1"),
    ]);

    // forward tree
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1", "2"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 898.0, 898.0, 0.0],
        true,
        "time",
        Algorithm::CostMatrix,
    );
    assert_eq!(warnings(&result).len(), 0);

    // bidir matrix allows less targets than sources and date_time on the sources
    let options = opts(&[
        ("/sources/0/date_time", "2016-07-03T08:06"),
        ("/sources/1/date_time", "current"),
        ("/costing_options/auto/speed_types/0", "current"),
        ("/prioritize_bidirectional", "1"),
    ]);
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1"], "auto", &options);
    check_matrix(&res_doc, &[0.0, 898.0], true, "time", Algorithm::CostMatrix);
    assert_eq!(warnings(&result).len(), 0);

    // we don't support date_time on the targets
    let options = opts(&[
        ("/targets/0/date_time", "2016-07-03T08:06"),
        ("/costing_options/auto/speed_types/0", "current"),
        ("/prioritize_bidirectional", "1"),
    ]);
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 115.0],
        false,
        "time",
        Algorithm::CostMatrix,
    );
    assert_eq!(warnings(&result).len(), 1);
    assert_eq!(warnings(&result)[0].code, 206);
}

#[test]
fn matrix_traffic_test_disallowed_request() {
    let mut map = traffic_map();
    map.config
        .put("service_limits.max_timedep_distance_matrix", "0")
        .unwrap();
    let options = opts(&[("/date_time/type", "0")]);
    let (result, _) = matrix(&map, &["1", "2"], &["1", "2"], "auto", &options);

    assert_eq!(warnings(&result).len(), 0);
    let o = result.options.as_ref().unwrap();
    for loc in &o.sources {
        assert_eq!(loc.date_time, "");
    }
    for loc in &o.targets {
        assert_eq!(loc.date_time, "");
    }

    // revert for other tests
    map.config
        .put("service_limits.max_timedep_distance_matrix", "50000")
        .unwrap();
}

#[test]
fn matrix_traffic_test_td_sources() {
    let map = traffic_map();
    // more sources than targets and arrive_by should work
    let options = opts(&[
        ("/date_time/type", "2"),
        ("/date_time/value", "2016-07-03T08:06"),
    ]);
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 115.0],
        true,
        "time",
        Algorithm::TimeDistanceMatrix,
    );
    assert_eq!(warnings(&result).len(), 0);

    // more targets than sources with date_time.type = 2 are disallowed
    let options = opts(&[
        ("/date_time/type", "2"),
        ("/date_time/value", "2016-07-03T08:06"),
    ]);
    let (result, res_doc) = matrix(&map, &["1"], &["1", "2"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 115.0],
        false,
        "time",
        Algorithm::CostMatrix,
    );
    assert_eq!(warnings(&result)[0].code, 202);
    assert_eq!(warnings(&result).len(), 1);

    // date_time on the sources, disallowed reverse
    let options = opts(&[
        ("/sources/0/date_time", "current"),
        ("/sources/1/date_time", "2016-07-03T08:06"),
        ("/costing_options/auto/speed_types/0", "current"),
    ]);
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 115.0],
        false,
        "time",
        Algorithm::CostMatrix,
    );
    assert_eq!(warnings(&result)[0].code, 201);
    assert_eq!(warnings(&result).len(), 1);
}

#[test]
fn matrix_traffic_test_td_targets() {
    let map = traffic_map();
    // more targets than sources are allowed
    let options = opts(&[("/date_time/type", "0"), ("/date_time/value", "current")]);
    let (result, res_doc) = matrix(&map, &["1"], &["1", "2"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 898.0],
        true,
        "time",
        Algorithm::TimeDistanceMatrix,
    );
    assert_eq!(warnings(&result).len(), 0);

    // more sources than targets with date_time.type = 1 are disallowed
    let options = opts(&[
        ("/date_time/type", "1"),
        ("/date_time/value", "2016-07-03T08:06"),
    ]);
    let (result, res_doc) = matrix(&map, &["1", "2"], &["1"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 115.0],
        false,
        "time",
        Algorithm::CostMatrix,
    );
    assert_eq!(warnings(&result).len(), 1);
    assert_eq!(warnings(&result)[0].code, 201);

    // date_time on the targets, disallowed forward
    let options = opts(&[
        ("/targets/0/date_time", "current"),
        ("/targets/1/date_time", "2016-07-03T08:06"),
    ]);
    let (result, res_doc) = matrix(&map, &["1"], &["1", "2"], "auto", &options);
    check_matrix(
        &res_doc,
        &[0.0, 115.0],
        false,
        "time",
        Algorithm::CostMatrix,
    );
    assert_eq!(warnings(&result).len(), 1);
    assert_eq!(warnings(&result)[0].code, 202);
}

// hierarchy limits are managed by thor's worker, since we call the algorithms directly here, we
// have to do this manually
fn set_hierarchy_limits(cost: &mut dyn DynamicCost, pt: &config::Config) {
    let opts = proto::costing::Options::default();
    let hl_config = parse_hierarchy_limits_from_config(pt, "costmatrix", true);
    let mut limits = cost.base().hierarchy_limits.clone();
    check_hierarchy_limits(&mut limits, cost, &opts, &hl_config, false, true);
    cost.base_mut().hierarchy_limits = limits;
}

fn build_matrix_request(
    sources: &[&str],
    targets: &[&str],
    costing: &str,
    options: &Opts,
    map: &Map,
) -> String {
    let sources_lls = to_lls(&map.nodes, sources);
    let targets_lls = to_lls(&map.nodes, targets);
    gurka::detail::build_valhalla_request(
        &["sources", "targets"],
        &[sources_lls, targets_lls],
        costing,
        options,
        "break",
    )
}

/// This test goes a little deeper in making sure that CostMatrix is actually pushing forward
/// time on one search tree and using invalid times on the reverse tree. We construct our own
/// little costing class that keeps track of the time info objects with which its EdgeCost method
/// is called.
///
/// We expect there to be similar counts of invalid and valid time info objects, and the maximum
/// value for "seconds_from_now" should be some non-zero value
#[test]
fn matrix_traffic_test_cost_matrix_pathfinding() {
    let map = traffic_map();
    let reader = Arc::new(GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap());
    let deps = LokiDeps::from_config(&map.config, &reader, None);
    let mut loki_worker = LokiWorker::new(&map.config, Arc::clone(&reader), deps).unwrap();
    loki_worker
        .search_mut()
        .reach_mut()
        .set_exact_expansion(Some(Box::new(DijkstrasReach::new(&map.config))));

    let test_request = build_matrix_request(
        &["1", "2"],
        &["1", "2"],
        "auto",
        &opts(&[("/date_time/type", "0")]),
        &map,
    );
    let mut request = Api::default();
    valhalla::worker::parse_api(&test_request, Action::SourcesToTargets, &mut request).unwrap();
    loki_worker.matrix(&mut request).unwrap();
    ThorWorker::adjust_locations(&mut request);

    let o = request.options.as_ref().unwrap();
    let mut cost = SimpleCost::new(&o.costings[&o.costing_type]);
    set_hierarchy_limits(&mut cost, &map.config);
    let cost = Arc::new(cost);
    let mut mode_costing: ModeCosting = Default::default();
    mode_costing[0] = Some(Arc::clone(&cost) as CostPtr);
    let mut cost_matrix = CostMatrix::default();
    cost_matrix
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();

    let time_infos = cost.time_infos.lock().unwrap();
    let invalid_count = time_infos.iter().filter(|a| !a.valid).count();
    let valid_count = time_infos.iter().filter(|a| a.valid).count();
    let max_seconds_from_now = time_infos
        .iter()
        .max_by_key(|a| a.seconds_from_now)
        .unwrap();

    assert_eq!(6, invalid_count);
    assert_eq!(7, valid_count);
    assert_eq!(2820, max_seconds_from_now.seconds_from_now);
}

#[test]
fn stand_alone_cost_matrix_deadends() {
    // ABI has a turn restriction
    // F is a blocking node
    let ascii_map = r"
       I
       |
    A--B--C
       |  |
       |  D
       E
      1|
       |
       F--H
       .
       G

  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential", "oneway" => "yes"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "BE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FH" => {"highway" => "residential"},
        "FG" => {"highway" => "residential"},
        "BI" => {"highway" => "residential"},
    };
    let nodes = gurka::nodes! {"F" => {"barrier" => "block"}};
    let relations = vec![gurka::Relation {
        members: vec![
            gurka::RelationMember::new(gurka::way_member, "AB", "from"),
            gurka::RelationMember::new(gurka::node_member, "B", "via"),
            gurka::RelationMember::new(gurka::way_member, "BI", "to"),
        ],
        tags: gurka::tags! {"type" => "restriction", "restriction" => "no_left_turn"},
    }];

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(
        &layout,
        &ways,
        &nodes,
        &relations,
        "test/data/costmatrix_deadends",
        &[],
    );

    // test that the we're taking the u-turn at D to get from A -> I because of the ABI turn
    // restriction
    {
        let (_, res_doc) = matrix(&map, &["A"], &["I"], "auto", &Opts::new());
        check_matrix(&res_doc, &[1.5], false, "distance", Algorithm::CostMatrix);
    }

    // then we force to go 1 -> F to hit a blocking node, doing a u-turn and go back the same way
    {
        let (_, res_doc) = matrix(
            &map,
            &["1"],
            &["B"],
            "auto",
            &opts(&[("/sources/0/preferred_side", "opposite")]),
        );
        check_matrix(&res_doc, &[0.8], false, "distance", Algorithm::CostMatrix);
    }

    // empty result if no connection can be found at all
    {
        let (_, res_doc) = matrix(&map, &["C"], &["A"], "auto", &Opts::new());
        check_matrix_empty(&res_doc);
    }
}

fn first_cell(res_doc: &Value) -> &Value {
    &res_doc["sources_to_targets"][0][0]
}

#[test]
fn stand_alone_cost_matrix_shapes() {
    // keep the same order in the map.nodes for encoding easily
    let ascii_map = r"
    A-B-C-D-E-F-G-H-I-J-K-------L
  ";
    let ways = gurka::ways! {
        "ABCDE" => {"highway" => "residential"},
        "EFGHIJK" => {"highway" => "residential"},
        "KL" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/costmatrix_shapes",
        &[],
    );

    // points of all nodes
    let vertices: Vec<PointLL> = map.nodes.values().copied().collect();

    // no shapes if not specified or "none"
    let (result, res_doc) = matrix(&map, &["A"], &["L"], "auto", &Opts::new());
    assert_eq!(m(&result).shapes[0], "");
    assert!(first_cell(&res_doc).get("shape").is_none());

    let mut options = opts(&[("/shape_format", "no_shape")]);
    let (result, res_doc) = matrix(&map, &["A"], &["L"], "auto", &options);
    assert_eq!(m(&result).shapes[0], "");
    assert!(first_cell(&res_doc).get("shape").is_none());

    // polyline5/6
    options.insert("/shape_format".into(), "polyline5".into());
    let encoded = midgard::encoded::encode(&vertices, 100_000);
    let (result, res_doc) = matrix(&map, &["A"], &["L"], "auto", &options);
    assert_eq!(m(&result).shapes[0], encoded);
    assert_eq!(first_cell(&res_doc)["shape"], Value::from(encoded.as_str()));

    options.insert("/shape_format".into(), "polyline6".into());
    let encoded = midgard::encoded::encode(&vertices, 1_000_000);
    let (result, res_doc) = matrix(&map, &["A"], &["L"], "auto", &options);
    assert_eq!(m(&result).shapes[0], encoded);
    assert_eq!(first_cell(&res_doc)["shape"], Value::from(encoded.as_str()));

    // geojson
    options.insert("/shape_format".into(), "geojson".into());
    let (result, res_doc) = matrix(&map, &["A"], &["L"], "auto", &options);
    assert_eq!(m(&result).shapes[0], encoded); // has the encoded polyline6 in PBF
    let gj_shp = &first_cell(&res_doc)["shape"];
    assert!(gj_shp.is_object());
    assert_eq!(gj_shp["coordinates"].as_array().unwrap().len(), 12);
    assert_eq!(gj_shp["type"], Value::from("LineString"));

    // trivial route
    // has a bug: https://github.com/valhalla/valhalla/issues/4433, but it's band-aided for now
    // floating point crap makes this fail though, it adds a tiny little bit on both ends,
    // resulting in 4 (not 2) points
    options.insert("/shape_format".into(), "polyline6".into());
    let _encoded = midgard::encoded::encode_default(&[map.nodes["G"], map.nodes["H"]]);
    let _ = matrix(&map, &["G"], &["H"], "auto", &options);

    // trivial route reverse
    // has a bug: https://github.com/valhalla/valhalla/issues/4433, but it's band-aided for now
    options.insert("/shape_format".into(), "polyline6".into());
    let _encoded = midgard::encoded::encode_default(&[map.nodes["H"], map.nodes["G"]]);
    let _ = matrix(&map, &["H"], &["G"], "auto", &options);

    // timedistancematrix
    options.insert("/shape_format".into(), "geojson".into());
    let (result, res_doc) = matrix(&map, &["A"], &["L"], "pedestrian", &options);
    assert!(first_cell(&res_doc).get("shape").is_none());
    assert_eq!(warnings(&result).len(), 1);
    assert_eq!(warnings(&result)[0].code, 207);
    assert_eq!(res_doc["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(res_doc["warnings"][0]["code"].as_u64().unwrap(), 207);
}

/// `DateTimeTest`: checks both with and without time zones present.
struct DateTimeMaps {
    map: Map,
    map_tz: Map,
}

fn date_time_maps() -> &'static DateTimeMaps {
    static SUITE: OnceLock<DateTimeMaps> = OnceLock::new();
    SUITE.get_or_init(|| {
        let gridsize = 1500.0;

        // ~ are approximate time zone crossings
        let ascii_map = r"
      A----------B
      |          |
      C          D
      |          |
      ~          ~
      |          |
      |          |
      E          F
      |          |
      G----------H
    ";

        let ways = gurka::ways! {
            "AC" => {"highway" => "residential"},
            "CE" => {"highway" => "residential"},
            "EG" => {"highway" => "residential"},
            "GH" => {"highway" => "residential"},
            "HF" => {"highway" => "residential"},
            "FD" => {"highway" => "residential"},
            "DB" => {"highway" => "residential"},
            "BA" => {"highway" => "residential"},
        };

        let layout = map_to_coordinates(ascii_map, gridsize, PointLL::new(-8.5755, 42.1079));
        let map = build(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/time_zone_matrix_no_tz",
            &[],
        );
        let tz = tz_path();
        let map_tz = build(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/time_zone_matrix",
            &[
                ("mjolnir.timezone", &tz),
                ("service_limits.max_timedep_distance_matrix", "50000"),
            ],
        );
        DateTimeMaps { map, map_tz }
    })
}

fn check_date_times(
    request: &Api,
    res: &Value,
    target_offsets: &[&str],
    target_timezones: &[&str],
) {
    let o = request.options.as_ref().unwrap();
    for source_idx in 0..o.sources.len() {
        for target_idx in 0..o.targets.len() {
            let cell = &res["sources_to_targets"][source_idx][target_idx];
            assert!(cell.get("date_time").is_some());
            assert_eq!(
                cell["time_zone_offset"].as_str().unwrap(),
                target_offsets[target_idx]
            );
            assert_eq!(
                cell["time_zone_name"].as_str().unwrap(),
                target_timezones[target_idx]
            );
        }
    }
}

#[test]
fn date_time_test_depart_at_cost_matrix() {
    let maps = date_time_maps();
    let (api, res_doc) = matrix(
        &maps.map_tz,
        &["A", "G"],
        &["A", "G"],
        "auto",
        &opts(&[
            ("/prioritize_bidirectional", "1"),
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-10-30T09:00"),
        ]),
    );

    // sanity check
    assert_eq!(m(&api).algorithm(), Algorithm::CostMatrix);
    check_date_times(
        &api,
        &res_doc,
        &["+01:00", "+00:00"],
        &["Europe/Madrid", "Europe/Lisbon"],
    );
}

#[test]
fn date_time_test_depart_at_time_distance_matrix() {
    let maps = date_time_maps();
    let (api, res_doc) = matrix(
        &maps.map_tz,
        &["A", "G"],
        &["A", "G"],
        "bicycle",
        &opts(&[
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-10-30T09:00"),
        ]),
    );

    // sanity check
    assert_eq!(m(&api).algorithm(), Algorithm::TimeDistanceMatrix);
    check_date_times(
        &api,
        &res_doc,
        &["+01:00", "+00:00"],
        &["Europe/Madrid", "Europe/Lisbon"],
    );
}

#[test]
fn date_time_test_no_time_zone() {
    let maps = date_time_maps();
    let (_, res_doc) = matrix(
        &maps.map,
        &["A", "G"],
        &["A", "G"],
        "auto",
        &opts(&[
            ("/prioritize_bidirectional", "true"),
            ("/date_time/type", "1"),
            ("/date_time/value", "2020-10-30T09:00"),
        ]),
    );

    let cell = first_cell(&res_doc);
    assert!(cell.get("date_time").is_none());
    assert!(cell.get("time_zone_offset").is_none());
    assert!(cell.get("time_zone_name").is_none());
}

/// `INSTANTIATE_TEST_SUITE_P(connection_check, TestConnectionCheck, Values("1", "0"))`; the
/// instances share their work dir, so they run one after the other.
const CONNECTION_CHECK_PARAMS: [&str; 2] = ["1", "0"];

#[test]
fn test_connection_check_matrix_second_pass() {
    for param in CONNECTION_CHECK_PARAMS {
        // from no-thru to no-thru should trigger a second pass
        // JL has a forward destination-only,
        //   so K -> I also triggers second pass (see oneway at HK), but I -> K doesn't (no oneway)
        let ascii_map = r"
    A---B           I---J
    |   |           |   |
    |   E---F---G---H   |
    |   |           ↓   |
    C---D           K---L
  ";

        let mut ways = Ways::new();
        for node_pair in [
            "AB", "BE", "AC", "CD", "DE", "EF", "FG", "GH", "HI", "IJ", "JL", "HK", "KL",
        ] {
            ways.insert(node_pair.into(), gurka::tags! {"highway" => "residential"});
        }
        ways.get_mut("JL")
            .unwrap()
            .entry("motor_vehicle".into())
            .or_insert_with(|| "destination".into());
        ways.get_mut("HK")
            .unwrap()
            .entry("oneway".into())
            .or_insert_with(|| "true".into());

        let layout = map_to_coordinates_default(ascii_map, 50.0);
        let map = build(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/matrix_second_pass",
            &[
                ("thor.costmatrix.allow_second_pass", "1"),
                ("thor.costmatrix.check_reverse_connection", param),
            ],
        );
        let graph_reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();

        // Make sure the relevant edges are actually built as no-thru
        let fe_edge = gurka::find_edge_by_nodes(&graph_reader, &layout, "F", "E").1;
        let gh_edge = gurka::find_edge_by_nodes(&graph_reader, &layout, "G", "H").1;
        let jl_edge = gurka::find_edge_by_nodes(&graph_reader, &layout, "J", "L").1;
        assert!(fe_edge.not_thru());
        assert!(gh_edge.not_thru());
        assert!(jl_edge.destonly());

        // Simple single route from no-thru to no-thru
        {
            let (api, _) = matrix(&map, &["A"], &["J"], "auto", &Opts::new());
            assert!(m(&api).times[0] > 0.0);
            assert!(m(&api).second_pass[0]);
            assert!(warnings(&api)[0].description.contains('0'));
            assert_eq!(warnings(&api)[0].code, 400);
        }

        // I -> K (idx 1) should pass on the first try
        // K -> I (idx 2) should need a second pass
        {
            let (api, _) = matrix(&map, &["I", "K"], &["I", "K"], "auto", &Opts::new());
            let mx = m(&api);
            assert!(mx.times[1] > 0.0);
            assert!(!mx.second_pass[1]);
            assert!(mx.times[2] > 0.0);
            assert!(mx.second_pass[2]);
            assert!(mx.distances[2] > mx.distances[1]);
            assert!(mx.times[2] > mx.times[1]);

            // I -> I & K -> K shouldn't be processed a second time either
            assert!(!mx.second_pass[0]);
            assert!(!mx.second_pass[3]);
            assert!(warnings(&api)[0].description.contains('2'));
            assert_eq!(warnings(&api)[0].code, 400);
        }
    }
}

#[test]
fn stand_alone_matrix_second_pass_uses_filtered_edges() {
    // a source heading of 0 leaves only the dead-end edge "Ao" as a candidate and puts "oC" into
    // filtered_edges, so C is only reachable if the second pass merges the filtered edges back in
    let ascii_map = r"
    A
    |
    o---C
  ";
    let ways = gurka::ways! {
        "Ao" => {"highway" => "residential", "oneway" => "-1"},
        "oC" => {"highway" => "residential"},
    };
    let layout = map_to_coordinates_default(ascii_map, 50.0);
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/matrix_second_pass_filtered_edges",
        &[("thor.costmatrix.allow_second_pass", "1")],
    );

    let (api, _) = matrix(
        &map,
        &["o"],
        &["C"],
        "auto",
        &opts(&[("/sources/0/heading", "0")]),
    );
    assert!(m(&api).second_pass[0]);
    assert!(m(&api).distances[0] > 0);
    assert!(m(&api).distances[0] < 100_000_000); // not kMaxCost
}

fn encode_shape(nodes: &[&str], layout: &NodeLayout) -> String {
    let shape: Vec<PointLL> = nodes.iter().map(|n| layout[*n]).collect();
    midgard::encoded::encode(&shape, 1_000_000)
}

#[test]
fn test_connection_check_cost_matrix_trivial_routes() {
    for param in CONNECTION_CHECK_PARAMS {
        let ascii_map = r"
    A---B--2->-1--C---D
        |         |
        6         5
        |         |
        E--3---4--F
  ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "BC" => {"highway" => "residential", "oneway" => "yes"},
            "CD" => {"highway" => "residential"},
            "BE" => {"highway" => "residential"},
            "EF" => {"highway" => "residential"},
            "FC" => {"highway" => "residential"},
        };
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        let map = build(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/costmatrix_trivial",
            &[("thor.costmatrix.check_reverse_connection", param)],
        );

        let options = opts(&[("/shape_format", "polyline6")]);

        // test the against-oneway case
        {
            let (api, _) = matrix(&map, &["1"], &["2"], "auto", &options);
            assert_eq!(m(&api).distances[0], 2400);
            let encoded = encode_shape(&["1", "C", "F", "E", "B", "2"], &layout);
            assert_eq!(m(&api).shapes[0], encoded);
        }

        // test the oneway case
        {
            let (api, _) = matrix(&map, &["2"], &["1"], "auto", &options);
            assert_eq!(m(&api).distances[0], 400);
            assert_eq!(m(&api).shapes[0], encode_shape(&["2", "1"], &layout));
        }

        // test the normal trivial case
        {
            let (api, _) = matrix(&map, &["3"], &["4"], "auto", &options);
            assert_eq!(m(&api).distances[0], 400);
            assert_eq!(m(&api).shapes[0], encode_shape(&["3", "4"], &layout));
        }

        // test trivial case via connecting edge
        {
            let (api, _) = matrix(&map, &["4"], &["5"], "auto", &options);
            assert_eq!(m(&api).distances[0], 500);
            assert_eq!(m(&api).shapes[0], encode_shape(&["4", "F", "5"], &layout));
        }
    }
}

#[test]
fn test_connection_check_hgv_no_access_penalty() {
    for param in CONNECTION_CHECK_PARAMS {
        // if hgv_no_penalty is on we should still respect the maxweight restriction on CD
        // so we should take the next-best hgv=no edge with JK
        let ascii_map = r"
    A-1-------B----C----D----E--2-------F
                   |    |
                   J----K
                   |    |
                   |    |
                   L----M
           ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "residential", "hgv" => "no"},
            "BC" => {"highway" => "residential"},
            "CD" => {"highway" => "residential", "hgv" => "no", "maxweight" => "3.5"},
            "DE" => {"highway" => "residential"},
            "EF" => {"highway" => "residential", "hgv" => "no"},
            "CJ" => {"highway" => "residential"},
            "JK" => {"highway" => "residential", "hgv" => "no"},
            "JLMK" => {"highway" => "residential"},
            "KD" => {"highway" => "residential"},
        };

        let layout = map_to_coordinates_default(ascii_map, 100.0);
        let map = build(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/hgv_no_access_penalty",
            &[
                ("service_limits.max_timedep_distance_matrix", "50000"),
                ("thor.costmatrix.check_reverse_connection", param),
            ],
        );

        let cost_matrix = opts(&[
            ("/costing_options/truck/hgv_no_access_penalty", "2000"),
            ("/sources/0/date_time", "2024-03-20T09:00"),
            ("/prioritize_bidirectional", "1"),
        ]);
        let td_matrix = opts(&[
            ("/costing_options/truck/hgv_no_access_penalty", "2000"),
            ("/sources/0/date_time", "2024-03-20T09:00"),
        ]);

        // do both costmatrix & timedistancematrix
        for mut truck_options in [cost_matrix, td_matrix] {
            // by default, take the detour via LM
            // NOTE, we're not snapping to the hgv=no edges either
            {
                let (api, _) = matrix(&map, &["1"], &["2"], "truck", &Opts::new());
                assert_eq!(m(&api).distances[0], 2500);
            }

            // with a high hgv_no_penalty also take the detour via LM, but do snap to the hgv=no
            // edges
            {
                let (api, _) = matrix(&map, &["1"], &["2"], "truck", &truck_options);
                // TODO(nils): timedistancematrix seems to have a tiny bug where time options
                // result in slightly less distances
                let d = m(&api).distances[0];
                assert!(d.abs_diff(3600) <= 2, "{d} vs 3600");
            }

            // with a low hgv_no_penalty take the JK edge
            {
                truck_options.insert(
                    "/costing_options/truck/hgv_no_access_penalty".into(),
                    "10".into(),
                );
                let (api, _) = matrix(&map, &["1"], &["2"], "truck", &truck_options);
                // TODO(nils): timedistancematrix seems to have a tiny bug where time options
                // result in slightly less distances
                let d = m(&api).distances[0];
                assert!(d.abs_diff(3000) <= 2, "{d} vs 3000");
            }
        }
    }
}

fn assert_verbose_members(res_doc: &Value) {
    for i in 0..4 {
        for j in 0..4 {
            let cell = &res_doc["sources_to_targets"][i][j];
            for member in [
                "begin_heading",
                "end_heading",
                "begin_lat",
                "begin_lon",
                "end_lat",
                "end_lon",
            ] {
                assert!(cell.get(member).is_some(), "{i},{j} misses {member}");
            }
        }
    }
}

#[test]
fn test_connection_check_verbose_response() {
    for param in CONNECTION_CHECK_PARAMS {
        let ascii_map = r"
    A-1-------B----C----D----E--2-------F
                   |    |
                   J----K--5------N
                   |    |         \
                   |    |          \
                   3    4           6
                   |    |            \
                   L----M             \
                                       O
                                       |
                                       7
                                       |
                                       P
           ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "BC" => {"highway" => "residential"},
            "CD" => {"highway" => "residential"},
            "DE" => {"highway" => "residential"},
            "FE" => {"highway" => "residential"},
            "CJ" => {"highway" => "residential"},
            "JK" => {"highway" => "residential"},
            "JLMK" => {"highway" => "residential"},
            "KD" => {"highway" => "residential"},
            "KNOP" => {"highway" => "residential"},
        };

        let layout = map_to_coordinates_default(ascii_map, 100.0);
        let map = build(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/matrix_verbose_response",
            &[
                ("service_limits.max_timedep_distance_matrix", "50000"),
                ("thor.costmatrix.check_reverse_connection", param),
            ],
        );
        {
            let (api, res_doc) = matrix(
                &map,
                &["1", "2", "3", "4"],
                &["1", "2", "3", "4"],
                "auto",
                &opts(&[("/prioritize_bidirectional", "1")]),
            );

            // sanity check
            assert_eq!(m(&api).algorithm(), Algorithm::CostMatrix);
            assert_verbose_members(&res_doc);

            let heading = |i: usize, j: usize, which: &str| {
                res_doc["sources_to_targets"][i][j][which].as_f64().unwrap()
            };
            assert_eq!(heading(0, 1, "begin_heading"), 90.0);
            assert_eq!(heading(0, 1, "end_heading"), 90.0);
            assert_eq!(heading(1, 0, "begin_heading"), 270.0);
            assert_eq!(heading(1, 0, "end_heading"), 270.0);
            assert_eq!(heading(0, 2, "begin_heading"), 90.0);
            assert_eq!(heading(0, 2, "end_heading"), 180.0);
        }

        // check heading at long and winding edges
        {
            let (api, res_doc) = matrix(
                &map,
                &["1", "5", "6", "7"],
                &["1", "5", "6", "7"],
                "auto",
                &opts(&[
                    ("/prioritize_bidirectional", "1"),
                    ("/shape_format", "polyline6"),
                ]),
            );

            // sanity check
            assert_eq!(m(&api).algorithm(), Algorithm::CostMatrix);
            assert_verbose_members(&res_doc);

            let get_shape = |i: usize, j: usize| {
                res_doc["sources_to_targets"][i][j]["shape"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            };
            let get_heading = |i: usize, j: usize, which: &str| {
                res_doc["sources_to_targets"][i][j][which].as_f64().unwrap()
            };

            // 1 -> 5
            let (a, b) = (0, 1);
            assert_eq!(
                get_heading(a, b, "begin_heading"),
                90.0,
                "{}",
                get_shape(a, b)
            );
            assert_eq!(
                get_heading(a, b, "end_heading"),
                90.0,
                "{}",
                get_shape(a, b)
            );

            // 5 -> 1
            let (a, b) = (1, 0);
            assert_eq!(
                get_heading(a, b, "begin_heading"),
                270.0,
                "{}",
                get_shape(a, b)
            );
            assert_eq!(
                get_heading(a, b, "end_heading"),
                270.0,
                "{}",
                get_shape(a, b)
            );

            // 1 -> 6
            let (a, b) = (0, 2);
            assert_eq!(
                get_heading(a, b, "begin_heading"),
                90.0,
                "{}",
                get_shape(a, b)
            );
            assert_eq!(
                get_heading(a, b, "end_heading"),
                140.1,
                "{}",
                get_shape(a, b)
            );

            // 6 -> 1
            let (a, b) = (2, 0);
            assert_eq!(
                get_heading(a, b, "begin_heading"),
                320.1,
                "{}",
                get_shape(a, b)
            );
            assert_eq!(
                get_heading(a, b, "end_heading"),
                270.0,
                "{}",
                get_shape(a, b)
            );

            // 1 -> 7
            let (a, b) = (0, 3);
            assert_eq!(
                get_heading(a, b, "begin_heading"),
                90.0,
                "{}",
                get_shape(a, b)
            );
            assert_eq!(
                get_heading(a, b, "end_heading"),
                180.0,
                "{}",
                get_shape(a, b)
            );

            // 7 -> 1
            let (a, b) = (3, 0);
            assert_eq!(
                get_heading(a, b, "begin_heading"),
                0.0,
                "{}",
                get_shape(a, b)
            );
            assert_eq!(
                get_heading(a, b, "end_heading"),
                270.0,
                "{}",
                get_shape(a, b)
            );
        }
    }
}

fn check_trivial_matrix(map: &Map, layout: &NodeLayout) {
    let options = opts(&[("/shape_format", "polyline6")]);
    // 1 -> 2
    {
        let (api, _) = matrix(map, &["1"], &["2"], "auto", &options);
        assert_eq!(m(&api).distances[0], 300);
        assert_eq!(m(&api).shapes[0], encode_shape(&["1", "2"], layout));
    }

    // 1 -> 3
    {
        let (api, _) = matrix(map, &["1"], &["3"], "auto", &options);
        assert_eq!(m(&api).distances[0], 3300);
        assert_eq!(
            m(&api).shapes[0],
            encode_shape(&["1", "A", "B", "C", "D", "3"], layout)
        );
    }

    // 1 -> 2,3
    {
        let (api, _) = matrix(map, &["1"], &["2", "3"], "auto", &options);
        assert_eq!(m(&api).distances[0], 300);
        assert_eq!(m(&api).shapes[0], encode_shape(&["1", "2"], layout));
        assert_eq!(m(&api).distances[1], 3300);
        assert_eq!(
            m(&api).shapes[1],
            encode_shape(&["1", "A", "B", "C", "D", "3"], layout)
        );
    }

    // 1 -> 3,2
    {
        let (api, _) = matrix(map, &["1"], &["3", "2"], "auto", &options);
        assert_eq!(m(&api).distances[0], 3300);
        assert_eq!(
            m(&api).shapes[0],
            encode_shape(&["1", "A", "B", "C", "D", "3"], layout)
        );
        assert_eq!(m(&api).distances[1], 300);
        assert_eq!(m(&api).shapes[1], encode_shape(&["1", "2"], layout));
    }
}

#[test]
fn test_connection_check_multiple_trivial_routes() {
    for param in CONNECTION_CHECK_PARAMS {
        let ascii_map = r"
    B-------------C
    |             |
    |             |
    |             |
    A---2--1--3---D
  ";
        let ways = gurka::ways! {
            "AB" => {"highway" => "residential"},
            "BC" => {"highway" => "residential", "oneway" => "yes"},
            "CD" => {"highway" => "residential"},
            "DA" => {"highway" => "residential", "oneway" => "yes"},
        };
        let layout = map_to_coordinates_default(ascii_map, 100.0);
        let mut map = build(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/costmatrix_fail",
            &[("thor.costmatrix.check_reverse_connection", param)],
        );
        check_trivial_matrix(&map, &layout);
        // ensure consistent behavior regardless of whether we do the reverse connection check
        map.config
            .put("thor.costmatrix_check_reverse_connection", "1")
            .unwrap();
        check_trivial_matrix(&map, &layout);
    }
}

#[test]
fn stand_alone_trivial_route_begin_end_node() {
    let ascii_map = r"
    A--B--1------------C
       |               |
       E---------------F
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "BE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FC" => {"highway" => "residential"},
    };
    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/costmatrix_trivial_end_node",
        &[],
    );

    let options = opts(&[("/shape_format", "polyline6")]);
    let (api, _) = matrix(&map, &["1"], &["B"], "auto", &options);
    assert_eq!(m(&api).distances[0], 300);
    assert_eq!(m(&api).shapes[0], encode_shape(&["1", "B"], &layout));

    let (api, _) = matrix(&map, &["B"], &["1"], "auto", &options);
    assert_eq!(m(&api).distances[0], 300);
    assert_eq!(m(&api).shapes[0], encode_shape(&["B", "1"], &layout));
}

#[test]
fn stand_alone_trivial_keep_expanding() {
    // target candidates includes AB but should be penalized
    // so that path 1B, BC, Cx has less cost than the trivial one
    let ascii_map = r"
    A---1-----------B
                    |
                    |
                2   |
    D-----------x---C
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 25.0);
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/costmatrix_keep_expanding",
        &[("thor.costmatrix.check_reverse_connection", "1")],
    );

    let (result, _) = matrix(
        &map,
        &["1"],
        &["2"],
        "auto",
        &opts(&[("/targets/0/radius", "80")]),
    );
    assert_eq!(m(&result).distances[0], 500);
}

/// inbound source edges should be kept in case of node snapping, as long as there are targets
/// snapped to the same node (and vice versa)
#[test]
fn stand_alone_trivial_correlation() {
    let ascii_map = r"
    2
    A------B------------C-----D
    1                   |     |
                        |     |
                        F-----E
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "DE" => {"highway" => "residential"},
        "EF" => {"highway" => "residential"},
        "FC" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 2.0);
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/costmatrix_trivial_correlation",
        &[("thor.costmatrix.check_reverse_connection", "1")],
    );

    let (result, _) = matrix(&map, &["1"], &["2"], "auto", &Opts::new());
    assert_eq!(m(&result).distances[0], 0);
}

#[test]
fn stand_alone_cost_matrix_invariant_reverse_tree() {
    // with invariant time and a single departure instant shared by all sources, the reverse
    // trees cost edges with time-dependent speeds too, so path selection near the targets
    // respects predicted traffic at the departure time
    let ascii_map = r"
    A----B----C----D
         |         |
         E---------F
  ";
    // the maxspeed 100 edges are the direct route; they get congested predicted speeds below
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "maxspeed" => "60"},
        "BC" => {"highway" => "primary", "maxspeed" => "100"},
        "CD" => {"highway" => "primary", "maxspeed" => "100"},
        "BE" => {"highway" => "primary", "maxspeed" => "60"},
        "EF" => {"highway" => "primary", "maxspeed" => "60"},
        "FD" => {"highway" => "primary", "maxspeed" => "60"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let tz = tz_path();
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/costmatrix_invariant_reverse",
        &[
            ("service_limits.max_timedep_distance_matrix", "50000"),
            ("mjolnir.timezone", &tz),
            ("mjolnir.shortcuts", "0"),
        ],
    );

    test_utils::customize_historical_traffic(&map.config, |e| {
        Some([if e.speed() >= 90 { 5.0 } else { 40.0 }; K_BUCKETS_PER_WEEK as usize])
    });

    let mut options = opts(&[
        ("/costing_options/auto/speed_types/0", "predicted"),
        ("/date_time/type", "3"),
        ("/date_time/value", "2021-11-08T08:00"),
        ("/prioritize_bidirectional", "1"),
    ]);

    // A-B-C-D is shorter (1.5 km) and wins with non-temporal speeds, but its BC/CD edges
    // crawl at 5 km/h in predicted traffic; the detour A-B-E-F-D (1.9 km at 40 km/h) is the
    // correct path at the departure time. The reverse tree starts at D on the congested CD,
    // so it must see predicted speeds for the detour to win.
    let (bidir, _) = matrix(&map, &["A"], &["D"], "auto", &options);
    assert_eq!(m(&bidir).algorithm(), Algorithm::CostMatrix);
    assert!(m(&bidir).distances[0].abs_diff(1900) <= 10);

    // the exact unidirectional algorithm agrees on both path and duration
    options.remove("/prioritize_bidirectional");
    let (exact, _) = matrix(&map, &["A"], &["D"], "auto", &options);
    assert_eq!(m(&exact).algorithm(), Algorithm::TimeDistanceMatrix);
    assert!(m(&exact).distances[0].abs_diff(1900) <= 10);
    assert!((m(&bidir).times[0] - m(&exact).times[0]).abs() <= 5.0);
}

#[test]
fn stand_alone_max_distance_cutoff() {
    let ascii_map = r"
    A------B------C------D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    // force timedistancematrix via config
    let map = build(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/expansion_max_distance",
        &[("thor.source_to_target_algorithm", "timedistancematrix")],
    );

    // without max_distance: all targets should be reachable
    {
        let (_, res_doc) = matrix(&map, &["A"], &["B", "C", "D"], "auto", &Opts::new());
        let row = &res_doc["sources_to_targets"][0];
        assert!(
            !row[0]["distance"].is_null(),
            "A->B should be reachable without max_distance"
        );
        assert!(
            !row[1]["distance"].is_null(),
            "A->C should be reachable without max_distance"
        );
        assert!(
            !row[2]["distance"].is_null(),
            "A->D should be reachable without max_distance"
        );
    }

    // with max_distance=4500, only A->B should succeed
    {
        let options = opts(&[("/expansion_max_distance", "4500")]);
        let (_, res_doc) = matrix(&map, &["A"], &["B", "C", "D"], "auto", &options);
        let row = &res_doc["sources_to_targets"][0];
        assert!(
            !row[0]["distance"].is_null(),
            "A->B should be reachable with max_distance=4500"
        );
        assert!(
            row[1]["distance"].is_null(),
            "A->C should NOT be reachable with max_distance=4500"
        );
        assert!(
            row[2]["distance"].is_null(),
            "A->D should NOT be reachable with max_distance=4500"
        );
    }
}
