//! Port of `test/matrix.cc`.
//!
//! The utrecht cases need the `utrecht_tiles` fixture and are ignored until `xtask fixtures`
//! builds it; `default_matrix`/`slim_matrix`/`test_matrix_osrm` assert on the matrix pbf instead
//! of the JSON of `tyr::serializeMatrix` (tyr's). The `StandAlone` reservation cases and the
//! algorithm checks run on a synthetic grid.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::unreadable_literal,
    clippy::doc_markdown,
    clippy::needless_pass_by_value,
    clippy::needless_range_loop
)]

mod common;

use std::sync::Arc;

use graph_reader::GraphReader;
use loki::pbf::latlng;
use loki::worker::{LokiDeps, LokiWorker};
use midgard::PointLL;
use proto::costing::Type as CostingType;
use proto::options::Action;
use proto::{Api, Location, Options};
use sif::hierarchy_limits::{K_DEFAULT_EXPANSION_WITHIN_DIST_BIDIR, K_DEFAULT_MAX_UP_TRANSITIONS};
use sif::{CostPtr, ModeCosting, TravelMode};
use thor::costmatrix::CostMatrix;
use thor::dijkstras::DijkstrasReach;
use thor::matrix_action::MatrixWorker;
use thor::matrixalgorithm::K_MAX_COST;
use thor::search_support::adjust_locations;
use thor::timedistancematrix::TimeDistanceMatrix;

use common::{ALL_ACTIONS, GraphSpec, SimpleCost, make_config};

const K_THRESHOLD: u32 = 1;

fn loc(lng: f64, lat: f64) -> Location {
    Location {
        ll: Some(latlng(&PointLL::new(lng, lat))),
        ..Default::default()
    }
}

fn loki(reader: Arc<GraphReader>) -> LokiWorker {
    let deps = LokiDeps {
        factory: Arc::new(sif::CostFactory::default()),
        connectivity: None,
        sample: None,
        route_matcher: None,
    };
    let mut worker = LokiWorker::new(&make_config(&ALL_ACTIONS), reader, deps).expect("worker");
    // `loki::Reach` is a `thor::Dijkstras`
    worker
        .search_mut()
        .reach_mut()
        .set_exact_expansion(Some(Box::new(DijkstrasReach::default())));
    worker
}

fn matrix_request(sources: &[(f64, f64)], targets: &[(f64, f64)]) -> Api {
    let mut options = Options {
        action: Action::SourcesToTargets as i32,
        costing_type: CostingType::Auto as i32,
        sources: sources.iter().map(|&(x, y)| loc(x, y)).collect(),
        targets: targets.iter().map(|&(x, y)| loc(x, y)).collect(),
        ..Default::default()
    };
    // the default costing options `ParseApi` fills in
    let mut warnings = Vec::new();
    sif::parse_costing_options(
        &serde_json::json!({}),
        "/costing_options",
        &mut options,
        &mut warnings,
    )
    .expect("costing options");
    options.has_matrix_locations = Some(proto::options::HasMatrixLocations::MatrixLocations(
        u32::MAX,
    ));
    Api {
        options: Some(options),
        ..Default::default()
    }
}

/// Correlates the request like `loki_worker.matrix(request); thor_worker_t::adjust_locations`.
fn correlate(reader: &Arc<GraphReader>, request: &mut Api) {
    loki(reader.clone()).matrix(request).expect("loki matrix");
    adjust_locations(request);
}

/// `set_hierarchy_limits`: `check_hierarchy_limits` with the costmatrix defaults and no user
/// limits.
fn set_hierarchy_limits(cost: &mut CostPtr) {
    let c = Arc::get_mut(cost).expect("unique costing");
    let use_hl = c.base().use_hierarchy_limits();
    for (i, l) in c.base_mut().hierarchy_limits_mut().iter_mut().enumerate() {
        if use_hl {
            l.max_up_transitions = K_DEFAULT_MAX_UP_TRANSITIONS[i];
            l.expand_within_dist = K_DEFAULT_EXPANSION_WITHIN_DIST_BIDIR[i];
        }
    }
    c.base_mut().set_default_hierarchy_limits(true);
}

