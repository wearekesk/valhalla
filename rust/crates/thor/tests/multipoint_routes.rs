//! Port of test/multipoint_routes.cc (utrecht fixture).
//!
//! The C++ narrates the legs with odin and compares maneuver street names, u-turn maneuvers and
//! direction summary lengths. odin is not ported yet, so the trip legs stand in: maneuvers are
//! approximated by runs of edges with the same street names, split at u-turns (an edge followed
//! by its opposing edge), plus the destination maneuver (no name) ending each leg; lengths come
//! from the trip leg summaries.
#![allow(
    clippy::doc_markdown,
    clippy::unreadable_literal,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::map_unwrap_or,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::too_many_lines
)]
#![allow(clippy::float_cmp)]

mod common;
mod route_support;

use baldr::GraphId;
use baldr::datetime::{get_tz_db, seconds_since_epoch};
use graph_reader::GraphReader;
use proto::costing::Type;
use proto::location::Type as LocType;
use proto::{Api, Location, TripLeg};
use route_support::{RouteTester, fixture_dir, make_config, route_request, set_date_time};

fn tester() -> RouteTester {
    let dir = fixture_dir("utrecht_tiles");
    assert!(dir.exists(), "fixture {} is missing", dir.display());
    RouteTester::new(&make_config(&dir))
}

/// The request with the middle location's type, an optional heading on the last location and
/// the optional `date_time` (`(type, value)`).
fn request(mid: LocType, last_heading: Option<u32>, date_time: Option<(u32, &str)>) -> Api {
    let mut api = route_request(
        &[
            (52.09015, 5.06362),
            (52.09041, 5.06337),
            (52.09015, 5.06362),
        ],
        Type::Auto,
        None,
    );
    let o = api.options.as_mut().unwrap();
    o.locations[1].r#type = mid as i32;
    if let Some(h) = last_heading {
        o.locations[2].has_heading = Some(proto::location::HasHeading::Heading(h));
    }
    if let Some((ty, value)) = date_time {
        set_date_time(&mut api, ty, value);
    }
    api
}

