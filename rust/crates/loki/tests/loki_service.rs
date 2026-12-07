//! Port of `test/loki_service.cc`.
//!
//! The HTTP round trips (`test_failure_requests`, `test_osrm_failure_requests`,
//! `test_actions_whitelist`) go through `ParseApi`, `loki_worker_t::work` and the error
//! serializers of the service crate (Wave 4, D3); they are written here against the worker for
//! every request whose error is raised by loki, and the remaining ones are ignored.

mod common;

use std::sync::Arc;

use config::Config;
use errors::ValhallaError;
use loki::geo::{PointLL, ll};
use loki::graph::{GraphAccess, TileMapReader};
use loki::pbf::{LocationExt, OptionsExt, latlng};
use loki::worker::{CostingFactory, LokiDeps, LokiWorker};
use proto::costing::Type as CostingType;
use proto::options::Action;
use proto::{Api, Costing, Location, Options, ShapeMatch, costing};
use sif::{CostPtr, ModeCosting, TravelMode};

use common::TestCost;

/// `test::make_config` with the loki_service overrides.
fn make_config(actions: &[&str]) -> Config {
    let actions: Vec<String> = actions.iter().map(|a| format!("\"{a}\"")).collect();
    let json = format!(
        r#"{{
      "mjolnir": {{"tile_dir": "", "concurrency": 1}},
      "additional_data": {{"elevation": ""}},
      "loki": {{
        "actions": [{}],
        "service_defaults": {{
          "heading_tolerance": 60,
          "minimum_reachability": 50,
          "node_snap_tolerance": 5,
          "radius": 0,
          "search_cutoff": 35000,
          "street_side_max_distance": 1000,
          "street_side_tolerance": 5,
          "mvt_min_zoom_road_class": [7, 7, 8, 10, 11, 11, 13, 14],
          "mvt_cache_min_zoom": 11
        }},
        "use_connectivity": true
      }},
      "meili": {{"default": {{"breakage_distance": 2000}}}},
      "service_limits": {{
        "auto": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "bicycle": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "bikeshare": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "auto_pedestrian": {{"max_distance": 500000.0, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "bus": {{"max_distance": 5000000.0, "max_locations": 50, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "centroid": {{"max_distance": 200000.0, "max_locations": 5}},
        "hierarchy_limits": {{"allow_modification": false}},
        "isochrone": {{"max_contours": 4, "max_distance": 25000.0, "max_locations": 1, "max_time_contour": 120, "max_distance_contour": 200}},
        "max_alternates": 2,
        "max_exclude_locations": 0,
        "max_exclude_polygons_length": 10000,
        "min_linear_cost_factor": 1,
        "max_linear_cost_edges": 50000,
        "max_radius": 200,
        "max_reachability": 100,
        "max_timedep_distance": 500000,
        "max_distance_disable_hierarchy_culling": 0,
        "motor_scooter": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "motorcycle": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "multimodal": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 0.0, "max_matrix_location_pairs": 0}},
        "pedestrian": {{"max_distance": 250000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500, "max_multimodal_walking_distance": 10000, "min_multimodal_walking_distance": 1}},
        "skadi": {{"max_shape": 100, "min_resample": 10.0}},
        "status": {{"allow_verbose": true}},
        "tile": {{"allow_verbose": true}},
        "taxi": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}},
        "trace": {{"max_alternates": 3, "max_alternates_shape": 100, "max_distance": 200000.0, "max_gps_accuracy": 100.0, "max_search_radius": 100.0, "max_shape": 16000}},
        "transit": {{"max_distance": 500000.0, "max_locations": 50, "max_matrix_distance": 200000.0, "max_matrix_location_pairs": 2500}},
        "truck": {{"max_distance": 5000000.0, "max_locations": 20, "max_matrix_distance": 400000.0, "max_matrix_location_pairs": 2500}}
      }}
    }}"#,
        actions.join(",")
    );
    Config::from_file_or_inline(&json).expect("config")
}

const ALL_ACTIONS: [&str; 13] = [
    "locate",
    "route",
    "height",
    "sources_to_targets",
    "optimized_route",
    "isochrone",
    "trace_route",
    "trace_attributes",
    "transit_available",
    "expansion",
    "centroid",
    "status",
    "tile",
];

/// Creates the test costing for any type, at the travel mode of the costing.
struct TestFactory;

