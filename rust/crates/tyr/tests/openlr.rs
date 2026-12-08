//! The `TripLeg` to `OpenLR` tests of `test/openlr.cc` (they go through `tyr::route_references`).

use baldr::openlr::{FormOfWay, OpenLr};
use json::{Map, Value};
use midgard::pointll::PointLL;
use proto::options::Action;
use proto::trip_leg::{Edge, Node, Use};
use proto::{Options, RoadClass, TripLeg, TripRoute};

fn create_leg(points: &[PointLL]) -> TripLeg {
    TripLeg {
        shape: midgard::encoded::encode_default(points),
        node: vec![Node {
            edge: Some(Edge {
                begin_shape_index: 0,
                end_shape_index: 1,
                r#use: Use::KRoadUse as i32,
                road_class: RoadClass::KPrimary as i32,
                ..Default::default()
            }),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn leg_to_openlrs(leg: TripLeg) -> Vec<OpenLr> {
    let options = Options {
        action: Action::Route as i32,
        linear_references: true,
        ..Default::default()
    };
    let route = TripRoute {
        legs: vec![leg],
        ..Default::default()
    };
    let mut container = Map::new();
    tyr::route_references(&mut container, &route, &options);
    let Some(Value::Array(references)) = container.get("linear_references") else {
        panic!("no linear_references");
    };
    references
        .iter()
        .map(|r| {
            let Value::String(b64) = r else {
                panic!("reference is not a string")
            };
            OpenLr::decode(b64, true).expect("valid openlr")
        })
        .collect()
}

fn assert_near(a: f64, b: f64, tol: f64) {
    assert!((a - b).abs() <= tol, "{a} vs {b}");
}

#[test]
fn open_lr_road_class_to_fow() {
    let mut leg = create_leg(&[PointLL::new(0.0, 0.0), PointLL::new(1.0, 1.0)]);
    let edge = leg.node[0].edge.as_mut().unwrap();
    edge.roundabout = true;
    edge.r#use = Use::KRoadUse as i32;
    edge.road_class = RoadClass::KPrimary as i32;
    let openlrs = leg_to_openlrs(leg);
    assert_eq!(openlrs[0].lrps[0].fow, FormOfWay::Roundabout);
}

fn check_two_points(points: &[PointLL]) {
    let openlrs = leg_to_openlrs(create_leg(points));
    assert_eq!(openlrs.len(), 1);
    let decoded = &openlrs[0];
    assert_eq!(decoded.lrps.len(), 2);
    let first = decoded.get_first_coordinate();
    assert_near(first.lat(), points[0].lat(), 0.0001);
    assert_near(first.lng(), points[0].lng(), 0.0001);
    let last = decoded.get_last_coordinate();
    assert_near(last.lat(), points[1].lat(), 0.0001);
    assert_near(last.lng(), points[1].lng(), 0.0001);
}

#[test]
fn open_lr_openlr_edges() {
    check_two_points(&[
        PointLL::new(5.085_312_21, 52.093_856_3),
        PointLL::new(5.086_586_7, 52.093_021_1),
    ]);
}

#[test]
fn open_lr_openlr_edges_duplicate() {
    check_two_points(&[
        PointLL::new(5.085_312_21, 52.093_856_3),
        PointLL::new(5.085_312_21, 52.093_856_3),
    ]);
}

#[test]
fn route_references_only_for_route_actions() {
    let options = Options {
        action: Action::TraceAttributes as i32,
        linear_references: true,
        ..Default::default()
    };
    let route = TripRoute {
        legs: vec![create_leg(&[
            PointLL::new(0.0, 0.0),
            PointLL::new(1.0, 1.0),
        ])],
        ..Default::default()
    };
    let mut container = Map::new();
    tyr::route_references(&mut container, &route, &options);
    assert!(container.is_empty());
}
