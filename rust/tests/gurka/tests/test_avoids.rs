//! Port of `test/gurka/test_avoids.cc`.

use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use baldr::GraphId;
use graph_reader::GraphReader;
use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action};
use loki::polygon_search::edges_in_rings;
use loki::worker::{LokiDeps, LokiWorker};
use midgard::pointll::PointLL;
use proto::costing::Type as CostingType;
use proto::lat_lng::{HasLat, HasLng};
use proto::options::Action;
use serde_json::{Value, json};
use valhalla::worker::Error;

type Ring = Vec<PointLL>;

fn get_avoid_locs(locs: &[PointLL]) -> Value {
    Value::Array(
        locs.iter()
            .map(|loc| json!({"lon": loc.lng(), "lat": loc.lat()}))
            .collect(),
    )
}

fn get_avoid_polys(rings: &[Ring]) -> Value {
    Value::Array(
        rings
            .iter()
            .map(|ring| {
                Value::Array(
                    ring.iter()
                        .map(|coord| json!([coord.lng(), coord.lat()]))
                        .collect(),
                )
            })
            .collect(),
    )
}

fn build_exclude_level_polygons(rings: &[Ring], levels: &[Vec<f32>]) -> Value {
    assert_eq!(rings.len(), levels.len());
    let features: Vec<Value> = rings
        .iter()
        .zip(levels)
        .map(|(ring, levels)| {
            // one GeoJSON feature per polygon, one ring per polygon
            let ring_j: Vec<Value> = ring
                .iter()
                .map(|coord| json!([coord.lng(), coord.lat()]))
                .collect();
            let level_j: Vec<Value> = levels.iter().map(|l| json!(f64::from(*l))).collect();
            json!({
                "type": "Feature",
                "properties": {"levels": level_j},
                "geometry": {"type": "Polygon", "coordinates": [ring_j]},
            })
        })
        .collect();
    json!({"type": "FeatureCollection", "features": features})
}

fn locations(waypoints: &[PointLL]) -> Value {
    Value::Array(
        waypoints
            .iter()
            .map(|w| json!({"lon": w.lng(), "lat": w.lat()}))
            .collect(),
    )
}

