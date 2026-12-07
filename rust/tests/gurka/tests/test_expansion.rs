//! Port of `test/gurka/test_expansion.cc`.

#![allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)]

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use baldr::NodeType;
use gurka::detail::{build_valhalla_request, map_to_coordinates_default, to_lls};
use gurka::{Map, Relations, buildtiles, find_node};
use prost::Message;
use proto::TravelMode;
use proto::directions_leg::maneuver::Type as ManeuverType;
use proto::options::Action;
use serde_json::Value;

/// The `valhalla_exception_t` a C++ caller would catch.
#[derive(Debug)]
struct ValhallaError {
    code: u32,
    message: String,
}

/// `gurka::do_action` for a request string, keeping the raw response bytes (which are a pbf for
/// `"format": "pbf"`).
fn try_action(
    map: &Map,
    action: Action,
    request: &str,
) -> Result<(proto::Api, Vec<u8>), ValhallaError> {
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    match actor.action(action, request, None, Some(&mut api)) {
        Ok(body) => Ok((api, body)),
        Err(valhalla::worker::Error::Valhalla(e)) => Err(ValhallaError {
            code: e.code,
            message: e.message,
        }),
        Err(valhalla::worker::Error::Std(e)) => panic!("expected a valhalla_exception_t, got {e}"),
    }
}

fn expansion_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        let gridsize = 10.0;

        // 5 birectional edges, 1 oneway = 11 directed edges
        let ascii_map = r"
            B  F--G
            |  |
         E--A--C--H
            |
            D
    ";

        let ways = gurka::ways! {
            "DAB" => {"highway" => "primary"},
            "EACH" => {"highway" => "primary"},
            "CFG" => {"highway" => "primary", "oneway" => "yes"},
        };

        let layout = map_to_coordinates_default(ascii_map, gridsize);
        buildtiles(
            &layout,
            &ways,
            &gurka::Nodes::new(),
            &Relations::new(),
            "test/data/expansion",
        )
    })
}

fn do_expansion_action(
    skip_opps: bool,
    dedupe: bool,
    action: &str,
    props: &[&str],
    waypoints: &[&str],
    pbf: bool,
    use_depart_at: bool,
) -> Result<(proto::Api, Vec<u8>), ValhallaError> {
    let map = expansion_map();
    let mut options: HashMap<String, String> = HashMap::from([
        (
            "/skip_opposites".into(),
            if skip_opps { "1" } else { "0" }.into(),
        ),
        ("/action".into(), action.into()),
        ("/dedupe".into(), if dedupe { "1" } else { "0" }.into()),
        ("/format".into(), if pbf { "pbf" } else { "json" }.into()),
    ]);
    for (i, prop) in props.iter().enumerate() {
        options
            .entry(format!("/expansion_properties/{i}"))
            .or_insert_with(|| (*prop).to_owned());
    }
    if action == "isochrone" {
        options
            .entry("/contours/0/time".into())
            .or_insert_with(|| "10".into());
        options
            .entry("/contours/1/time".into())
            .or_insert_with(|| "20".into());
    }
    if action == "route" && use_depart_at {
        options
            .entry("/date_time/type".into())
            .or_insert_with(|| "1".into());
        options
            .entry("/date_time/value".into())
            .or_insert_with(|| "2025-08-15T14:50".into());
    }

    let request = if action == "sources_to_targets" {
        build_valhalla_request(
            &["sources", "targets"],
            &[
                to_lls(&map.nodes, &[waypoints[0]]),
                to_lls(&map.nodes, &[waypoints[1]]),
            ],
            "auto",
            &options,
            "break",
        )
    } else {
        build_valhalla_request(
            &["locations"],
            &[to_lls(&map.nodes, waypoints)],
            "auto",
            &options,
            "break",
        )
    };
    eprintln!("[          ] Valhalla request is: {request}");
    try_action(map, Action::Expansion, &request)
}

