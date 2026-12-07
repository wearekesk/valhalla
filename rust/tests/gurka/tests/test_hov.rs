//! Port of `test/gurka/test_hov.cc`.

use std::sync::{Arc, OnceLock};

use baldr::{HOVEdgeType, K_AUTO_ACCESS};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, Nodes, Relations, Ways, buildtiles_with, do_action, find_edge_by_nodes};
use proto::options::Action;

const NO_OPTIONS: [(&str, &str); 0] = [];

fn build(layout: &gurka::NodeLayout, ways: &Ways, workdir: &str) -> Map {
    buildtiles_with(
        layout,
        ways,
        &Nodes::new(),
        &Relations::new(),
        workdir,
        NO_OPTIONS,
    )
}

fn motorway(extra: &[(&str, &str)]) -> Ways {
    let mut tags = vec![("highway", "motorway"), ("oneway", "yes"), ("name", "RT 1")];
    tags.extend_from_slice(extra);
    let mut ways = Ways::new();
    ways.insert("AB".into(), gurka::tags(tags));
    ways
}

#[test]
fn hov_test_mistagged_hov() {
    let gridsize = 10.0;

    let ascii_map = r"
    A---------------------------B
  ";

    // none of these are correctly tagged for HOV routing.
    let all_ways = [
        // specifying nothing should definitely not be considered hov
        motorway(&[]),
        // To be correctly tagged the way must specify both:
        // hov=designated and ( hov:minimum=2 or hov:minimum=3 )
        motorway(&[("hov", "yes")]),
        motorway(&[("hov", "true")]),
        motorway(&[("hov:minimum", "1")]),
        motorway(&[("hov:minimum", "2")]),
        motorway(&[("hov:minimum", "3")]),
        motorway(&[("hov", "designated")]),
        motorway(&[("hov", "yes"), ("hov:minimum", "3")]),
        motorway(&[("hov", "true"), ("hov:minimum", "3")]),
        motorway(&[("hov", "designated"), ("hov:minimum", "4")]),
        motorway(&[("hov", "designated"), ("hov:minimum", "6")]),
        // Also, ways that might change direction or have conditional access will not be considered
        {
            let mut w = motorway(&[("hov", "designated"), ("hov:minimum", "2")]);
            w.get_mut("AB")
                .unwrap()
                .insert("oneway".into(), "reversible".into());
            w
        },
        {
            let mut w = motorway(&[("hov", "designated"), ("hov:minimum", "2")]);
            w.get_mut("AB")
                .unwrap()
                .insert("oneway".into(), "alternating".into());
            w
        },
        {
            let mut w = motorway(&[("hov", "designated"), ("hov:minimum", "2")]);
            w.get_mut("AB")
                .unwrap()
                .insert("oneway".into(), "false".into());
            w
        },
        {
            let mut w = motorway(&[("hov", "designated"), ("hov:minimum", "2")]);
            w.get_mut("AB")
                .unwrap()
                .insert("oneway".into(), "no".into());
            w
        },
        motorway(&[
            ("hov", "designated"),
            ("hov:minimum", "2"),
            ("oneway:conditional", "yes"),
        ]),
        motorway(&[
            ("hov", "designated"),
            ("hov:minimum", "2"),
            ("access:conditional", "yes"),
        ]),
    ];

    let layout = map_to_coordinates_default(ascii_map, gridsize);
    for ways in &all_ways {
        let map = build(&layout, ways, "test/data/mistagged_HOV");
        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
        let (_, edge) = find_edge_by_nodes(&reader, &layout, "A", "B");
        assert!(!edge.is_hov_only());
        assert!(edge.forwardaccess() & u32::from(K_AUTO_ACCESS) != 0);
    }
}

#[test]
fn hov_test_correctly_tagged_hov() {
    let gridsize = 10.0;

    let ascii_map = r"
    A---------------------------B
  ";

    // These are correctly tagged for HOV because they specify:
    // hov=designated and ( hov:minimum=2 or hov:minimum=3 )

    // HOV-2
    {
        let hov2_ways = motorway(&[("hov", "designated"), ("hov:minimum", "2")]);
        let layout = map_to_coordinates_default(ascii_map, gridsize);
        let map = build(&layout, &hov2_ways, "test/data/correctly_tagged_HOV");
        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
        let (_, edge) = find_edge_by_nodes(&reader, &layout, "A", "B");
        assert!(edge.is_hov_only());
        assert_eq!(edge.hov_type(), HOVEdgeType::HOV2);
        assert_ne!(edge.hov_type(), HOVEdgeType::HOV3);
    }

    // HOV-3
    {
        let hov3_ways = motorway(&[("hov", "designated"), ("hov:minimum", "3")]);
        let layout = map_to_coordinates_default(ascii_map, gridsize);
        let map = build(&layout, &hov3_ways, "test/data/correctly_tagged_HOV");
        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
        let (_, edge) = find_edge_by_nodes(&reader, &layout, "A", "B");
        assert!(edge.is_hov_only());
        assert_ne!(edge.hov_type(), HOVEdgeType::HOV2);
        assert_eq!(edge.hov_type(), HOVEdgeType::HOV3);
    }
}

