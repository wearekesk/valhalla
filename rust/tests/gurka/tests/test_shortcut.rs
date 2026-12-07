//! Port of `test/gurka/test_shortcut.cc`.

#![allow(clippy::cast_possible_truncation, clippy::match_same_arms)]

use std::sync::{Mutex, MutexGuard};

use baldr::graph_tile_header::K_BIN_COUNT;
use baldr::{AccessType, GraphId, K_ALL_ACCESS, K_AUTO_ACCESS, K_NO_ELEVATION_DATA};
use graph_reader::GraphReader;
use gurka::detail::map_to_coordinates_default;
use gurka::{Map, NodeLayout, Nodes, Relations, Ways, buildtiles, find_edge_by_nodes};
use midgard::pointll::PointLL;

// several tests rebuild the same work dir, which the C++ suite does sequentially
static SHARED_WORKDIR: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SHARED_WORKDIR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn build(layout: &NodeLayout, ways: &Ways, workdir: &str) -> Map {
    buildtiles(layout, ways, &Nodes::new(), &Relations::new(), workdir)
}

fn reader(map: &Map) -> GraphReader {
    GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap()
}

/// `(shortcut id, speed, truck speed)` of every drivable level 0 shortcut.
fn level0_shortcuts(reader: &GraphReader) -> Vec<(GraphId, baldr::DirectedEdge)> {
    let mut found = Vec::new();
    for tileid in reader.get_tile_set_level(0) {
        if reader.over_committed() {
            reader.trim();
        }
        let tile = reader.get_graph_tile(tileid).unwrap();
        for (j, edge) in tile.directed_edges().iter().enumerate() {
            // skip it if its not a shortcut or the shortcut is one we will never traverse
            if !edge.is_shortcut() || edge.forwardaccess() & u32::from(K_AUTO_ACCESS) == 0 {
                continue;
            }
            let mut shortcutid = tileid;
            shortcutid.set_id(j as u32);
            found.push((shortcutid, *edge));
        }
    }
    found
}

// Here 2 shortcuts should be created: from A to C all edges have speed 80 and from C to A all have
// speed 90
#[test]
fn shortcuts_create_valid() {
    let gridsize = 50.0;
    let ascii_map = r"
      A---B--C
  ";
    let ways = gurka::ways! {
        "AB" => {
            "highway" => "primary",
            "name" => "Independence Avenue",
            "maxspeed:forward" => "80",
            "maxspeed:backward" => "90",
        },
        "BC" => {
            "highway" => "primary",
            "name" => "Independence Avenue",
            "maxspeed:forward" => "80",
            "maxspeed:backward" => "90",
        },
    };
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = build(
        &layout,
        &ways,
        "test/data/gurka_openlrjoiner_shortcut_speed",
    );
    let graph_reader = reader(&map);

    // find shortcut edges
    let shortcut_edge = find_edge_by_nodes(&graph_reader, &layout, "A", "C").1;
    let opp_shortcut_edged = find_edge_by_nodes(&graph_reader, &layout, "C", "A").1;

    assert_eq!(shortcut_edge.speed(), 80);
    assert_eq!(opp_shortcut_edged.speed(), 90);
}

#[test]
fn shortcuts_loop_without_shortcut() {
    let _guard = lock();
    let gridsize = 50.0;
    let ascii_map = r"
      A--B
      |  |
      |  |
      C--D
  ";
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary"},
        "BD" => {"highway" => "primary"},
        "DC" => {"highway" => "primary"},
        "CA" => {"highway" => "primary"},
    };
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = build(&layout, &ways, "test/data/gurka_shortcut");
    let graph_reader = reader(&map);

    let loop_edge = find_edge_by_nodes(&graph_reader, &layout, "A", "B").0;
    let shortcut = graph_reader.get_shortcut(loop_edge);

    assert!(!shortcut.is_valid(), "Shortcuts found. Check the map.");
}

const BENT_MAP: &str = r"A-----B\
                                           \C
                                            |\
                                            | \
                                            F  \
                                                |
                                                |
                                                |
                                                D
                                                |
                                                |
                                                |
                                                E";

