//! Port of `test/gurka/test_route_summary.cc`.

use std::sync::{Mutex, MutexGuard};

use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{Map, Nodes, Relations, buildtiles, buildtiles_with, do_action_waypoints};
use midgard::pointll::PointLL;
use proto::options::Action;
use serde_json::Value;

// GetSummary and TripLegSummary build in the same work dir
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn route(
    map: &Map,
    waypoints: &[&str],
    costing: &str,
    options: &[(&str, &str)],
    response: Option<&mut String>,
) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        costing,
        options.iter().copied(),
        None,
        response,
        "break",
        None,
    )
}

fn admin() -> String {
    format!(
        "{}test/data/netherlands_admin.sqlite",
        test_utils::source_dir()
    )
}

fn routes_size(api: &proto::Api) -> usize {
    api.trip.as_ref().map_or(0, |t| t.routes.len())
}

fn legs_size(api: &proto::Api, route: usize) -> usize {
    api.trip.as_ref().unwrap().routes[route].legs.len()
}

fn summary(api: &proto::Api) -> &proto::Summary {
    api.trip.as_ref().unwrap().routes[0].legs[0]
        .summary
        .as_ref()
        .unwrap()
}

fn remove_workdir(workdir: &str) {
    let _ = std::fs::remove_dir_all(test_utils::resolve(workdir));
}

#[test]
fn test_route_summary_get_summary() {
    let _guard = lock();
    let ascii_map = r"
                                C--------D
                                |        |
      A-------------------------B        E-----------------------------------------F
                                |\      /|
                                | I----J |
                                |        |
                                G--------H
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "name" => "RT 1"},
        "BIJE" => {"highway" => "motorway", "name" => "RT 2"},
        "BCDE" => {"highway" => "primary", "name" => "RT 3", "foot" => "yes", "bicycle" => "no"},
        "BGHE" => {"highway" => "primary", "name" => "RT 4", "foot" => "no", "bicycle" => "yes"},
        "EF" => {"highway" => "primary", "name" => "RT 5"},
    };

    let node_layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(5.108, 52.01));

    let admin = admin();
    let config_map = [
        ("mjolnir.data_processing.use_direction_on_ways", "true"),
        ("mjolnir.admin", admin.as_str()),
    ];

    let workdir = "test/data/gurka_test_route_summary";
    let mut map = buildtiles_with(
        &node_layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        config_map,
    );

    map.nodes = node_layout;

    // Shortest route chosen: ABIJEF
    let mut result0 = route(&map, &["A", "F"], "auto", &[], None);
    assert_eq!(routes_size(&result0), 1);
    assert_eq!(legs_size(&result0, 0), 1);
    gurka::assert::osrm::expect_steps(&mut result0, &["RT 1", "RT 2", "RT 5"], true, "routes");
    gurka::assert::osrm::expect_summaries(&mut result0, &["RT 1, RT 5"]);

    // Bikes avoid motorways, so the shortest route is not an option.
    // ABCDEF is the next shortest route, but BCDE is marked bicycle=no.
    // The only remaining option is the southernmost route: ABGHEF
    let mut result1 = route(&map, &["A", "F"], "bicycle", &[], None);
    assert_eq!(routes_size(&result1), 1);
    assert_eq!(legs_size(&result1, 0), 1);
    gurka::assert::osrm::expect_steps(&mut result1, &["RT 1", "RT 4", "RT 5"], true, "routes");
    gurka::assert::osrm::expect_summaries(&mut result1, &["RT 1, RT 5"]);

    // Pedestrians avoid motorways, so the shortest route is not an option.
    // BGHE is marked foot=no, so the only option is the northermost route: ABCDEF.
    let mut result2 = route(&map, &["A", "F"], "pedestrian", &[], None);
    assert_eq!(routes_size(&result2), 1);
    assert_eq!(legs_size(&result2, 0), 1);
    gurka::assert::osrm::expect_steps(&mut result2, &["RT 1", "RT 3", "RT 5"], true, "routes");
    gurka::assert::osrm::expect_summaries(&mut result2, &["RT 1, RT 5"]);

    // You can see above that all three results have the same summary: "RT 1, RT 5".
    // Below we mash together the three above results into a single result. When we
    // ask for the summary for the mashed up result below, the summarization logic
    // will be forced generate unique summaries for each route/leg - in this case by
    // adding the middle section of each route/leg.
    let mut result = proto::Api {
        // take any options
        options: result0.options.clone(),
        ..Default::default()
    };

    // add in the three routes
    let trip = result.trip.get_or_insert_with(Default::default);
    for r in [&result0, &result1, &result2] {
        trip.routes.push(r.trip.as_ref().unwrap().routes[0].clone());
    }

    assert_eq!(routes_size(&result), 3);
    assert_eq!(legs_size(&result, 0), 1);
    assert_eq!(legs_size(&result, 1), 1);
    assert_eq!(legs_size(&result, 2), 1);

    // add in the three directions
    let directions = result.directions.get_or_insert_with(Default::default);
    for r in [&result0, &result1, &result2] {
        directions
            .routes
            .push(r.directions.as_ref().unwrap().routes[0].clone());
    }

    let expected_route_summary0 = "RT 1, RT 2, RT 5";
    let expected_route_summary1 = "RT 1, RT 4, RT 5";
    let expected_route_summary2 = "RT 1, RT 3, RT 5";
    gurka::assert::osrm::expect_summaries(
        &mut result,
        &[
            expected_route_summary0,
            expected_route_summary1,
            expected_route_summary2,
        ],
    );

    remove_workdir(workdir);
}

