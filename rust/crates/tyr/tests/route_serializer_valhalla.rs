//! `valhalla_serializers::serialize` on hand-built trips. The expected strings follow the C++
//! writer calls one by one (rapidjson `Writer` with `SetMaxDecimalPlaces`, which truncates).
#![allow(clippy::too_many_lines, clippy::cast_precision_loss)]

use proto::directions_leg::Maneuver;
use proto::trip_leg::{Cost, Edge, Node, PathCost};
use proto::{
    Api, BoundingBox, CodedDescription, Correlation, Costing, Directions, DirectionsLeg,
    DirectionsRoute, Info, LatLng, Location, Options, StreetName, Summary, Trip, TripLeg,
    TripRoute, TurnLane, costing, lat_lng, options,
};

fn ll(lng: f64, lat: f64) -> LatLng {
    LatLng {
        has_lat: Some(lat_lng::HasLat::Lat(lat)),
        has_lng: Some(lat_lng::HasLng::Lng(lng)),
    }
}

fn path_cost(seconds: f64, cost: f64) -> PathCost {
    PathCost {
        elapsed_cost: Some(Cost { seconds, cost }),
        transition_cost: None,
    }
}

fn node(edge: Option<Edge>, seconds: f64, cost: f64) -> Node {
    Node {
        edge,
        cost: Some(path_cost(seconds, cost)),
        ..Default::default()
    }
}