fn simple_mode_costing() -> ModeCosting {
    let mut mode_costing: ModeCosting = Default::default();
    let mut c = SimpleCost::ptr();
    set_hierarchy_limits(&mut c);
    mode_costing[0] = Some(c);
    mode_costing
}

/// A 4 x 3 grid of two way roads, ~68 m by ~111 m cells.
fn grid() -> (Arc<GraphReader>, Vec<PointLL>) {
    let mut nodes = Vec::new();
    for row in 0..3 {
        for col in 0..4 {
            nodes.push(PointLL::new(
                5.100 + f64::from(col) * 0.001,
                52.100 + f64::from(row) * 0.001,
            ));
        }
    }
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    for row in 0..3 {
        for col in 0..4 {
            let i = row * 4 + col;
            if col < 3 {
                spec.road(i, i + 1, &format!("row {row}"));
            }
            if row < 2 {
                spec.road(i, i + 4, &format!("col {col}"));
            }
        }
    }
    (Arc::new(common::build(&spec)), nodes)
}

const GRID_SOURCES: [(f64, f64); 3] = [(5.1005, 52.1000), (5.1020, 52.1015), (5.1030, 52.1006)];
const GRID_TARGETS: [(f64, f64); 4] = [
    (5.1005, 52.1000),
    (5.1015, 52.1020),
    (5.1001, 52.1012),
    (5.1025, 52.1010),
];

fn within_tolerance(v1: u32, v2: u32) -> bool {
    v1.abs_diff(v2) <= K_THRESHOLD
}

#[test]
fn matrix_costmatrix_and_timedistancematrix_agree() {
    let (reader, _) = grid();
    let mut request = matrix_request(&GRID_SOURCES, &GRID_TARGETS);
    correlate(&reader, &mut request);
    let mode_costing = simple_mode_costing();

    let mut cost_matrix = CostMatrix::default();
    assert!(
        cost_matrix
            .source_to_target(
                &mut request,
                &reader,
                &mode_costing,
                TravelMode::Drive,
                400_000.0
            )
            .unwrap()
    );
    let cm = request.matrix.take().unwrap();
    assert_eq!(cm.times.len(), 12);

    let mut td = TimeDistanceMatrix::default();
    td.source_to_target(
        &mut request,
        &reader,
        &mode_costing,
        TravelMode::Drive,
        400_000.0,
    )
    .unwrap();
    let tdm = request.matrix.take().unwrap();

    for i in 0..cm.times.len() {
        assert!(cm.times[i] < K_MAX_COST, "{i} not found");
        // costmatrix rounds the partial distances of both end edges, the time distance
        // matrix truncates them
        assert!(
            cm.distances[i].abs_diff(tdm.distances[i]) <= 2,
            "{i}: {} vs {}",
            cm.distances[i],
            tdm.distances[i]
        );
        assert!(
            within_tolerance(cm.times[i] as u32, tdm.times[i] as u32),
            "{i}: {} vs {}",
            cm.times[i],
            tdm.times[i]
        );
        assert_eq!(cm.from_indices[i], tdm.from_indices[i]);
        assert_eq!(cm.to_indices[i], tdm.to_indices[i]);
    }
    // source 0 and target 0 are the same location
    assert_eq!(cm.distances[0], 0);
    assert_eq!(tdm.distances[0], 0);
    assert_eq!(tdm.times[0], 0.0);
}

#[test]
fn matrix_costmatrix_is_symmetric_on_two_way_roads() {
    let (reader, _) = grid();
    let a = (5.1005, 52.1000);
    let b = (5.1025, 52.1010);
    let mode_costing = simple_mode_costing();

    let mut ab = matrix_request(&[a], &[b]);
    correlate(&reader, &mut ab);
    let mut cm = CostMatrix::default();
    cm.source_to_target(
        &mut ab,
        &reader,
        &mode_costing,
        TravelMode::Drive,
        400_000.0,
    )
    .unwrap();
    cm.clear();
    let mut ba = matrix_request(&[b], &[a]);
    correlate(&reader, &mut ba);
    cm.source_to_target(
        &mut ba,
        &reader,
        &mode_costing,
        TravelMode::Drive,
        400_000.0,
    )
    .unwrap();

    let (ab, ba) = (ab.matrix.unwrap(), ba.matrix.unwrap());
    // the same path, summed in the other order
    assert!((ab.times[0] - ba.times[0]).abs() < 1e-3);
    assert_eq!(ab.distances, ba.distances);
    assert!(ab.distances[0] > 0);
}

