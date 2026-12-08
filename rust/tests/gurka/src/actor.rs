//! The request half of gurka: `do_action` through `valhalla::Actor`, `convert_to_json` and the
//! osrm assertions built on it.
//!

use std::sync::Arc;

use graph_reader::GraphReader;
use proto::options::{Action, Format};

use crate::{Map, detail};

fn reader_or_clean(map: &Map, reader: Option<Arc<GraphReader>>) -> Arc<GraphReader> {
    reader.unwrap_or_else(|| {
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").expect("mjolnir"))
    })
}

fn actor(map: &Map, reader: Arc<GraphReader>) -> valhalla::Actor {
    valhalla::Actor::new(&map.config, Some(reader)).unwrap_or_else(|e| panic!("{e}"))
}

fn bytes_to_string(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// `do_action(map, api, reader)`: runs a pbf request, returning the serialized response.
pub fn do_action_api(map: &Map, api: &mut proto::Api, reader: Option<Arc<GraphReader>>) -> Vec<u8> {
    eprintln!("[          ] Valhalla request is pbf ");
    let reader = reader_or_clean(map, reader);
    actor(map, reader)
        .act(api, None)
        .unwrap_or_else(|e| panic!("{e}"))
}

/// `do_action(action, map, request_json, reader, json)`: the response body goes to `response`
/// when given.
pub fn do_action(
    action: Action,
    map: &Map,
    request_json: &str,
    reader: Option<Arc<GraphReader>>,
    response: Option<&mut String>,
) -> proto::Api {
    try_do_action(action, map, request_json, reader, response).unwrap_or_else(|e| panic!("{e}"))
}

/// [`do_action`] returning the `valhalla_exception_t` the C++ version throws.
pub fn try_do_action(
    action: Action,
    map: &Map,
    request_json: &str,
    reader: Option<Arc<GraphReader>>,
    response: Option<&mut String>,
) -> Result<proto::Api, errors::ValhallaError> {
    eprintln!("[          ] Valhalla request is: {request_json}");
    let reader = reader_or_clean(map, reader);
    let mut actor = actor(map, reader);
    let mut api = proto::Api::default();
    let result = match action {
        Action::Route => actor.route(request_json, None, Some(&mut api)),
        Action::TraceRoute => actor.trace_route(request_json, None, Some(&mut api)),
        Action::TraceAttributes => actor.trace_attributes(request_json, None, Some(&mut api)),
        Action::Locate => actor.locate(request_json, None, Some(&mut api)),
        Action::Centroid => actor.centroid(request_json, None, Some(&mut api)),
        Action::Expansion => actor.expansion(request_json, None, Some(&mut api)),
        Action::Isochrone => actor.isochrone(request_json, None, Some(&mut api)),
        Action::OptimizedRoute => actor.optimized_route(request_json, None, Some(&mut api)),
        Action::SourcesToTargets => actor.matrix(request_json, None, Some(&mut api)),
        Action::Height => actor.height(request_json, None, Some(&mut api)),
        Action::Status => actor.status(request_json, None, Some(&mut api)),
        Action::TransitAvailable => actor.transit_available(request_json, None, Some(&mut api)),
        Action::Tile => actor.tile(request_json, None, Some(&mut api)),
        other @ Action::NoAction => panic!("Unsupported action {other:?}"),
    };
    let body = result.map_err(|e| e.into_valhalla(0))?;
    if let Some(response) = response {
        *response = bytes_to_string(body);
    }
    Ok(api)
}

/// `do_action(action, map, waypoints, costing, options, reader, json, stop_type, request_json)`.
pub fn do_action_waypoints<S: AsRef<str>, K: AsRef<str>, V: AsRef<str>>(
    action: Action,
    map: &Map,
    waypoints: &[S],
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
    reader: Option<Arc<GraphReader>>,
    response: Option<&mut String>,
    stop_type: &str,
    request_json: Option<&mut String>,
) -> proto::Api {
    try_do_action_waypoints(
        action,
        map,
        waypoints,
        costing,
        options,
        reader,
        response,
        stop_type,
        request_json,
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// [`do_action_waypoints`] returning the `valhalla_exception_t` the C++ version throws.
pub fn try_do_action_waypoints<S: AsRef<str>, K: AsRef<str>, V: AsRef<str>>(
    action: Action,
    map: &Map,
    waypoints: &[S],
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
    reader: Option<Arc<GraphReader>>,
    response: Option<&mut String>,
    stop_type: &str,
    request_json: Option<&mut String>,
) -> Result<proto::Api, errors::ValhallaError> {
    let reader = reader_or_clean(map, reader);
    let names: Vec<&str> = waypoints.iter().map(AsRef::as_ref).collect();
    eprintln!(
        "[          ] {} with mjolnir.tile_dir = {} with locations {} with costing {costing}",
        action.as_str_name(),
        detail::tile_dir(map),
        names.join(", ")
    );
    let lls = detail::to_lls(&map.nodes, &names);
    let location_type = if matches!(
        action,
        Action::TraceRoute | Action::TraceAttributes | Action::Height
    ) {
        "shape"
    } else {
        "locations"
    };
    let request =
        detail::build_valhalla_request(&[location_type], &[lls], costing, options, stop_type);
    if let Some(r) = request_json {
        r.clone_from(&request);
    }
    try_do_action(action, map, &request, Some(reader), response)
}

/// `do_action(action, map, sources, targets, costing, options, reader, response, request_json)`
/// for `/sources_to_targets`.
pub fn do_action_matrix<S: AsRef<str>, K: AsRef<str>, V: AsRef<str>>(
    action: Action,
    map: &Map,
    sources: &[S],
    targets: &[S],
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
    reader: Option<Arc<GraphReader>>,
    response: Option<&mut String>,
    request_json: Option<&mut String>,
) -> proto::Api {
    let reader = reader_or_clean(map, reader);
    let sources: Vec<&str> = sources.iter().map(AsRef::as_ref).collect();
    let targets: Vec<&str> = targets.iter().map(AsRef::as_ref).collect();
    eprintln!(
        "[          ] {} with mjolnir.tile_dir = {} with sources {} and targets {} with costing {costing}",
        action.as_str_name(),
        detail::tile_dir(map),
        sources.join(", "),
        targets.join(", ")
    );
    let request = detail::build_valhalla_request(
        &["sources", "targets"],
        &[
            detail::to_lls(&map.nodes, &sources),
            detail::to_lls(&map.nodes, &targets),
        ],
        costing,
        options,
        "break",
    );
    if let Some(r) = request_json {
        r.clone_from(&request);
    }
    do_action(action, map, &request, Some(reader), response)
}

/// `do_action(action, map, center, zoom, costing, options, reader, response, request_json)` for
/// `/tile`: requests the slippy map tile containing `center` at `zoom`.
pub fn do_action_tile<K: AsRef<str>, V: AsRef<str>>(
    action: Action,
    map: &Map,
    center: &str,
    zoom: u32,
    costing: &str,
    options: impl IntoIterator<Item = (K, V)>,
    reader: Option<Arc<GraphReader>>,
    response: Option<&mut String>,
    request_json: Option<&mut String>,
) -> proto::Api {
    let reader = reader_or_clean(map, reader);
    eprintln!(
        "[          ] {} with mjolnir.tile_dir = {} with center {center} and zoom {zoom}",
        action.as_str_name(),
        detail::tile_dir(map)
    );
    let c = detail::to_ll(&map.nodes, center);
    let n = 2f64.powi(zoom as i32);
    let x = ((c.lng() + 180.0) / 360.0 * n) as u32;
    let y = ((1.0
        - (c.lat() * midgard::constants::K_PI_DOUBLE / 180.0)
            .tan()
            .asinh()
            / midgard::constants::K_PI_DOUBLE)
        / 2.0
        * n) as u32;
    let mut opts: std::collections::HashMap<String, String> = options
        .into_iter()
        .map(|(k, v)| (k.as_ref().to_owned(), v.as_ref().to_owned()))
        .collect();
    opts.insert("/tile/x".into(), x.to_string());
    opts.insert("/tile/y".into(), y.to_string());
    opts.insert("/tile/z".into(), zoom.to_string());
    let request = detail::build_valhalla_request(&[], &[], costing, &opts, "break");
    if let Some(r) = request_json {
        r.clone_from(&request);
    }
    do_action(action, map, &request, Some(reader), response)
}

/// `convert_to_json(raw_result, format)`: the directions serialized in `format`, parsed.
pub fn convert_to_json(
    raw_result: &mut proto::Api,
    format: Format,
) -> Result<serde_json::Value, serde_json::Error> {
    raw_result
        .options
        .get_or_insert_with(Default::default)
        .format = format as i32;
    let json = tyr::serialize_directions(raw_result);
    serde_json::from_slice(&json)
}

pub mod osrm {
    use proto::options::Format;
    use serde_json::Value;

    use super::convert_to_json;

    fn step_names(route: &Value) -> Vec<String> {
        let legs = route["legs"].as_array().expect("legs array");
        let mut names = Vec::new();
        for leg in legs {
            for step in leg["steps"].as_array().expect("steps array") {
                names.push(step["name"].as_str().expect("step name").to_owned());
            }
        }
        names
    }

    fn dedupe_consecutive(names: &mut Vec<String>, dedupe: bool) {
        if dedupe {
            names.dedup();
        }
    }

    /// `expect_steps(raw_result, expected_names, dedupe, route_name)`: the step names of the
    /// single route in the osrm output.
    pub fn expect_steps<S: AsRef<str>>(
        raw_result: &mut proto::Api,
        expected_names: &[S],
        dedupe: bool,
        route_name: &str,
    ) {
        let result = convert_to_json(raw_result, Format::Osrm)
            .expect("Error converting route response to JSON");
        let routes = result[route_name].as_array().expect("routes array");
        assert_eq!(routes.len(), 1);
        let mut actual = step_names(&routes[0]);
        dedupe_consecutive(&mut actual, dedupe);
        let expected: Vec<&str> = expected_names.iter().map(AsRef::as_ref).collect();
        assert_eq!(actual, expected, "Actual steps didn't match expected steps");
    }

    /// `expect_summaries`: the first leg summary of every route.
    #[allow(clippy::assert_is_empty)] // printing an empty array adds nothing
    pub fn expect_summaries<S: AsRef<str>>(raw_result: &mut proto::Api, expected_summaries: &[S]) {
        let result = convert_to_json(raw_result, Format::Osrm)
            .expect("Error converting route response to JSON");
        let routes = result["routes"].as_array().expect("routes array");
        assert_eq!(routes.len(), expected_summaries.len());
        for (route, expected) in routes.iter().zip(expected_summaries) {
            let legs = route["legs"].as_array().expect("legs array");
            assert!(!legs.is_empty());
            let actual = legs[0]["summary"].as_str().expect("summary string");
            assert_eq!(
                actual,
                expected.as_ref(),
                "Actual summary didn't match expected summary"
            );
        }
    }

    /// `expect_match`: the step names of the single matching.
    pub fn expect_match<S: AsRef<str>>(
        raw_result: &mut proto::Api,
        expected_names: &[S],
        dedupe: bool,
    ) {
        let result = convert_to_json(raw_result, Format::Osrm)
            .expect("Error converting route response to JSON");
        let matchings = result["matchings"].as_array().expect("matchings array");
        assert_eq!(matchings.len(), 1);
        let mut actual = step_names(&matchings[0]);
        dedupe_consecutive(&mut actual, dedupe);
        let expected: Vec<&str> = expected_names.iter().map(AsRef::as_ref).collect();
        assert_eq!(actual, expected, "Actual path didn't match expected path");
    }
}
