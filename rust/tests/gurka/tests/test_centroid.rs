//! Port of `test/gurka/test_centroid.cc`.

use gurka::detail::map_to_coordinates_default;
use gurka::{Nodes, Relations, buildtiles, do_action_waypoints};
use proto::lat_lng::{HasLat, HasLng};
use proto::options::Action;

fn ll(api: &proto::Api, route: usize) -> (f64, f64) {
    let ll = api.trip.as_ref().unwrap().routes[route].legs[0].location[1]
        .ll
        .clone()
        .unwrap_or_default();
    let lat = match ll.has_lat {
        Some(HasLat::Lat(l)) => l,
        None => 0.0,
    };
    let lng = match ll.has_lng {
        Some(HasLng::Lng(l)) => l,
        None => 0.0,
    };
    (lat, lng)
}

#[test]
fn centroid_minimal() {
    let ascii_map = r"A-----B--1--C-----D";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
    };
    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_centroid_minimal",
    );
    let api = do_action_waypoints(
        Action::Centroid,
        &map,
        &["A", "D"],
        "pedestrian",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "",
        None,
    );
    let trip = api.trip.as_ref().unwrap();
    assert_eq!(trip.routes.len(), 2);
    assert_eq!(trip.routes[0].legs.len(), 1);
    assert_eq!(trip.routes[1].legs.len(), 1);
    let (lat0, lng0) = ll(&api, 0);
    let (lat1, lng1) = ll(&api, 1);
    assert_eq!(lat0, lat1);
    assert_eq!(lng0, lng1);
    assert!((map.nodes["1"].lat() - lat0).abs() <= 0.000_000_1);
    assert!((map.nodes["1"].lng() - lng0).abs() <= 0.000_000_1);
}
