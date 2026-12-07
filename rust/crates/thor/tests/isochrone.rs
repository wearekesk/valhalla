//! Port of `test/isochrone.cc`.
//!
//! The gurka maps of `OriginEdge`, `LongEdge` and `ContoursOutOfBounds` are built as synthetic
//! tiles with the same layout. `Basic` needs the utrecht fixture and checks the contour
//! properties and geometry types of the expected GeoJSON (the GeoJSON writer is tyr's); the
//! GeoTIFF cases belong with the GeoTIFF serializer in tyr.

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

use config::Config;
use graph_reader::GraphReader;
use loki::pbf::latlng;
use loki::worker::{LokiDeps, LokiWorker};
use midgard::util::point_in_poly;
use midgard::{DistanceApproximator, PointLL};
use proto::costing::Type as CostingType;
use proto::options::Action;
use proto::{Api, Location, Options};
use sif::{ModeCosting, TravelMode};
use thor::isochrone::{Isochrone, generate_contours, group_contours, interval_color, isochrones};

use common::{ALL_ACTIONS, GraphSpec, TestFactory, make_config};

fn loki_with(reader: Arc<GraphReader>, config: &Config) -> LokiWorker {
    let deps = LokiDeps {
        factory: Arc::new(TestFactory),
        connectivity: None,
        sample: None,
        route_matcher: None,
    };
    LokiWorker::new(config, reader, deps).expect("worker")
}

