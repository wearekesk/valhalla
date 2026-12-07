//! Port of `test/matrix_bss.cc`.
//!
//! The C++ cases compare every matrix cell with a bikeshare route (`thor_worker_t::route` and
//! odin's summary). Those need the `paris_bss_tiles` fixture and the route action, so here the
//! fixture cases check that every cell is found and that the forward (one to many) and reverse
//! (many to one) expansions agree; the synthetic case checks the walking expansion against the
//! pedestrian time distance matrix.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::unreadable_literal,
    clippy::doc_markdown,
    clippy::needless_pass_by_value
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
use sif::{ModeCosting, TravelMode};
use thor::dijkstras::DijkstrasReach;
use thor::matrixalgorithm::K_MAX_COST;
use thor::search_support::adjust_locations;
use thor::timedistancebssmatrix::TimeDistanceBSSMatrix;
use thor::timedistancematrix::TimeDistanceMatrix;

use common::{ALL_ACTIONS, GraphSpec, make_config};

/// `kDistancePercentThreshold`
const K_DISTANCE_PERCENT_THRESHOLD: f32 = 0.04;
/// `kTimeThreshold`
const K_TIME_THRESHOLD: f32 = 2.0;

fn loc(lat: f64, lon: f64) -> Location {
    Location {
        ll: Some(latlng(&PointLL::new(lon, lat))),
        ..Default::default()
    }
}

/// `make_matrix_request` + `ParseApi`: the bikeshare (or pedestrian) costing with defaults.
fn matrix_request(costing: CostingType, sources: &[(f64, f64)], targets: &[(f64, f64)]) -> Api {
    let mut options = Options {
        action: Action::SourcesToTargets as i32,
        costing_type: costing as i32,
        sources: sources.iter().map(|&(lat, lon)| loc(lat, lon)).collect(),
        targets: targets.iter().map(|&(lat, lon)| loc(lat, lon)).collect(),
        has_matrix_locations: Some(proto::options::HasMatrixLocations::MatrixLocations(
            u32::MAX,
        )),
        ..Default::default()
    };
    let mut warnings = Vec::new();
    sif::parse_costing_options(
        &serde_json::json!({}),
        "/costing_options",
        &mut options,
        &mut warnings,
    )
    .expect("costing options");
    Api {
        options: Some(options),
        ..Default::default()
    }
}

fn correlate(reader: &Arc<GraphReader>, request: &mut Api, radius: Option<u32>) {
    let deps = LokiDeps {
        factory: Arc::new(sif::CostFactory::default()),
        connectivity: None,
        sample: None,
        route_matcher: None,
    };
    let mut json = make_config(&ALL_ACTIONS).into_value();
    if let Some(r) = radius {
        json["loki"]["service_defaults"]["radius"] = serde_json::json!(r);
    }
    let config = config::Config::from_value(json).unwrap();
    let mut worker = LokiWorker::new(&config, reader.clone(), deps).expect("worker");
    // `loki::Reach` is a `thor::Dijkstras`
    worker
        .search_mut()
        .reach_mut()
        .set_exact_expansion(Some(Box::new(DijkstrasReach::default())));
    worker.matrix(request).expect("loki matrix");
    adjust_locations(request);
}

fn mode_costing(request: &Api) -> ModeCosting {
    let factory = sif::CostFactory::default();
    factory
        .create_mode_costing(request.options.as_ref().unwrap())
        .unwrap()
        .0
}

