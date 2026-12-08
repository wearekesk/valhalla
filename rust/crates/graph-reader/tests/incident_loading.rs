//! Port of `test/incident_loading.cc`, plus `GraphReader::GetIncidents` end to end.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines
)]

mod common;

use std::collections::{BTreeMap, HashSet};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use baldr::graph_tile::SUFFIX_NON_COMPRESSED;
use baldr::traffic_tile::TrafficSpeed;
use baldr::{GraphId, GraphTile};
use graph_reader::incidents::{
    IncidentConfig, IncidentState, IncidentWatcher, read_tile, update_tile, watch,
};
use graph_reader::{GraphReader, IncidentsTile};
use prost::Message;
use proto::incidents_tile::metadata::Type;
use proto::incidents_tile::{Location, Metadata};
use serde_json::json;

fn scratch() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn location(edge_index: u32, start: f32, end: f32, metadata_index: u32) -> Location {
    Location {
        edge_index,
        start_offset: start,
        end_offset: end,
        metadata_index,
    }
}

fn write(path: &Path, tile: &IncidentsTile) {
    std::fs::write(path, tile.encode_to_vec()).unwrap();
}

#[test]
fn incident_loading_read_tile() {
    let dir = scratch();
    let filepath = dir.path().join("foobar");

    // no file to read
    assert!(
        read_tile(&filepath).is_none(),
        "should fail to find the file to read"
    );

    // failed to parse
    std::fs::write(&filepath, "bazqux").unwrap();
    assert!(
        read_tile(&filepath).is_none(),
        "should fail to parse the file"
    );

    // empty but valid
    let mut t = IncidentsTile::default();
    write(&filepath, &t);
    assert!(read_tile(&filepath).is_none(), "should ignore empty tile");

    // actually something
    t.locations.push(location(0, 0.0, 1.0, 0));
    write(&filepath, &t);
    assert!(read_tile(&filepath).is_some(), "should return valid tile");
}

#[test]
fn incident_loading_update_tile() {
    // no slot exists
    let state = IncidentState::new();
    assert!(
        update_tile(&state, GraphId::from_value(0), None),
        "unable to update nonexistent tile"
    );
    assert!(
        state.contains(GraphId::from_value(0)),
        "cannot find new tile in cache"
    );
    assert!(
        state.get(GraphId::from_value(0)).is_none(),
        "tile should be null"
    );

    // slot exists already
    let tile = Arc::new(IncidentsTile::default());
    assert!(
        update_tile(&state, GraphId::from_value(0), Some(tile)),
        "unable to update existing tile"
    );
    assert!(state.contains(GraphId::from_value(0)));
    assert!(
        state.get(GraphId::from_value(0)).is_some(),
        "tile should be non null"
    );

    // unexpected tile
    state.set_lock_free(true);
    assert!(
        !update_tile(&state, GraphId::from_value(1), None),
        "should not be able to update this tile"
    );
    assert!(
        !state.contains(GraphId::from_value(1)),
        "should not be able to find this tile"
    );

    // an existing slot is still updated in lock free mode
    assert!(
        update_tile(&state, GraphId::from_value(0), None),
        "unable to update existing tile"
    );
    assert!(state.contains(GraphId::from_value(0)));
    assert!(
        state.get(GraphId::from_value(0)).is_none(),
        "tile should be null"
    );
}

#[test]
fn incident_loading_disabled() {
    // the keys are nested under mjolnir, so the watcher sees neither and bails early
    let config = common::config(
        json!({"mjolnir": {"incident_log": "/foo/bar/baz/qux", "incident_dir": "/foo/bar/baz/"}}),
    );
    let state = IncidentState::new();
    watch(
        &IncidentConfig::from_config(&config),
        &HashSet::new(),
        &state,
        Some(Box::new(|_| panic!("This code should never be reached"))),
    );
    assert!(state.is_initialized());
}

/// The changelog the test edits in place: one `u64` per entry.
struct Log {
    path: PathBuf,
}

impl Log {
    fn create(path: &Path) -> Self {
        std::fs::write(path, []).unwrap();
        Self {
            path: path.to_path_buf(),
        }
    }

    fn len(&self) -> usize {
        std::fs::metadata(&self.path).unwrap().len() as usize / 8
    }