fn iso_request(costing: CostingType, ll: PointLL, contour: proto::Contour) -> Api {
    let mut options = Options {
        action: Action::Isochrone as i32,
        costing_type: costing as i32,
        locations: vec![Location {
            ll: Some(latlng(&ll)),
            ..Default::default()
        }],
        contours: vec![contour],
        has_denoise: Some(proto::options::HasDenoise::Denoise(1.0)),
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

fn time_contour(minutes: f32) -> proto::Contour {
    proto::Contour {
        has_time: Some(proto::contour::HasTime::Time(minutes)),
        ..Default::default()
    }
}

fn distance_contour(km: f32) -> proto::Contour {
    proto::Contour {
        has_distance: Some(proto::contour::HasDistance::Distance(km)),
        ..Default::default()
    }
}

/// `gurka::detail::map_to_coordinates`-like layout: `(col, row)` cells of `gridsize` meters
/// east and south of 5.0/52.0.
fn layout(cells: &[(f64, f64)], gridsize: f64) -> Vec<PointLL> {
    let origin = PointLL::new(5.0, 52.0);
    let m_per_lng = DistanceApproximator::<f64>::meters_per_lng_degree(origin.lat());
    let m_per_lat = midgard::constants::K_METERS_PER_DEGREE_LAT;
    cells
        .iter()
        .map(|&(c, r)| {
            PointLL::new(
                origin.lng() + c * gridsize / m_per_lng,
                origin.lat() - r * gridsize / m_per_lat,
            )
        })
        .collect()
}

/// The first ring of the isochrone of `request` (the expansion, contour generation and the
/// grouping of the GeoJSON writer).
fn isochrone_ring(reader: Arc<GraphReader>, mut request: Api) -> Vec<PointLL> {
    loki_with(reader.clone(), &make_config(&ALL_ACTIONS))
        .isochrones(&mut request)
        .expect("loki isochrones");
    let factory = sif::CostFactory::default();
    let (mut mode_costing, mode) = factory
        .create_mode_costing(request.options.as_ref().unwrap())
        .unwrap();
    let mut iso_gen = Isochrone::default();
    let result = isochrones(&mut iso_gen, &mut request, &reader, &mut mode_costing, mode)
        .unwrap()
        .unwrap();
    let mut intervals = result.intervals.clone();
    let contours = generate_contours(
        request.options.as_ref().unwrap(),
        &mut intervals,
        &result.grid,
    );
    let feature = &contours[0][0];
    let groups = group_contours(request.options.as_ref().unwrap().polygons, feature);
    feature[groups[0][0]].clone()
}

#[test]
fn isochrones_origin_edge() {
    //   a-b-c   (gridsize 2000)
    let nodes = layout(&[(0.0, 0.0), (2.0, 0.0), (4.0, 0.0)], 2000.0);
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    spec.road(0, 1, "abc");
    spec.road(1, 2, "abc");
    let reader = Arc::new(common::build(&spec));

    let ring = isochrone_ring(
        reader,
        iso_request(CostingType::Pedestrian, nodes[1], time_contour(10.0)),
    );
    assert!(point_in_poly(&nodes[1], &ring));
    assert!(!point_in_poly(&nodes[0], &ring));
    assert!(!point_in_poly(&nodes[2], &ring));
}

/// ```text
///           c----d
///          /
///       a-b--------------f
/// ```
fn long_edge_map() -> (Arc<GraphReader>, Vec<PointLL>) {
    let nodes = layout(
        &[
            (6.0, 2.0),
            (8.0, 2.0),
            (10.0, 0.0),
            (15.0, 0.0),
            (23.0, 2.0),
        ],
        100.0,
    );
    let mut spec = GraphSpec {
        nodes: nodes.clone(),
        edges: Vec::new(),
    };
    spec.road(0, 1, "ab");
    spec.road(1, 2, "bc");
    spec.road(2, 3, "cd");
    spec.road(1, 4, "bf");
    (Arc::new(common::build(&spec)), nodes)
}

#[test]
fn isochrones_long_edge() {
    let (reader, nodes) = long_edge_map();
    let ring = isochrone_ring(
        reader,
        iso_request(CostingType::Pedestrian, nodes[0], time_contour(15.0)),
    );
    for (i, inside) in [(0, true), (1, true), (2, true), (3, true), (4, false)] {
        assert_eq!(point_in_poly(&nodes[i], &ring), inside, "node {i}");
    }
    // the b-f edge is visited and partially within the isochrone
    let interpolated = nodes[1].point_along_segment(&nodes[4], 0.4);
    assert!(point_in_poly(&interpolated, &ring));
}

#[test]
fn isochrones_contours_out_of_bounds() {
    let (reader, nodes) = long_edge_map();
    let mut json = make_config(&ALL_ACTIONS).into_value();
    json["service_limits"]["isochrone"]["max_distance_contour"] = serde_json::json!(400);
    json["service_limits"]["isochrone"]["max_time_contour"] = serde_json::json!(200);
    let config = Config::from_value(json).unwrap();
    let mut worker = loki_with(reader.clone(), &config);

    // within the service limits
    for contour in [distance_contour(399.0), time_contour(199.0)] {
        let mut r = iso_request(CostingType::Pedestrian, nodes[0], contour);
        worker.isochrones(&mut r).expect("within limits");
        let factory = sif::CostFactory::default();
        let (mut mode_costing, mode): (ModeCosting, TravelMode) = factory
            .create_mode_costing(r.options.as_ref().unwrap())
            .unwrap();
        let mut iso_gen = Isochrone::default();
        assert!(
            isochrones(&mut iso_gen, &mut r, &reader, &mut mode_costing, mode)
                .unwrap()
                .is_some()
        );
    }

    let mut r = iso_request(CostingType::Pedestrian, nodes[0], distance_contour(500.0));
    let e = worker.isochrones(&mut r).unwrap_err();
    assert_eq!(e.message, "Exceeded max distance: 400");
    assert_eq!(e.code, 166);

    let mut r = iso_request(CostingType::Pedestrian, nodes[0], time_contour(220.0));
    let e = worker.isochrones(&mut r).unwrap_err();
    assert_eq!(e.message, "Exceeded max time: 200");
    assert_eq!(e.code, 151);
}

#[test]
fn isochrones_test_clear_reserved_memory() {
    let config = Config::from_value(serde_json::json!({"clear_reserved_memory": true})).unwrap();
    let mut isochrone = Isochrone::new(&config);
    isochrone.clear();
    assert!(isochrone.dijkstras.clear_reserved_memory);
    assert_eq!(isochrone.dijkstras.bdedgelabels.capacity(), 0);
    assert_eq!(isochrone.dijkstras.mmedgelabels.capacity(), 0);
}

#[test]
fn isochrones_test_max_reserved_labels_count() {
    let config =
        Config::from_value(serde_json::json!({"max_reserved_labels_count_dijkstras": 10})).unwrap();
    let mut isochrone = Isochrone::new(&config);
    isochrone.clear();
    let max = isochrone.dijkstras.max_reserved_labels_count as usize;
    assert_eq!(max, 10);
    assert!(isochrone.dijkstras.bdedgelabels.capacity() <= max);
    assert!(isochrone.dijkstras.mmedgelabels.capacity() <= max);
}

/// After an expansion with more labels than the reservation, `Clear` shrinks to it.
#[test]
fn isochrones_clear_shrinks_to_reservation() {
    let (reader, nodes) = long_edge_map();
    let mut request = iso_request(CostingType::Pedestrian, nodes[0], time_contour(15.0));
    loki_with(reader.clone(), &make_config(&ALL_ACTIONS))
        .isochrones(&mut request)
        .unwrap();
    let config =
        Config::from_value(serde_json::json!({"max_reserved_labels_count_dijkstras": 2})).unwrap();
    let mut iso_gen = Isochrone::new(&config);
    let factory = sif::CostFactory::default();
    let (mut mode_costing, mode) = factory
        .create_mode_costing(request.options.as_ref().unwrap())
        .unwrap();
    isochrones(&mut iso_gen, &mut request, &reader, &mut mode_costing, mode).unwrap();
    assert!(iso_gen.dijkstras.bdedgelabels.len() > 2);
    iso_gen.clear();
    assert!(iso_gen.dijkstras.bdedgelabels.capacity() <= 2);
}

#[test]
fn isochrones_interval_colors() {
    let intervals = vec![
        (0, 10.0, "time".to_string(), String::new()),
        (0, 20.0, "time".to_string(), "ff0000".to_string()),
        (1, 5.0, "distance".to_string(), String::new()),
    ];
    // the first computed color is the one of the single-contour expectations
    assert_eq!(interval_color(&intervals[..1], 0), "#bf4040");
    assert_eq!(interval_color(&intervals, 1), "#ff0000");
    assert_eq!(interval_color(&intervals, 2), "#6abf40");
}

/// `Basic` request 1 and 2: the properties and geometry types of the expected features.
#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn isochrones_basic() {
    let reader = Arc::new(common::utrecht_reader());
    let origin = PointLL::new(5.115321, 52.078937);

    let mut r = iso_request(CostingType::Auto, origin, time_contour(9.1));
    r.options.as_mut().unwrap().has_generalize =
        Some(proto::options::HasGeneralize::Generalize(55.0));
    let ring = isochrone_ring(reader.clone(), r);
    assert!(ring.len() > 3);
    // a LineString ring closes on itself
    assert_eq!(ring.first(), ring.last());
    assert!(point_in_poly(&origin, &ring));

    let mut r = iso_request(CostingType::Bicycle, origin, time_contour(15.0));
    {
        let o = r.options.as_mut().unwrap();
        o.polygons = true;
        o.has_denoise = Some(proto::options::HasDenoise::Denoise(0.2));
    }
    let ring = isochrone_ring(reader, r);
    assert!(point_in_poly(&origin, &ring));
}