impl CostingFactory for TestFactory {
    fn create_mode_costing(&self, options: &Options) -> Result<(ModeCosting, TravelMode), String> {
        let mode = match CostingType::try_from(options.costing_type) {
            Ok(CostingType::Pedestrian) => TravelMode::Pedestrian,
            Ok(CostingType::Bicycle) => TravelMode::Bicycle,
            Ok(CostingType::Transit) => TravelMode::PublicTransit,
            Ok(_) => TravelMode::Drive,
            Err(_) => return Err("No costing method found".to_string()),
        };
        let mut mc: ModeCosting = Default::default();
        mc[mode.0 as usize] = Some(self.create(CostingType::Auto)?);
        if options.costing_type == CostingType::AutoPedestrian as i32 {
            mc[TravelMode::Pedestrian.0 as usize] = Some(self.create(CostingType::Pedestrian)?);
        }
        Ok((mc, mode))
    }

    fn create(&self, _costing: CostingType) -> Result<CostPtr, String> {
        Ok(TestCost::ptr(u32::from(baldr::K_ALL_ACCESS)))
    }
}

fn worker_with(actions: &[&str], reader: TileMapReader) -> LokiWorker {
    let reader: Arc<dyn GraphAccess> = Arc::new(reader);
    let deps = LokiDeps { factory: Arc::new(TestFactory), connectivity: None, sample: None, route_matcher: None };
    LokiWorker::new(&make_config(actions), reader, deps).expect("worker")
}

fn worker() -> LokiWorker {
    worker_with(&ALL_ACTIONS, TileMapReader::default())
}

fn loc(lng: f64, lat: f64) -> Location {
    Location { ll: Some(latlng(&ll(lng, lat))), ..Default::default() }
}

fn api(action: Action, costing: CostingType, locations: Vec<Location>) -> Api {
    let options = Options { action: action as i32, costing_type: costing as i32, locations, ..Default::default() };
    Api { options: Some(options), ..Default::default() }
}

fn assert_err(r: Result<(), ValhallaError>, code: u32, message: &str) {
    let e = r.expect_err("expected an error");
    assert_eq!(e.code, code, "{e:?}");
    assert_eq!(e.message, message);
}

/// test warning for the disable_hierarchy_pruning costing option
fn test_hierarchy_warning(action: Action, ty: CostingType) {
    let mut request = api(action, ty, vec![loc(8.0, 46.0), loc(8.4, 47.0)]);
    let options = request.options.as_mut().unwrap();
    if action == Action::SourcesToTargets {
        options.sources.push(loc(8.0, 46.0));
        options.targets.push(loc(8.4, 47.0));
    }
    let costing_options = costing::Options { disable_hierarchy_pruning: true, ..Default::default() };
    options.costings.insert(
        ty as i32,
        Costing { has_options: Some(costing::HasOptions::Options(costing_options)), ..Default::default() },
    );

    let mut worker = worker();
    // ignore all errors
    let _ = if action == Action::Route { worker.route(&mut request) } else { worker.matrix(&mut request) };
    worker.cleanup();

    let warnings = request.info.unwrap_or_default().warnings;
    if ty == CostingType::Bicycle || ty == CostingType::Pedestrian {
        assert_eq!(warnings.len(), 0, "{action:?} {ty:?}");
    } else {
        assert_eq!(warnings.len(), 1, "{action:?} {ty:?}");
        assert_eq!(warnings[0].code, 205);
    }
}

#[test]
fn loki_service_test_hierarchy_warning() {
    let actions = [Action::Route, Action::SourcesToTargets];
    let costing_types = [
        CostingType::Bicycle,
        CostingType::Bus,
        CostingType::MotorScooter,
        CostingType::Pedestrian,
        CostingType::Truck,
        CostingType::Motorcycle,
        CostingType::Taxi,
        CostingType::Auto,
    ];
    for action in actions {
        for ty in costing_types {
            test_hierarchy_warning(action, ty);
        }
    }
}

