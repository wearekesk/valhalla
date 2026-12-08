//! Port of `test/actor.cc` on the pine grove tiles (`test/traffic_matcher_tiles`). The json
//! assertions need odin's narrative and tyr's serializers; until those land the cases run with
//! [`common::ProtoBackend`] and check the request protobuf loki and thor filled in instead.
#![allow(
    clippy::unreadable_literal,
    clippy::assert_is_empty,
    clippy::items_after_statements
)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{ProtoBackend, fixture_dir, make_config, pine_grove_config};
use errors::ValhallaError;
use proto::options::{Action, Format};
use proto::{Api, Contour, LatLng, Location, Options};
use valhalla::Actor;
use worker::pbf::{ContourExt, LatLngExt, OptionsExt, TileExt};

const ROUTE: &str = r#"{"locations":[{"lat":40.546115,"lon":-76.385076,"type":"break"},
      {"lat":40.544232,"lon":-76.385752,"type":"break"}],"costing":"auto"}"#;
const TRACE: &str = r#"{"shape":[{"lat":40.546115,"lon":-76.385076},
      {"lat":40.544232,"lon":-76.385752}],"costing":"auto","shape_match":"map_snap"}"#;
const TRANSIT: &str = r#"{"locations":[{"lat":35.647452, "lon":-79.597477, "radius":20},
      {"lat":34.766908, "lon":-80.325936,"radius":10}]}"#;

fn actor() -> Actor {
    Actor::with_backend(&pine_grove_config(), None, Box::new(ProtoBackend), false).unwrap()
}

fn edge_names(api: &Api) -> Vec<String> {
    api.trip
        .iter()
        .flat_map(|t| &t.routes)
        .flat_map(|r| &r.legs)
        .flat_map(|l| &l.node)
        .filter_map(|n| n.edge.as_ref())
        .flat_map(|e| &e.name)
        .map(|n| n.value.clone())
        .collect()
}