#[test]
fn matrix_timedistancematrix_forward_and_reverse() {
    let (reader, _) = grid();
    let mode_costing = simple_mode_costing();

    // fewer sources: forward expansion from each source
    let mut forward = matrix_request(&GRID_SOURCES[..2], &GRID_TARGETS);
    correlate(&reader, &mut forward);
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut forward,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    // fewer targets: reverse expansion from each target
    let mut reverse = matrix_request(&GRID_TARGETS, &GRID_SOURCES[..2]);
    correlate(&reader, &mut reverse);
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut reverse,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();

    let (f, r) = (forward.matrix.unwrap(), reverse.matrix.unwrap());
    assert_eq!(f.times.len(), 8);
    assert_eq!(r.times.len(), 8);
    for s in 0..2 {
        for t in 0..4 {
            let fi = s * 4 + t;
            let ri = t * 2 + s;
            assert!(
                within_tolerance(f.distances[fi], r.distances[ri]),
                "{s} {t}"
            );
            assert!(
                within_tolerance(f.times[fi] as u32, r.times[ri] as u32),
                "{s} {t}"
            );
        }
    }
}

#[test]
fn matrix_partial_matrix() {
    let (reader, _) = grid();
    let mode_costing = simple_mode_costing();
    let mut request = matrix_request(&[(5.1030, 52.1006)], &GRID_TARGETS);
    request.options.as_mut().unwrap().has_matrix_locations =
        Some(proto::options::HasMatrixLocations::MatrixLocations(2));
    correlate(&reader, &mut request);
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    let found = request
        .matrix
        .unwrap()
        .distances
        .iter()
        .filter(|&&d| d > 0)
        .count();
    assert_eq!(
        found, 2,
        " partial result did not find 2 results as expected"
    );
}

#[test]
fn matrix_costmatrix_shape_and_verbose() {
    let (reader, _) = grid();
    let mode_costing = simple_mode_costing();
    let mut request = matrix_request(&[(5.1005, 52.1000)], &[(5.1025, 52.1010)]);
    {
        let o = request.options.as_mut().unwrap();
        o.has_shape_format = Some(proto::options::HasShapeFormat::ShapeFormat(
            proto::ShapeFormat::Polyline6 as i32,
        ));
        o.has_verbose = Some(proto::options::HasVerbose::Verbose(true));
    }
    correlate(&reader, &mut request);
    let mut cm = CostMatrix::default();
    cm.source_to_target(
        &mut request,
        &reader,
        &mode_costing,
        TravelMode::Drive,
        400_000.0,
    )
    .unwrap();
    let m = request.matrix.unwrap();
    assert_ne!(m.shapes[0], "");
    let pts: Vec<PointLL> = midgard::encoded::decode(m.shapes[0].as_bytes(), 1e-6).unwrap();
    // the shape starts and ends at the snapped locations
    assert!((pts[0].lng() - 5.1005).abs() < 1e-5 && (pts[0].lat() - 52.1).abs() < 1e-5);
    let last = pts[pts.len() - 1];
    assert!((last.lng() - 5.1025).abs() < 1e-5 && (last.lat() - 52.101).abs() < 1e-5);
    assert!((m.begin_lat[0] - 52.1).abs() < 1e-5);
    assert!((m.end_lon[0] - 5.1025).abs() < 1e-5);
}

