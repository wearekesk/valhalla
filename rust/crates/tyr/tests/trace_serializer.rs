//! `serializeTraceAttributes` on hand-built trips. The expected strings follow the C++ writer
//! calls one by one (rapidjson `Writer` with `SetMaxDecimalPlaces`, which truncates).
#![allow(clippy::too_many_lines)]

use baldr::GraphId;
use baldr::attributes_controller::{AttributesController, FilterAction};
use meili::match_result::MatchResult;
use midgard::pointll::PointLL;
use prost::Message;
use proto::trip_leg::{Admin, Cost, Edge, Node, PathCost, ShapeAttributes, Speeds, edge};
use proto::{Api, Options, StreetName, Trip, TripLeg, TripRoute, options};

fn controller(attributes: &[&str]) -> AttributesController {
    AttributesController::from_options(FilterAction::Include, attributes, 0.0, true)
}

fn api(units: options::Units) -> Api {
    let e = Edge {
        name: vec![StreetName {
            value: "Main".into(),
            ..Default::default()
        }],
        length_km: 0.5,
        speed: 50.4,
        speed_limit: 255,
        road_class: 2,
        r#use: 0,
        traversability: 3,
        surface: 1,
        way_id: 123,
        id: 456,
        mean_elevation: 10,
        begin_shape_index: 0,
        end_shape_index: 3,
        source_along_edge: 0.25,
        target_along_edge: 1.0,
        has_begin_osm_node_id: Some(edge::HasBeginOsmNodeId::BeginOsmNodeId(7)),
        has_end_osm_node_id: Some(edge::HasEndOsmNodeId::EndOsmNodeId(8)),
        has_speeds_non_faded: Some(edge::HasSpeedsNonFaded::SpeedsNonFaded(Speeds {
            free_flow: 40.6,
            no_flow: 0.0,
            ..Default::default()
        })),
        ..Default::default()
    };
    let leg = TripLeg {
        osm_changeset: 42,
        shape: "xyz".into(),
        admin: vec![Admin {
            country_code: "NL".into(),
            ..Default::default()
        }],
        node: vec![
            Node {
                edge: Some(e),
                ..Default::default()
            },
            Node {
                cost: Some(PathCost {
                    elapsed_cost: Some(Cost {
                        seconds: 35.712_34,
                        cost: 40.0,
                    }),
                    transition_cost: Some(Cost {
                        seconds: 1.5,
                        cost: 0.0,
                    }),
                }),
                admin_index: 0,
                ..Default::default()
            },
        ],
        shape_attributes: Some(ShapeAttributes {
            time: vec![1500, 2250],
            length: vec![12345],
            speed: vec![139],
            ..Default::default()
        }),
        ..Default::default()
    };
    Api {
        options: Some(Options {
            units: units as i32,
            has_id: Some(options::HasId::Id("t".into())),
            format: options::Format::Json as i32,
            ..Default::default()
        }),
        trip: Some(Trip {
            routes: vec![TripRoute {
                legs: vec![leg],
                ..Default::default()
            }],
        }),
        ..Default::default()
    }
}

fn matched() -> MatchResult {
    MatchResult {
        lnglat: PointLL::new(5.123_456_789, 52.1),
        distance_from: 1.234_567_89,
        edgeid: GraphId::INVALID,
        distance_along: 0.5,
        ..Default::default()
    }
}