fn check_results(
    action: &str,
    waypoints: &[&str],
    skip_opps: bool,
    exp_feats: usize,
    props: &[&str],
    dedupe: bool,
    use_depart_at: bool,
    expected_props: &[(&str, &str)],
) -> Result<(), ValhallaError> {
    check_result_json(
        action,
        waypoints,
        skip_opps,
        dedupe,
        exp_feats,
        props,
        use_depart_at,
        expected_props,
    )?;
    check_result_pbf(
        action,
        waypoints,
        skip_opps,
        dedupe,
        exp_feats,
        props,
        use_depart_at,
    )
}

fn check_result_pbf(
    action: &str,
    waypoints: &[&str],
    skip_opps: bool,
    dedupe: bool,
    exp_feats: usize,
    props: &[&str],
    use_depart_at: bool,
) -> Result<(), ValhallaError> {
    let (_, res) = do_expansion_action(
        skip_opps,
        dedupe,
        action,
        props,
        waypoints,
        true,
        use_depart_at,
    )?;

    let parsed_api = proto::Api::decode(res.as_slice()).expect("parse pbf response");
    let expansion = parsed_api.expansion.unwrap_or_default();

    assert_eq!(expansion.geometries.len(), exp_feats);

    let has = |p: &str| props.contains(&p);
    let count = |present: bool| if present { exp_feats } else { 0 };
    assert_eq!(expansion.geometries.len(), exp_feats);
    assert_eq!(expansion.edge_status.len(), count(has("edge_status")));
    assert_eq!(expansion.distances.len(), count(has("distance")));
    assert_eq!(expansion.durations.len(), count(has("duration")));
    assert_eq!(expansion.pred_edge_id.len(), count(has("pred_edge_id")));
    assert_eq!(expansion.edge_id.len(), count(has("edge_id")));
    assert_eq!(expansion.costs.len(), count(has("cost")));
    assert_eq!(expansion.expansion_type.len(), count(has("expansion_type")));
    assert_eq!(expansion.travel_modes.len(), count(has("travel_mode")));
    assert_eq!(
        expansion.expansion_index.len(),
        count(has("expansion_index"))
    );
    Ok(())
}

fn check_result_json(
    action: &str,
    waypoints: &[&str],
    skip_opps: bool,
    dedupe: bool,
    exp_feats: usize,
    props: &[&str],
    use_depart_at: bool,
    expected_props: &[(&str, &str)],
) -> Result<(), ValhallaError> {
    let has_flow_sources = props.contains(&"flow_sources");

    let (_, res) = do_expansion_action(
        skip_opps,
        dedupe,
        action,
        props,
        waypoints,
        false,
        use_depart_at,
    )?;
    // get the MultiLineString feature
    let res_doc: Value = serde_json::from_slice(&res).expect("json response");
    let features = res_doc["features"].as_array().expect("features");
    assert_eq!(features.len(), exp_feats);
    let feat = &features[0];
    assert_eq!(feat["geometry"]["type"].as_str(), Some("LineString"));
    let properties = feat["properties"].as_object().expect("properties");

    assert_eq!(
        properties.len(),
        if has_flow_sources {
            props.len() + 3
        } else {
            props.len()
        }
    );
    for prop in props {
        if *prop != "flow_sources" {
            assert!(properties.contains_key(*prop), "missing property {prop}");
        }
    }

    if has_flow_sources {
        for p in [
            "flow_sources_current",
            "flow_sources_free_flow",
            "flow_sources_predicted",
            "flow_sources_constrained",
        ] {
            assert!(properties.contains_key(p));
        }
    }

    for (key, value) in expected_props {
        assert!(res_doc["properties"].get(*key).is_some(), "missing {key}");
        assert_eq!(res_doc["properties"][*key].as_str(), Some(*value));
    }
    Ok(())
}

/// The `ExpandPropsTest` instantiation.
const EXPAND_PROPS: [&[&str]; 5] = [
    &["edge_status"],
    &["distance", "duration", "pred_edge_id", "expansion_type"],
    &["edge_id", "cost"],
    &["edge_id", "travel_mode"],
    &["expansion_index", "expansion_type"],
];

fn for_each_param(f: impl Fn(&[&str]) -> Result<(), ValhallaError>) {
    for props in EXPAND_PROPS {
        eprintln!("[          ] ExpandPropsTest/{props:?}");
        f(props).unwrap_or_else(|e| panic!("{props:?}: {}", e.message));
    }
}