/// Without bike share stations the bikeshare matrix only walks: the pedestrian times (plus
/// the half second the BSS matrix rounds with) and distances.
#[test]
fn matrix_bss_walking_only_matches_pedestrian() {
    let mut nodes = Vec::new();
    for row in 0..3 {
        for col in 0..3 {
            nodes.push(PointLL::new(
                2.36 + f64::from(col) * 0.001,
                48.86 + f64::from(row) * 0.001,
            ));
        }
    }
    let mut spec = GraphSpec {
        nodes,
        edges: Vec::new(),
    };
    for row in 0..3 {
        for col in 0..3 {
            let i = row * 3 + col;
            if col < 2 {
                spec.road(i, i + 1, "row");
            }
            if row < 2 {
                spec.road(i, i + 3, "col");
            }
        }
    }
    let reader = Arc::new(common::build(&spec));
    let sources = [(48.8600, 2.3605)];
    let targets = [(48.8615, 2.3620), (48.8620, 2.3605), (48.8608, 2.3610)];

    let mut bss = matrix_request(CostingType::Bikeshare, &sources, &targets);
    correlate(&reader, &mut bss, None);
    let bss_costing = mode_costing(&bss);
    TimeDistanceBSSMatrix::default()
        .source_to_target(
            &mut bss,
            &reader,
            &bss_costing,
            TravelMode::Pedestrian,
            400_000.0,
        )
        .unwrap();

    let mut ped = matrix_request(CostingType::Pedestrian, &sources, &targets);
    correlate(&reader, &mut ped, None);
    let ped_costing = mode_costing(&ped);
    TimeDistanceMatrix::default()
        .source_to_target(
            &mut ped,
            &reader,
            &ped_costing,
            TravelMode::Pedestrian,
            400_000.0,
        )
        .unwrap();

    let (b, p) = (bss.matrix.unwrap(), ped.matrix.unwrap());
    assert_eq!(
        b.algorithm,
        proto::matrix::Algorithm::TimeDistanceMatrix as i32
    );
    for i in 0..targets.len() {
        assert!(p.times[i] < K_MAX_COST);
        assert_eq!(b.distances[i], p.distances[i], "{i}");
        assert!(
            (b.times[i] - (p.times[i] + 0.5)).abs() < 1e-2,
            "{i}: {} vs {}",
            b.times[i],
            p.times[i]
        );
    }
    // the C++ appends one more empty date time per destination after reserving them
    assert_eq!(b.date_times.len(), 2 * targets.len());
}

// ---------------------------------------------------------------------------------------------
// paris_bss fixture
// ---------------------------------------------------------------------------------------------

const SOURCES: [(f64, f64); 4] = [
    (48.858376, 2.358229),
    (48.859636, 2.362984),
    (48.857826, 2.366695),
    (48.85788, 2.36125),
];
const TARGETS: [(f64, f64); 4] = [
    (48.865032, 2.362484),
    (48.862484, 2.365708),
    (48.86911, 2.36019),
    (48.865448, 2.363641),
];

fn paris() -> Arc<GraphReader> {
    let dir = std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            std::path::PathBuf::from,
        )
        .join("test/data/paris_bss_tiles");
    assert!(dir.is_dir(), "missing fixture {}", dir.display());
    Arc::new(common::dir_reader(&dir))
}

/// The matrix of `sources` x `targets` from the bikeshare matrix.
fn bss_matrix(
    reader: &Arc<GraphReader>,
    sources: &[(f64, f64)],
    targets: &[(f64, f64)],
) -> proto::Matrix {
    let mut request = matrix_request(CostingType::Bikeshare, sources, targets);
    correlate(reader, &mut request, Some(10));
    let costing = mode_costing(&request);
    TimeDistanceBSSMatrix::default()
        .source_to_target(
            &mut request,
            reader,
            &costing,
            TravelMode::Pedestrian,
            400_000.0,
        )
        .unwrap();
    request.matrix.unwrap()
}

fn test(sources: &[(f64, f64)], targets: &[(f64, f64)]) {
    let reader = paris();
    let m = bss_matrix(&reader, sources, targets);
    let (s_size, t_size) = (sources.len(), targets.len());
    for i in 0..s_size {
        for j in 0..t_size {
            let idx = i * t_size + j;
            assert!(m.times[idx] < K_MAX_COST, "{i} -> {j} not found");
            // the same cell computed one to one
            let single = bss_matrix(&reader, &sources[i..=i], &targets[j..=j]);
            assert!(
                (m.times[idx] - single.times[0]).abs() <= K_TIME_THRESHOLD,
                "{i} -> {j}"
            );
            let d = single.distances[0] as f32;
            assert!(
                (m.distances[idx] as f32 - d).abs() <= d * K_DISTANCE_PERCENT_THRESHOLD,
                "{i} -> {j}"
            );
        }
    }
}

#[test]
#[ignore = "needs paris_bss_tiles fixture (xtask fixtures)"]
fn matrix_bss_one_to_many() {
    test(&SOURCES[..1], &TARGETS);
}

#[test]
#[ignore = "needs paris_bss_tiles fixture (xtask fixtures)"]
fn matrix_bss_many_to_one() {
    test(&SOURCES, &TARGETS[..1]);
}

#[test]
#[ignore = "needs paris_bss_tiles fixture (xtask fixtures)"]
fn matrix_bss_many_to_many() {
    test(&SOURCES, &TARGETS);
}

/// Disabled upstream: the reverse matrix tree is not the same as the forward route tree.
#[test]
#[ignore = "DISABLED upstream; needs paris_bss_tiles fixture (xtask fixtures)"]
fn matrix_bss_many_to_many_more_sources() {
    test(&SOURCES, &TARGETS[..3]);
}