#[test]
fn matrix_abort_on_max_matrix_distance() {
    let (reader, _) = grid();
    let mode_costing = simple_mode_costing();
    let mut request = matrix_request(&GRID_SOURCES, &GRID_TARGETS);
    correlate(&reader, &mut request);
    let mut cm = CostMatrix::default();
    // a path distance threshold of 50 m only finds the trivial connections
    let all = cm
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            100.0,
        )
        .unwrap();
    assert!(!all);
    let m = request.matrix.unwrap();
    let found = m
        .distances
        .iter()
        .filter(|&&d| (d as f32) < K_MAX_COST)
        .count();
    assert!((1..12).contains(&found), "{found}");
    // failed connections are marked for a second pass
    assert!(m.second_pass.iter().any(|&b| b));
}

/// The matrix action picks the algorithm, warns about matrix_locations for costmatrix and
/// fills the matrix.
#[test]
fn matrix_action_select_optimal() {
    let (reader, _) = grid();
    let config = config::Config::from_value(serde_json::json!({
        "thor": {"source_to_target_algorithm": "select_optimal"},
        "service_limits": {"auto": {"max_matrix_distance": 400000.0}, "max_radius": 200}
    }))
    .unwrap();
    let mut worker = MatrixWorker::new(&config).unwrap();
    assert_eq!(worker.max_matrix_distance.get("auto"), Some(&400_000.0));
    assert_eq!(worker.max_matrix_distance.len(), 1);

    let mut request = matrix_request(&GRID_SOURCES, &GRID_TARGETS);
    loki(reader.clone()).matrix(&mut request).unwrap();
    let mut mode_costing = simple_mode_costing();
    let mut no_check = |_: &mut dyn sif::DynamicCost, _: &Options| None;
    worker
        .matrix(
            &mut request,
            &reader,
            &mut mode_costing,
            TravelMode::Drive,
            &mut no_check,
        )
        .unwrap();
    let m = request.matrix.as_ref().unwrap();
    assert_eq!(m.algorithm, proto::matrix::Algorithm::CostMatrix as i32);
    assert_eq!(m.times.len(), 12);
    // matrix_locations is set (to "all") so no warning 211
    assert!(
        request
            .info
            .as_ref()
            .is_none_or(|i| i.warnings.iter().all(|w| w.code != 211))
    );
}

/// `TestCostMatrix` of `test/matrix.cc`: the reservations kept by `Clear`.
fn check_reservations(conf: serde_json::Value, labels: usize, locations: usize, clear: bool) {
    let (reader, _) = grid();
    let config = config::Config::from_value(conf).unwrap();
    let mut matrix = CostMatrix::new(&config);
    assert_eq!(matrix.max_reserved_labels_count() as usize, labels);
    assert_eq!(matrix.max_reserved_locations_count() as usize, locations);
    assert_eq!(matrix.base.clear_reserved_memory, clear);

    let mut request = matrix_request(&GRID_SOURCES[..2], &GRID_TARGETS);
    // four sources and targets like the C++ test request
    request
        .options
        .as_mut()
        .unwrap()
        .sources
        .extend([loc(5.1015, 52.1020), loc(5.1001, 52.1012)]);
    correlate(&reader, &mut request);
    let mode_costing = simple_mode_costing();
    matrix
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    assert_eq!(matrix.locs_count(), [4, 4]);

    let location_counts = matrix.locs_count();
    matrix.clear();
    for is_fwd in 0..2 {
        let (edgelabel, astar, adjacency, edgestatus) = matrix.location_capacities(is_fwd);
        if clear {
            assert_eq!((edgelabel, astar, adjacency, edgestatus), (0, 0, 0, 0));
        } else {
            let expected = (location_counts[is_fwd] as usize).min(locations);
            assert_eq!(edgelabel, expected);
            assert_eq!(astar, expected);
            assert_eq!(adjacency, expected);
            assert_eq!(edgestatus, expected);
            for (len, cap) in matrix.edgelabel_sizes(is_fwd).into_iter().take(expected) {
                assert_eq!(len, 0);
                assert_eq!(cap, labels);
            }
        }
    }
}

#[test]
fn standalone_matrix_reservations_default() {
    check_reservations(serde_json::json!({}), 2_000_000, 25, false);
}