/// The common method can't deal with arrays of floats. `type` is a single pointer token.
fn build_route_request(
    waypoints: &[PointLL],
    costing: &str,
    geom_obj: Value,
    r#type: &str,
) -> String {
    let mut doc = serde_json::Map::new();
    doc.insert("locations".into(), locations(waypoints));
    doc.insert("costing".into(), json!(costing));
    doc.insert(r#type.trim_start_matches('/').into(), geom_obj);
    Value::Object(doc).to_string()
}

fn build_matrix_request(
    sources: &[PointLL],
    targets: &[PointLL],
    costing: &str,
    geom_obj: Value,
    r#type: &str,
) -> String {
    let mut doc = serde_json::Map::new();
    doc.insert("sources".into(), locations(sources));
    doc.insert("targets".into(), locations(targets));
    doc.insert("costing".into(), json!(costing));
    doc.insert(r#type.trim_start_matches('/').into(), geom_obj);
    Value::Object(doc).to_string()
}

/// `gurka::do_action` keeping the error it throws.
fn try_action(map: &Map, action: Action, request: &str) -> Result<proto::Api, Error> {
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    let mut api = proto::Api::default();
    let result = match action {
        Action::Route => actor.route(request, None, Some(&mut api)),
        Action::SourcesToTargets => actor.matrix(request, None, Some(&mut api)),
        other => panic!("unexpected action {other:?}"),
    };
    result.map(|_| api)
}

fn expect_error_code(result: Result<proto::Api, Error>, code: u32) {
    match result {
        Err(Error::Valhalla(e)) => assert_eq!(e.code, code),
        Err(e) => panic!("Expected valhalla_exception_t, got {e:?}"),
        Ok(_) => panic!("Expected to fail"),
    }
}

const COSTINGS: [&str; 8] = [
    "auto",
    "truck",
    "bicycle",
    "pedestrian",
    "motorcycle",
    "motor_scooter",
    "taxi",
    "bus",
];

fn avoid_map() -> &'static Map {
    static MAP: OnceLock<Map> = OnceLock::new();
    MAP.get_or_init(|| {
        // several polygons and one location to avoid to reference in the tests
        let ascii_map = r"
                                                        t----w
                                                  a-----+----+----b
                                     A---x--B---G-+--H--+-I--+-J  |
                                     |      |     |  |  u----v |  |
                                   h---i  l---m   |  K----L----M  |
                                   | | |  | | |   d-------+----+--c
                                   k---j  o---n           |    |
                                     |      |   p-q       |    |
                                     C------D---|-|---E---F----N
                                                s-r
                                     ";

        let ways = gurka::ways! {
            "AB" => {"highway" => "tertiary", "name" => "High"},
            "CD" => {"highway" => "tertiary", "name" => "Low"},
            "AC" => {"highway" => "tertiary", "name" => "1st"},
            "BD" => {"highway" => "tertiary", "name" => "2nd"},
            "DE" => {"highway" => "tertiary", "name" => "2nd"},
            "EF" => {"highway" => "tertiary", "name" => "2nd"},
            "GB" => {"highway" => "tertiary"},
            "GH" => {"highway" => "corridor", "level" => "5"},
            "HI" => {"highway" => "corridor", "level" => "2"},
            "HK" => {"highway" => "corridor", "level" => "3"},
            "KL" => {"highway" => "corridor", "level" => "3"},
            "LM" => {"highway" => "corridor", "level" => "3"},
            "IJ" => {"highway" => "corridor", "level" => "2"},
            "JM" => {"highway" => "corridor"},
            "LF" => {"highway" => "corridor"},
            "FN" => {"highway" => "corridor"},
            "MN" => {"highway" => "corridor"},
            "JM" => {"highway" => "corridor"},
        };
        let layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(1.01, 1.01));
        // Add low length limit for exclude_polygons so it throws an error
        buildtiles_with(
            &layout,
            &ways,
            &Nodes::new(),
            &Relations::new(),
            "test/data/gurka_avoids",
            [
                ("service_limits.max_exclude_polygons_length", "10000"),
                ("mjolnir.shortcut_caching", "true"),
            ],
        )
    })
}

fn nodes(map: &Map, names: &[&str]) -> Vec<PointLL> {
    names.iter().map(|n| map.nodes[*n]).collect()
}

#[test]
fn avoid_test_test_max_polygon_perimeter() {
    let avoid_map = avoid_map();
    // Add a polygon with longer perimeter than the limit
    let rings: Vec<Ring> = vec![vec![
        PointLL::new(13.386_253_61, 52.465_255_8),
        PointLL::new(13.386_253_61, 52.480_001_28),
        PointLL::new(13.418_176_9, 52.480_001_28),
        PointLL::new(13.418_176_9, 52.465_255_8),
    ]];

    let lls = nodes(avoid_map, &["A", "C"]);
    let req = build_route_request(&lls, "auto", get_avoid_polys(&rings), "/exclude_polygons");

    // make sure the right exception is thrown
    match try_action(avoid_map, Action::Route, &req) {
        Err(Error::Valhalla(e)) => assert_eq!(e.code, 167),
        Err(e) => panic!("Expected valhalla_exception_t, got {e:?}"),
        Ok(_) => {}
    }
}

#[test]
fn avoid_test_test_avoid_polygon_with_deprecated_param() {
    let avoid_map = avoid_map();
    for costing in COSTINGS {
        // avoid the first polygon;
        // use deprecated "avoid_polygons" instead of "exclude_polygons"
        let rings = vec![nodes(avoid_map, &["h", "i", "j", "k"])];

        // build request manually for now
        let lls = nodes(avoid_map, &["A", "C"]);
        let req = build_route_request(&lls, costing, get_avoid_polys(&rings), "/avoid_polygons");

        // will avoid 1st
        let route = do_action(Action::Route, avoid_map, &req, None, None);
        gurka::assert::raw::expect_path(&route, &["High", "2nd", "Low"], costing);
    }
}