#[test]
fn loki_service_test_failure_requests() {
    let mut w = worker();
    let north = || loc(0.0, 90.0);

    // /route with no locations
    assert_err(
        w.route(&mut api(Action::Route, CostingType::Auto, vec![])),
        110,
        "Insufficiently specified required parameter 'locations'",
    );
    // /optimized_route with no locations
    assert_err(
        w.matrix(&mut api(Action::OptimizedRoute, CostingType::Auto, vec![])),
        112,
        "Insufficiently specified required parameter 'locations' or 'sources & targets'",
    );
    // /route with one location
    assert_err(
        w.route(&mut api(Action::Route, CostingType::Auto, vec![north()])),
        120,
        "Insufficient number of locations provided",
    );
    // /route without costing
    assert_err(
        w.route(&mut api(Action::Route, CostingType::None, vec![north(), north()])),
        124,
        "No edge/node costing provided",
    );
    assert_err(
        w.route(&mut api(Action::Route, CostingType::None, vec![north(), north(), north()])),
        124,
        "No edge/node costing provided",
    );
    // pedestrian from pole to pole
    assert_err(
        w.route(&mut api(Action::Route, CostingType::Pedestrian, vec![north(), loc(0.0, -90.0)])),
        154,
        "Path distance exceeds the max distance limit: 250000 meters",
    );
    // 21 locations for auto
    assert_err(
        w.route(&mut api(Action::Route, CostingType::Auto, (0..21).map(|_| north()).collect())),
        150,
        "Exceeded max locations: 20",
    );
    // /optimized_route with one location
    assert_err(
        w.matrix(&mut api(Action::OptimizedRoute, CostingType::Auto, vec![north()])),
        120,
        "Insufficient number of locations provided",
    );
    // /sources_to_targets with only targets
    let mut r = api(Action::SourcesToTargets, CostingType::Auto, vec![]);
    r.options.as_mut().unwrap().targets.push(north());
    assert_err(
        w.matrix(&mut r),
        112,
        "Insufficiently specified required parameter 'locations' or 'sources & targets'",
    );
    // /optimized_route without costing
    assert_err(
        w.matrix(&mut api(Action::OptimizedRoute, CostingType::None, vec![north(), north()])),
        124,
        "No edge/node costing provided",
    );
    // exclude_locations beyond max_exclude_locations (0)
    let mut r = api(Action::Route, CostingType::Pedestrian, vec![loc(0.0, 0.0), loc(0.0, 0.0)]);
    r.options.as_mut().unwrap().exclude_locations.push(loc(0.0, 0.0));
    assert_err(w.route(&mut r), 157, "Exceeded max avoid locations: 0");
    // map_snap with best_paths 3 and 102 shape points
    let mut r = api(Action::TraceAttributes, CostingType::Auto, vec![]);
    let o = r.options.as_mut().unwrap();
    o.shape = (0..102).map(|i| loc(-76.3 + f64::from(i) * 0.0001, 40.04)).collect();
    o.shape_match = ShapeMatch::MapSnap as i32;
    o.set_alternates(2);
    assert_err(w.trace(&mut r), 153, "Too many shape points: (102). The best paths shape limit is 100");
}

#[test]
#[ignore = "needs ParseApi, loki_worker_t::work and the error serializers (service crate, D3)"]
fn loki_service_test_osrm_failure_requests() {
    // the same requests as test_failure_requests with "format": "osrm" map the errors to their
    // osrm_error codes, which is the serializer's job; the codes themselves are covered above
    let e = ValhallaError::new(154, "250000 meters");
    assert_eq!(e.osrm_error, "DistanceExceeded");
}

#[test]
fn loki_service_test_actions_whitelist() {
    // only the configured actions are allowed
    for action in 1..=13 {
        let name = loki::worker::action_name(action);
        let wrong = if action == 13 { action - 1 } else { action + 1 };
        let w = worker_with(&[loki::worker::action_name(wrong)], TileMapReader::default());
        assert!(!w.action_allowed(action), "{name}");
        assert!(w.action_allowed(wrong));
        assert!(w.action_str().contains(&format!("'/{}'", loki::worker::action_name(wrong))));
    }
}

#[test]
fn loki_worker_rejects_unknown_actions() {
    let reader: Arc<dyn GraphAccess> = Arc::new(TileMapReader::default());
    let deps = LokiDeps { factory: Arc::new(TestFactory), connectivity: None, sample: None, route_matcher: None };
    let e = LokiWorker::new(&make_config(&["yak"]), reader, deps).unwrap_err();
    assert_eq!(e, "Action not supported yak");
}

