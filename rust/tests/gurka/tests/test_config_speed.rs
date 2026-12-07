//! Port of `test/gurka/test_config_speed.cc`.

#![allow(clippy::too_many_lines, clippy::needless_raw_string_hashes)]

use std::sync::{Mutex, MutexGuard};

use baldr::{DirectedEdge, K_VEHICULAR_ACCESS, RoadClass, Use};
use graph_reader::GraphReader;
use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{Nodes, Relations, Ways, buildtiles_with};
use midgard::pointll::PointLL;
use mjolnir::speed_assigner::SpeedAssigner;

// the tests share test/data/speed_config.json, which the C++ suite writes sequentially
static SPEED_CONFIG: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    SPEED_CONFIG
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn speed_config_path(name: &str) -> String {
    let dir = test_utils::resolve("test/data");
    std::fs::create_dir_all(&dir).expect("couldn't create directories");
    format!("{dir}/{name}")
}

fn write_config(json: &str) -> SpeedAssigner {
    let path = speed_config_path("speed_config.json");
    std::fs::write(&path, json).unwrap();
    SpeedAssigner::new(Some(&path))
}

/// `tables.empty()`: the tables are private, but any loaded table (they always hold the `""`
/// fallback or the US / US.PA entries these configs use) makes `UpdateSpeed` use a config speed.
fn tables_empty(assigner: &SpeedAssigner) -> bool {
    for (country, state) in [("", ""), ("US", ""), ("US", "PA")] {
        for density in [0, 6, 15] {
            let mut edge = DirectedEdge::default();
            edge.set_all_forward_access();
            if assigner.update_speed(&mut edge, density, true, country, state) {
                return false;
            }
        }
    }
    true
}

fn add_density_ways(ways: &mut Ways) {
    // we need to add a bunch of edges to pump up the road density
    for from in b'a'..=b'j' {
        for to in from + 1..=b'j' {
            for too in to + 1..=b'j' {
                let nodes: String = [from as char, to as char, too as char].iter().collect();
                ways.entry(nodes).or_insert_with(
                    || gurka::tags! {"maxspeed" => "99", "highway" => "residential"},
                );
            }
        }
    }
}