#[test]
fn shortcuts_shortcut_speed() {
    let _guard = lock();
    // At C node turn duration is present. As a result the speed for AE shortcut is decreased
    // from 100 kph to 93 kph and for EA shortcut - from 100 kph to 98 kph in the test case below.
    // Similarly truck speed is decreased form 90 kph to 85 kph for AE and from 90 to 89 for EA.
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "90", "name" => "High street"},
        "BC" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "90", "name" => "High street"},
        "CD" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "90", "name" => "High street"},
        "DE" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "90", "name" => "High street"},
        "CF" => {"highway" => "service"},
    };
    let layout = map_to_coordinates_default(BENT_MAP, 10.0);
    let map = build(&layout, &ways, "test/data/gurka_shortcut");
    let reader = reader(&map);

    let shortcut_infos = level0_shortcuts(&reader);
    for (id, edge) in &shortcut_infos {
        // For current test case the values should be different
        assert_ne!(edge.speed(), edge.truck_speed());
        let tile = reader.get_graph_tile(*id).unwrap();
        // no elevation sentinel
        assert_eq!(
            tile.edgeinfo(edge).unwrap().mean_elevation(),
            K_NO_ELEVATION_DATA
        );
    }

    assert_eq!(shortcut_infos.len(), 2);

    for (shortcutid, shortcut) in &shortcut_infos {
        let edgeids = reader.recover_shortcut(*shortcutid);

        // if it gave us back the shortcut we failed
        assert_ne!(edgeids[0], *shortcutid);

        // Compare the speed on the recovered edges to the speed on the shortcut
        // Shortcut speed should be lower because it is calculated including turn duration
        for edgeid in edgeids {
            let de = reader.directededge(edgeid, &mut None).unwrap();
            assert!(de.speed() > shortcut.speed());
            assert!(de.truck_speed() > shortcut.truck_speed());
        }
    }
}

#[test]
fn shortcuts_truck_speed_not_set() {
    let _guard = lock();
    // When truck speed is not set normal speed is used to calculate shortcut truck speed
    // As a result it should be equal to normal shortcut speed.
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
        "BC" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
        "CD" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
        "DE" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
        "CF" => {"highway" => "service"},
    };
    let layout = map_to_coordinates_default(BENT_MAP, 10.0);
    let map = build(&layout, &ways, "test/data/gurka_shortcut");
    let reader = reader(&map);

    let shortcuts = level0_shortcuts(&reader);
    for (_, edge) in &shortcuts {
        // truck speed should be equal to edge speed by default
        assert_eq!(edge.speed(), edge.truck_speed());
    }
    assert!(!shortcuts.is_empty(), "No shortcuts found. Check the map.");
}

#[test]
fn shortcuts_truck_speed_partially_set() {
    let _guard = lock();
    // When truck speed is not set normal speed is used to calculate shortcut truck speed.
    // As a result, when truck speed is set only for some of constituent edges, resulting speed is
    // range from truck speed to normal speed
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "90", "name" => "High street"},
        "BC" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "90", "name" => "High street"},
        "CD" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
        "DE" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
    };
    let layout = map_to_coordinates_default(r"A---B---C---D---E", 10.0);
    let map = build(&layout, &ways, "test/data/gurka_shortcut");
    let reader = reader(&map);

    let shortcuts = level0_shortcuts(&reader);
    for (_, edge) in &shortcuts {
        // 4 equal-length edges, 2 have 100kmh and 2 have 90kmh for trucks which gives 95 as a result
        assert_eq!(95, edge.truck_speed());
        // but as all 4 have the same 100kmh regular speed, shortcut also has 100kmh
        assert_eq!(100, edge.speed());
    }
    assert!(!shortcuts.is_empty(), "No shortcuts found. Check the map.");
}

