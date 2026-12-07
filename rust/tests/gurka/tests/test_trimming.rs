//! Port of `test/gurka/test_trimming.cc`.

use std::collections::HashMap;

use baldr::{AttributesController, GraphId, K_INVALID_RESTRICTION};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates;
use gurka::{Relations, buildtiles_with, find_edge};
use midgard::pointll::PointLL;
use proto::{Location, TripLeg};
use sif::{CostFactory, Warnings};
use thor::pathalgorithm::PathInfo;
use thor::triplegbuilder::TripLegBuilder;

fn lat_lng(ll: &PointLL) -> proto::LatLng {
    proto::LatLng {
        has_lat: Some(proto::lat_lng::HasLat::Lat(ll.lat())),
        has_lng: Some(proto::lat_lng::HasLng::Lng(ll.lng())),
    }
}

fn fake_location(edge_id: GraphId, ll: &PointLL, along: f64) -> Location {
    let path_edge = proto::PathEdge {
        graph_id: edge_id.value,
        ll: Some(lat_lng(ll)),
        percent_along: along,
        begin_node: false,
        end_node: false,
        ..Default::default()
    };
    Location {
        ll: Some(lat_lng(ll)),
        correlation: Some(proto::Correlation {
            edges: vec![path_edge],
            ..Default::default()
        }),
        ..Default::default()
    }
}

#[test]
fn trimming_routes() {
    // build a very simple graph
    let ascii_map = r"AB----C";
    let ways = gurka::ways! {"AB" => {"highway" => "motorway"}, "BC" => {"highway" => "motorway"}};
    let layout = map_to_coordinates(ascii_map, 90.857, PointLL::new(52.098_114_5, 5.130_943_1));
    let map = buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Relations::new(),
        "test/data/gurka_trimming_make",
        [("mjlonir.timezone", "/path/to/timezone.sqlite")],
    );

    // grab start and end edges that we want to use for a route
    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    let (start_id, start_edge, _, _) = find_edge(&reader, &map.nodes, "AB", "B");
    let (end_id, end_edge, _, _) = find_edge(&reader, &map.nodes, "BC", "C");
    let start_edge = *start_edge.expect("AB edge");
    let end_edge = *end_edge.expect("BC edge");

    // we start by getting the shape for the two edges we want a route on
    let tile = reader.get_graph_tile(start_id).unwrap();
    let mut start_shape = tile.edgeinfo(&start_edge).unwrap().shape().unwrap();
    if !start_edge.forward() {
        start_shape.reverse();
    }
    let mut end_shape = tile.edgeinfo(&end_edge).unwrap().shape().unwrap();
    if !end_edge.forward() {
        end_shape.reverse();
    }
    let start_length = midgard::util::length(&start_shape);
    let end_length = midgard::util::length(&end_shape);

    // we expect that the actual length is shorter than the rounded off length;
    // but, due to the possible precision loss while encoding-decoding edge shape we can't
    // completely rely on this fact. So, we just check that actual length is close to the edge length
    assert!((start_length - f64::from(start_edge.length())).abs() <= 1.0);
    // we expect that the distance to the starting point of our route is within the
    // margin of length rounding error to the end of the edge
    let start_back = *start_shape.last().unwrap();
    let start = PointLL::new(start_back.lng() - 0.000_000_5, start_back.lat());
    let end = *end_shape.last().unwrap();
    assert!(start.distance(&start_back) < 0.5);
    // we expect that the percentage along the edge with respect to the actual length is less than 1
    // meaning its not all the way at the end of the edge
    let offset = start_shape[0].distance(&start) / start_length;
    assert!(offset < 1.0);
    // we expect that multiplying the percent along by the rounded length will result in a number that
    // is larger than the actual length
    // TODO: with the fixes in precision to PointLL this test no longer exposes the issue, needs new
    // test EXPECT_GT(offset * start_edge->length(), start_length);

    // fake a costing
    let doc = serde_json::Value::Null;
    let mut options = proto::Options {
        costing_type: proto::costing::Type::Auto as i32,
        ..Default::default()
    };
    let mut warnings = Warnings::new();
    sif::parse::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings)
        .unwrap();
    let factory = CostFactory::default();
    let (mode_costings, mode) = factory.create_mode_costing(&options).unwrap();
    let costing = mode_costings[mode.0 as usize].as_ref().unwrap();

    // fake up a route
    // like the C++ aggregate, the restriction index lands in `path_distance`
    let path = [
        PathInfo::new(
            costing.travel_mode(),
            sif::Cost::new(0.001, 0.001),
            start_id,
            0,
            f32::from(K_INVALID_RESTRICTION),
        ),
        PathInfo::new(
            costing.travel_mode(),
            sif::Cost::new(45.0, 45.0),
            end_id,
            0,
            f32::from(K_INVALID_RESTRICTION),
        ),
    ];
    let mut origin = fake_location(start_id, &start, offset);
    let mut dest = fake_location(end_id, &end, 1.0);

    // build a leg with a tiny portion of the start edge and all of the end edge. in previous versions
    // of the code the shape trimming was not robust to the discrepancy between rounded off edge length
    // and actual length of edge shape. this would lead to the trimmer not trimming anything at the
    // beginning or end of the edge and you getting the whole shape when what you wanted was just a tiny
    // sliver of the end of the edge
    let c = AttributesController::default();
    let mut leg = TripLeg::default();
    TripLegBuilder::build(
        &proto::Options::default(),
        &c,
        &reader,
        &mode_costings,
        &path,
        &mut origin,
        &mut dest,
        &mut leg,
        &[],
        None,
        &HashMap::new(),
        &[],
    )
    .unwrap();
    let leg_shape: Vec<PointLL> = midgard::encoded::decode_default(&leg.shape).unwrap();
    let leg_length = midgard::util::length(&leg_shape);

    // since the start point is at the very end of the start edge, the shape should pretty much be just
    // the second edge
    assert!(
        (end_length - leg_length).abs() <= 1.0,
        "{end_length} vs {leg_length}"
    );
}