fn level_costing(levels: &[f32], map: &Map) -> (proto::Options, sif::dynamic_cost::CostPtr) {
    let mut options = proto::Options {
        costing_type: CostingType::Pedestrian as i32,
        ..proto::Options::default()
    };
    let co = proto::Costing {
        r#type: CostingType::Pedestrian as i32,
        ..proto::Costing::default()
    };
    options
        .costings
        .insert(CostingType::Pedestrian as i32, co.clone());

    // create the polygon intersecting a shortcut
    options.exclude_levels.push(proto::Levels {
        levels: levels.to_vec(),
    });
    options.exclude_polygons.push(proto::Ring {
        coords: nodes(map, &["a", "b", "c", "d", "a"])
            .iter()
            .map(lat_lng)
            .collect(),
    });
    let costing = sif::CostFactory::default().create(&co).unwrap();
    (options, costing)
}

fn lat_lng(coord: &PointLL) -> proto::LatLng {
    proto::LatLng {
        has_lat: Some(HasLat::Lat(coord.lat())),
        has_lng: Some(HasLng::Lng(coord.lng())),
    }
}

fn edge_names(reader: &GraphReader, edge_ids: &HashSet<GraphId>) -> String {
    edge_ids
        .iter()
        .map(|id| {
            let tile = reader.get_graph_tile(*id).unwrap();
            let edge = tile.directededge(id.id() as usize).unwrap();
            tile.get_names(edge).unwrap()[0].clone()
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[test]
fn avoid_test_exclude_levels() {
    let avoid_map = avoid_map();

    // make sure the correct amounts of edges are excluded given a list of levels per ring
    let params: Vec<(Vec<f32>, usize)> = vec![
        (vec![2.0], 4),
        (vec![3.0], 6),
        (vec![5.0], 2),
        (vec![], 18),
        (vec![0.0], 0),
        (vec![2.0, 3.0], 10),
        (vec![0.0, 5.0], 2),
    ];

    let reader =
        test_utils::make_clean_graphreader(&avoid_map.config.get_child("mjolnir").unwrap());
    for (levels, expected) in params {
        let (options, costing) = level_costing(&levels, avoid_map);

        // should return the shortcut edge ID as well
        let avoid_edges = edges_in_rings(&options, &reader, &costing, 10000.0, 1000).unwrap();
        assert_eq!(
            avoid_edges.len(),
            expected,
            "{}",
            edge_names(&reader, &avoid_edges)
        );
    }
}

#[test]
fn avoid_test_exclude_levels_json() {
    let avoid_map = avoid_map();
    let exclude_ring = vec![nodes(avoid_map, &["a", "b", "c", "d", "a"])];
    let waypoints = nodes(avoid_map, &["M", "L"]);

    let levels = vec![vec![3.0f32]];
    let excludes_j = build_exclude_level_polygons(&exclude_ring, &levels);
    let req = build_route_request(&waypoints, "pedestrian", excludes_j, "/exclude_polygons");

    let res = do_action(Action::Route, avoid_map, &req, None, None);
    gurka::assert::raw::expect_path(&res, &["MN", "FN", "LF"], "");
}

#[test]
fn avoid_test_exclude_levels_json_multiple() {
    let avoid_map = avoid_map();
    let exclude_ring = vec![nodes(avoid_map, &["a", "b", "c", "d", "a"])];
    let waypoints = nodes(avoid_map, &["G", "L"]);

    let levels = vec![vec![3.0f32, 2.0]];
    let excludes_j = build_exclude_level_polygons(&exclude_ring, &levels);
    let req = build_route_request(&waypoints, "pedestrian", excludes_j, "/exclude_polygons");

    let res = do_action(Action::Route, avoid_map, &req, None, None);
    gurka::assert::raw::expect_path(&res, &["GB", "2nd", "2nd", "2nd", "LF"], "");
}

#[test]
fn avoid_test_exclude_levels_json_multi_ring() {
    let avoid_map = avoid_map();
    let exclude_rings = vec![
        nodes(avoid_map, &["a", "b", "c", "d", "a"]),
        nodes(avoid_map, &["t", "u", "v", "w", "t"]),
    ];
    let waypoints = nodes(avoid_map, &["G", "L"]);

    let levels = vec![vec![3.0f32], vec![2.0]];
    let excludes_j = build_exclude_level_polygons(&exclude_rings, &levels);
    let req = build_route_request(&waypoints, "pedestrian", excludes_j, "/exclude_polygons");

    let res = do_action(Action::Route, avoid_map, &req, None, None);
    gurka::assert::raw::expect_path(&res, &["GB", "2nd", "2nd", "2nd", "LF"], "");
}

#[test]
fn avoid_test_exclude_levels_json_only_one_level_exclude() {
    let avoid_map = avoid_map();
    let exclude_rings = vec![
        nodes(avoid_map, &["a", "b", "c", "d", "a"]),
        nodes(avoid_map, &["t", "u", "v", "w", "t"]),
    ];
    let waypoints = nodes(avoid_map, &["G", "L"]);

    // second one is empty levels
    let levels = vec![vec![3.0f32], vec![]];
    let excludes_j = build_exclude_level_polygons(&exclude_rings, &levels);
    let req = build_route_request(&waypoints, "pedestrian", excludes_j, "/exclude_polygons");

    let res = do_action(Action::Route, avoid_map, &req, None, None);
    gurka::assert::raw::expect_path(&res, &["GB", "2nd", "2nd", "2nd", "LF"], "");
}

#[test]
fn avoid_test_test_avoid2_polygons() {
    let avoid_map = avoid_map();
    for costing in COSTINGS {
        // create 2 small polygons intersecting all connecting roads so it fails to find a path
        // one clockwise ring, one counter-clockwise ring
        let rings = vec![
            nodes(avoid_map, &["h", "i", "j", "k"]),
            nodes(avoid_map, &["o", "n", "m", "l"]),
        ];

        // build request manually for now
        let lls = nodes(avoid_map, &["A", "C"]);
        let req = build_route_request(&lls, costing, get_avoid_polys(&rings), "/exclude_polygons");

        // make sure the right exception is thrown
        match try_action(avoid_map, Action::Route, &req) {
            Err(Error::Valhalla(e)) => assert_eq!(e.code, 442, "{costing}"),
            Err(e) => panic!("Expected valhalla_exception_t, got {e:?}"),
            Ok(_) => {}
        }
    }
}

#[test]
fn avoid_test_test_invalid_avoid_polygons() {
    let avoid_map = avoid_map();
    // https://github.com/valhalla/valhalla/issues/3905
    let (a, d) = (avoid_map.nodes["A"], avoid_map.nodes["D"]);
    let req_base = format!(
        r#"{{
          "locations": [
            {{"lat": {:.6}, "lon": {:.6}}},
            {{"lat": {:.6}, "lon": {:.6}}}
          ],
          "costing":"auto",
        "#,
        a.lat(),
        a.lng(),
        d.lat(),
        d.lng()
    );

    // empty polygon
    let req_str = req_base.clone() + r#""avoid_polygons": [[]]}"#;
    eprintln!("{req_str}");
    let mut request = proto::Api::default();
    valhalla::worker::parse_api(&req_str, Action::Route, &mut request).unwrap();
    // loki would previously segfault on exclude_polygons=[[]]
    do_action(Action::Route, avoid_map, &req_str, None, None);
    assert_eq!(request.options.as_ref().unwrap().exclude_polygons.len(), 0);

    // an object!
    let req_str = req_base.clone() + r#""avoid_polygons": {}}"#;
    eprintln!("{req_str}");
    let mut request = proto::Api::default();
    let result = valhalla::worker::parse_api(&req_str, Action::Route, &mut request)
        .and_then(|()| try_action(avoid_map, Action::Route, &req_str));
    match result {
        Err(Error::Valhalla(e)) => assert_eq!(e.code, 137),
        Err(e) => panic!("Expected different error, got {e:?}"),
        Ok(_) => panic!("Expected to throw"),
    }

    // array of empty array and empty object
    let req_str = req_base.clone() + r#""avoid_polygons": [[]]}"#;
    let mut request = proto::Api::default();
    valhalla::worker::parse_api(&req_str, Action::Route, &mut request).unwrap();
    do_action(Action::Route, avoid_map, &req_str, None, None);
    assert_eq!(request.options.as_ref().unwrap().exclude_polygons.len(), 0);

    // a valid polygon and an empty object!
    let req_str = req_base
        + r#""avoid_polygons": [[[1.0, 1.0], [1.00001, 1.00001], [1.00002, 1.00002], [1.0, 1.0]],
      {}]}"#;
    let mut request = proto::Api::default();
    valhalla::worker::parse_api(&req_str, Action::Route, &mut request).unwrap();
    let _res = do_action(Action::Route, avoid_map, &req_str, None, None);
    assert_eq!(request.options.as_ref().unwrap().exclude_polygons.len(), 1);

    // protect the public API too
    let reader =
        Arc::new(GraphReader::new(&avoid_map.config.get_child("mjolnir").unwrap()).unwrap());
    let deps = LokiDeps::from_config(&avoid_map.config, &reader, None);
    let mut loki_worker = LokiWorker::new(&avoid_map.config, reader, deps).unwrap();
    let mut vanilla_request = proto::Api::default();
    let options = vanilla_request.options.get_or_insert_with(Default::default);
    options.costing_type = CostingType::Auto as i32;
    options.exclude_polygons.push(proto::Ring::default());
    options
        .costings
        .entry(CostingType::Auto as i32)
        .or_default();

    // adding an empty polygon was previously causing a segfault
    loki_worker
        .parse_costing(&mut vanilla_request, false)
        .unwrap();
    assert_eq!(
        vanilla_request
            .options
            .as_ref()
            .unwrap()
            .exclude_polygons
            .len(),
        1
    );
}

#[test]
fn avoid_test_test_avoid_shortcuts_truck() {
    let avoid_map = avoid_map();
    let mut options = proto::Options {
        costing_type: CostingType::Truck as i32,
        ..proto::Options::default()
    };
    let co = proto::Costing {
        r#type: CostingType::Truck as i32,
        ..proto::Costing::default()
    };
    options
        .costings
        .insert(CostingType::Truck as i32, co.clone());

    // create the polygon intersecting a shortcut
    options.exclude_polygons.push(proto::Ring {
        coords: nodes(avoid_map, &["p", "q", "r", "s"])
            .iter()
            .map(lat_lng)
            .collect(),
    });

    let costing = sif::CostFactory::default().create(&co).unwrap();
    let reader =
        test_utils::make_clean_graphreader(&avoid_map.config.get_child("mjolnir").unwrap());

    // should return the shortcut edge ID as well
    let avoid_edges = edges_in_rings(&options, &reader, &costing, 10000.0, 1000).unwrap();
    let found_shortcuts = avoid_edges
        .iter()
        .filter(|edge_id| {
            reader
                .get_graph_tile(**edge_id)
                .unwrap()
                .directededge(edge_id.id() as usize)
                .unwrap()
                .is_shortcut()
        })
        .count();

    // 2 shortcuts + 2 edges
    assert_eq!(avoid_edges.len(), 4);
    assert_eq!(found_shortcuts, 2);
}

#[test]
fn avoid_test_test_avoid_location() {
    let avoid_map = avoid_map();
    for costing in COSTINGS {
        // avoid the location on "High road"
        let avoid_locs = nodes(avoid_map, &["x"]);

        // build request manually for now
        let lls = nodes(avoid_map, &["A", "B"]);
        let req = build_route_request(
            &lls,
            costing,
            get_avoid_locs(&avoid_locs),
            "/exclude_locations",
        );

        // will avoid 1st
        let route = do_action(Action::Route, avoid_map, &req, None, None);
        gurka::assert::raw::expect_path(&route, &["1st", "Low", "2nd"], costing);
    }
}

// clang-format off
const LARGE_ASCII_MAP: &str = r"
a---------------------------------------------------------------------------------------------------------------------------------------------b
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                              A-x--B                                                                         |
|                                                              |    |                                                                         |
|                                                              |    |                                                                         |
|                                                              C----D---E---F                                                                 |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
|                                                                                                                                             |
c---------------------------------------------------------------------------------------------------------------------------------------------d
                                     ";

#[test]
fn large_avoid_test_test_avoid_huge_polygon() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "tertiary", "name" => "High"},
        "CD" => {"highway" => "tertiary", "name" => "Low"},
        "AC" => {"highway" => "tertiary", "name" => "1st"},
        "BD" => {"highway" => "tertiary", "name" => "2nd"},
        "DE" => {"highway" => "tertiary", "name" => "2nd"},
        "EF" => {"highway" => "tertiary", "name" => "2nd"},
    };
    let layout = map_to_coordinates(LARGE_ASCII_MAP, 1000.0, PointLL::new(1.0, 1.0));
    let avoid_map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_avoid_huge",
        [("service_limits.max_exclude_polygons_length", "1000000000")],
    );
    let rings = vec![nodes(&avoid_map, &["a", "b", "d", "c", "a"])];

    // build request manually for now
    let lls = nodes(&avoid_map, &["x", "E"]);
    let req = build_route_request(&lls, "auto", get_avoid_polys(&rings), "/exclude_polygons");

    // with a polygon this large, it should miss edges in non-line-intersecting bins
    expect_error_code(try_action(&avoid_map, Action::Route, &req), 442);
}