#[test]
fn edges_nodes_and_scores() {
    let mut request = api(options::Units::Kilometers);
    let c = controller(&[
        "osm_changeset",
        "shape",
        "confidence_score",
        "raw_score",
        "edge.names",
        "edge.length",
        "edge.speed",
        "edge.speed_limit",
        "edge.road_class",
        "edge.use",
        "edge.traversability",
        "edge.surface",
        "edge.way_id",
        "edge.id",
        "edge.mean_elevation",
        "edge.begin_osm_node_id",
        "edge.end_osm_node_id",
        "edge.speeds_non_faded",
        "edge.speeds_faded",
        "node.elapsed_time",
        "node.transition_time",
        "node.admin_index",
        "matched.point",
        "matched.type",
        "matched.edge_index",
        "matched.distance_from_trace_point",
        "shape_attributes.time",
        "shape_attributes.length",
        "shape_attributes.speed",
    ]);
    let mut results = vec![(0.987_654_f32, 12.5_f32, vec![matched()])];
    let out = tyr::trace_serializer::serialize_trace_attributes(&mut request, &c, &mut results);
    let expected = concat!(
        r#"{"id":"t","units":"kilometers","osm_changeset":42,"shape":"xyz","#,
        r#""confidence_score":0.987,"raw_score":12.5,"admins":[{"country_code":"NL"}],"#,
        r#""edges":[{"speed_limit":"unlimited","mean_elevation":10,"way_id":123,"node_id":7,"#,
        r#""id":456,"surface":"paved","use":"road","traversability":"both","#,
        r#""road_class":"primary","speed":50,"speeds_non_faded":{"free_flow":41,"no_flow":0},"#,
        r#""length":0.5,"source_percent_along":0.25,"names":["Main"],"#,
        r#""end_node":{"elapsed_time":35.712,"elapsed_cost":40.0,"node_id":8,"admin_index":0,"#,
        r#""transition_time":1.5}}],"#,
        r#""matched_points":[{"lon":5.123456,"lat":52.1,"type":"unmatched"}],"#,
        r#""shape_attributes":{"time":[1.5,2.25],"length":[1.234],"speed":[50.04]},"#,
        r#""alternate_paths":[]}"#
    );
    assert_eq!(String::from_utf8(out).unwrap(), expected);
    let route = &request.trip.as_ref().unwrap().routes[0];
    assert_eq!(route.confidence_score, 0.987_654);
    assert_eq!(route.raw_score, 12.5);
    assert_eq!(route.matched_points.len(), 1);
}

#[test]
fn miles_and_alternates() {
    let mut request = api(options::Units::Miles);
    let leg = request.trip.as_ref().unwrap().routes[0].clone();
    request.trip.as_mut().unwrap().routes.push(leg);
    let c = controller(&["edge.length", "edge.speed", "edge.mean_elevation"]);
    let mut results = vec![(1.0, 0.0, vec![]), (0.5, 1.0, vec![])];
    let out = tyr::trace_serializer::serialize_trace_attributes(&mut request, &c, &mut results);
    // 0.5 km is 0.3106855 mi, 50.4 kph rounds to 31 mph, 10 m are 32 ft
    let edges = r#""admins":[{"country_code":"NL"}],"edges":[{"mean_elevation":32,"speed":31,"length":0.31,"source_percent_along":0.25,"names":["Main"]}]"#;
    let expected =
        format!(r#"{{"id":"t","units":"miles",{edges},"alternate_paths":[{{{edges}}}]}}"#);
    assert_eq!(String::from_utf8(out).unwrap(), expected);
}

#[test]
fn pbf_fills_matched_points() {
    let mut request = api(options::Units::Kilometers);
    request.options.as_mut().unwrap().format = options::Format::Pbf as i32;
    request.options.as_mut().unwrap().action = options::Action::TraceAttributes as i32;
    let c = controller(&[
        "matched.point",
        "matched.type",
        "matched.begin_route_discontinuity",
        "matched.distance_from_trace_point",
    ]);
    let mut results = vec![(0.75, 3.0, vec![matched()])];
    let out = tyr::trace_serializer::serialize_trace_attributes(&mut request, &c, &mut results);
    let decoded = Api::decode(out.as_slice()).unwrap();
    let route = &decoded.trip.as_ref().unwrap().routes[0];
    assert_eq!(route.confidence_score, 0.0);
    let p = &route.matched_points[0];
    assert_eq!(
        p.r#type,
        proto::trip_route::matched_point::MatchType::KUnmatched as i32
    );
    assert!(p.has_latlng.is_some());
    // unmatched points have no distances
    assert!(p.has_distance_from_trace_point.is_none());
    assert!(p.has_edge_index.is_none());
    // the trip is what trace_attributes serializes, options are dropped
    assert!(decoded.options.is_none());
}