fn base_ways() -> Ways {
    let oneway = ("oneway", "yes");
    let dest = ("destination", "north pole");
    let w = |kvs: &[(&str, &str)]| gurka::tags(kvs.iter().copied());
    let mut ways = Ways::new();
    let mut add = |name: &str, kvs: &[(&str, &str)]| {
        ways.entry(name.to_owned()).or_insert_with(|| w(kvs));
    };
    // way (we throw out speeds lower than 10kph so we had to start higher)
    add("AK", &[("maxspeed", "66"), ("highway", "motorway")]);
    add("AL", &[("maxspeed", "67"), ("highway", "trunk")]);
    add("AM", &[("maxspeed", "68"), ("highway", "primary")]);
    add("AN", &[("maxspeed", "69"), ("highway", "secondary")]);
    add("DK", &[("maxspeed", "70"), ("highway", "tertiary")]);
    add("DL", &[("maxspeed", "71"), ("highway", "unclassified")]);
    add("DM", &[("maxspeed", "72"), ("highway", "residential")]);
    add("DN", &[("maxspeed", "73"), ("highway", "service")]);
    // link exiting
    add(
        "OP",
        &[
            ("maxspeed", "10"),
            oneway,
            dest,
            ("highway", "motorway_link"),
        ],
    );
    add(
        "QR",
        &[("maxspeed", "11"), oneway, dest, ("highway", "trunk_link")],
    );
    add(
        "ST",
        &[
            ("maxspeed", "12"),
            oneway,
            dest,
            ("highway", "primary_link"),
        ],
    );
    add(
        "UV",
        &[
            ("maxspeed", "13"),
            oneway,
            dest,
            ("highway", "secondary_link"),
        ],
    );
    add(
        "WX",
        &[
            ("maxspeed", "14"),
            oneway,
            dest,
            ("highway", "tertiary_link"),
        ],
    );
    // link turning
    add(
        "AB",
        &[("maxspeed", "16"), oneway, ("highway", "motorway_link")],
    );
    add(
        "CD",
        &[("maxspeed", "17"), oneway, ("highway", "trunk_link")],
    );
    add(
        "AG",
        &[("maxspeed", "18"), oneway, ("highway", "primary_link")],
    );
    add(
        "HI",
        &[("maxspeed", "19"), oneway, ("highway", "secondary_link")],
    );
    add(
        "KL",
        &[("maxspeed", "20"), oneway, ("highway", "tertiary_link")],
    );
    // roundabout
    add(
        "BC",
        &[
            ("maxspeed", "22"),
            ("junction", "roundabout"),
            ("highway", "motorway"),
        ],
    );
    add(
        "BD",
        &[
            ("maxspeed", "23"),
            ("junction", "roundabout"),
            ("highway", "trunk"),
        ],
    );
    add(
        "BI",
        &[
            ("maxspeed", "24"),
            ("junction", "roundabout"),
            ("highway", "primary"),
        ],
    );
    add(
        "BH",
        &[
            ("maxspeed", "25"),
            ("junction", "roundabout"),
            ("highway", "secondary"),
        ],
    );
    add(
        "BK",
        &[
            ("maxspeed", "26"),
            ("junction", "roundabout"),
            ("highway", "tertiary"),
        ],
    );
    add(
        "BE",
        &[
            ("maxspeed", "27"),
            ("junction", "roundabout"),
            ("highway", "unclassified"),
        ],
    );
    add(
        "BF",
        &[
            ("maxspeed", "28"),
            ("junction", "roundabout"),
            ("highway", "residential"),
        ],
    );
    add(
        "BJ",
        &[
            ("maxspeed", "29"),
            ("junction", "roundabout"),
            ("highway", "service"),
        ],
    );
    // service
    add(
        "BW",
        &[
            ("maxspeed", "30"),
            ("highway", "service"),
            ("service", "driveway"),
        ],
    );
    add(
        "BX",
        &[
            ("maxspeed", "31"),
            ("highway", "service"),
            ("service", "alley"),
        ],
    );
    add(
        "BY",
        &[
            ("maxspeed", "32"),
            ("highway", "service"),
            ("service", "parking_aisle"),
        ],
    );
    add(
        "BZ",
        &[
            ("maxspeed", "33"),
            ("highway", "service"),
            ("service", "drive-through"),
        ],
    );
    // ferry stuff is untouched
    add(
        "xy",
        &[
            ("maxspeed", "1"),
            ("route", "ferry"),
            ("motor_vehicle", "yes"),
        ],
    );
    add(
        "yz",
        &[
            ("maxspeed", "1"),
            ("route", "shuttle_train"),
            ("motor_vehicle", "yes"),
        ],
    );
    ways
}

