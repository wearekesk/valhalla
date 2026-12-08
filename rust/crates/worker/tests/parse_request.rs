//! Port of the eleven worker-level cases of `test/parse_request.cc` (the costing cases are in
//! `sif/tests/parse_request.rs`), plus `ParseApi` cases for defaults, errors, warnings and the
//! protobuf and http entry points.
#![allow(
    clippy::float_cmp,
    clippy::assert_is_empty,
    clippy::cast_possible_truncation,
    clippy::field_reassign_with_default,
    clippy::too_many_lines
)]

use errors::ValhallaError;
use proto::options::{Action, DateTimeType, Format};
use proto::{Api, FilterAction, ShapeFormat, ShapeMatch};
use worker::conversions::{filter_action_enum_name, shape_match_enum_name};
use worker::pbf::{LatLngExt, LocationExt, OptionsExt, SearchFilterExt, TileExt};
use worker::{Error, HttpRequest, parse_api, parse_http_api};

fn get_request(request_str: &str, action: Action) -> Api {
    let mut request = Api::default();
    parse_api(request_str, action, &mut request).expect("parse");
    request
}

fn options(api: &Api) -> &proto::Options {
    api.options.as_ref().unwrap()
}

/// `std::to_string(float)`
fn to_string_f(v: f32) -> String {
    format!("{:.6}", f64::from(v))
}