#[test]
fn test_route_summary_dup_summary_fix() {
    let ascii_map = r"
                   G-------------------H                I
                  /                     \              / \
      A----------B                       E------------F   J
                 |                       |             \ /
                 |                       |              K
                 |                       |
                 |                       |
                 |                       |
                 C-----------------------D
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "name" => "RT 1"},
        "BGHE" => {"highway" => "motorway", "name" => "RT 1"},
        "EF" => {"highway" => "primary", "name" => "RT 2"},
        "FIJ" => {"highway" => "motorway", "name" => "RT 3"},
        "BCDE" => {"highway" => "primary", "name" => "RT 2"},
        "FKJ" => {"highway" => "primary", "name" => "RT 4"},
    };

    let node_layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(5.108, 52.01));

    let admin = admin();
    let config_map = [
        ("mjolnir.data_processing.use_direction_on_ways", "true"),
        ("mjolnir.admin", admin.as_str()),
    ];

    let workdir = "test/data/gurka_test_dup_summary_fix";
    let mut map = buildtiles_with(
        &node_layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        config_map,
    );

    map.nodes = node_layout;

    // auto will take the short route via the motorway
    let mut result0 = route(&map, &["A", "J"], "auto", &[], None);
    assert_eq!(routes_size(&result0), 1);
    assert_eq!(legs_size(&result0, 0), 1);
    gurka::assert::osrm::expect_steps(&mut result0, &["RT 1", "RT 2", "RT 3"], true, "routes");
    gurka::assert::osrm::expect_summaries(&mut result0, &["RT 1, RT 2"]);

    // Pedestrians avoid the motorways
    let mut result1 = route(&map, &["A", "J"], "pedestrian", &[], None);
    assert_eq!(routes_size(&result1), 1);
    assert_eq!(legs_size(&result1, 0), 1);
    gurka::assert::osrm::expect_steps(&mut result1, &["RT 1", "RT 2", "RT 4"], true, "routes");
    gurka::assert::osrm::expect_summaries(&mut result1, &["RT 1, RT 2"]);

    // You can see above that all two results have the same summary: RT 1, RT 2. However, each
    // chose different paths. The auto's longest named segment was RT 1 and the ped's longest
    // named segment was RT 2. Because the longest legs were different, the summary logic
    // stopped searching after the first named segment and returned the minimum number of
    // named segments (2) which resulted in them both having the same summary: RT 1, RT 2.
    // The route's can be made unique by having the auto choose RT 3 and the ped choose RT 4
    // at the end of the route.
    let mut result = proto::Api {
        // take any options
        options: result0.options.clone(),
        ..Default::default()
    };

    // add in the routes
    let trip = result.trip.get_or_insert_with(Default::default);
    for r in [&result0, &result1] {
        trip.routes.push(r.trip.as_ref().unwrap().routes[0].clone());
    }

    assert_eq!(routes_size(&result), 2);
    assert_eq!(legs_size(&result, 0), 1);
    assert_eq!(legs_size(&result, 1), 1);

    // add in the directions
    let directions = result.directions.get_or_insert_with(Default::default);
    for r in [&result0, &result1] {
        directions
            .routes
            .push(r.directions.as_ref().unwrap().routes[0].clone());
    }

    let expected_route_summary0 = "RT 1, RT 2, RT 3";
    let expected_route_summary1 = "RT 1, RT 2, RT 4";
    gurka::assert::osrm::expect_summaries(
        &mut result,
        &[expected_route_summary0, expected_route_summary1],
    );

    remove_workdir(workdir);
}