#[test]
fn expansion_test_isochrone() {
    // test Dijkstra expansion
    // 11 because there's a one-way
    for_each_param(|p| check_results("isochrone", &["A"], false, 11, p, false, false, &[]));
}

#[test]
fn expansion_test_isochrone_no_opposites() {
    // test Dijkstra expansion and skip collecting more expensive opposite edges
    for_each_param(|p| check_results("isochrone", &["A"], true, 6, p, false, false, &[]));
}

#[test]
fn expansion_test_routing() {
    // test AStar expansion
    for_each_param(|p| check_results("route", &["E", "H"], false, 23, p, false, false, &[]));
}

#[test]
fn expansion_test_routing_with_depart_at() {
    // test AStar expansion
    for_each_param(|p| {
        check_results(
            "route",
            &["E", "H"],
            false,
            10,
            p,
            false,
            true,
            &[("algorithm", "unidirectional_astar")],
        )
    });
}

#[test]
fn expansion_test_routing_no_opposites() {
    // test AStar expansion and no opposite edges
    for_each_param(|p| check_results("route", &["E", "H"], true, 15, p, false, false, &[]));
}

#[test]
fn expansion_test_matrix() {
    for_each_param(|p| {
        check_results(
            "sources_to_targets",
            &["E", "H"],
            false,
            54,
            p,
            false,
            false,
            &[],
        )
    });
}

#[test]
fn expansion_test_matrix_no_opposites() {
    for_each_param(|p| {
        check_results(
            "sources_to_targets",
            &["E", "H"],
            true,
            24,
            p,
            false,
            false,
            &[],
        )
    });
}

#[test]
fn expansion_test_isochrone_dedupe() {
    // test Dijkstra expansion
    // 11 because there's a one-way
    for_each_param(|p| check_results("isochrone", &["A"], false, 11, p, true, false, &[]));
}

#[test]
fn expansion_test_isochrone_no_opposites_dedupe() {
    // test Dijkstra expansion and skip collecting more expensive opposite edges
    for_each_param(|p| check_results("isochrone", &["A"], true, 6, p, true, false, &[]));
}

#[test]
fn expansion_test_routing_dedupe() {
    // test AStar expansion
    for_each_param(|p| check_results("route", &["E", "H"], false, 9, p, true, false, &[]));
}

#[test]
fn expansion_test_routing_no_opposites_dedupe() {
    // test AStar expansion and no opposite edges
    for_each_param(|p| check_results("route", &["E", "H"], true, 5, p, true, false, &[]));
}

#[test]
fn expansion_test_matrix_dedupe() {
    for_each_param(|p| {
        check_results(
            "sources_to_targets",
            &["E", "H"],
            false,
            11,
            p,
            true,
            false,
            &[],
        )
    });
}

#[test]
fn expansion_test_matrix_no_opposites_dedupe() {
    for_each_param(|p| {
        check_results(
            "sources_to_targets",
            &["E", "H"],
            true,
            6,
            p,
            true,
            false,
            &[],
        )
    });
}

#[test]
fn expansion_test_unsupported_action() {
    if let Err(err) = check_results("status", &["E", "H"], true, 16, &[], false, false, &[]) {
        assert_eq!(err.code, 144);
    }
}

#[test]
fn expansion_test_unsupported_prop_type() {
    if let Err(err) = check_results(
        "route",
        &["E", "H"],
        true,
        16,
        &["foo", "bar"],
        false,
        false,
        &[],
    ) {
        assert_eq!(err.code, 168);
    }
}

#[test]
fn expansion_test_no_action() {
    let map = expansion_map();
    let center_node = map.nodes["A"];
    let req = format!(
        r#"{{"locations":[{{"lat":{:.6},"lon":{:.6}}}],"costing":"auto","contours":[{{"distance":0.05}}]}}"#,
        center_node.lat(),
        center_node.lng()
    );

    if let Err(err) = try_action(map, Action::Expansion, &req) {
        assert_eq!(err.code, 115);
    }
}

#[test]
fn expansion_test_unsupported_action_dedupe() {
    if let Err(err) = check_results("status", &["E", "H"], true, 5, &[], true, false, &[]) {
        assert_eq!(err.code, 144);
    }
}