const INCLUDE_HOV2_TRUE: &str = r#""include_hov2": true"#;
const INCLUDE_HOV3_TRUE: &str = r#""include_hov3": true"#;
const INCLUDE_HOT_TRUE: &str = r#""include_hot": true"#;

/// `std::format(req_hov, ...)`.
fn req_hov(map: &Map, from: &str, to: &str, costing_option: &str) -> String {
    let (a, b) = (map.nodes[from], map.nodes[to]);
    format!(
        r#"{{
  "locations": [
    {{"lat": {:.6}, "lon": {:.6}}},
    {{"lat": {:.6}, "lon": {:.6}}}
  ],
  "costing": "auto",
  "costing_options": {{
    "auto": {{
      {costing_option}
    }}
  }},
  "date_time": {{ "type": 3, "value": "current" }},
  "format": "osrm",
  "shape_format": "geojson",
  "filters": {{
    "attributes": [
      "shape_attributes.closure"
    ],
    "action": "include"
  }}
}}
"#,
        a.lat(),
        a.lng(),
        b.lat(),
        b.lng()
    )
}

struct Fixture {
    map: Map,
    reader: Arc<GraphReader>,
}

fn fixture(ascii_map: &str, gridsize: f64, ways: &Ways, workdir: &str) -> Fixture {
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = build(&layout, ways, workdir);
    let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
    Fixture { map, reader }
}

fn route(f: &Fixture, req: &str) -> proto::Api {
    do_action(Action::Route, &f.map, req, Some(f.reader.clone()), None)
}

fn maneuver_street(result: &proto::Api, index: usize) -> &str {
    &result.directions.as_ref().unwrap().routes[0].legs[0].maneuver[index].street_name[0].value
}

fn maneuver_count(result: &proto::Api) -> usize {
    result.directions.as_ref().unwrap().routes[0].legs[0]
        .maneuver
        .len()
}

fn hov2() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let ascii_map = r"
      A-----------------------------------------------------C
      D-----------1--------------------------------2--------F
    ";
        let ways = gurka::ways! {
            "AC" => {"highway" => "motorway", "oneway" => "yes", "name" => "RT 36"},
            "DF" => {"highway" => "motorway", "oneway" => "yes", "name" => "HOVExpress2",
                     "hov" => "designated", "hov:minimum" => "2"},
        };
        fixture(ascii_map, 10.0, &ways, "test/data/HOV2")
    })
}

#[test]
fn hov2_test_default_avoids_hov2() {
    let f = hov2();
    let req = req_hov(&f.map, "1", "2", "");
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "RT 36");
}

#[test]
fn hov2_test_hov2_true_uses_hov2() {
    let f = hov2();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOV2_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "HOVExpress2");
}

#[test]
fn hov2_test_hot_true_avoids_hov2() {
    let f = hov2();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOT_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "RT 36");
}

#[test]
fn hov2_test_hov3_true_uses_hov2() {
    let f = hov2();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOV3_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "HOVExpress2");
}

#[test]
fn hov2_test_hov_costing_uses_auto_hov2() {
    let f = hov2();
    let req = req_hov(&f.map, "1", "2", "").replace("auto", "hov");
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "HOVExpress2");
}

fn hov3() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let ascii_map = r"
      A---------------------------B---------------------------C
      D------1--------------------E------------------2--------F
    ";
        let ways = gurka::ways! {
            "ABC" => {"highway" => "motorway", "oneway" => "yes", "name" => "RT 36"},
            "DEF" => {"highway" => "motorway", "oneway" => "yes", "name" => "HOVExpress3",
                      "hov" => "designated", "hov:minimum" => "3"},
        };
        fixture(ascii_map, 10.0, &ways, "test/data/HOV3")
    })
}

#[test]
fn hov3_test_default_avoids_hov3() {
    let f = hov3();
    let req = req_hov(&f.map, "1", "2", "");
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "RT 36");
}

#[test]
fn hov3_test_hov2_true_avoids_hov3() {
    let f = hov3();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOV2_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "RT 36");
}