fn rural_ways(ways: &mut Ways) {
    let oneway = ("oneway", "yes");
    let dest = ("destination", "north pole");
    let mut add = |name: &str, kvs: &[(&str, &str)]| {
        ways.entry(name.to_owned())
            .or_insert_with(|| gurka::tags(kvs.iter().copied()));
    };
    // way
    add("01", &[("maxspeed", "34"), ("highway", "motorway")]);
    add("02", &[("maxspeed", "35"), ("highway", "trunk")]);
    add("03", &[("maxspeed", "36"), ("highway", "primary")]);
    add("04", &[("maxspeed", "37"), ("highway", "secondary")]);
    add("05", &[("maxspeed", "38"), ("highway", "tertiary")]);
    add("06", &[("maxspeed", "39"), ("highway", "unclassified")]);
    add("07", &[("maxspeed", "40"), ("highway", "residential")]);
    add("08", &[("maxspeed", "41"), ("highway", "service")]);
    // link exiting
    add(
        "36",
        &[
            ("maxspeed", "42"),
            oneway,
            dest,
            ("highway", "motorway_link"),
        ],
    );
    add(
        "37",
        &[("maxspeed", "43"), oneway, dest, ("highway", "trunk_link")],
    );
    add(
        "13",
        &[
            ("maxspeed", "44"),
            oneway,
            dest,
            ("highway", "primary_link"),
        ],
    );
    add(
        "14",
        &[
            ("maxspeed", "45"),
            oneway,
            dest,
            ("highway", "secondary_link"),
        ],
    );
    add(
        "15",
        &[
            ("maxspeed", "46"),
            oneway,
            dest,
            ("highway", "tertiary_link"),
        ],
    );
    // link turning
    add(
        "kl",
        &[("maxspeed", "48"), oneway, ("highway", "motorway_link")],
    );
    add(
        "mn",
        &[("maxspeed", "49"), oneway, ("highway", "trunk_link")],
    );
    add(
        "op",
        &[("maxspeed", "50"), oneway, ("highway", "primary_link")],
    );
    add(
        "qr",
        &[("maxspeed", "51"), oneway, ("highway", "secondary_link")],
    );
    add(
        "st",
        &[("maxspeed", "52"), oneway, ("highway", "tertiary_link")],
    );
    // roundabouts
    add(
        "24",
        &[
            ("maxspeed", "54"),
            ("junction", "roundabout"),
            ("highway", "motorway"),
        ],
    );
    add(
        "25",
        &[
            ("maxspeed", "55"),
            ("junction", "roundabout"),
            ("highway", "trunk"),
        ],
    );
    add(
        "26",
        &[
            ("maxspeed", "56"),
            ("junction", "roundabout"),
            ("highway", "primary"),
        ],
    );
    add(
        "27",
        &[
            ("maxspeed", "57"),
            ("junction", "roundabout"),
            ("highway", "secondary"),
        ],
    );
    add(
        "28",
        &[
            ("maxspeed", "58"),
            ("junction", "roundabout"),
            ("highway", "tertiary"),
        ],
    );
    add(
        "29",
        &[
            ("maxspeed", "59"),
            ("junction", "roundabout"),
            ("highway", "unclassified"),
        ],
    );
    add(
        "34",
        &[
            ("maxspeed", "60"),
            ("junction", "roundabout"),
            ("highway", "residential"),
        ],
    );
    add(
        "35",
        &[
            ("maxspeed", "61"),
            ("junction", "roundabout"),
            ("highway", "service"),
        ],
    );
    // service
    add(
        "17",
        &[
            ("maxspeed", "62"),
            ("highway", "service"),
            ("service", "driveway"),
        ],
    );
    add(
        "18",
        &[
            ("maxspeed", "63"),
            ("highway", "service"),
            ("service", "alley"),
        ],
    );
    add(
        "19",
        &[
            ("maxspeed", "64"),
            ("highway", "service"),
            ("service", "parking_aisle"),
        ],
    );
    add(
        "23",
        &[
            ("maxspeed", "65"),
            ("highway", "service"),
            ("service", "drive-through"),
        ],
    );
    // ferry stuff is untouched
    add(
        "uv",
        &[
            ("maxspeed", "1"),
            ("route", "ferry"),
            ("motor_vehicle", "yes"),
        ],
    );
    add(
        "vw",
        &[
            ("maxspeed", "1"),
            ("route", "shuttle_train"),
            ("motor_vehicle", "yes"),
        ],
    );
}