fn edge_name(leg: &TripLeg, i: usize) -> String {
    leg.node[i]
        .edge
        .as_ref()
        .map(|e| {
            e.name
                .iter()
                .map(|n| n.value.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default()
}

/// Approximated maneuver names of the legs and the number of u-turns.
fn maneuver_names(reader: &GraphReader, legs: &[TripLeg]) -> (Vec<String>, usize) {
    let mut names = Vec::new();
    let mut uturns = 0;
    for leg in legs {
        let edges: Vec<usize> = (0..leg.node.len())
            .filter(|&i| leg.node[i].edge.is_some())
            .collect();
        let mut prev: Option<(GraphId, String)> = None;
        for &i in &edges {
            let id = GraphId::from_value(leg.node[i].edge.as_ref().unwrap().id);
            let name = edge_name(leg, i);
            let uturn = prev
                .as_ref()
                .is_some_and(|(p, _)| reader.get_opposing_edge_id(*p, &mut None) == id);
            uturns += usize::from(uturn);
            if prev.as_ref().is_none_or(|(_, n)| *n != name) || uturn {
                names.push(name.clone());
            }
            prev = Some((id, name));
        }
        names.push(String::new());
    }
    (names, uturns)
}

fn legs(response: &Api) -> &[TripLeg] {
    &response.trip.as_ref().unwrap().routes[0].legs
}

fn length(legs: &[TripLeg]) -> f32 {
    legs.iter()
        .map(|l| l.summary.as_ref().map_or(0.0, |s| s.length))
        .sum()
}

fn check_dates(time_dependent: bool, locations: &[Location], reader: &GraphReader) {
    // non-time dependent should get no dates, time dependent should all have dates that increase
    let mut epoch = 0u64;
    for l in locations {
        if l.date_time.is_empty() {
            assert!(
                !time_dependent,
                "Routes with time dependency should have dates attached"
            );
        } else {
            assert!(
                time_dependent,
                "Routes without time dependency should have not dates attached"
            );
            // should be localtime, ie no timezone
            let t = l.date_time.find('T').unwrap();
            assert!(!l.date_time[t..].contains('+') && !l.date_time[t..].contains('-'));
            // the timezone of the end node of the first candidate
            let edge_id = GraphId::from_value(l.correlation.as_ref().unwrap().edges[0].graph_id);
            let mut tile = None;
            let edge = reader.directededge(edge_id, &mut tile).unwrap();
            let node = reader.nodeinfo(edge.endnode(), &mut tile).unwrap();
            let ltime = seconds_since_epoch(
                &l.date_time,
                get_tz_db().from_index(node.timezone() as usize),
            );
            assert!(
                ltime >= epoch,
                "Date time should be increasing with each route leg"
            );
            epoch = ltime;
        }
    }
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_string()).collect()
}

fn test_mid_break(date_time: Option<(u32, &str)>) -> f32 {
    let mut tester = tester();
    let response = tester
        .test(request(LocType::KBreak, None, date_time))
        .unwrap();
    let legs = legs(&response);
    // Should have two legs with two sets of directions
    assert_eq!(legs.len(), 2);
    let (n, uturns) = maneuver_names(&tester.reader, legs);
    // Should not encounter any u-turns
    assert_eq!(uturns, 0);
    assert_eq!(
        n,
        names(&[
            "Korianderstraat",
            "Maanzaadstraat",
            "",
            "Maanzaadstraat",
            "Korianderstraat",
            ""
        ]),
        "Should be a destination at the midpoint and reverse the route for the second leg"
    );
    check_dates(
        date_time.is_some(),
        &response.options.as_ref().unwrap().locations,
        &tester.reader,
    );
    length(legs)
}

fn test_mid_through(date_time: Option<(u32, &str)>) -> f32 {
    let mut tester = tester();
    let response = tester
        .test(request(LocType::KThrough, Some(0), date_time))
        .unwrap();
    let legs = legs(&response);
    // Should have 1 leg with 1 set of directions
    assert_eq!(legs.len(), 1);
    let (n, uturns) = maneuver_names(&tester.reader, legs);
    assert_eq!(uturns, 0);
    assert_eq!(
        n,
        names(&[
            "Korianderstraat",
            "Maanzaadstraat",
            "Pimpernelstraat",
            "Selderiestraat",
            "Korianderstraat",
            ""
        ]),
        "Should continue through the midpoint and around the block"
    );
    check_dates(
        date_time.is_some(),
        &response.options.as_ref().unwrap().locations,
        &tester.reader,
    );
    length(legs)
}

fn test_mid_via(date_time: Option<(u32, &str)>) {
    let mid_break_distance = test_mid_break(date_time);
    let mut tester = tester();
    let response = tester
        .test(request(LocType::KVia, None, date_time))
        .unwrap();
    let legs = legs(&response);
    assert_eq!(legs.len(), 1);
    let (n, uturns) = maneuver_names(&tester.reader, legs);
    assert_eq!(
        uturns, 1,
        "Should be exactly 1 u-turn but there are: {uturns}"
    );
    let mid_via_distance = length(legs);
    assert!(
        (mid_via_distance - mid_break_distance).abs() <= 0.001,
        "The only difference in path between mid break and mid via is arrive/depart guidance"
    );
    assert_eq!(
        n,
        names(&[
            "Korianderstraat",
            "Maanzaadstraat",
            "Maanzaadstraat",
            "Korianderstraat",
            ""
        ]),
        "Should be a uturn at the mid point"
    );
    check_dates(
        date_time.is_some(),
        &response.options.as_ref().unwrap().locations,
        &tester.reader,
    );
}

fn test_mid_break_through(date_time: Option<(u32, &str)>) {
    let mid_through_distance = test_mid_through(date_time);
    let mut tester = tester();
    let response = tester
        .test(request(LocType::KBreakThrough, Some(0), date_time))
        .unwrap();
    let legs = legs(&response);
    assert_eq!(legs.len(), 2);
    let (n, uturns) = maneuver_names(&tester.reader, legs);
    assert_eq!(uturns, 0);
    let mid_break_through_distance = length(legs);
    assert!(
        (mid_break_through_distance - mid_through_distance).abs() <= 0.001,
        "The only difference in path between mid through and mid break through is arrive/depart \
         guidance"
    );
    assert_eq!(
        n,
        names(&[
            "Korianderstraat",
            "Maanzaadstraat",
            "",
            "Maanzaadstraat",
            "Pimpernelstraat",
            "Selderiestraat",
            "Korianderstraat",
            ""
        ]),
        "Should be a destination at the midpoint and continue around the block"
    );
    check_dates(
        date_time.is_some(),
        &response.options.as_ref().unwrap().locations,
        &tester.reader,
    );
}

const DEPART_AT: Option<(u32, &str)> = Some((1, "2016-07-03T08:06"));
const ARRIVE_BY: Option<(u32, &str)> = Some((2, "2016-07-03T08:06"));

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_break_test_mid_break_no_time() {
    test_mid_break(None);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_break_test_mid_break_depart_at() {
    test_mid_break(DEPART_AT);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_break_test_mid_break_arrive_by() {
    test_mid_break(ARRIVE_BY);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_through_test_mid_through_no_time() {
    test_mid_through(None);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_through_test_mid_through_depart_at() {
    test_mid_through(DEPART_AT);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_through_test_mid_through_arrive_by() {
    test_mid_through(ARRIVE_BY);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_via_test_mid_via_no_time() {
    test_mid_via(None);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_via_test_mid_via_depart_at() {
    test_mid_via(DEPART_AT);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_via_test_mid_via_arrive_by() {
    test_mid_via(ARRIVE_BY);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_break_through_test_mid_break_through_no_time() {
    test_mid_break_through(None);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_break_through_test_mid_break_through_depart_at() {
    test_mid_break_through(DEPART_AT);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_break_through_test_mid_break_through_arrive_by() {
    test_mid_break_through(ARRIVE_BY);
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn multi_point_routes_break_through_test_mid_break_through_elapsed() {
    // The second leg triggers the bidirectional A* case where the forward path is 3 edges and
    // the reverse path is 1 edge, the same as the last forward edge (BidirectionalAstar::FormPath)
    let mut tester = tester();
    let mut api = route_request(
        &[
            (52.1191920, 5.1026068),
            (52.1189946, 5.1029042),
            (52.1192212, 5.1024556),
        ],
        Type::Auto,
        None,
    );
    for l in &mut api.options.as_mut().unwrap().locations {
        l.r#type = LocType::KBreakThrough as i32;
        l.has_node_snap_tolerance =
            Some(proto::location::HasNodeSnapTolerance::NodeSnapTolerance(0));
    }
    let response = tester.test(api).unwrap();
    let legs = legs(&response);
    assert_eq!(legs.len(), 2);
    // the turn cost onto B is attached to the end of A in the legs and not part of A's elapsed
    // time, so B minus A's turn cost still takes longer than A
    let nodes = &legs[legs.len() - 1].node;
    let last_node = &nodes[nodes.len() - 1];
    let previous_node = &nodes[nodes.len() - 2];
    let secs = |n: &proto::trip_leg::Node| {
        n.cost
            .as_ref()
            .and_then(|c| c.elapsed_cost.as_ref())
            .map_or(0.0, |c| c.seconds)
    };
    let transition = previous_node
        .cost
        .as_ref()
        .and_then(|c| c.transition_cost.as_ref())
        .map_or(0.0, |c| c.seconds);
    assert!(secs(previous_node) < secs(last_node) - transition);
    assert!((secs(last_node) - 11.2).abs() <= 0.2);
}