#[test]
fn standalone_matrix_reservations_small() {
    check_reservations(
        serde_json::json!({"costmatrix": {"max_reserved_locations": "1"},
                           "max_reserved_labels_count_bidir_dijkstras": "20"}),
        20,
        1,
        false,
    );
}

#[test]
fn standalone_matrix_no_reservations() {
    check_reservations(
        serde_json::json!({"clear_reserved_memory": "1"}),
        2_000_000,
        25,
        true,
    );
}

// ---------------------------------------------------------------------------------------------
// utrecht fixture
// ---------------------------------------------------------------------------------------------

const TEST_SOURCES: [(f64, f64); 4] = [
    (5.101728, 52.106337),
    (5.089717, 52.111276),
    (5.081005, 52.103105),
    (5.06813, 52.103948),
];
const TEST_TARGETS: [(f64, f64); 4] = [
    (5.101497, 52.106126),
    (5.087099, 52.100469),
    (5.081005, 52.103105),
    (5.075254, 52.094273),
];

/// `{time, distance}`
const MATRIX_ANSWERS: [[u32; 2]; 16] = [
    [28, 28],
    [2027, 1837],
    [2403, 2213],
    [4163, 3838],
    [1519, 1398],
    [1808, 1638],
    [2061, 1951],
    [3944, 3639],
    [2311, 2111],
    [701, 641],
    [0, 0],
    [2821, 2626],
    [5562, 5177],
    [3952, 3707],
    [4367, 4107],
    [1825, 1680],
];

fn utrecht() -> Arc<GraphReader> {
    Arc::new(common::utrecht_reader())
}

fn check_answers(m: &proto::Matrix, answers: &[[u32; 2]], algo: &str) {
    for (i, a) in answers.iter().enumerate() {
        assert!(
            within_tolerance(m.distances[i], a[1]),
            "result {i}'s distance is not close enough to expected value for {algo}"
        );
        assert!(
            within_tolerance(m.times[i] as u32, a[0]),
            "result {i}'s time is not close enough to expected value for {algo}"
        );
    }
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn matrix_test_matrix() {
    let reader = utrecht();
    let mut request = matrix_request(&TEST_SOURCES, &TEST_TARGETS);
    correlate(&reader, &mut request);
    let mode_costing = simple_mode_costing();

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
    check_answers(
        request.matrix.as_ref().unwrap(),
        &MATRIX_ANSWERS,
        "CostMatrix",
    );
    request.matrix = None;

    let mut cost_matrix_abort_source = CostMatrix::default();
    cost_matrix_abort_source
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            7000.0,
        )
        .unwrap();
    let found = request
        .matrix
        .take()
        .unwrap()
        .distances
        .iter()
        .filter(|&&d| (d as f32) < K_MAX_COST)
        .count();
    assert_eq!(found, 15, " not the number of results as expected");

    let mut cost_matrix_abort_target = CostMatrix::default();
    cost_matrix_abort_target
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            5000.0,
        )
        .unwrap();
    let found = request
        .matrix
        .take()
        .unwrap()
        .distances
        .iter()
        .filter(|&&d| (d as f32) < K_MAX_COST)
        .count();
    assert_eq!(found, 13, " not the number of results as expected");

    let mut timedist_matrix = TimeDistanceMatrix::default();
    timedist_matrix
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    check_answers(
        request.matrix.as_ref().unwrap(),
        &MATRIX_ANSWERS,
        "TDMatrix",
    );
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn matrix_test_timedistancematrix_forward() {
    let reader = utrecht();
    let mut request = matrix_request(&TEST_SOURCES[..3], &TEST_TARGETS);
    correlate(&reader, &mut request);
    let mode_costing = simple_mode_costing();
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    check_answers(
        request.matrix.as_ref().unwrap(),
        &MATRIX_ANSWERS[..12],
        "TDMatrix",
    );
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn matrix_test_timedistancematrix_reverse() {
    let reader = utrecht();
    let mut request = matrix_request(&TEST_SOURCES, &TEST_TARGETS[..3]);
    correlate(&reader, &mut request);
    let mode_costing = simple_mode_costing();
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    let expected: Vec<[u32; 2]> = MATRIX_ANSWERS
        .chunks(4)
        .flat_map(|row| row[..3].to_vec())
        .collect();
    check_answers(request.matrix.as_ref().unwrap(), &expected, "TDMatrix");
}

/// `test_matrix_osrm`: the values `check_osrm_response` reads, on the pbf.
#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn matrix_test_matrix_osrm() {
    let reader = utrecht();
    let mut request = matrix_request(&TEST_SOURCES, &TEST_TARGETS);
    correlate(&reader, &mut request);
    let mode_costing = simple_mode_costing();

    let check = |m: &proto::Matrix, algo: &str| {
        assert!((f64::from(m.distances[0]) - 28.0).abs() <= 1.0, "{algo}");
        assert_eq!(m.times[0] as u64, 28, "{algo}");
        assert!((f64::from(m.distances[15]) - 1680.0).abs() <= 1.0, "{algo}");
        assert_eq!(m.times[15] as u64, 1825, "{algo}");
    };
    CostMatrix::default()
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    check(request.matrix.as_ref().unwrap(), "costmatrix");
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    check(request.matrix.as_ref().unwrap(), "timedistancematrix");
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn matrix_partial_matrix_utrecht() {
    let reader = utrecht();
    let mut request = matrix_request(&[(5.06813, 52.103948)], &TEST_TARGETS);
    request.options.as_mut().unwrap().has_matrix_locations =
        Some(proto::options::HasMatrixLocations::MatrixLocations(2));
    correlate(&reader, &mut request);
    let mode_costing = simple_mode_costing();
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut request,
            &reader,
            &mode_costing,
            TravelMode::Drive,
            400_000.0,
        )
        .unwrap();
    let found = request
        .matrix
        .unwrap()
        .distances
        .iter()
        .filter(|&&d| d > 0)
        .count();
    assert_eq!(
        found, 2,
        " partial result did not find 2 results as expected"
    );
}