// NOTE: So the ways above are specified in the order of the speed config below. Notice that the
// configs speeds are in ascending order so too are the maxspeed (speed limit) tags on all of the
// ways except that they are 1 kph higher than the default speeds we want to assign. This makes it
// so that our test cases are also built into the data so that to verify the assignment happened
// properly all we have to do is subtract one from the speed limit and check that the default speed
// has that value EXCEPT the ferries because they should remain untouched by the config speeds
fn check_speeds(map: &gurka::Map) {
    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        for edge in tile.directed_edges() {
            let info = tile.edgeinfo(edge).unwrap();
            let name = info.get_names().unwrap().into_iter().next().unwrap();
            let first = name.as_bytes()[0];
            // skip anything that looks like the extra length we added to make it urban
            if (b'a'..=b'j').contains(&first) {
                continue;
            }
            // skip links that aren't drivable in the forward direction (since they arent exits or turns)
            if edge.link() && edge.forwardaccess() & u32::from(K_VEHICULAR_ACCESS) == 0 {
                continue;
            }

            let diff = i64::from(info.speed_limit()) - i64::from(edge.speed());
            if edge.use_type() == Use::Ferry || edge.use_type() == Use::RailFerry {
                assert!(
                    diff < 0,
                    "{name} should have had a negative difference in speed limit and default speed"
                );
            } else {
                assert_eq!(
                    diff, 1,
                    "{name} should have had a default speed that was one less than the speed limit"
                );
            }
        }
    }
}

const GRID: &str = r"
    a  j  i
     ABCDE
     FGHIJ
    bKLMNOh
     PQRST
    cUVWXYg
     Z xyz
    d  e  f
  ";

#[test]
fn standalone_default_speed_config() {
    let _guard = lock();
    let mut layout = map_to_coordinates_default(GRID, 190.0);

    let rural = r"
            0 klmnopqrstuvw
           9 1
          8   2
          7   3
           6 4
            5
  ";
    let rural_layout = map_to_coordinates(rural, 100.0, PointLL::new(7.0, 58.0));
    for (k, v) in rural_layout {
        layout.entry(k).or_insert(v);
    }

    let mut ways = base_ways();
    rural_ways(&mut ways);
    add_density_ways(&mut ways);

    let path = speed_config_path("speed_config.json");
    let _ = std::fs::remove_file(&path);
    std::fs::write(
        &path,
        r#"
      [{
        "urban": {
          "way": [65,66,67,68,69,70,71,72],
          "link_exiting": [9,10,11,12,13],
          "link_turning": [15,16,17,18,19],
          "roundabout": [21,22,23,24,25,26,27,28],
          "driveway": 29,
          "alley": 30,
          "parking_aisle": 31,
          "drive-through": 32
        },
        "suburban": {
          "way": [88,88,88,88,88,88,88,88],
          "link_exiting": [88,88,88,88,88],
          "link_turning": [88,88,88,88,88],
          "roundabout": [88,88,88,88,88,88,88,88],
          "driveway": 88,
          "alley": 88,
          "parking_aisle": 88,
          "drive-through": 88
        },
        "rural": {
          "way": [33,34,35,36,37,38,39,40],
          "link_exiting": [41,42,43,44,45],
          "link_turning": [47,48,49,50,51],
          "roundabout": [53,54,55,56,57,58,59,60],
          "driveway": 61,
          "alley": 62,
          "parking_aisle": 63,
          "drive-through": 64
        }
      }]
    "#,
    )
    .unwrap();

    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/speed_config",
        [
            ("mjolnir.default_speeds_config", path.as_str()),
            ("mjolnir.reclassify_links", "false"),
        ],
    );
    check_speeds(&map);
}