fn location(lng: f64, lat: f64, index: u32) -> Location {
    Location {
        ll: Some(ll(lng, lat)),
        correlation: Some(Correlation {
            original_index: index,
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// A two maneuver leg from (5.1, 52.1) to (5.2, 52.2).
fn api() -> Api {
    let edge = Edge {
        end_heading: 90,
        begin_shape_index: 0,
        end_shape_index: 2,
        ..Default::default()
    };
    let trip_leg = TripLeg {
        node: vec![
            node(Some(edge.clone()), 0.0, 0.0),
            node(Some(edge), 10.0, 12.0),
            node(None, 20.5, 25.123_456),
        ],
        ..Default::default()
    };
    let maneuvers = vec![
        Maneuver {
            r#type: 2,
            text_instruction: "Drive east on Main Street.".into(),
            street_name: vec![StreetName {
                value: "Main Street".into(),
                ..Default::default()
            }],
            length: 1.234_567,
            time: 20.5,
            begin_heading: 90,
            begin_shape_index: 0,
            end_shape_index: 2,
            begin_path_index: 0,
            end_path_index: 2,
            portions_toll: true,
            ..Default::default()
        },
        Maneuver {
            r#type: 4,
            text_instruction: "You have arrived at your destination.".into(),
            begin_shape_index: 2,
            end_shape_index: 2,
            begin_path_index: 2,
            end_path_index: 2,
            travel_mode: 2,
            bicycle_type: 3,
            ..Default::default()
        },
    ];
    let directions_leg = DirectionsLeg {
        location: vec![location(5.1, 52.1, 0), location(5.2, 52.2, 1)],
        summary: Some(Summary {
            length: 1.234_567,
            time: 20.5,
            bbox: Some(BoundingBox {
                min_ll: Some(ll(5.1, 52.1)),
                max_ll: Some(ll(5.2, 52.2)),
            }),
            has_highway: true,
            ..Default::default()
        }),
        maneuver: maneuvers,
        shape: "abc".into(),
        ..Default::default()
    };
    Api {
        options: Some(Options {
            has_language: Some(options::HasLanguage::Language("en-US".into())),
            has_id: Some(options::HasId::Id("my_id".into())),
            ..Default::default()
        }),
        trip: Some(Trip {
            routes: vec![TripRoute {
                legs: vec![trip_leg],
                ..Default::default()
            }],
        }),
        directions: Some(Directions {
            routes: vec![DirectionsRoute {
                legs: vec![directions_leg],
            }],
        }),
        ..Default::default()
    }
}

const LEG: &str = concat!(
    r#"{"maneuvers":[{"type":2,"instruction":"Drive east on Main Street.","#,
    r#""street_names":["Main Street"],"bearing_after":90,"time":20.5,"length":1.234,"#,
    r#""cost":25.123,"begin_shape_index":0,"end_shape_index":2,"toll":true,"#,
    r#""travel_mode":"drive","travel_type":"car"},"#,
    r#"{"type":4,"instruction":"You have arrived at your destination.","bearing_before":90,"#,
    r#""time":0.0,"length":0.0,"cost":0.0,"begin_shape_index":2,"end_shape_index":2,"#,
    r#""travel_mode":"bicycle","travel_type":"mountain"}],"#,
    r#""summary":{"has_time_restrictions":false,"has_toll":true,"has_highway":true,"#,
    r#""has_ferry":false,"min_lat":52.1,"min_lon":5.1,"max_lat":52.2,"max_lon":5.2,"#,
    r#""time":20.5,"length":1.234,"cost":25.123},"shape":"abc"}"#
);

const LOCATIONS: &str = concat!(
    r#""locations":[{"type":"break","lat":52.1,"lon":5.1,"original_index":0},"#,
    r#"{"type":"break","lat":52.2,"lon":5.2,"original_index":1}]"#
);

const SUMMARY: &str = concat!(
    r#""summary":{"has_time_restrictions":false,"has_toll":false,"has_highway":true,"#,
    r#""has_ferry":false,"min_lat":52.1,"min_lon":5.1,"max_lat":52.2,"max_lon":5.2,"#,
    r#""time":20.5,"length":1.234,"cost":25.123},"#,
    r#""status_message":"Found route between points","status":0,"units":"kilometers","#,
    r#""language":"en-US""#
);

#[test]
fn single_route() {
    let mut api = api();
    let expected = format!(r#"{{"trip":{{{LOCATIONS},"legs":[{LEG}],{SUMMARY}}},"id":"my_id"}}"#);
    assert_eq!(
        tyr::route_serializer_valhalla::serialize(&mut api),
        expected
    );
}

#[test]
fn alternates_and_warnings() {
    let mut api = api();
    let route = api.directions.as_ref().unwrap().routes[0].clone();
    api.directions.as_mut().unwrap().routes.push(route);
    let trip_route = api.trip.as_ref().unwrap().routes[0].clone();
    api.trip.as_mut().unwrap().routes.push(trip_route);
    api.options.as_mut().unwrap().has_id = None;
    api.info = Some(Info {
        warnings: vec![CodedDescription {
            description: "w".into(),
            code: 200,
        }],
        ..Default::default()
    });
    let warnings = r#""warnings":[{"code":200,"text":"w"}]"#;
    let trip = format!(r#"{{{LOCATIONS},"legs":[{LEG}],{SUMMARY},{warnings}}}"#);
    let expected = format!(r#"{{"trip":{trip},"alternates":[{{"trip":{trip}}}]}}"#);
    assert_eq!(
        tyr::route_serializer_valhalla::serialize(&mut api),
        expected
    );
}

#[test]
fn miles_recostings_and_lanes() {
    let mut api = api();
    {
        let options = api.options.as_mut().unwrap();
        options.units = options::Units::Miles as i32;
        options.turn_lanes = true;
        options.has_id = None;
        options.recostings = vec![
            Costing {
                has_name: Some(costing::HasName::Name("a".into())),
                ..Default::default()
            },
            Costing {
                has_name: Some(costing::HasName::Name("b".into())),
                ..Default::default()
            },
        ];
    }
    {
        let leg = &mut api.trip.as_mut().unwrap().routes[0].legs[0];
        for (i, n) in leg.node.iter_mut().enumerate() {
            let s = i as f64 * 3.25;
            n.recosts = vec![path_cost(s, s), PathCost::default()];
        }
        leg.node[1].edge.as_mut().unwrap().turn_lanes = vec![
            TurnLane {
                directions_mask: 1,
                state: proto::turn_lane::State::KActive as i32,
                active_direction: 1,
            },
            TurnLane {
                directions_mask: 6,
                state: proto::turn_lane::State::KValid as i32,
                active_direction: 4,
            },
            TurnLane {
                directions_mask: 8,
                state: proto::turn_lane::State::KInvalid as i32,
                active_direction: 0,
            },
        ];
    }
    let out = tyr::route_serializer_valhalla::serialize(&mut api);
    // miles: lengths with 4 decimals
    assert!(out.contains(r#""time":20.5,"length":1.2345,"cost":25.123,"begin_shape_index":0,"end_shape_index":2,"time_a":6.5,"time_b":null,"toll":true"#), "{out}");
    // the arrival maneuver starts at node 2 so it gets the lanes of the edge before it
    assert!(out.contains(r#""travel_mode":"bicycle","travel_type":"mountain","lanes":[{"directions":1,"active":1},{"directions":6,"valid":4},{"directions":8}]}"#), "{out}");
    // leg summary recosts come from the last node
    assert!(
        out.contains(
            r#""time":20.5,"length":1.2345,"cost":25.123,"time_a":6.5,"time_b":null},"shape":"abc""#
        ),
        "{out}"
    );
    // route summary: a recosting without elapsed cost is null
    assert!(out.contains(r#""time":20.5,"length":1.2345,"cost":25.123,"time_a":6.5,"time_b":null},"status_message""#), "{out}");
    assert!(
        out.ends_with(r#""units":"miles","language":"en-US"}}"#),
        "{out}"
    );
}

#[test]
fn travel_mode_types() {
    use tyr::route_serializer_valhalla::travel_mode_type;
    let m = |travel_mode, vehicle_type, pedestrian_type, bicycle_type, transit_type| Maneuver {
        travel_mode,
        vehicle_type,
        pedestrian_type,
        bicycle_type,
        transit_type,
        ..Default::default()
    };
    assert_eq!(
        travel_mode_type(&m(0, 4, 0, 0, 0)),
        ("drive", "motor_scooter")
    );
    assert_eq!(travel_mode_type(&m(0, 9, 0, 0, 0)), ("drive", "car"));
    assert_eq!(
        travel_mode_type(&m(1, 0, 1, 0, 0)),
        ("pedestrian", "wheelchair")
    );
    assert_eq!(travel_mode_type(&m(1, 0, 2, 0, 0)), ("pedestrian", "foot"));
    assert_eq!(travel_mode_type(&m(2, 0, 0, 1, 0)), ("bicycle", "cross"));
    assert_eq!(
        travel_mode_type(&m(3, 0, 0, 0, 5)),
        ("transit", "cable_car")
    );
    assert_eq!(travel_mode_type(&m(3, 0, 0, 0, 2)), ("transit", "rail"));
}