fn request_bool(key: &str, v: bool) -> String {
    format!(r#"{{"{key}":{v}}}"#)
}

fn request_float(key: &str, v: f32) -> String {
    format!(r#"{{"{key}":{}}}"#, to_string_f(v))
}

fn request_parent_float(parent: &str, key: &str, v: f32) -> String {
    format!(r#"{{"{parent}":{{"{key}":{}}}}}"#, to_string_f(v))
}

fn test_polygons_parsing(expected: bool) {
    let request = get_request(&request_bool("polygons", expected), Action::Isochrone);
    assert_eq!(options(&request).polygons, expected, "incorrect polygons");
}

fn test_denoise_parsing(expected: f32) {
    let request = get_request(&request_float("denoise", expected), Action::Isochrone);
    assert!(options(&request).has_denoise_case());
    assert_eq!(options(&request).denoise(), expected);
}

fn test_generalize_parsing(expected: f32) {
    let request = get_request(&request_float("generalize", expected), Action::Isochrone);
    assert!(options(&request).has_generalize_case());
    assert_eq!(options(&request).generalize(), expected);
}

fn test_show_locations_parsing(expected: bool) {
    let request = get_request(&request_bool("show_locations", expected), Action::Isochrone);
    assert_eq!(options(&request).show_locations, expected);
}

fn test_shape_match_parsing(expected: ShapeMatch, action: Action) {
    let request = get_request(
        &format!(
            r#"{{"shape_match":"{}"}}"#,
            shape_match_enum_name(expected as i32)
        ),
        action,
    );
    assert_eq!(options(&request).shape_match, expected as i32);
}

fn test_best_paths_parsing(expected: u32) {
    let request = get_request(
        &format!(r#"{{"best_paths":{expected}}}"#),
        Action::Isochrone,
    );
    assert!(options(&request).has_alternates_case());
    assert_eq!(options(&request).alternates() + 1, expected);
}

fn test_trace_option_parsing(key: &str, expected: f32, get: fn(&proto::Options) -> (bool, f32)) {
    let request = get_request(
        &request_parent_float("trace_options", key, expected),
        Action::Isochrone,
    );
    let (has, value) = get(options(&request));
    assert!(has, "float value not found in pbf for key={key}");
    assert_eq!(value, expected, "incorrect {key}");
}

fn test_filter_action_parsing(expected: FilterAction) {
    let request = get_request(
        &format!(
            r#"{{"filters":{{"action":"{}"}}}}"#,
            filter_action_enum_name(expected as i32)
        ),
        Action::TraceAttributes,
    );
    assert_eq!(options(&request).filter_action, expected as i32);
}

fn test_filter_attributes_parsing(expected: &[&str]) {
    let values: Vec<String> = expected.iter().map(|v| format!(r#""{v}""#)).collect();
    let request = get_request(
        &format!(r#"{{"filters":{{"attributes":[{}]}}}}"#, values.join(",")),
        Action::TraceAttributes,
    );
    assert!(!options(&request).filter_attributes.is_empty());
    assert_eq!(options(&request).filter_attributes, expected);
}

#[test]
fn parse_request_test_polygons() {
    test_polygons_parsing(true);
    test_polygons_parsing(false);
}

#[test]
fn parse_request_test_denoise() {
    test_denoise_parsing(0.0);
    test_denoise_parsing(0.5);
    test_denoise_parsing(1.0);
}

#[test]
fn parse_request_test_generalize() {
    test_generalize_parsing(20.0);
    test_generalize_parsing(50.0);
}

#[test]
fn parse_request_test_show_locations() {
    test_show_locations_parsing(true);
    test_show_locations_parsing(false);
}

#[test]
fn parse_request_test_shape_match() {
    test_shape_match_parsing(ShapeMatch::MapSnap, Action::TraceRoute);
    test_shape_match_parsing(ShapeMatch::MapSnap, Action::TraceAttributes);
    test_shape_match_parsing(ShapeMatch::EdgeWalk, Action::TraceRoute);
    test_shape_match_parsing(ShapeMatch::EdgeWalk, Action::TraceAttributes);
}

#[test]
fn parse_request_test_best_paths() {
    test_best_paths_parsing(1);
    test_best_paths_parsing(2);
    test_best_paths_parsing(4);
}

#[test]
fn parse_request_test_gps_accuracy() {
    let get = |o: &proto::Options| (o.has_gps_accuracy_case(), o.gps_accuracy());
    test_trace_option_parsing("gps_accuracy", 5.0, get);
    test_trace_option_parsing("gps_accuracy", 30.0, get);
}

#[test]
fn parse_request_test_search_radius() {
    let get = |o: &proto::Options| (o.has_search_radius_case(), o.search_radius());
    test_trace_option_parsing("search_radius", 10.0, get);
    test_trace_option_parsing("search_radius", 40.0, get);
}

#[test]
fn parse_request_test_turn_penalty_factor() {
    let get = |o: &proto::Options| (o.has_turn_penalty_factor_case(), o.turn_penalty_factor());
    test_trace_option_parsing("turn_penalty_factor", 50.0, get);
    test_trace_option_parsing("turn_penalty_factor", 100.0, get);
}

#[test]
fn parse_request_test_filter_action() {
    test_filter_action_parsing(FilterAction::Exclude);
    test_filter_action_parsing(FilterAction::Include);
}

#[test]
fn parse_request_test_filter_attributes() {
    test_filter_attributes_parsing(&["edge.names", "edge.id", "edge.weighted_grade", "edge.speed"]);
}

// ---- beyond the C++ file: defaults, errors and warnings of from_json ----

fn parse_err(request: &str, action: Action) -> Error {
    let mut api = Api::default();
    parse_api(request, action, &mut api).expect_err(request)
}

fn code(e: &Error) -> u32 {
    match e {
        Error::Valhalla(v) => v.code,
        Error::Std(m) => panic!("std exception {m}"),
    }
}

fn warning_codes(api: &Api) -> Vec<u64> {
    api.info
        .as_ref()
        .unwrap()
        .warnings
        .iter()
        .map(|w| w.code)
        .collect()
}

#[test]
fn route_defaults() {
    let api = get_request(
        r#"{"locations":[{"lat":52.1,"lon":5.1},{"lat":52.2,"lon":365.2,"type":"via"},{"lat":52.3,"lon":5.3,"type":"through"}],"costing":"auto"}"#,
        Action::Route,
    );
    let o = options(&api);
    assert_eq!(o.action, Action::Route as i32);
    assert_eq!(o.language(), "en-US");
    assert_eq!(o.format, Format::Json as i32);
    assert_eq!(o.costing_type, proto::costing::Type::Auto as i32);
    assert!(
        o.costings
            .contains_key(&(proto::costing::Type::Auto as i32))
    );
    assert_eq!(o.locations.len(), 3);
    // first and last are breaks
    assert_eq!(o.locations[0].r#type, proto::location::Type::KBreak as i32);
    assert_eq!(o.locations[1].r#type, proto::location::Type::KVia as i32);
    assert_eq!(o.locations[2].r#type, proto::location::Type::KBreak as i32);
    // longitude wraps
    assert!((o.locations[1].ll.unwrap().lng() - 5.2).abs() < 1e-9);
    for (i, l) in o.locations.iter().enumerate() {
        assert_eq!(l.correlation.as_ref().unwrap().original_index, i as u32);
        assert_eq!(l.time(), -1.0);
        let sf = l.search_filter.as_ref().unwrap();
        assert!(sf.exclude_closures());
        assert_eq!(sf.min_road_class(), proto::RoadClass::KServiceOther as i32);
        assert_eq!(sf.max_road_class(), proto::RoadClass::KMotorway as i32);
        assert_eq!(sf.level(), f32::MAX);
        assert!(!sf.exclude_steps());
    }
    // no time dependence: predicted and current flows are off
    let auto = &o.costings[&(proto::costing::Type::Auto as i32)];
    let mask = sif::OptionsExt::flow_mask(sif::CostingExt::options(auto));
    assert_eq!(mask & (4 | 8), 0);
    assert_eq!(o.matrix_locations(), u32::MAX);
    assert!(o.roundabout_exits());
    // three locations: no alternates
    assert_eq!(o.alternates(), 0);
    assert!(warning_codes(&api).is_empty());
}

#[test]
fn trace_route_locations_default_to_via() {
    let api = get_request(
        r#"{"shape":[{"lat":52.1,"lon":5.1},{"lat":52.2,"lon":5.2},{"lat":52.3,"lon":5.3}],"costing":"bicycle"}"#,
        Action::TraceRoute,
    );
    let o = options(&api);
    assert_eq!(o.shape[1].r#type, proto::location::Type::KVia as i32);
    assert_eq!(o.shape[0].r#type, proto::location::Type::KBreak as i32);
    // bicycles exclude steps
    assert!(o.shape[1].search_filter.as_ref().unwrap().exclude_steps());
}

#[test]
fn encoded_polyline_and_durations() {
    let encoded = midgard::encoded::encode(
        &[
            midgard::PointLL::new(5.1, 52.1),
            midgard::PointLL::new(5.2, 52.2),
            midgard::PointLL::new(5.3, 52.3),
        ],
        1_000_000,
    );
    let api = get_request(
        &format!(
            r#"{{"encoded_polyline":"{}","durations":[10,20.5],"begin_time":100,"use_timestamps":true,"costing":"auto"}}"#,
            encoded.replace('\\', "\\\\")
        ),
        Action::TraceAttributes,
    );
    let o = options(&api);
    assert_eq!(o.shape.len(), 3);
    assert_eq!(o.shape[0].time(), 100.0);
    assert_eq!(o.shape[1].time(), 110.0);
    assert_eq!(o.shape[2].time(), 130.5);
    assert_eq!(o.shape[1].r#type, proto::location::Type::KVia as i32);

    let e = parse_err(
        &format!(
            r#"{{"encoded_polyline":"{}","durations":[10]}}"#,
            encoded.replace('\\', "\\\\")
        ),
        Action::TraceAttributes,
    );
    assert_eq!(code(&e), 136);
    // a json shape always gets a time (-1 when absent), so only a missing shape fails
    get_request(
        r#"{"shape":[{"lat":52.1,"lon":5.1},{"lat":52.2,"lon":5.2}],"use_timestamps":true}"#,
        Action::TraceAttributes,
    );
}

#[test]
fn error_codes() {
    assert_eq!(code(&parse_err("{", Action::Route)), 100);
    assert_eq!(code(&parse_err(r#"{"costing":"car"}"#, Action::Route)), 125);
    let e = parse_err(r#"{"costing":"car"}"#, Action::Route);
    assert_eq!(
        e.clone().into_valhalla(199).message,
        "No costing method found: 'car'"
    );
    assert_eq!(
        code(&parse_err(
            r#"{"locations":[{"lon":5}],"costing":"auto"}"#,
            Action::Route
        )),
        130
    );
    assert_eq!(
        code(&parse_err(
            r#"{"sources":[{"lat":95,"lon":5}],"costing":"auto"}"#,
            Action::SourcesToTargets
        )),
        131
    );
    assert_eq!(
        code(&parse_err(
            r#"{"targets":[5],"costing":"auto"}"#,
            Action::SourcesToTargets
        )),
        132
    );
    assert_eq!(
        code(&parse_err(
            r#"{"exclude_locations":[{}],"costing":"auto"}"#,
            Action::Route
        )),
        133
    );
    assert_eq!(
        code(&parse_err(
            r#"{"avoid_locations":[{}],"costing":"auto"}"#,
            Action::Route
        )),
        133
    );
    assert_eq!(
        code(&parse_err(r#"{"shape":[{}]}"#, Action::TraceRoute)),
        134
    );
    assert_eq!(
        code(&parse_err(r#"{"trace":[{}]}"#, Action::TraceRoute)),
        135
    );
    assert_eq!(
        code(&parse_err(
            r#"{"contours":[{"color":"ff0000"}]}"#,
            Action::Isochrone
        )),
        111
    );
    assert_eq!(
        code(&parse_err(
            r#"{"date_time":{"type":1},"costing":"auto"}"#,
            Action::Route
        )),
        160
    );
    assert_eq!(
        code(&parse_err(
            r#"{"date_time":{"type":2},"costing":"auto"}"#,
            Action::Route
        )),
        161
    );
    assert_eq!(
        code(&parse_err(
            r#"{"date_time":{"type":3},"costing":"auto"}"#,
            Action::Route
        )),
        165
    );
    assert_eq!(
        code(&parse_err(
            r#"{"date_time":{"type":1,"value":"yesterday"},"costing":"auto"}"#,
            Action::Route
        )),
        162
    );
    assert_eq!(
        code(&parse_err(
            r#"{"date_time":{"type":2,"value":"2020-01-01T10:00"},"costing":"multimodal"}"#,
            Action::Route
        )),
        141
    );
    assert_eq!(
        code(&parse_err(
            r#"{"date_time":{"type":2,"value":"2020-01-01T10:00"},"costing":"auto"}"#,
            Action::Isochrone
        )),
        142
    );
    assert_eq!(
        code(&parse_err(r#"{"shape_format":"polyline7"}"#, Action::Route)),
        164
    );
    assert_eq!(
        code(&parse_err(r#"{"shape_format":"no_shape"}"#, Action::Height)),
        164
    );
    assert_eq!(
        code(&parse_err(r#"{"shape_match":"foo"}"#, Action::TraceRoute)),
        445
    );
    assert_eq!(
        code(&parse_err(r#"{"action":"foo"}"#, Action::Expansion)),
        144
    );
    assert_eq!(code(&parse_err("{}", Action::Expansion)), 115);
    assert_eq!(
        code(&parse_err(
            r#"{"action":"route","expansion_properties":["foo"]}"#,
            Action::Expansion
        )),
        168
    );
    assert_eq!(
        code(&parse_err(r#"{"tile":{"z":31,"x":0,"y":0}}"#, Action::Tile)),
        174
    );
    assert_eq!(
        code(&parse_err(r#"{"tile":{"z":1,"x":2,"y":0}}"#, Action::Tile)),
        174
    );
    assert_eq!(
        code(&parse_err(r#"{"tile":{"z":1,"x":1}}"#, Action::Tile)),
        174
    );
    assert_eq!(
        code(&parse_err(
            r#"{"costing":"auto","costing_options":{"auto":{"ignore_closures":true}},"locations":[{"lat":1,"lon":1,"search_filter":{"exclude_closures":false}}]}"#,
            Action::Route
        )),
        143
    );
    assert_eq!(
        code(&parse_err(
            r#"{"recostings":[{"name":"a"}]}"#,
            Action::Route
        )),
        127
    );
    assert_eq!(
        code(&parse_err(
            r#"{"recostings":[{"costing":"auto"},{"costing":"auto"}]}"#,
            Action::Route
        )),
        128
    );
    assert_eq!(
        code(&parse_err(
            r#"{"recostings":[{"costing":"auto","name":"a"},{"costing":"bicycle","name":"a"}]}"#,
            Action::Route
        )),
        128
    );
    assert_eq!(
        code(&parse_err(r#"{"use_timestamps":true}"#, Action::TraceRoute)),
        159
    );
}

#[test]
fn polygon_errors() {
    let e = parse_err(r#"{"exclude_polygons":[[[1,2],[3]]]}"#, Action::Route);
    assert_eq!(
        e.into_valhalla(199),
        ValhallaError::new(
            137,
            "Polygon coordinates must consist of [Lon, Lat] arrays."
        )
    );
    let e = parse_err(r#"{"exclude_polygons":[[[1,95],[3,4]]]}"#, Action::Route);
    assert_eq!(
        e.into_valhalla(199).message,
        "Failed to parse polygon: Latitude must be in the range [-90, 90] degrees"
    );
    let e = parse_err(
        r#"{"exclude_polygons":[{"type":"Feature"}]}"#,
        Action::Route,
    );
    assert_eq!(
        e.into_valhalla(199).message,
        "Failed to parse polygon: Expected object to have coordinates member"
    );
    // not an array or object: a warning
    let api = get_request(r#"{"exclude_polygons":5}"#, Action::Route);
    assert_eq!(warning_codes(&api), vec![204]);
    // feature collections with levels
    let api = get_request(
        r#"{"exclude_polygons":{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[1,2],[3,4],[5,6]]]},"properties":{"levels":[1.0,2,-1.5]}}, []]}}"#,
        Action::Route,
    );
    let o = options(&api);
    assert_eq!(o.exclude_polygons.len(), 1);
    assert_eq!(o.exclude_polygons[0].coords.len(), 3);
    // integers are not rapidjson floats
    assert_eq!(o.exclude_levels[0].levels, vec![1.0, -1.5]);
}

#[test]
fn linear_cost_factor_errors() {
    let e = parse_err(
        r#"{"linear_cost_factors":[{"shape":"","factor":2}]}"#,
        Action::Route,
    );
    assert_eq!(
        e.into_valhalla(199).message,
        "Failed to parse line feature: Failed to parse line feature: feature coordinates are empty"
    );
    let api = get_request(r#"{"linear_cost_factors":{}}"#, Action::Route);
    assert_eq!(warning_codes(&api), vec![212]);
    let api = get_request(
        r#"{"linear_cost_factors":[{"type":"Feature","geometry":{"coordinates":[[5.1,52.1],[5.2,52.2]]},"properties":{"factor":0.5,"allow_types":["all"]}}]}"#,
        Action::Route,
    );
    let l = &options(&api).cost_factor_lines[0];
    assert_eq!(l.shape.len(), 2);
    assert_eq!(l.cost_factor, 0.5);
    assert_eq!(l.allow_types, u32::MAX);
    // float precision as GetFloat reads it
    assert_eq!(l.shape[0].ll.unwrap().lng(), f64::from(5.1f32));
}

#[test]
fn warnings_and_deprecations() {
    let api = get_request(
        r#"{"costing":"auto_shorter","jsonp":"cb","best_paths":2,"format":"gpx","directions_options":{"units":"mi","language":"de"}}"#,
        Action::Locate,
    );
    let o = options(&api);
    assert_eq!(warning_codes(&api), vec![104, 211, 100, 103]);
    assert_eq!(o.format, Format::Json as i32);
    assert_eq!(o.units, proto::options::Units::Miles as i32);
    assert_eq!(o.language(), "de");
    assert_eq!(o.costing_type, proto::costing::Type::Auto as i32);
    let auto = &o.costings[&(proto::costing::Type::Auto as i32)];
    assert!(sif::CostingExt::options(auto).shortest);

    let api = get_request(r#"{"costing":"hov","language":"xx"}"#, Action::Route);
    assert_eq!(warning_codes(&api), vec![101]);
    assert_eq!(options(&api).language(), "en-US");
    let auto = &options(&api).costings[&(proto::costing::Type::Auto as i32)];
    assert!(sif::CostingExt::options(auto).include_hov2);

    let api = get_request(r#"{"costing":"auto_data_fix"}"#, Action::Route);
    assert_eq!(warning_codes(&api), vec![102]);
    let auto = &options(&api).costings[&(proto::costing::Type::Auto as i32)];
    let ao = sif::CostingExt::options(auto);
    assert!(ao.ignore_restrictions && ao.ignore_oneways && ao.ignore_access);

    // waiting on a via location
    let api = get_request(
        r#"{"locations":[{"lat":1,"lon":1},{"lat":1,"lon":2,"type":"via","waiting":10},{"lat":1,"lon":3,"waiting":10},{"lat":1,"lon":4}]}"#,
        Action::Route,
    );
    assert_eq!(warning_codes(&api), vec![203]);
    assert_eq!(options(&api).locations[2].waiting_secs, 10.0);
    assert_eq!(options(&api).locations[3].waiting_secs, 0.0);
}

#[test]
fn time_dependence() {
    let api = get_request(
        r#"{"locations":[{"lat":1,"lon":1},{"lat":1,"lon":2}],"costing":"auto","date_time":{"type":2,"value":"2020-01-01T10:00"}}"#,
        Action::Route,
    );
    let o = options(&api);
    assert_eq!(o.date_time_type, DateTimeType::ArriveBy as i32);
    assert!(o.locations[0].date_time.is_empty());
    assert_eq!(o.locations[1].date_time, "2020-01-01T10:00");
    let auto = &o.costings[&(proto::costing::Type::Auto as i32)];
    assert_ne!(
        sif::OptionsExt::flow_mask(sif::CostingExt::options(auto)) & 4,
        0
    );

    // transit without a time is current
    let api = get_request(r#"{"costing":"multimodal"}"#, Action::Route);
    assert_eq!(options(&api).date_time_type, DateTimeType::Current as i32);
    assert_eq!(options(&api).date_time(), "current");

    // matrix: arrive_by goes to the targets
    let api = get_request(
        r#"{"sources":[{"lat":1,"lon":1}],"targets":[{"lat":1,"lon":2}],"costing":"auto","date_time":{"type":2,"value":"2020-01-01T10:00"}}"#,
        Action::SourcesToTargets,
    );
    let o = options(&api);
    assert!(o.sources[0].date_time.is_empty());
    assert_eq!(o.targets[0].date_time, "2020-01-01T10:00");
    assert!(o.verbose());
    assert_eq!(o.shape_format(), ShapeFormat::NoShape as i32);
}

#[test]
fn tile_request() {
    let api = get_request(
        r#"{"tile":{"z":3,"x":7,"y":1},"tile_options":{"exclude_layers":["edges","foo",5]}}"#,
        Action::Tile,
    );
    let o = options(&api);
    let t = o.tile_xyz.unwrap();
    assert_eq!((t.z(), t.x(), t.y()), (3, 7, 1));
    assert_eq!(o.format, Format::Mvt as i32);
    assert_eq!(
        o.tile_options.as_ref().unwrap().exclude_layers,
        vec!["edges"]
    );
    assert_eq!(warning_codes(&api), vec![212, 212]);
    assert_eq!(
        api.info.as_ref().unwrap().warnings[1].description,
        "Invalid layer name in exclude_layers array: not a string"
    );
}

#[test]
fn pbf_requests_keep_their_options() {
    let ll = |lng: f64, lat: f64| {
        let mut l = proto::LatLng::default();
        l.set_lat(lat);
        l.set_lng(lng);
        Some(l)
    };
    let mut first = proto::Location {
        ll: ll(1.0, 1.0),
        ..Default::default()
    };
    first.set_radius(7);
    let mut api = Api {
        options: Some(proto::Options {
            costing_type: proto::costing::Type::Pedestrian as i32,
            locations: vec![
                first,
                proto::Location {
                    ll: ll(2.0, 1.0),
                    ..Default::default()
                },
            ],
            reverse: true,
            has_id: Some(proto::options::HasId::Id("abc".into())),
            ..Default::default()
        }),
        info: Some(proto::Info {
            warnings: vec![proto::CodedDescription::default()],
            ..Default::default()
        }),
        ..Default::default()
    };
    parse_api("", Action::Route, &mut api).unwrap();
    let o = options(&api);
    assert_eq!(o.id(), "abc");
    assert_eq!(o.costing_type, proto::costing::Type::Pedestrian as i32);
    assert!(
        o.costings
            .contains_key(&(proto::costing::Type::Pedestrian as i32))
    );
    assert_eq!(o.locations[0].radius(), 7);
    assert_eq!(o.language(), "en-US");
    // reverse is always taken from the (empty) json
    assert!(!o.reverse);
    assert!(warning_codes(&api).is_empty());
    // parsing it again conflicts: the costing now has ignore_closures and the locations
    // exclude_closures, as in the C++
    assert_eq!(
        parse_api("", Action::Route, &mut api).map_err(|e| code(&e)),
        Err(143)
    );

    // invalid pbf road classes are cleared then defaulted
    let mut api = Api::default();
    let mut loc = proto::Location {
        ll: Some(proto::LatLng::default()),
        ..Default::default()
    };
    {
        let ll = loc.ll.as_mut().unwrap();
        worker::pbf::LatLngExt::set_lat(ll, 1.0);
        worker::pbf::LatLngExt::set_lng(ll, 2.0);
    }
    let mut sf = proto::SearchFilter::default();
    sf.set_min_road_class(42);
    loc.search_filter = Some(sf);
    api.options = Some(proto::Options {
        locations: vec![loc.clone(), loc],
        ..Default::default()
    });
    parse_api("", Action::Locate, &mut api).unwrap();
    let sf = options(&api).locations[0].search_filter.unwrap();
    assert_eq!(sf.min_road_class(), proto::RoadClass::KServiceOther as i32);

    // pbf polygons are validated
    let mut api = Api::default();
    api.options = Some(proto::Options {
        exclude_polygons: vec![proto::Ring::default()],
        ..Default::default()
    });
    assert_eq!(
        parse_api("", Action::Route, &mut api),
        Err(Error::Std("IsArray()".into()))
    );
}

#[test]
fn http_requests() {
    let q = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    };
    let mut api = Api::default();
    let query = q(&[
        ("json", r#"{"costing":"auto","id":"x"}"#),
        ("id", "y"),
        ("format", "osrm"),
    ]);
    parse_http_api(
        &HttpRequest {
            method: "GET",
            path: "/route",
            query: &query,
            ..Default::default()
        },
        &mut api,
    )
    .unwrap();
    let o = options(&api);
    assert_eq!(o.action, Action::Route as i32);
    // the json wins over the query parameter
    assert_eq!(o.id(), "x");
    assert_eq!(o.format, Format::Osrm as i32);
    // from_json clears the api of a json request, is_service included, as the C++ does
    assert!(!api.info.as_ref().unwrap().is_service);

    // the body and repeated parameters
    let query = q(&[("filters", "a"), ("filters", "b")]);
    let mut api = Api::default();
    parse_http_api(
        &HttpRequest {
            method: "POST",
            path: "/locate",
            query: &query,
            body: br#"{"costing":"bicycle"}"#,
            ..Default::default()
        },
        &mut api,
    )
    .unwrap();
    assert_eq!(
        options(&api).costing_type,
        proto::costing::Type::Bicycle as i32
    );

    // methods, unknown paths, broken bodies
    let mut api = Api::default();
    let e = parse_http_api(
        &HttpRequest {
            method: "PUT",
            path: "/route",
            ..Default::default()
        },
        &mut api,
    )
    .unwrap_err();
    assert_eq!(code(&e), 101);
    let e = parse_http_api(
        &HttpRequest {
            method: "POST",
            path: "/route",
            body: b"{",
            ..Default::default()
        },
        &mut api,
    )
    .unwrap_err();
    assert_eq!(code(&e), 100);
    parse_http_api(
        &HttpRequest {
            method: "GET",
            path: "/nope",
            ..Default::default()
        },
        &mut api,
    )
    .unwrap();
    assert_eq!(options(&api).action, Action::NoAction as i32);

    // protobuf bodies
    let e = parse_http_api(
        &HttpRequest {
            method: "POST",
            path: "/route",
            content_type: Some("application/x-protobuf"),
            body: b"\xff\xff",
            ..Default::default()
        },
        &mut api,
    )
    .unwrap_err();
    assert_eq!(code(&e), 103);
    let pbf = Api {
        options: Some(proto::Options {
            costing_type: proto::costing::Type::Truck as i32,
            format: Format::Pbf as i32,
            ..Default::default()
        }),
        ..Default::default()
    };
    let body = prost::Message::encode_to_vec(&pbf);
    parse_http_api(
        &HttpRequest {
            method: "POST",
            path: "/route",
            content_type: Some("application/x-protobuf"),
            body: &body,
            ..Default::default()
        },
        &mut api,
    )
    .unwrap();
    let o = options(&api);
    assert_eq!(o.action, Action::Route as i32);
    assert_eq!(o.costing_type, proto::costing::Type::Truck as i32);
    assert_eq!(o.format, Format::Pbf as i32);
    assert!(
        o.costings
            .contains_key(&(proto::costing::Type::Truck as i32))
    );
}

#[test]
fn location_details() {
    let api = get_request(
        r#"{"locations":[{"lat":1,"lon":1,"heading":-1,"node_snap_tolerance":5.7,"display_lat":2,"display_lon":182,"preferred_side":"opposite","street_side_cutoff":"primary","rank_candidates":false,"search_filter":{"min_road_class":"bogus","exclude_steps":true,"level":2}},{"lat":1,"lon":2,"display_lat":91,"display_lon":1}],"costing":"auto"}"#,
        Action::Route,
    );
    let l = &options(&api).locations;
    assert_eq!(l[0].heading(), u32::MAX);
    assert_eq!(l[0].node_snap_tolerance(), 5);
    let d = l[0].display_ll.unwrap();
    assert!((d.lng() - -178.0).abs() < 1e-9);
    assert_eq!(
        l[0].preferred_side,
        proto::location::PreferredSide::Opposite as i32
    );
    assert_eq!(l[0].street_side_cutoff(), proto::RoadClass::KPrimary as i32);
    assert!(l[0].skip_ranking_candidates);
    let sf = l[0].search_filter.unwrap();
    // an unknown road class falls back to the default
    assert_eq!(sf.min_road_class(), proto::RoadClass::KServiceOther as i32);
    assert!(sf.exclude_steps());
    assert_eq!(sf.level(), 2.0);
    assert!(l[1].display_ll.is_none());
}