#[test]
fn standalone_suburban_speed_config() {
    let _guard = lock();
    let layout = map_to_coordinates_default(GRID, 100.0);

    let mut ways = base_ways();
    add_density_ways(&mut ways);

    let path = speed_config_path("speed_config_suburban.json");
    let _ = std::fs::remove_file(&path);
    std::fs::write(
        &path,
        r#"
      [{
        "suburban": {
          "way": [65,66,67,68,69,70,71,72],
          "link_exiting": [9,10,11,12,13],
          "link_turning": [15,16,17,18,19],
          "roundabout": [21,22,23,24,25,26,27,28],
          "driveway": 29,
          "alley": 30,
          "parking_aisle": 31,
          "drive-through": 32
        },
        "urban": {
          "way": [88,88,88,88,88,88,88,88],
          "link_exiting": [88,88,88,88,88],
          "link_turning": [88,88,88,88,88],
          "roundabout": [88,88,88,88,88,88,88,88],
          "driveway": 88,
          "alley": 88,
          "parking_aisle": 88,
          "drive-through": 88
        },
        "rural": {
          "way": [33,34,35,36,37,38,39,40],
          "link_exiting": [41,42,43,44,45],
          "link_turning": [47,48,49,50,51],
          "roundabout": [53,54,55,56,57,58,59,60],
          "driveway": 61,
          "alley": 62,
          "parking_aisle": 63,
          "drive-through": 64
        }
      }]
    "#,
    )
    .unwrap();

    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/speed_config_suburban",
        [
            ("mjolnir.default_speeds_config", path.as_str()),
            ("mjolnir.reclassify_links", "false"),
        ],
    );
    check_speeds(&map);
}

#[test]
fn standalone_admin_fallback() {
    let _guard = lock();
    let mut edge = DirectedEdge::default();
    edge.set_all_forward_access();

    {
        let assigner = write_config(
            r#"
      [{
        "urban": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        },
        "suburban": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        },
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        }
      }]
    "#,
        );
        assert!(assigner.update_speed(&mut edge, 6, true, "foo", "bar"));
        assert!(assigner.update_speed(&mut edge, 6, true, "foo", ""));
        assert!(assigner.update_speed(&mut edge, 6, true, "", "bar"));
        assert!(assigner.update_speed(&mut edge, 6, true, "", ""));
    }

    {
        let assigner = write_config(
            r#"
      [{
        "iso3166-1": "US", "iso3166-2": "PA",
        "urban": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        },
        "suburban": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        },
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        }
      }]
    "#,
        );
        assert!(!assigner.update_speed(&mut edge, 6, true, "foo", "bar"));
        assert!(!assigner.update_speed(&mut edge, 6, true, "foo", ""));
        assert!(!assigner.update_speed(&mut edge, 6, true, "", "bar"));
        assert!(!assigner.update_speed(&mut edge, 6, true, "", ""));
        edge.set_link(true);
        edge.set_classification(RoadClass::ServiceOther);
        assert!(!assigner.update_speed(&mut edge, 6, true, "US", "PA"));
        assert!(!assigner.update_speed(&mut edge, 6, true, "US", "PA"));
        edge.set_classification(RoadClass::Motorway);
        edge.set_link(false);
    }

    {
        let assigner = write_config(
            r#"
      [{
        "iso3166-1": "US", "iso3166-2": "PA",
        "urban": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        },
        "suburban": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        },
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        }
      },
      {
        "iso3166-1": "US",
        "urban": {
          "way": [12,12,12,12,12,12,12,12], "link_exiting": [12,12,12,12,12], "link_turning": [12,12,12,12,12],
          "roundabout": [12,12,12,12,12,12,12,12], "driveway": 12, "alley": 12, "parking_aisle": 12, "drive-through": 12
        },
        "suburban": {
          "way": [12,12,12,12,12,12,12,12], "link_exiting": [12,12,12,12,12], "link_turning": [12,12,12,12,12],
          "roundabout": [12,12,12,12,12,12,12,12], "driveway": 12, "alley": 12, "parking_aisle": 12, "drive-through": 12
        },
        "rural": {
          "way": [12,12,12,12,12,12,12,12], "link_exiting": [12,12,12,12,12], "link_turning": [12,12,12,12,12],
          "roundabout": [12,12,12,12,12,12,12,12], "driveway": 12, "alley": 12, "parking_aisle": 12, "drive-through": 12
        }
      },
      {
        "urban": {
          "way": [13,13,13,13,13,13,13,13], "link_exiting": [13,13,13,13,13], "link_turning": [13,13,13,13,13],
          "roundabout": [13,13,13,13,13,13,13,13], "driveway": 13, "alley": 13, "parking_aisle": 13, "drive-through": 13
        },
        "suburban": {
          "way": [13,13,13,13,13,13,13,13], "link_exiting": [13,13,13,13,13], "link_turning": [13,13,13,13,13],
          "roundabout": [13,13,13,13,13,13,13,13], "driveway": 13, "alley": 13, "parking_aisle": 13, "drive-through": 13
        },
        "rural": {
          "way": [13,13,13,13,13,13,13,13], "link_exiting": [13,13,13,13,13], "link_turning": [13,13,13,13,13],
          "roundabout": [13,13,13,13,13,13,13,13], "driveway": 13, "alley": 13, "parking_aisle": 13, "drive-through": 13
        }
      }]
    "#,
        );
        assert!(assigner.update_speed(&mut edge, 6, true, "foo", "bar"));
        assert_eq!(edge.speed(), 13);
        assert!(assigner.update_speed(&mut edge, 6, true, "US", "bar"));
        assert_eq!(edge.speed(), 12);
        assert!(assigner.update_speed(&mut edge, 6, true, "PA", "PA"));
        assert_eq!(edge.speed(), 13);
        assert!(assigner.update_speed(&mut edge, 6, true, "US", "PA"));
        assert_eq!(edge.speed(), 11);
    }
}