fn json_summary(result_json: &str) -> (Value, Value) {
    let result: Value = serde_json::from_str(result_json).unwrap();
    let trip = &result["trip"];
    (trip["summary"].clone(), trip["legs"][0]["summary"].clone())
}

#[test]
fn standalone_trip_leg_summary() {
    let _guard = lock();
    let ascii_map = r"
      A---B---C---D
    ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"},
        "BC" => {"highway" => "motorway", "toll" => "yes"},
        "CD" => {"route" => "ferry"},
    };
    let gridsize = 100.0;
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let workdir = "test/data/gurka_test_route_summary";

    let mut result_json = String::new();

    let map = buildtiles(&layout, &ways, &Nodes::new(), &Relations::new(), workdir);

    let none = [("/directions_type", "none")];
    let result0 = route(&map, &["A", "B"], "auto", &none, Some(&mut result_json));
    assert!(summary(&result0).has_highway);
    assert!(!summary(&result0).has_toll);
    assert!(!summary(&result0).has_ferry);

    let (summary_json, _) = json_summary(&result_json);
    assert!(summary_json["has_highway"].as_bool().unwrap());
    assert!(!summary_json["has_toll"].as_bool().unwrap());
    assert!(!summary_json["has_ferry"].as_bool().unwrap());
    result_json.clear();

    let result1 = route(&map, &["B", "C"], "auto", &none, None);
    assert!(summary(&result1).has_highway);
    assert!(summary(&result1).has_toll);
    assert!(!summary(&result1).has_ferry);

    let result2 = route(&map, &["C", "D"], "auto", &none, None);
    assert!(!summary(&result2).has_highway);
    assert!(!summary(&result2).has_toll);
    assert!(summary(&result2).has_ferry);

    // Validate that the presence of highway, toll, and ferry tags in route summaries is consistent
    // and does not depend on the `directions_type` value

    let result3 = route(&map, &["A", "D"], "auto", &none, Some(&mut result_json));

    assert!(summary(&result3).has_highway);
    assert!(summary(&result3).has_toll);
    assert!(summary(&result3).has_ferry);

    let (summary_json, leg_none) = json_summary(&result_json);
    assert!(summary_json["has_highway"].as_bool().unwrap());
    assert!(summary_json["has_toll"].as_bool().unwrap());
    assert!(summary_json["has_ferry"].as_bool().unwrap());

    assert!(leg_none["has_highway"].as_bool().unwrap());
    assert!(leg_none["has_toll"].as_bool().unwrap());
    assert!(leg_none["has_ferry"].as_bool().unwrap());
    result_json.clear();

    let result4 = route(
        &map,
        &["A", "D"],
        "auto",
        &[("/directions_type", "maneuvers")],
        Some(&mut result_json),
    );
    assert!(summary(&result4).has_highway);
    assert!(summary(&result4).has_toll);
    assert!(summary(&result4).has_ferry);

    let (summary_json, leg_maneuvers) = json_summary(&result_json);
    assert!(summary_json["has_highway"].as_bool().unwrap());
    assert!(summary_json["has_toll"].as_bool().unwrap());
    assert!(summary_json["has_ferry"].as_bool().unwrap());

    assert!(leg_maneuvers["has_highway"].as_bool().unwrap());
    assert!(leg_maneuvers["has_toll"].as_bool().unwrap());
    assert!(leg_maneuvers["has_ferry"].as_bool().unwrap());

    remove_workdir(workdir);
}