/// `Actor.Basic` as the C++ checks it, on the json of odin and tyr.
#[test]
fn basic_json() {
    let conf = pine_grove_config();
    let mut actor = Actor::new(&conf, None).unwrap();
    let route_json = String::from_utf8(actor.route(ROUTE, None, None).unwrap()).unwrap();
    assert!(route_json.contains("Tulpehocken"));
    let attributes_json =
        String::from_utf8(actor.trace_attributes(TRACE, None, None).unwrap()).unwrap();
    assert!(attributes_json.contains("Tulpehocken"));
    let status_json = String::from_utf8(actor.status("", None, None).unwrap()).unwrap();
    assert!(status_json.contains("tileset_last_modified"));
    let status_json =
        String::from_utf8(actor.status(r#"{"verbose":true}"#, None, None).unwrap()).unwrap();
    assert!(status_json.contains("Polygon"));
}

/// `Actor.Basic` on the protobuf instead of the json.
#[test]
fn actor_basic() {
    let mut actor = actor();
    let mut api = Api::default();
    actor.route(ROUTE, None, Some(&mut api)).unwrap();
    actor.cleanup();
    let mut api = Api::default();
    actor.route(ROUTE, None, Some(&mut api)).unwrap();
    actor.cleanup();
    assert!(
        edge_names(&api).iter().any(|n| n.contains("Tulpehocken")),
        "{:?}",
        edge_names(&api)
    );

    let mut api = Api::default();
    actor.trace_attributes(TRACE, None, Some(&mut api)).unwrap();
    actor.cleanup();
    assert!(edge_names(&api).iter().any(|n| n.contains("Tulpehocken")));

    actor.transit_available(TRANSIT, None, None).unwrap();
    actor.cleanup();
    let transit = actor.transit_available(TRANSIT, None, None).unwrap();
    actor.cleanup();
    assert_eq!(String::from_utf8(transit).unwrap(), "[false, false]");

    let mut api = Api::default();
    actor.status("", None, Some(&mut api)).unwrap();
    actor.cleanup();
    let status = api.status.unwrap();
    assert!(!status.available_actions.is_empty());
    assert!(status.has_bbox.is_none());

    let mut api = Api::default();
    actor
        .status(r#"{"verbose":true}"#, None, Some(&mut api))
        .unwrap();
    actor.cleanup();
    match api.status.unwrap().has_bbox {
        Some(proto::status::HasBbox::Bbox(b)) => assert!(b.contains("Polygon")),
        None => panic!("verbose status without a bbox"),
    }
}

fn interrupting() -> (thor::pathalgorithm::InterruptFn, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    let f: thor::pathalgorithm::InterruptFn = Arc::new(move || {
        c.fetch_add(1, Ordering::Relaxed);
        Err(ValhallaError::new(499, "test_exception_t"))
    });
    (f, calls)
}

#[test]
fn actor_route() {
    let mut actor = actor();
    let (interrupt, calls) = interrupting();
    let e = actor.route(ROUTE, Some(interrupt), None).unwrap_err();
    assert_eq!(e.into_valhalla(599).message, "Unknown: test_exception_t");
    assert!(calls.load(Ordering::Relaxed) > 0);
}

#[test]
fn actor_trace_attributes() {
    let mut actor = actor();
    let (interrupt, calls) = interrupting();
    assert!(
        actor
            .trace_attributes(TRACE, Some(interrupt), None)
            .is_err()
    );
    assert!(calls.load(Ordering::Relaxed) > 0);
}

#[test]
#[ignore = "needs the utrecht_tiles fixture (xtask fixtures)"]
fn actor_tile() {
    let dir = fixture_dir("utrecht_tiles").expect("utrecht_tiles");
    let conf = make_config(dir.to_str().unwrap(), &[]);
    let mut actor = Actor::with_backend(&conf, None, Box::new(ProtoBackend), false).unwrap();
    // Utrecht center (52.08778N, 5.13142E) at zoom 14
    let tile_data = actor
        .tile(r#"{"tile": {"z": 14,"x": 8425,"y": 5405}}"#, None, None)
        .unwrap();
    actor.cleanup();
    assert!(tile_data.len() > 110_000, "{}", tile_data.len());
    assert!(tile_data.len() < 120_000, "{}", tile_data.len());
}

fn location(lat: f64, lng: f64) -> Location {
    let mut ll = LatLng::default();
    ll.set_lat(lat);
    ll.set_lng(lng);
    Location {
        ll: Some(ll),
        ..Default::default()
    }
}

/// `Actor.SupportedFormats`: every action accepts every format (unsupported ones fall back
/// to json with a warning) from a protobuf request.
#[test]
fn actor_supported_formats() {
    let loc1 = location(40.546115, -76.385076);
    let loc2 = location(40.544232, -76.385752);

    let mut options = Options {
        costing_type: proto::costing::Type::Auto as i32,
        locations: vec![loc1.clone(), loc2],
        ..Default::default()
    };
    options.sources.clone_from(&options.locations);
    options.targets.clone_from(&options.locations);
    options.shape.clone_from(&options.locations);
    options.set_expansion_action(Action::Route as i32);

    let mut contour = Contour::default();
    contour.set_color("ff0000".into());
    contour.set_time(10.0);
    let isochrone_options = Options {
        contours: vec![contour],
        costing_type: proto::costing::Type::Auto as i32,
        locations: vec![loc1],
        ..Default::default()
    };

    let mut tile_options = Options::default();
    let xyz = tile_options.tile_xyz.get_or_insert_with(Default::default);
    xyz.set_x(8425);
    xyz.set_y(5405);
    xyz.set_z(14);

    type ActionFn = fn(
        &mut Actor,
        &str,
        Option<thor::pathalgorithm::InterruptFn>,
        Option<&mut Api>,
    ) -> Result<Vec<u8>, worker::Error>;
    let tests: [(Action, ActionFn, &Options); 13] = [
        (Action::Route, Actor::route, &options),
        (Action::Locate, Actor::locate, &options),
        (Action::SourcesToTargets, Actor::matrix, &options),
        (Action::OptimizedRoute, Actor::optimized_route, &options),
        (Action::Isochrone, Actor::isochrone, &isochrone_options),
        (Action::TraceRoute, Actor::trace_route, &options),
        (Action::TraceAttributes, Actor::trace_attributes, &options),
        (Action::Height, Actor::height, &options),
        (Action::TransitAvailable, Actor::transit_available, &options),
        (Action::Expansion, Actor::expansion, &options),
        (Action::Centroid, Actor::centroid, &options),
        (Action::Status, Actor::status, &options),
        (Action::Tile, Actor::tile, &tile_options),
    ];
    assert_eq!(tests.len(), Action::Tile as usize);

    let mut actor = actor();
    for (action, action_fn, opts) in &tests {
        for format in Format::Json as i32..=Format::Mvt as i32 {
            let mut api = Api {
                options: Some(Options {
                    format,
                    action: *action as i32,
                    ..(*opts).clone()
                }),
                ..Default::default()
            };
            actor.cleanup();
            let r = action_fn(&mut actor, "", None, Some(&mut api));
            assert!(r.is_ok(), "{}: {format}: {r:?}", action.as_str_name());
        }
    }
}

#[test]
fn act_needs_an_action() {
    let mut actor = actor();
    let mut api = Api::default();
    let e = actor.act(&mut api, None).unwrap_err();
    assert_eq!(e.into_valhalla(599).code, 106);
    let mut api = Api {
        options: Some(Options {
            action: Action::Status as i32,
            ..Default::default()
        }),
        ..Default::default()
    };
    actor.act(&mut api, None).unwrap();
    assert!(api.status.is_some());
}