#[test]
fn loki_worker_parse_location_defaults() {
    let w = worker();
    let mut l = loc(5.1, 52.1);
    assert_eq!(w.parse_location(&mut l), (false, false));
    assert_eq!(l.minimum_inbound_reachability(), 50);
    assert_eq!(l.minimum_outbound_reachability(), 50);
    assert_eq!(l.radius(), 0);
    assert_eq!(l.heading_tolerance(), 60);
    assert_eq!(l.node_snap_tolerance(), 5);
    assert_eq!(l.search_cutoff(), 35000);
    assert_eq!(l.street_side_tolerance(), 5);
    assert_eq!(l.street_side_max_distance(), 1000);
    assert_eq!(l.street_radius, 200);
    assert!((l.street_threshold - 0.6).abs() < 1e-6);

    // clamped reachability and radius
    let mut l = loc(5.1, 52.1);
    l.set_minimum_reachability(1000);
    l.set_radius(1000);
    l.street_radius = 10_000;
    l.street_threshold = 3.0;
    w.parse_location(&mut l);
    assert_eq!(l.minimum_inbound_reachability(), 100);
    assert_eq!(l.minimum_outbound_reachability(), 100);
    assert_eq!(l.radius(), 200);
    assert_eq!(l.street_radius, 5000);
    assert_eq!(l.street_threshold, 1.0);

    // a level filter gets the indoor search cutoff, or clamps it
    let mut l = loc(5.1, 52.1);
    let mut f = proto::SearchFilter::default();
    loki::pbf::SearchFilterExt::set_level(&mut f, 1.0);
    l.search_filter = Some(f.clone());
    assert_eq!(w.parse_location(&mut l), (true, false));
    assert_eq!(l.search_cutoff(), 300);
    let mut l = loc(5.1, 52.1);
    l.search_filter = Some(f);
    l.set_search_cutoff(5000);
    assert_eq!(w.parse_location(&mut l), (false, true));
    assert_eq!(l.search_cutoff(), 1000);
}

/// A route through the synthetic town resolves both locations.
fn town() -> (TileMapReader, Vec<PointLL>) {
    let nodes = vec![ll(5.10, 52.10), ll(5.11, 52.10), ll(5.12, 52.10)];
    let mut spec = common::GraphSpec { nodes: nodes.clone(), edges: Vec::new() };
    spec.road(0, 1, "Main Street");
    spec.road(1, 2, "Main Street");
    (common::build(&spec), nodes)
}

#[test]
fn loki_worker_route_correlates() {
    let (reader, _) = town();
    let mut w = worker_with(&ALL_ACTIONS, reader);
    let mut r = api(Action::Route, CostingType::Auto, vec![loc(5.105, 52.1001), loc(5.115, 52.0999)]);
    w.route(&mut r).expect("route");
    let options = r.options.unwrap();
    for l in &options.locations {
        assert_eq!(l.correlation.as_ref().unwrap().edges.len(), 2);
    }
    // the first location doesn't need inbound reach, the last no outbound reach
    assert_eq!(options.locations[0].minimum_inbound_reachability(), 0);
    assert_eq!(options.locations[1].minimum_outbound_reachability(), 0);
    let stats = r.info.unwrap().statistics;
    assert_eq!(stats[0].key, "route.info.loki.latency_ms");

    // nothing to correlate to
    let mut r = api(Action::Route, CostingType::Auto, vec![loc(6.105, 52.1001), loc(6.115, 52.0999)]);
    assert_err(w.route(&mut r), 171, "No suitable edges near location");
}

#[test]
fn loki_worker_matrix_and_isochrone() {
    let (reader, _) = town();
    let mut w = worker_with(&ALL_ACTIONS, reader);
    let mut r = api(Action::OptimizedRoute, CostingType::Auto, vec![loc(5.105, 52.1001), loc(5.115, 52.0999)]);
    w.matrix(&mut r).expect("matrix");
    let o = r.options.unwrap();
    assert!(o.locations.is_empty());
    assert_eq!(o.sources.len(), 2);
    assert!(o.targets.iter().all(|t| t.correlation.as_ref().is_some_and(|c| !c.edges.is_empty())));

    let mut r = api(Action::Isochrone, CostingType::Auto, vec![loc(5.105, 52.1001)]);
    assert_err(w.isochrones(&mut r), 113, "Insufficiently specified required parameter 'contours'");
    let mut r = api(Action::Isochrone, CostingType::Auto, vec![loc(5.105, 52.1001)]);
    r.options.as_mut().unwrap().contours =
        vec![proto::Contour { has_time: Some(proto::contour::HasTime::Time(121.0)), ..Default::default() }];
    assert_err(w.isochrones(&mut r), 151, "Exceeded max time: 120");
    let mut r = api(Action::Isochrone, CostingType::Auto, vec![loc(5.105, 52.1001)]);
    r.options.as_mut().unwrap().contours =
        vec![proto::Contour { has_time: Some(proto::contour::HasTime::Time(10.0)), ..Default::default() }];
    r.options.as_mut().unwrap().locations[0].set_heading(10);
    w.isochrones(&mut r).expect("isochrone");
    let l = &r.options.unwrap().locations[0];
    assert!(!l.has_heading_case());
    assert!(!l.correlation.as_ref().unwrap().edges.is_empty());
}