/// `default_matrix` / `slim_matrix`: the first cell of the auto matrix through the matrix
/// action with the real auto costing (5.88 km, 473 s). tyr serializes times truncated.
fn auto_matrix(sources: &[(f64, f64)], targets: &[(f64, f64)]) -> proto::Matrix {
    let reader = utrecht();
    let mut request = matrix_request(sources, targets);
    loki(reader.clone()).matrix(&mut request).unwrap();
    let config = make_config(&ALL_ACTIONS);
    let mut worker = MatrixWorker::new(&config).unwrap();
    let factory = sif::CostFactory::default();
    let (mut mode_costing, mode) = factory
        .create_mode_costing(request.options.as_ref().unwrap())
        .unwrap();
    let mut check = |cost: &mut dyn sif::DynamicCost, _: &Options| {
        let use_hl = cost.base().use_hierarchy_limits();
        for (i, l) in cost
            .base_mut()
            .hierarchy_limits_mut()
            .iter_mut()
            .enumerate()
        {
            if use_hl {
                l.max_up_transitions = K_DEFAULT_MAX_UP_TRANSITIONS[i];
                l.expand_within_dist = K_DEFAULT_EXPANSION_WITHIN_DIST_BIDIR[i];
            }
        }
        None
    };
    worker
        .matrix(&mut request, &reader, &mut mode_costing, mode, &mut check)
        .unwrap();
    request.matrix.unwrap()
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn matrix_default_matrix() {
    let m = auto_matrix(&[(5.06813, 52.103948)], &TEST_TARGETS);
    assert!((f64::from(m.distances[0]) / 1000.0 - 5.88).abs() < 0.0001);
    assert_eq!(m.times[0] as u64, 473);
    assert_eq!(m.to_indices[0], 0);
    assert_eq!(m.from_indices[0], 0);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn matrix_slim_matrix() {
    let m = auto_matrix(
        &[(5.06813, 52.103948), (5.089717, 52.111276)],
        &TEST_TARGETS[..3],
    );
    assert_eq!(m.distances.len(), 6);
    assert!((f64::from(m.distances[0]) / 1000.0 - 5.88).abs() < 0.0001);
    assert_eq!(m.times[0] as u64, 473);
}