#[test]
fn expansion_test_unsupported_prop_type_dedupe() {
    if let Err(err) = check_results(
        "route",
        &["E", "H"],
        true,
        5,
        &["foo", "bar"],
        true,
        false,
        &[],
    ) {
        assert_eq!(err.code, 168);
    }
}

#[test]
fn stand_alone_multi_modal_a_star_modes() {
    let ascii_map = r"
      A--------------B-----------C-----------D
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
    };

    let nodes = gurka::nodes! {"B" => {"amenity" => "parking"}};

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &test_utils::resolve("test/data/gurka_parking"),
    );

    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let node = find_node(&reader, &layout, "B");
    let nodeinfo = reader.nodeinfo(node, &mut None).expect("nodeinfo");

    assert_eq!(
        nodeinfo.node_type(),
        NodeType::Parking,
        "Expected parking, got {}",
        nodeinfo.node_type().as_str()
    );
    assert_eq!(
        nodeinfo.access(),
        2047,
        "Expected vehicular and pedestrian access , got {}",
        nodeinfo.access()
    );

    let result = gurka::do_action_waypoints(
        Action::Route,
        &map,
        &["A", "D"],
        "auto_pedestrian",
        Vec::<(&str, &str)>::new(),
        None,
        None,
        "break",
        None,
    );

    gurka::assert::raw::expect_maneuvers(
        &result,
        &[
            ManeuverType::KStart,
            ManeuverType::KParkVehicle,
            ManeuverType::KDestination,
        ],
    );

    // travel mode changes along the route
    let leg = &result.directions.as_ref().unwrap().routes[0].legs[0];
    assert_eq!(leg.maneuver[0].travel_mode(), TravelMode::KDrive);
    assert_eq!(
        leg.maneuver[leg.maneuver.len() - 1].travel_mode(),
        TravelMode::KPedestrian
    );
}

#[test]
fn standalone_choose_optimal_path() {
    let ascii_map = r"
      A--------------B-----------C-----------D
                     |           |
                     |           |
                     |     Z     |
                     |     |     |
                     E-1---X     |
                           |     |
                           Y--2--F
                           |
                           U
  ";

    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
        "BE" => {"highway" => "residential"},
        "E1XY2F" => {"highway" => "residential"},
        "FC" => {"highway" => "residential"},
        "XZ" => {"highway" => "residential"},
        "YU" => {"highway" => "residential"},
    };

    // create two parking nodes
    let nodes = gurka::nodes! {
        "1" => {"amenity" => "parking"},
        "2" => {"amenity" => "parking"},
    };

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles(
        &layout,
        &ways,
        &nodes,
        &Relations::new(),
        &test_utils::resolve("test/data/gurka_multimodal_astar_expansion"),
    );

    let reader: Arc<_> =
        test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    for n in ["1", "2"] {
        let node = find_node(&reader, &layout, n);
        let nodeinfo = reader.nodeinfo(node, &mut None).expect("nodeinfo");

        assert_eq!(
            nodeinfo.node_type(),
            NodeType::Parking,
            "Expected parking, got {}",
            nodeinfo.node_type().as_str()
        );
        assert_eq!(
            nodeinfo.access(),
            2047,
            "Expected vehicular and pedestrian access , got {}",
            nodeinfo.access()
        );
    }

    let options = HashMap::from([
        ("/action", "route"),
        ("/expansion_properties/0", "travel_mode"),
    ]);
    let result = gurka::do_action_waypoints(
        Action::Expansion,
        &map,
        &["A", "D"],
        "auto_pedestrian",
        options,
        None,
        None,
        "break",
        None,
    );

    let expansion = result.expansion.unwrap_or_default();
    assert_ne!(expansion.travel_modes.len(), 0);
    let has_pedestrian = expansion
        .travel_modes
        .contains(&(TravelMode::KPedestrian as i32));
    let has_drive = expansion
        .travel_modes
        .contains(&(TravelMode::KDrive as i32));
    assert!(
        has_pedestrian,
        "Expected pedestrian travel mode in expansion results"
    );
    assert!(has_drive, "Expected drive travel mode in expansion results");
}