#[test]
fn loki_worker_locate_and_trace() {
    let (reader, _) = town();
    let mut w = worker_with(&ALL_ACTIONS, reader);
    let mut r = api(Action::Locate, CostingType::None, vec![loc(5.105, 52.1001)]);
    w.locate(&mut r).expect("locate");
    assert_eq!(r.options.unwrap().locations[0].correlation.as_ref().unwrap().edges.len(), 2);

    let mut r = api(Action::TraceRoute, CostingType::Auto, vec![]);
    let o = r.options.as_mut().unwrap();
    o.shape = vec![loc(5.101, 52.10), loc(5.105, 52.10), loc(5.115, 52.10)];
    w.trace(&mut r).expect("trace");
    let o = r.options.unwrap();
    assert_eq!(o.locations.len(), 2);
    assert!(o.locations.iter().all(|l| l.radius() == 10 && l.node_snap_tolerance() == 0));

    let mut r = api(Action::TraceRoute, CostingType::Auto, vec![]);
    r.options.as_mut().unwrap().shape = vec![loc(5.101, 52.10)];
    assert_err(w.trace(&mut r), 123, "Insufficient shape provided");
}

#[test]
fn loki_worker_height() {
    let mut w = worker();
    let mut r = api(Action::Height, CostingType::None, vec![]);
    assert_err(w.height(&mut r).map(|_| ()), 312, "Insufficiently specified required parameter 'shape' or 'encoded_polyline'");

    let mut r = api(Action::Height, CostingType::None, vec![]);
    let o = r.options.as_mut().unwrap();
    o.shape = vec![loc(5.10, 52.10), loc(5.11, 52.10)];
    o.range = true;
    let (heights, ranges) = w.height(&mut r).expect("height");
    assert_eq!(heights, vec![-32768.0, -32768.0]);
    assert_eq!(ranges.len(), 2);
    assert!((ranges[1] - 684.6).abs() < 1.0, "{}", ranges[1]);

    let mut r = api(Action::Height, CostingType::None, vec![]);
    let o = r.options.as_mut().unwrap();
    o.shape = vec![loc(5.10, 52.10), loc(5.11, 52.10)];
    o.set_resample_distance(5.0);
    assert_err(w.height(&mut r).map(|_| ()), 313, "'resample_distance' must be >= :  10.000000 meters");

    // 1.4 km at 10 m is beyond the 100 shape points of the config
    let mut r = api(Action::Height, CostingType::None, vec![]);
    let o = r.options.as_mut().unwrap();
    o.shape = vec![loc(5.10, 52.10), loc(5.12, 52.10)];
    o.set_resample_distance(10.0);
    let e = w.height(&mut r).unwrap_err();
    assert_eq!(e.code, 314);
    assert!(e.message.ends_with("after resampling). The limit is 100"), "{}", e.message);
}

#[test]
fn loki_worker_status() {
    let (reader, _) = town();
    let w = worker_with(&ALL_ACTIONS, reader);
    let mut r = api(Action::Status, CostingType::None, vec![]);
    w.status(&mut r);
    let s = r.status.clone().unwrap();
    assert_eq!(s.available_actions.len(), 13);
    assert_eq!(s.available_actions[0], "route");
    assert!(s.has_has_tiles.is_none());

    r.options.as_mut().unwrap().set_verbose(true);
    r.status = None;
    w.status(&mut r);
    let s = r.status.unwrap();
    assert_eq!(s.has_has_tiles, Some(proto::status::HasHasTiles::HasTiles(true)));
    assert_eq!(s.has_has_transit_tiles, Some(proto::status::HasHasTransitTiles::HasTransitTiles(false)));
}