#[test]
fn shortcuts_truck_speed_partially_set_low() {
    let _guard = lock();
    // When truck speed is not set normal speed is used to calculate shortcut truck speed.
    // As a result, when truck speed is set only for some of constituent edges, resulting speed is
    // range from truck speed to normal speed
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "60", "name" => "High street"},
        "BC" => {"highway" => "motorway", "maxspeed" => "100", "maxspeed:hgv" => "60", "name" => "High street"},
        "CD" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
        "DE" => {"highway" => "motorway", "maxspeed" => "100", "name" => "High street"},
    };
    let layout = map_to_coordinates_default(r"A---B---C---D---E", 10.0);
    let map = build(&layout, &ways, "test/data/gurka_shortcut");
    let reader = reader(&map);

    let shortcuts = level0_shortcuts(&reader);
    for (_, edge) in &shortcuts {
        assert!(60 < edge.truck_speed());
        assert!(85 > edge.truck_speed());
    }
    assert!(!shortcuts.is_empty(), "No shortcuts found. Check the map.");
}

#[test]
fn shortcuts_shortcuts_in_bins() {
    let _guard = lock();
    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway", "name" => "High Street"},
        "BC" => {"highway" => "motorway", "name" => "High Street"},
    };
    let layout = map_to_coordinates_default(r"A---B---C", 10.0);
    let map = build(&layout, &ways, "test/data/gurka_shortcut");
    let reader = reader(&map);

    let mut edge_ids = Vec::new();
    for tileid in reader.get_tile_set_level(2) {
        if reader.over_committed() {
            reader.trim();
        }
        let tile = reader.get_graph_tile(tileid).unwrap();
        for j in 0..K_BIN_COUNT {
            edge_ids.extend_from_slice(tile.get_bin(j).unwrap());
        }
    }

    let shortcut_cnt = edge_ids
        .iter()
        .filter(|id| reader.directededge(**id, &mut None).unwrap().is_shortcut())
        .count();
    assert_eq!(shortcut_cnt, 1);
}

#[test]
fn shortcuts_shortcut_restrictions() {
    // the first line should produce only one HUGE shortcut, the second line one small one
    let ascii_map = r"
  A--B--C--D--E--F

  G--H--I--J--K--L
  ";

    let high_access_res = gurka::tags! {
        "highway" => "motorway", "hazmat" => "yes", "maxweight" => "30",
        "maxheight" => "6", "maxlength" => "10", "maxaxles" => "10",
    };
    let low_access_res = gurka::tags! {
        "highway" => "motorway", "hazmat" => "no", "maxweight" => "3",
        "maxheight" => "3", "maxlength" => "4", "maxaxles" => "4",
    };

    let mut ways = gurka::ways! {
        "AB" => {"highway" => "motorway"},
        "BC" => {"highway" => "motorway"},
        "EF" => {"highway" => "motorway"},

        "GH" => {"highway" => "motorway"},
        "HI" => {"highway" => "motorway", "motorcar:conditional" => "yes @ 00:00-07:00"},
        "IJ" => {"highway" => "motorway", "motorcar:conditional" => "no @ 00:00-07:00"},
        "JK" => {"highway" => "motorway"},
        "KL" => {"highway" => "motorway"},
    };
    ways.insert("CD".into(), high_access_res);
    ways.insert("DE".into(), low_access_res.clone());
    let layout = map_to_coordinates_default(ascii_map, 500.0);
    let map = build(&layout, &ways, "test/data/gurka_shortcut_restrictions");
    let reader = reader(&map);

    // test we got the right shortcuts edges for the second line of the map
    // implicitly means they were broken properly
    for (a, b) in [("A", "F"), ("F", "A"), ("J", "L"), ("L", "J")] {
        let shortcut = find_edge_by_nodes(&reader, &layout, a, b);
        assert!(shortcut.1.is_shortcut(), "{a}{b}");
    }

    // test that the long shortcut has the strictest non-conditional access restrictions
    let (af_id, _) = find_edge_by_nodes(&reader, &layout, "A", "F");
    let tile = reader.get_graph_tile(af_id).unwrap();
    let af_res: Vec<_> = tile
        .get_access_restrictions(af_id.id(), u32::from(K_ALL_ACCESS))
        .copied()
        .collect();
    assert_eq!(af_res.len(), 5);
    let num = |k: &str| low_access_res[k].parse::<u64>().unwrap();
    for res in &af_res {
        let expected_value = match res.access_type() {
            // should be false/0
            AccessType::Hazmat => 0,
            AccessType::MaxWeight => num("maxweight") * 100,
            AccessType::MaxHeight => num("maxheight") * 100,
            AccessType::MaxLength => num("maxlength") * 100,
            AccessType::MaxAxles => num("maxaxles"),
            _ => 0,
        };
        assert_eq!(res.value(), expected_value);
    }

    // test the right edges are really superseded by a shortcut
    // forward
    for (a, b) in [("A", "B"), ("J", "K")] {
        assert_ne!(find_edge_by_nodes(&reader, &layout, a, b).1.superseded(), 0);
    }
    // reverse
    for (a, b) in [("F", "E"), ("L", "K")] {
        assert_ne!(find_edge_by_nodes(&reader, &layout, a, b).1.superseded(), 0);
    }

    // test that without those restrictions we're still building all shortcuts

    // remove those access restrictions
    for w in ["CD", "DE", "HI", "IJ"] {
        ways.insert(w.into(), gurka::tags! {"highway" => "motorway"});
    }
    let map2 = build(
        &layout,
        &ways,
        "test/data/gurka_shortcut_without_restrictions",
    );
    let reader2 = self::reader(&map2);

    // we don't have those small shortcuts anymore
    for end_node in ["C", "J"] {
        let shortcut = gurka::find_edge_with(
            &reader2,
            &layout,
            "highway",
            end_node,
            GraphId::INVALID,
            0,
            true,
        );
        assert!(shortcut.1.is_none());
        assert!(shortcut.3.is_none());
    }

    // we did build the long shorcuts across all edges
    for (a, b) in [("A", "F"), ("F", "A"), ("G", "L"), ("L", "G")] {
        let shortcut = find_edge_by_nodes(&reader2, &layout, a, b).1;
        assert!(shortcut.is_shortcut());
        assert!((f64::from(shortcut.length()) - 7500.0).abs() <= 1.0);
    }
}