    fn set(&self, i: usize, v: u64) {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .open(&self.path)
            .unwrap();
        f.seek(SeekFrom::Start(i as u64 * 8)).unwrap();
        f.write_all(&v.to_le_bytes()).unwrap();
    }

    fn push(&self, v: u64) {
        self.set(self.len(), v);
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn incident_loading_watch() {
    let dir = scratch();
    let scratch_dir = dir.path().join("incident_loading");
    let log_path = dir.path().join("incident_loading/log");
    let snake_eyes = GraphId::new(11, 1, 0);
    let box_cars = GraphId::new(66, 2, 0);
    let static_set: HashSet<GraphId> = [snake_eyes, box_cars].into_iter().collect();
    for (key, path, tileset) in [
        ("incident_dir", scratch_dir.clone(), HashSet::new()),
        ("incident_log", log_path.clone(), HashSet::new()),
        ("incident_dir", scratch_dir.clone(), static_set.clone()),
        ("incident_log", log_path.clone(), static_set.clone()),
    ] {
        let _ = std::fs::remove_dir_all(&scratch_dir);
        let config = IncidentConfig {
            incident_log: if key == "incident_log" {
                path.to_str().unwrap().to_owned()
            } else {
                String::new()
            },
            incident_dir: if key == "incident_dir" {
                path.to_str().unwrap().to_owned()
            } else {
                String::new()
            },
            max_loading_latency: 0,
        };
        let snake_eyes_name =
            scratch_dir.join(GraphTile::file_suffix(snake_eyes, ".pbf", None).unwrap());
        let box_cars_name =
            scratch_dir.join(GraphTile::file_suffix(box_cars, ".pbf", None).unwrap());
        std::fs::create_dir_all(snake_eyes_name.parent().unwrap()).unwrap();
        std::fs::create_dir_all(box_cars_name.parent().unwrap()).unwrap();
        let log = Log::create(&log_path);

        // a static tileset maps the log once, so it must already hold its entries
        if !tileset.is_empty() {
            log.push(0);
            log.push(0);
        }

        let state = IncidentState::new();
        let mut snake_eyes_tile = IncidentsTile::default();
        let mut box_cars_tile = IncidentsTile::default();
        let tileset_len = tileset.len();
        let static_set = !tileset.is_empty();
        let st = state.clone();
        let (se_name, bc_name) = (snake_eyes_name.clone(), box_cars_name.clone());
        let bc_expected = Arc::new(std::sync::Mutex::new(IncidentsTile::default()));
        let bc_e = bc_expected.clone();
        let interrupt = move |i: usize| -> bool {
            match i {
                1 => {
                    assert_eq!(
                        st.len(),
                        tileset_len,
                        "in the first iteration the cache should be the same size as the tileset"
                    );
                    snake_eyes_tile = IncidentsTile::default();
                    snake_eyes_tile.locations.push(location(0, 0.0, 1.0, 0));
                    write(&se_name, &snake_eyes_tile);
                    while log.len() < 1 {
                        log.push(0);
                    }
                    log.set(0, snake_eyes.value | (now() << 25));
                    false
                }
                2 => {
                    assert_eq!(
                        st.len(),
                        if static_set { 2 } else { 1 },
                        "wrong number of cache entries"
                    );
                    assert!(
                        st.contains(snake_eyes),
                        "there should be one tile in here now"
                    );
                    assert_eq!(
                        *st.get(snake_eyes).expect("non null"),
                        snake_eyes_tile,
                        "the tile should be equal to the one written"
                    );
                    snake_eyes_tile
                        .locations
                        .push(location(25, 0.2345, 0.6789, 1));
                    snake_eyes_tile.metadata.push(Metadata {
                        id: 2_343_324,
                        description: "foo bar baz".into(),
                        long_description: "long foo bar baz quux".into(),
                        start_time: 123_456,
                        r#type: Type::Accident as i32,
                        ..Metadata::default()
                    });
                    write(&se_name, &snake_eyes_tile);
                    log.set(0, snake_eyes.value | (now() << 25));
                    false
                }
                3 => {
                    assert_eq!(
                        st.len(),
                        if static_set { 2 } else { 1 },
                        "wrong number of cache entries"
                    );
                    assert!(st.contains(snake_eyes), "should still be in there");
                    assert_eq!(
                        *st.get(snake_eyes).expect("non null"),
                        snake_eyes_tile,
                        "should have all the changes that were made"
                    );
                    std::fs::remove_file(&se_name).unwrap();
                    log.set(0, snake_eyes.value | (now() << 25));
                    false
                }
                4 => {
                    assert_eq!(
                        st.len(),
                        if static_set { 2 } else { 1 },
                        "wrong number of cache entries"
                    );
                    assert!(st.contains(snake_eyes), "should still be in there");
                    assert!(st.get(snake_eyes).is_none(), "should be null now");
                    write(&se_name, &snake_eyes_tile);
                    box_cars_tile.locations.push(location(12, 0.31, 0.321, 5));
                    box_cars_tile.metadata.push(Metadata {
                        id: 1234,
                        description: "fafeasef".into(),
                        long_description: "asefsaefsaefsaefasefsaef".into(),
                        start_time: 73532,
                        r#type: Type::Weather as i32,
                        ..Metadata::default()
                    });
                    write(&bc_name, &box_cars_tile);
                    log.set(0, snake_eyes.value | (now() << 25));
                    while log.len() < 2 {
                        log.push(0);
                    }
                    log.set(1, box_cars.value | (now() << 25));
                    false
                }
                5 => {
                    assert_eq!(st.len(), 2, "wrong number of cache entries");
                    assert_eq!(
                        *st.get(snake_eyes).expect("should be not null"),
                        snake_eyes_tile,
                        "should be equivalent"
                    );
                    assert_eq!(
                        *st.get(box_cars).expect("should be not null"),
                        box_cars_tile,
                        "should be equivalent"
                    );
                    std::fs::remove_file(&se_name).unwrap();
                    log.set(1, box_cars.value | (now() << 25));
                    false
                }
                6 => {
                    assert_eq!(st.len(), 2, "wrong number of cache entries");
                    assert!(st.contains(snake_eyes), "should still be in there");
                    assert!(st.get(snake_eyes).is_none(), "should be null now");
                    assert_eq!(
                        *st.get(box_cars).expect("should be not null"),
                        box_cars_tile,
                        "should be equivalent"
                    );
                    *bc_e.lock().unwrap() = box_cars_tile.clone();
                    true
                }
                _ => panic!("This code should never be reached"),
            }
        };
        watch(&config, &tileset, &state, Some(Box::new(interrupt)));

        // one loaded and one null at the end of the dance
        assert_eq!(state.len(), 2, "wrong number of cache entries");
        assert!(state.contains(snake_eyes));
        assert!(state.get(snake_eyes).is_none(), "should be null now");
        assert_eq!(*state.get(box_cars).unwrap(), *bc_expected.lock().unwrap());
    }
}

#[test]
fn incident_loading_constructor() {
    let config = IncidentConfig {
        max_loading_latency: 1,
        ..IncidentConfig::default()
    };
    // initializes: no error
    assert!(
        IncidentWatcher::with_watch(
            config.clone(),
            HashSet::new(),
            Box::new(|_, _, state, _| state.set_initialized(true))
        )
        .is_ok()
    );
    // never initializes: error after the latency
    let e = IncidentWatcher::with_watch(
        config,
        HashSet::new(),
        Box::new(|_, _, state, _| state.set_initialized(false)),
    )
    .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Unable to initialize incident watcher in the configured time period"
    );
}

fn box_cars_tile() -> IncidentsTile {
    IncidentsTile {
        locations: vec![location(12, 0.31, 0.321, 5)],
        metadata: vec![Metadata {
            id: 1234,
            description: "fafeasef".into(),
            long_description: "asefsaefsaefsaefasefsaef".into(),
            start_time: 73532,
            r#type: Type::Weather as i32,
            ..Metadata::default()
        }],
    }
}

#[test]
fn incident_loading_get() {
    let dir = scratch();
    let box_cars = GraphId::new(66, 2, 0);
    let box_cars_name = dir
        .path()
        .join(GraphTile::file_suffix(box_cars, ".pbf", None).unwrap());
    std::fs::create_dir_all(box_cars_name.parent().unwrap()).unwrap();
    let tile = box_cars_tile();
    write(&box_cars_name, &tile);

    let config = common::config(json!({"incident_dir": dir.path().to_str().unwrap()}));
    let watcher = IncidentWatcher::start(&config, HashSet::new()).unwrap();
    let got = watcher.get(box_cars).unwrap();
    assert_eq!(*got, tile);
    // the one that isnt there
    assert!(watcher.get(GraphId::from_value(0)).is_none());
}

/// `GetIncidents`: an edge flagged in live traffic gets its locations from the incident tile.
#[test]
fn graph_reader_get_incidents() {
    let g = common::two_tiles();
    let f = common::write_fixture(&g.spec);
    let edge = g.spec.edge_id(g.a1a2, true);
    let other = g.spec.edge_id(g.a0a1, true);

    // live traffic marks `edge` as having incidents
    let mut speeds = BTreeMap::new();
    speeds.insert(
        edge.id(),
        TrafficSpeed::new(20, 20, 0, 0, 255, 0, 0, 0, 0, true),
    );
    let traffic = f.tmp.path().join("traffic.tar");
    let members: Vec<tile_store::tar::Member<'static>> = f
        .tiles
        .iter()
        .map(|(id, t)| {
            let mut v = tile_store::header::empty_traffic_tile(
                *id,
                tile_store::header::directededgecount(t).unwrap(),
            );
            if *id == g.tile_a {
                for (&idx, sp) in &speeds {
                    let off = 32 + 8 * idx as usize;
                    v[off..off + 8].copy_from_slice(&sp.to_bits().to_le_bytes());
                }
            }
            tile_store::tar::Member {
                name: GraphTile::file_suffix(*id, SUFFIX_NON_COMPRESSED, None).unwrap(),
                data: v.into(),
            }
        })
        .collect();
    tile_store::tar::write_indexed_tar(&members, &traffic, 0).unwrap();

    // incidents on edges before, at and after `edge`
    let incident_dir = f.tmp.path().join("incidents");
    let name = incident_dir.join(GraphTile::file_suffix(g.tile_a, ".pbf", None).unwrap());
    std::fs::create_dir_all(name.parent().unwrap()).unwrap();
    let id = edge.id();
    let itile = IncidentsTile {
        locations: vec![
            location(id - 1, 0.0, 1.0, 0),
            location(id, 0.0, 0.5, 1),
            location(id, 0.5, 1.0, 2),
            location(id + 1, 0.0, 1.0, 3),
        ],
        metadata: Vec::new(),
    };
    write(&name, &itile);

    let config = common::config(json!({
        "tile_dir": f.tile_dir.to_str().unwrap(),
        "traffic_extract": traffic.to_str().unwrap(),
        "incident_dir": incident_dir.to_str().unwrap(),
    }));
    let reader = GraphReader::new(&config).unwrap();
    let mut tile = None;
    let r = reader.get_incidents(edge, &mut tile);
    assert_eq!((r.start_index, r.end_index), (1, 3));
    assert_eq!(*r.tile.unwrap(), itile);
    // a sibling reads the same live traffic and incidents through the same watcher
    let sibling = reader.sibling(&config).unwrap();
    assert!(Arc::ptr_eq(
        reader.incident_watcher().unwrap(),
        sibling.incident_watcher().unwrap()
    ));
    let r = sibling.get_incidents(edge, &mut None);
    assert_eq!((r.start_index, r.end_index), (1, 3));
    assert_eq!(*r.tile.unwrap(), itile);
    assert_eq!(
        *reader
            .get_incident_tile(GraphId::new(g.tile_a.tileid(), 2, 5))
            .unwrap(),
        itile
    );
    // no incident flag in live traffic: nothing
    let r = reader.get_incidents(other, &mut None);
    assert!(r.tile.is_none());
    // incidents disabled
    let plain = GraphReader::new(&common::dir_config(&f.tile_dir)).unwrap();
    assert!(plain.get_incidents(edge, &mut None).tile.is_none());
    assert!(plain.get_incident_tile(g.tile_a).is_none());
}

#[test]
fn incident_watcher_stops_with_its_reader() {
    let dir = scratch();
    let config = common::config(
        json!({"incident_dir": dir.path().to_str().unwrap(), "incident_max_loading_latency": 3600}),
    );
    let watcher = IncidentWatcher::start(&config, HashSet::new()).unwrap();
    let state = watcher.state().clone();
    assert_eq!(Arc::strong_count(&state), 3);
    drop(watcher);
    // the thread wakes from its hour-long sleep and exits, releasing its state
    let start = std::time::Instant::now();
    while Arc::strong_count(&state) > 1 {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "watcher did not stop"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}