#[test]
fn hov3_test_hot_true_avoids_hov3() {
    let f = hov3();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOT_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "RT 36");
}

#[test]
fn hov3_test_hov3_true_uses_hov3() {
    let f = hov3();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOV3_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "HOVExpress3");
}

fn hot() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let ascii_map = r"
      A---------------------------B---------------------------C
      D---------1-----------------E--------------------2------F
    ";
        let ways = gurka::ways! {
            "ABC" => {"highway" => "motorway", "oneway" => "yes", "name" => "RT 36"},
            "DEF" => {"highway" => "motorway", "oneway" => "yes", "name" => "HOTExpress3",
                      "hov" => "designated", "hov:minimum" => "3", "toll" => "yes"},
        };
        fixture(ascii_map, 10.0, &ways, "test/data/HOT")
    })
}

#[test]
fn hot_test_default_avoids_hot() {
    let f = hot();
    let req = req_hov(&f.map, "1", "2", "");
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "RT 36");
}

#[test]
fn hot_test_hov2_true_avoids_hot3() {
    let f = hot();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOV2_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "RT 36");
}

#[test]
fn hot_test_hov3_true_uses_hot3() {
    let f = hot();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOV3_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "HOTExpress3");
}

#[test]
fn hot_test_hot_true_uses_hot3() {
    let f = hot();
    let req = req_hov(&f.map, "1", "2", INCLUDE_HOT_TRUE);
    let result = route(f, &req);
    assert_eq!(maneuver_street(&result, 0), "HOTExpress3");
}

fn hov_choices() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        // This gridsize/map is attempting to emulate a real-world hov-lane that parallels
        // a highway. It isn't perfect... the hov-lane would probably be a little less than
        // 5 meters from the highway lane... and AC would be much longer. The transition from
        // E to A and from C to F are about 90 m, which is accurate based on my measurements.
        // Note also that EA is a motorway-link, which emulates what I'm seeing in the real
        // world. However, CF is not a motorway-link.
        let ascii_map = r"
                                        A------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------C
      D--------------E--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------F----------------G
    ";
        let ways = gurka::ways! {
            "DEFG" => {"highway" => "motorway", "oneway" => "yes", "maxspeed" => "40",
                       "name" => "RT 36"},
            "EA" => {"highway" => "motorway_link", "oneway" => "yes",
                     "name" => "US 36 Express Lane", "hov" => "designated", "hov:minimum" => "3",
                     "maxspeed" => "65", "toll" => "yes"},
            "ACF" => {"highway" => "motorway", "oneway" => "yes",
                      "name" => "US 36 Express Lane", "hov" => "designated", "hov:minimum" => "3",
                      "maxspeed" => "65", "toll" => "yes"},
        };
        fixture(ascii_map, 5.0, &ways, "test/data/HOVChosen")
    })
}

#[test]
fn hov_choices_choices() {
    let f = hov_choices();
    {
        let req = req_hov(&f.map, "D", "G", "");
        let result = route(f, &req);

        // The hov lane is fastest, but router cannot choose it because
        // the user has not specified any hov settings.
        assert_eq!(maneuver_count(&result), 2);
        assert_eq!(maneuver_street(&result, 0), "RT 36");
    }

    {
        let req = req_hov(&f.map, "D", "G", INCLUDE_HOV2_TRUE);
        let result = route(f, &req);

        // The hov lane is fastest, but router cannot choose it because
        // the user has allowed hov2 but the highway is hot3.
        assert_eq!(maneuver_count(&result), 2);
        assert_eq!(maneuver_street(&result, 0), "RT 36");
    }

    {
        let req = req_hov(&f.map, "D", "G", INCLUDE_HOT_TRUE);
        let result = route(f, &req);

        // User allows hot-lanes and the router can choose the faster US 36 Express Lane.
        // Note: the return angle from the HOV lane onto the highway is very slight,
        // so we don't announce a maneuver returning onto RT-36.
        assert_eq!(maneuver_count(&result), 3);
        assert_eq!(maneuver_street(&result, 0), "RT 36");
        assert_eq!(maneuver_street(&result, 1), "US 36 Express Lane");
    }

    {
        let req = req_hov(&f.map, "D", "G", INCLUDE_HOV3_TRUE);
        let result = route(f, &req);

        // User allows hov3-lanes and the router can choose the faster US 36 Express Lane.
        // Note: the return angle from the HOV lane onto the highway is very slight,
        // so we don't announce a maneuver returning onto RT-36.
        assert_eq!(maneuver_count(&result), 3);
        assert_eq!(maneuver_street(&result, 0), "RT 36");
        assert_eq!(maneuver_street(&result, 1), "US 36 Express Lane");
    }
}