#[test]
fn shortcuts_duplicate() {
    let gridsize = 50.0;
    let ascii_map = r"
                D
                |
      L         |                    M
      |     ----C-------I----        |
      |    /    |       |    \       |
      A---B     |       |     G------H
      |    \    |       |    /       |
      |     ----J-------E----        |
      K                 |            N
                        |
                        F
  ";
    let ways = gurka::ways! {
        "ABCIGH" => {"highway" => "tertiary", "name" => "Fabrieksgracht"},
        "BJEG" => {"highway" => "tertiary", "name" => "Fabrieksgracht"},
        "DCJ" => {"highway" => "residential", "name" => "Molenplantsoen"},
        "FEI" => {"highway" => "residential", "name" => "Jan in 't Veltstraat "},
        "LAK" => {"highway" => "primary", "name" => "Querstraße"},
        "MHN" => {"highway" => "primary", "name" => "Querstraße"},
    };
    let layout = map_to_coordinates_default(ascii_map, gridsize);
    let map = build(&layout, &ways, "test/data/duplicate_shortcuts");
    let reader = reader(&map);

    let b = gurka::find_node(&reader, &layout, "B");
    let b_ni = reader.nodeinfo(b, &mut None).unwrap();

    let mut found_shortcuts = 0;
    let mut edge_id = b;
    edge_id.set_id(b_ni.edge_index());
    let mut shapes: Vec<Vec<PointLL>> = Vec::new();
    for _ in 0..b_ni.edge_count() {
        let de = reader.directededge(edge_id, &mut None).unwrap();
        if de.is_shortcut() {
            found_shortcuts += 1;
            let mut tile = None;
            shapes.push(
                reader
                    .edgeinfo(edge_id, &mut tile)
                    .unwrap()
                    .shape()
                    .unwrap(),
            );
        }
        edge_id.increment();
    }
    assert_eq!(found_shortcuts, 2);

    assert_eq!(shapes.len(), 2);
    assert_eq!(shapes[0].len(), shapes[1].len());
    assert_eq!(shapes[0][0], shapes[1][0]);
    assert!(
        test_utils::shape_equality(&shapes[0], &shapes[1], 1.0).is_err(),
        "Expected shapes to differ: {} vs {}",
        midgard::encoded::encode_default(&shapes[0]),
        midgard::encoded::encode_default(&shapes[1])
    );
}