#[test]
fn standalone_malformed() {
    let _guard = lock();
    for json in [
        r#"foo"#,
        r#"{}"#,
        r#"
      [{
        "iso3166-1": ""
      }]
    "#,
        r#"
      [{
        "iso3166-1": "US", "iso3166-2": ""
      }]
    "#,
        r#"
      [{
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        }
      }]
    "#,
        r#"
      [{
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        },
        "suburban": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
        }
      }]
    "#,
        r#"[{"urban": {"way": [11]}}]"#,
        r#"
      [{
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11]
        }
      }]
    "#,
        r#"
      [{
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11
        }
      }]
    "#,
        r#"
      [{
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11
        }
      }]
    "#,
        r#"
      [{
        "rural": {
          "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
          "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11
        }
      }]
    "#,
    ] {
        let assigner = write_config(json);
        assert!(tables_empty(&assigner), "{json}");
    }
}

#[test]
fn standalone_handle_nulls() {
    let _guard = lock();
    let mut edge = DirectedEdge::default();
    edge.set_all_forward_access();

    let assigner = write_config(
        r#"
    [{
      "urban": {
        "way": [null,null,null,null,null,null,null,null], "link_exiting": [null,null,null,null,null], "link_turning": [null,null,null,null,null],
        "roundabout": [null,null,null,null,null,null,null,null], "driveway": null, "alley": null, "parking_aisle": null, "drive-through": null
      },
      "suburban": {
        "way": [null,null,null,null,null,null,null,null], "link_exiting": [null,null,null,null,null], "link_turning": [null,null,null,null,null],
        "roundabout": [null,null,null,null,null,null,null,null], "driveway": null, "alley": null, "parking_aisle": null, "drive-through": null
      },
      "rural": {
        "way": [11,11,11,11,11,11,11,11], "link_exiting": [11,11,11,11,11], "link_turning": [11,11,11,11,11],
        "roundabout": [11,11,11,11,11,11,11,11], "driveway": 11, "alley": 11, "parking_aisle": 11, "drive-through": 11
      }
    }]
  "#,
    );
    assert!(!tables_empty(&assigner));
    assert!(!assigner.update_speed(&mut edge, 6, true, "foo", "bar"));
    assert!(assigner.update_speed(&mut edge, 1, true, "foo", "bar"));
    assert_eq!(edge.speed(), 11);
}