#[test]
fn large_avoid_test_test_avoid_huge_polygon_with_levels() {
    let ways = gurka::ways! {
        "AB" => {"highway" => "corridor", "level" => "1"},
        "CD" => {"highway" => "corridor", "level" => "1"},
        "AC" => {"highway" => "corridor", "level" => "1"},
        "BD" => {"highway" => "corridor", "level" => "1"},
        "DE" => {"highway" => "corridor", "level" => "1"},
        "EF" => {"highway" => "corridor", "level" => "1"},
    };
    let layout = map_to_coordinates(LARGE_ASCII_MAP, 1000.0, PointLL::new(7.0, 52.0));
    let avoid_map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_avoids_huge_levels",
        [("service_limits.max_exclude_polygons_length", "1000000000")],
    );
    let rings = vec![nodes(&avoid_map, &["a", "b", "d", "c", "a"])];
    let levels = vec![vec![2.0f32]];

    // build request manually for now
    let lls = nodes(&avoid_map, &["x", "E"]);
    let value = build_exclude_level_polygons(&rings, &levels);
    let req = build_route_request(&lls, "pedestrian", value, "/exclude_polygons");

    // with a polygon this large, it should miss edges in non-line-intersecting bins
    if let Err(e) = try_action(&avoid_map, Action::Route, &req) {
        panic!("Expected the route to succeed: {e:?}");
    }

    let levels = vec![vec![1.0f32]];
    let value = build_exclude_level_polygons(&rings, &levels);
    let req = build_route_request(&lls, "pedestrian", value, "/exclude_polygons");
    expect_error_code(try_action(&avoid_map, Action::Route, &req), 442);
}

#[test]
fn stand_alone_super_trivial_excluded_connection() {
    let ascii_map = r"
              1--------2
    A------B-x+--------+yC------D
              |        |
              |        |
              4--------3
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "residential"},
        "BC" => {"highway" => "residential"},
        "CD" => {"highway" => "residential"},
    };

    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/supertrivial",
        [
            ("thor.source_to_target_algorithm", "costmatrix"),
            ("service_limits.max_exclude_polygons_length", "1000000000"),
        ],
    );
    {
        let rings = vec![nodes(&map, &["1", "2", "3", "4", "1"])];

        let lls = nodes(&map, &["x"]);
        let req = build_matrix_request(
            &lls,
            &lls,
            "auto",
            get_avoid_polys(&rings),
            "/exclude_polygons",
        );
        let res = do_action(Action::SourcesToTargets, &map, &req, None, None);
        // kMaxCost
        assert_eq!(res.matrix.as_ref().unwrap().distances[0], 100_000_000);
    }
}
