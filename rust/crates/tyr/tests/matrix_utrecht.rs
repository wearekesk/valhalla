//! `default_matrix` and `slim_matrix` of `test/matrix.cc`: the JSON of the auto matrix over
//! utrecht.

#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::doc_markdown
)]

mod common;

use std::sync::Arc;

use loki::worker::{LokiDeps, LokiWorker};
use proto::options::{Action, Format, HasShapeFormat, HasVerbose};
use proto::{Api, LatLng, Location, Options, ShapeFormat, lat_lng};
use serde_json::Value;
use thor::dijkstras::DijkstrasReach;
use thor::worker::ThorWorker;
use tyr::matrix_serializer::serialize_matrix;

const TARGETS: [(f64, f64); 4] = [
    (5.101497, 52.106126),
    (5.087099, 52.100469),
    (5.081005, 52.103105),
    (5.075254, 52.094273),
];

fn loc(lng: f64, lat: f64) -> Location {
    Location {
        ll: Some(LatLng {
            has_lat: Some(lat_lng::HasLat::Lat(lat)),
            has_lng: Some(lat_lng::HasLng::Lng(lng)),
        }),
        ..Default::default()
    }
}

/// The JSON of the auto matrix with `ParseApi`'s matrix defaults (`no_shape`).
fn matrix_json(sources: &[(f64, f64)], targets: &[(f64, f64)], verbose: bool) -> Value {
    let reader = common::utrecht_reader();
    let config = common::make_config();
    let mut options = Options {
        action: Action::SourcesToTargets as i32,
        format: Format::Json as i32,
        costing_type: proto::costing::Type::Auto as i32,
        sources: sources.iter().map(|&(x, y)| loc(x, y)).collect(),
        targets: targets.iter().map(|&(x, y)| loc(x, y)).collect(),
        has_verbose: Some(HasVerbose::Verbose(verbose)),
        has_shape_format: Some(HasShapeFormat::ShapeFormat(ShapeFormat::NoShape as i32)),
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
    options.has_matrix_locations = Some(proto::options::HasMatrixLocations::MatrixLocations(
        u32::MAX,
    ));
    let mut request = Api {
        options: Some(options),
        ..Default::default()
    };

    let deps = LokiDeps {
        factory: Arc::new(sif::CostFactory::default()),
        connectivity: None,
        sample: None,
        route_matcher: None,
    };
    let mut loki = LokiWorker::new(&config, reader.clone(), deps).expect("loki");
    loki.search_mut()
        .reach_mut()
        .set_exact_expansion(Some(Box::new(DijkstrasReach::default())));
    loki.matrix(&mut request).expect("loki matrix");
    let mut thor = ThorWorker::new(&config, Some(reader)).expect("thor");
    thor.matrix(&mut request).expect("thor matrix");
    let bytes = serialize_matrix(&mut request);
    serde_json::from_slice(&bytes).expect("json")
}

#[test]
fn matrix_default_matrix() {
    let json = matrix_json(&[(5.06813, 52.103948)], &TARGETS, true);
    let first = &json["sources_to_targets"][0][0];
    let obj = first.as_object().expect("object");
    assert_eq!(obj.len(), 11);
    for key in [
        "distance",
        "time",
        "to_index",
        "from_index",
        "begin_heading",
        "end_heading",
        "begin_lat",
        "begin_lon",
        "end_lat",
        "end_lon",
    ] {
        assert!(obj.contains_key(key), "{key}");
    }
    assert_eq!(
        obj.len(),
        json["sources_to_targets"][0][1].as_object().unwrap().len()
    );
    assert!((first["distance"].as_f64().unwrap() - 5.88).abs() < 0.0001);
    assert_eq!(first["time"].as_i64(), Some(473));
    assert_eq!(first["to_index"].as_i64(), Some(0));
    assert_eq!(first["from_index"].as_i64(), Some(0));
    assert!(json.get("sources").is_some());
    assert!(json.get("targets").is_some());
    assert!(json.get("units").is_some());
}

#[test]
fn matrix_slim_matrix() {
    let json = matrix_json(
        &[(5.06813, 52.103948), (5.089717, 52.111276)],
        &TARGETS[..3],
        false,
    );
    let s2t = json["sources_to_targets"].as_object().expect("object");
    assert_eq!(s2t.len(), 2);
    assert!(s2t["durations"].is_array());
    assert!(s2t["distances"].is_array());
    assert_eq!(
        s2t["durations"][0].as_array().unwrap().len(),
        s2t["distances"][0].as_array().unwrap().len()
    );
    assert!((s2t["distances"][0][0].as_f64().unwrap() - 5.88).abs() < 0.0001);
    assert_eq!(s2t["durations"][0][0].as_i64(), Some(473));
    assert!(json.get("sources").is_none());
    assert!(json.get("targets").is_none());
    assert!(json.get("units").is_some());
}
