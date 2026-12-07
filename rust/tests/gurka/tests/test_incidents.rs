//! Port of `test/gurka/test_incidents.cc`.
//!
//! The C++ `test_reader` overrides `GetIncidentTile`; here the incident tiles are written to an
//! `incident_dir` that a fresh reader's incident watcher loads before answering.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines
)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use baldr::{GraphId, GraphTile};
use graph_reader::GraphReader;
use gurka::detail::{build_valhalla_request, map_to_coordinates, to_ll};
use gurka::{Map, Nodes, Relations, buildtiles_with, do_action_waypoints, find_edge_by_nodes};
use loki::mvt::{self, GeomType};
use midgard::pointll::PointLL;
use proto::IncidentsTile;
use proto::incidents_tile::metadata::{Impact, LatLng as MetaLatLng, Type as MetaType};
use proto::incidents_tile::{Location, Metadata};
use proto::options::Action;
use serde_json::Value;

/// Builds the tiles and the live traffic of `tile_dir`.
fn build_map(ascii_map: &str, gridsize: f64, tile_dir: &str) -> Map {
    // connect the ways via the nodes
    let ways = gurka::ways! {
        "AB" => {"highway" => "tertiary", "driving_side" => "left"},
        "BC" => {"highway" => "service", "driving_side" => "left"},
        "DEF" => {"highway" => "primary", "driving_side" => "left"},
        "GHI" => {"highway" => "primary", "driving_side" => "left"},
        "ADG" => {"highway" => "motorway", "driving_side" => "left"},
        "BE" => {"highway" => "secondary", "driving_side" => "left"},
        "EH" => {"highway" => "tertiary", "driving_side" => "left"},
    };

    // generate the lls for the nodes in the map
    let layout = map_to_coordinates(
        ascii_map,
        gridsize,
        PointLL::new(-111.962_238_354, 49.003_392_362),
    );

    // make the tiles
    let admin = format!(
        "{}test/data/language_admin.sqlite",
        test_utils::source_dir()
    );
    let traffic = format!("{}/traffic.tar", test_utils::resolve(tile_dir));
    let map = buildtiles_with(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        tile_dir,
        [
            ("mjolnir.traffic_extract", traffic.as_str()),
            ("mjolnir.admin", admin.as_str()),
        ],
    );

    // stage up some live traffic data
    test_utils::build_live_traffic_data_default(&map.config);
    map
}

fn fixture() -> MutexGuard<'static, Map> {
    static MAP: OnceLock<Mutex<Map>> = OnceLock::new();
    MAP.get_or_init(|| {
        let ascii_map = r"
    A----------0----------B----------1----------C
    |                     |
    |                     |
    |                     |
    2                     |
    |                     |
    |                     |
    |                     |
    D----------4----------E----------5----------F
    |                     |
    |                     z
    |                     |
    6                     7
    |                     |
    |                     |
    |                     |
    G----------8----------H----------9----------I";
        Mutex::new(build_map(ascii_map, 100.0, "test/data/route_incidents"))
    })
    .lock()
    .unwrap_or_else(PoisonError::into_inner)
}

/// For asserting where the incident starts and ends on the route and how long it is.
struct IncidentLocation {
    incident_id: u64,
    leg_index: usize,
    begin_edge_index: usize,
    begin_pct: f64,
    end_edge_index: usize,
    end_pct: f64,
}

const fn loc(
    incident_id: u64,
    leg_index: usize,
    begin_edge_index: usize,
    begin_pct: f64,
    end_edge_index: usize,
    end_pct: f64,
) -> IncidentLocation {
    IncidentLocation {
        incident_id,
        leg_index,
        begin_edge_index,
        begin_pct,
        end_edge_index,
        end_pct,
    }
}

fn assert_near(actual: f64, expected: f64, margin: f64, msg: &str) {
    assert!(
        (actual - expected).abs() <= margin,
        "{msg}: {actual} is not within {margin} of {expected}"
    );
}

fn check_incident_locations(api: &proto::Api, locations: &[IncidentLocation]) {
    let route = &api.trip.as_ref().unwrap().routes[0];

    // for every length we save the distance along the leg a given shape point is
    let mut leg_lengths: Vec<Vec<f64>> = Vec::new();
    let mut incident_count = 0;
    for leg in &route.legs {
        // keep the distances between shape points for this leg
        let shape: Vec<PointLL> = midgard::encoded::decode_default(&leg.shape).unwrap();
        let mut lengths: Vec<f64> = Vec::with_capacity(shape.len());
        for i in 0..shape.len() {
            let l = if i == 0 {
                0.0
            } else {
                shape[i - 1].distance(&shape[i]) + lengths[i - 1]
            };
            lengths.push(l);
        }
        leg_lengths.push(lengths);

        // also check that incidents are in the right order
        let mut last_shape_index = 0;
        for incident in &leg.incidents {
            assert!(
                incident.begin_shape_index >= last_shape_index,
                " leg incidents were out of order"
            );
            last_shape_index = incident.begin_shape_index;
        }
        incident_count += leg.incidents.len();
    }

    // check all the incidents are in the right place in the route
    for location in locations {
        let leg = &route.legs[location.leg_index];
        // find the incident
        let incident = leg
            .incidents
            .iter()
            .find(|i| i.metadata.as_ref().map_or(0, |m| m.id) == location.incident_id)
            .unwrap_or_else(|| {
                panic!(
                    "Couldn't find incident {} on leg {} on edge {}",
                    location.incident_id, location.leg_index, location.begin_edge_index
                )
            });

        // check that we are on the right edges of the path
        let begin_edge = leg.node[location.begin_edge_index].edge.as_ref().unwrap();
        assert!(
            begin_edge.begin_shape_index <= incident.begin_shape_index
                && incident.begin_shape_index <= begin_edge.end_shape_index,
            "Metadata {} on leg {} on edge {} begins on wrong edge",
            location.incident_id,
            location.leg_index,
            location.begin_edge_index
        );
        let end_edge = leg.node[location.end_edge_index].edge.as_ref().unwrap();
        assert!(
            end_edge.begin_shape_index <= incident.end_shape_index
                && incident.end_shape_index <= end_edge.end_shape_index,
            "Metadata {} on leg {} on edge {} ends on wrong edge",
            location.incident_id,
            location.leg_index,
            location.end_edge_index
        );

        // check that we are on the right shape points
        let lengths = &leg_lengths[location.leg_index];
        let at = |i: u32| lengths[i as usize];
        let begin_edge_length = at(begin_edge.end_shape_index) - at(begin_edge.begin_shape_index);
        let begin_edge_pct =
            (at(incident.begin_shape_index) - at(begin_edge.begin_shape_index)) / begin_edge_length;
        assert_near(
            begin_edge_pct,
            location.begin_pct,
            0.01,
            &format!(
                "Metadata {} on leg {} on edge {} begins at wrong location along the edge",
                location.incident_id, location.leg_index, location.begin_edge_index
            ),
        );

        let end_edge_length = at(end_edge.end_shape_index) - at(end_edge.begin_shape_index);
        let end_edge_pct =
            (at(incident.end_shape_index) - at(end_edge.begin_shape_index)) / end_edge_length;
        assert_near(
            end_edge_pct,
            location.end_pct,
            0.1,
            &format!(
                "Metadata {} on leg {} on edge {} ends at wrong location along the edge",
                location.incident_id, location.leg_index, location.end_edge_index
            ),
        );
    }

    assert_eq!(
        incident_count,
        locations.len(),
        "Expected number of incidents does not match actual"
    );
}

fn check_incident_country_code(leg: &proto::TripLeg, expected_country_codes: &[(&str, &str)]) {
    assert_eq!(
        leg.incidents.len(),
        expected_country_codes.len(),
        "Expected number of incidents does not match actual"
    );

    for (i, (incident, (alpha2, alpha3))) in
        leg.incidents.iter().zip(expected_country_codes).enumerate()
    {
        let incident_metadata = incident.metadata.as_ref().unwrap();
        assert_eq!(
            incident_metadata.iso_3166_1_alpha2, *alpha2,
            "Expected iso_3166_1_alpha2 code of incident at index {i} did not match"
        );
        assert_eq!(
            incident_metadata.iso_3166_1_alpha3, *alpha3,
            "Expected iso_3166_1_alpha3 code of incident at index {i} did not match"
        );
    }
}

/// The C++ `test_reader`: incident tiles each test fills in, served by the readers it makes.
struct TestReader {
    mjolnir: config::Config,
    incident_dir: String,
    incidents: HashMap<GraphId, IncidentsTile>,
}

impl TestReader {
    fn add(&mut self, id: GraphId, location: Location, incident_id: u64, description: &str) {
        // Grab the incidents-tile we need to add to
        let incidents_tile = self.incidents.entry(id.tile_base()).or_default();

        // See if we have this incident metadata already
        let metadata_index = incidents_tile
            .metadata
            .iter()
            .position(|m| m.id == incident_id)
            .unwrap_or(incidents_tile.metadata.len());

        // We're not yet tracking this incident, so add it new
        if metadata_index == incidents_tile.metadata.len() {
            incidents_tile.metadata.push(Metadata {
                id: incident_id,
                description: description.to_owned(),
                ..Metadata::default()
            });
        }

        // Finally, add the relation from edge to the incident metadata
        incidents_tile.locations.push(Location {
            metadata_index: metadata_index as u32,
            ..location
        });
    }

    fn sort(&mut self) {
        for tile in self.incidents.values_mut() {
            tile.locations.sort_by(|a, b| {
                (a.edge_index, a.start_offset, a.end_offset, a.metadata_index)
                    .partial_cmp(&(b.edge_index, b.start_offset, b.end_offset, b.metadata_index))
                    .unwrap()
            });
        }
    }

    /// A reader serving the incident tiles as they are now.
    fn reader(&self) -> Arc<GraphReader> {
        let _ = std::fs::remove_dir_all(&self.incident_dir);
        for (tile_id, tile) in &self.incidents {
            let path = format!(
                "{}/{}",
                self.incident_dir,
                GraphTile::file_suffix(*tile_id, ".pbf", None).unwrap()
            );
            std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).unwrap();
            std::fs::write(&path, prost::Message::encode_to_vec(tile)).unwrap();
        }
        std::fs::create_dir_all(&self.incident_dir).unwrap();
        let mut mjolnir = self.mjolnir.clone();
        mjolnir.put("incident_dir", &self.incident_dir).unwrap();
        mjolnir.put("incident_max_loading_latency", &3600).unwrap();
        Arc::new(GraphReader::new(&mjolnir).unwrap())
    }
}

/// Helper factory function.
fn create_incident_location(edge_index: u32, start_offset: f32, end_offset: f32) -> Location {
    Location {
        edge_index,
        start_offset,
        end_offset,
        ..Location::default()
    }
}

/// Used to make a graphreader and mark some edges as having incidents.
fn setup_test(map: &Map, names: &[&str], edge_ids: &mut Vec<GraphId>) -> TestReader {
    let mjolnir = map.config.get_child("mjolnir").unwrap();
    let reader = test_utils::make_clean_graphreader(&mjolnir);

    // modify traffic speed info to say that this edge has an incident
    for name in names {
        let (begin_node, end_node) = name.split_at(1);
        let edge_id = find_edge_by_nodes(&reader, &map.nodes, begin_node, end_node).0;
        test_utils::customize_live_traffic_data(&map.config, |_, header, edge_index, current| {
            if edge_id.tile_base().value == header.tile_id && edge_id.id() == edge_index {
                current.set_has_incidents(true);
            }
        });
        edge_ids.push(edge_id);
    }

    let tile_dir: String = map.config.get("mjolnir.tile_dir").unwrap();
    // prepare for incidents
    TestReader {
        mjolnir,
        incident_dir: format!("{tile_dir}_incidents"),
        incidents: HashMap::new(),
    }
}

const FILTERS: [(&str, &str); 2] = [
    ("/filters/action", "include"),
    ("/filters/attributes/0", "incidents"),
];

fn route(map: &Map, waypoints: &[&str], reader: Arc<GraphReader>) -> proto::Api {
    do_action_waypoints(
        Action::Route,
        map,
        waypoints,
        "auto",
        FILTERS,
        Some(reader),
        None,
        "break",
        None,
    )
}

#[test]
fn incidents_test_simple_cut() {
    let map = fixture();
    // mark the edges with incidents
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);

    // modify the incident tile to have incidents on this edge
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.75),
        1234,
        "",
    );

    // do the route
    let result = route(&map, &["C", "B"], reader.reader());

    // check its right
    check_incident_locations(&result, &[loc(1234, 0, 0, 0.25, 0, 0.75)]);
    // check incident country code
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN")],
    );
}

#[test]
fn incidents_test_whole_edge() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.0, 1.0),
        1234,
        "",
    );

    let result = route(&map, &["C", "B"], reader.reader());

    check_incident_locations(&result, &[loc(1234, 0, 0, 0.0, 0, 1.0)]);
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN")],
    );
}

#[test]
fn incidents_test_left() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.0, 0.5),
        1234,
        "",
    );

    let result = route(&map, &["C", "B"], reader.reader());

    check_incident_locations(&result, &[loc(1234, 0, 0, 0.0, 0, 0.5)]);
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN")],
    );
}

#[test]
fn incidents_test_right() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        1234,
        "",
    );

    let result = route(&map, &["C", "B"], reader.reader());

    check_incident_locations(&result, &[loc(1234, 0, 0, 0.5, 0, 1.0)]);
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN")],
    );
}

#[test]
fn incidents_test_multiedge() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        1234,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 1.0),
        8888,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 0.5),
        5555,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[
            loc(1234, 0, 0, 0.5, 0, 1.0),
            loc(8888, 0, 0, 1.0, 2, 0.0),
            loc(5555, 0, 2, 0.0, 2, 0.5),
        ],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("US", "USA"), ("US", "USA")],
    );
}

#[test]
fn incidents_test_multiincident() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.4),
        123,
        "",
    );
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 0.5),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.75, 0.9),
        789,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[
            loc(123, 0, 0, 0.25, 0, 0.4),
            loc(456, 0, 0, 0.5, 2, 0.5),
            loc(789, 0, 2, 0.75, 2, 0.9),
        ],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("CA", "CAN"), ("US", "USA")],
    );
}

#[test]
fn incidents_test_interleaved() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.75),
        123,
        "",
    );
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 0.5),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.25, 0.9),
        789,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[
            loc(123, 0, 0, 0.25, 0, 0.75),
            loc(456, 0, 0, 0.5, 2, 0.5),
            loc(789, 0, 2, 0.25, 2, 0.9),
        ],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("CA", "CAN"), ("US", "USA")],
    );
}

#[test]
fn incidents_test_collisions() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.5),
        123,
        "",
    );
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 0.5),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.5, 0.9),
        789,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[
            loc(123, 0, 0, 0.25, 0, 0.5),
            loc(456, 0, 0, 0.5, 2, 0.5),
            loc(789, 0, 2, 0.5, 2, 0.9),
        ],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("CA", "CAN"), ("US", "USA")],
    );
}

#[test]
fn incidents_test_full_overlap() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        123,
        "",
    );
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        456,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[loc(123, 0, 0, 0.5, 0, 1.0), loc(456, 0, 0, 0.5, 0, 1.0)],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("CA", "CAN")],
    );
}

#[test]
fn incidents_test_multileg() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.75),
        123,
        "",
    );
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 1.0),
        456,
        "",
    );

    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 1.0),
        789,
        "",
    );

    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 0.5),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 0.9),
        789,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "B", "E", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[
            loc(123, 0, 0, 0.25, 0, 0.75),
            loc(456, 0, 0, 0.5, 0, 1.0),
            loc(456, 1, 0, 0.0, 0, 1.0),
            loc(789, 1, 0, 0.0, 0, 1.0),
            loc(456, 2, 0, 0.0, 0, 0.5),
            loc(789, 2, 0, 0.0, 0, 0.9),
        ],
    );
    // check incident country code for different legs
    let legs = &result.trip.as_ref().unwrap().routes[0].legs;
    check_incident_country_code(&legs[0], &[("CA", "CAN"), ("CA", "CAN")]);
    check_incident_country_code(&legs[1], &[("US", "USA"), ("US", "USA")]);
    check_incident_country_code(&legs[2], &[("US", "USA"), ("US", "USA")]);
}

#[test]
fn incidents_test_clipped() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH", "HI"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.75),
        123,
        "",
    );
    reader.add(
        edge_ids[3],
        create_incident_location(edge_ids[3].id(), 0.25, 0.75),
        456,
        "",
    );
    reader.sort();

    let result = route(&map, &["1", "9"], reader.reader());
    gurka::assert::raw::expect_path(&result, &["BC", "BE", "EH", "GHI"], "");

    check_incident_locations(
        &result,
        &[loc(123, 0, 0, 0.0, 0, 0.5), loc(456, 0, 3, 0.5, 3, 1.0)],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("US", "USA")],
    );
}

#[test]
fn incidents_test_missed() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH", "HI"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.1, 0.2),
        123,
        "",
    );
    reader.add(
        edge_ids[3],
        create_incident_location(edge_ids[3].id(), 0.6, 0.7),
        456,
        "",
    );
    reader.sort();

    let result = route(&map, &["1", "9"], reader.reader());

    check_incident_locations(&result, &[]);
}

#[test]
fn incidents_test_simple_point() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.25),
        123,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "B"], reader.reader());

    check_incident_locations(&result, &[loc(123, 0, 0, 0.25, 0, 0.25)]);
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN")],
    );
}

#[test]
fn incidents_test_left_point() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.0, 0.0),
        123,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(&result, &[loc(123, 0, 0, 0.0, 0, 0.0)]);
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN")],
    );
}

#[test]
fn incidents_test_right_point() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 1.0, 1.0),
        123,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "B"], reader.reader());

    check_incident_locations(&result, &[loc(123, 0, 0, 1.0, 0, 1.0)]);
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN")],
    );
}

#[test]
fn incidents_test_multipoint() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 0.5),
        123,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 0.0),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.2, 0.2),
        789,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[
            loc(123, 0, 0, 0.5, 0, 0.5),
            loc(456, 0, 1, 0.0, 1, 0.0),
            loc(789, 0, 2, 0.2, 2, 0.2),
        ],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("US", "USA"), ("US", "USA")],
    );
}

#[test]
fn incidents_test_point_collisions() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 0.5),
        123,
        "",
    );
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.5, 0.5),
        456,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 1.0, 1.0),
        789,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 1.0, 1.0),
        987,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.9, 0.9),
        654,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.9, 0.9),
        321,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[
            loc(123, 0, 0, 0.5, 0, 0.5),
            loc(456, 0, 0, 0.5, 0, 0.5),
            loc(789, 0, 1, 1.0, 1, 1.0),
            loc(987, 0, 1, 1.0, 1, 1.0),
            loc(654, 0, 2, 0.9, 2, 0.9),
            loc(321, 0, 2, 0.9, 2, 0.9),
        ],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[
            ("CA", "CAN"),
            ("CA", "CAN"),
            ("US", "USA"),
            ("US", "USA"),
            ("US", "USA"),
            ("US", "USA"),
        ],
    );
}

#[test]
fn incidents_test_point_shared() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH"], &mut edge_ids);

    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 1.0, 1.0),
        123,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 0.0),
        123,
        "",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 1.0, 1.0),
        456,
        "",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 0.0),
        456,
        "",
    );
    reader.sort();

    let result = route(&map, &["C", "H"], reader.reader());

    check_incident_locations(
        &result,
        &[loc(123, 0, 0, 1.0, 0, 1.0), loc(456, 0, 1, 1.0, 1, 1.0)],
    );
    check_incident_country_code(
        &result.trip.as_ref().unwrap().routes[0].legs[0],
        &[("CA", "CAN"), ("US", "USA")],
    );
}

#[test]
fn incidents_test_armageddon() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB", "BE", "EH", "HI"], &mut edge_ids);
    let e = edge_ids.clone();

    reader.add(
        e[0],
        create_incident_location(e[0].id(), 0.25, 0.75),
        123,
        "",
    );
    reader.add(e[0], create_incident_location(e[0].id(), 0.5, 1.0), 456, "");
    reader.add(e[0], create_incident_location(e[0].id(), 0.5, 0.5), 987, "");
    reader.add(e[0], create_incident_location(e[0].id(), 1.0, 1.0), 666, "");

    reader.add(e[1], create_incident_location(e[1].id(), 0.0, 0.0), 666, "");
    reader.add(e[1], create_incident_location(e[1].id(), 0.0, 1.0), 456, "");
    reader.add(e[1], create_incident_location(e[1].id(), 0.0, 1.0), 789, "");
    reader.add(e[1], create_incident_location(e[1].id(), 0.6, 0.6), 321, "");

    reader.add(e[2], create_incident_location(e[2].id(), 0.0, 0.5), 456, "");
    reader.add(e[2], create_incident_location(e[2].id(), 0.0, 0.6), 789, "");
    reader.add(e[2], create_incident_location(e[2].id(), 0.65, 0.65), 0, "");
    reader.add(e[2], create_incident_location(e[2].id(), 0.69, 0.69), 1, "");
    reader.add(e[2], create_incident_location(e[2].id(), 0.7, 1.0), 2, "");
    reader.add(e[2], create_incident_location(e[2].id(), 0.8, 1.0), 3, "");

    reader.add(e[3], create_incident_location(e[3].id(), 0.0, 0.1), 2, "");
    reader.add(e[3], create_incident_location(e[3].id(), 0.0, 0.7), 3, "");

    // out of bounds
    reader.add(e[0], create_incident_location(e[0].id(), 0.3, 0.3), 654, "");
    reader.add(e[0], create_incident_location(e[0].id(), 0.25, 0.25), 4, "");
    reader.add(e[0], create_incident_location(e[0].id(), 0.1, 0.3), 5, "");
    reader.add(e[3], create_incident_location(e[3].id(), 0.9, 0.9), 6, "");
    reader.add(e[3], create_incident_location(e[3].id(), 0.6, 0.95), 7, "");

    reader.sort();

    let result = route(&map, &["1", "B", "E", "9"], reader.reader());

    check_incident_locations(
        &result,
        &[
            // first edge is only half the edge because we start in the
            // middle of it
            loc(123, 0, 0, 0.0, 0, 0.5),
            loc(456, 0, 0, 0.0, 0, 1.0),
            loc(987, 0, 0, 0.0, 0, 0.0),
            loc(666, 0, 0, 1.0, 0, 1.0),
            loc(666, 1, 0, 0.0, 0, 0.0),
            loc(456, 1, 0, 0.0, 0, 1.0),
            loc(789, 1, 0, 0.0, 0, 1.0),
            loc(321, 1, 0, 0.6, 0, 0.6),
            loc(456, 2, 0, 0.0, 0, 0.5),
            loc(789, 2, 0, 0.0, 0, 0.6),
            loc(0, 2, 0, 0.65, 0, 0.65),
            loc(1, 2, 0, 0.69, 0, 0.69),
            loc(2, 2, 0, 0.7, 1, 0.2),
            loc(3, 2, 0, 0.8, 1, 1.0),
        ],
    );
}

#[test]
fn incidents_test_locate_matches_route_serialization() {
    let map = fixture();
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["CB"], &mut edge_ids);
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.25, 0.75),
        1234,
        "",
    );

    // copies the only incident of the route or of the located edges
    let route_incident = |reader: &TestReader| -> Value {
        let mut json = String::new();
        do_action_waypoints(
            Action::Route,
            &map,
            &["C", "B"],
            "auto",
            [
                ("/format", "osrm"),
                ("/filters/action", "include"),
                ("/filters/attributes/0", "incidents"),
            ],
            Some(reader.reader()),
            Some(&mut json),
            "break",
            None,
        );
        let doc: Value = serde_json::from_str(&json).unwrap();
        let incidents = doc["routes"][0]["legs"][0]["incidents"].as_array().unwrap();
        assert_eq!(incidents.len(), 1, "{json}");
        incidents[0].clone()
    };
    let locate_incident = |reader: &TestReader| -> Value {
        let mut json = String::new();
        do_action_waypoints(
            Action::Locate,
            &map,
            &["1"],
            "auto",
            [("/verbose", "1")],
            Some(reader.reader()),
            Some(&mut json),
            "break",
            None,
        );
        let doc: Value = serde_json::from_str(&json).unwrap();
        let mut found = 0;
        let mut incident = Value::Null;
        for edge in doc[0]["edges"].as_array().unwrap() {
            if let Some(incidents) = edge.get("incidents") {
                let incidents = incidents.as_array().unwrap();
                assert_eq!(incidents.len(), 1, "{json}");
                incident = incidents[0].clone();
                found += 1;
            }
        }
        assert_eq!(found, 1, "{json}");
        incident
    };

    // only the id is set: unset fields are left out
    let locate = locate_incident(&reader);
    let keys: BTreeSet<String> = locate.as_object().unwrap().keys().cloned().collect();
    assert_eq!(
        keys,
        ["id", "type", "lanes_blocked"]
            .map(String::from)
            .into_iter()
            .collect::<BTreeSet<_>>()
    );

    {
        let meta = &mut reader
            .incidents
            .get_mut(&edge_ids[0].tile_base())
            .unwrap()
            .metadata[0];
        meta.set_type(MetaType::Accident);
        meta.set_impact(Impact::Major);
        meta.description = "fender bender".into();
        meta.long_description = "two cars, right lane".into();
        meta.sub_type = "collision".into();
        meta.sub_type_description = "rear end".into();
        meta.creation_time = 1_600_000_000;
        meta.start_time = 1_600_000_000;
        meta.end_time = 1_600_003_600;
        meta.num_lanes_blocked = 1;
        meta.length = 120;
        meta.clear_lanes = "left lane open".into();
        meta.road_closed = true;
        meta.alertc_codes.push(201);
        meta.lanes_blocked.push("right".into());
        meta.congestion.get_or_insert_with(Default::default).value = 42;
        let display_ll = meta.display_ll.get_or_insert_with(MetaLatLng::default);
        display_ll.has_lat = Some(proto::incidents_tile::metadata::lat_lng::HasLat::Lat(49.0));
        display_ll.has_lng = Some(proto::incidents_tile::metadata::lat_lng::HasLng::Lng(
            -111.9,
        ));
    }

    let mut route = route_incident(&reader);
    let locate = locate_incident(&reader);
    assert_eq!(locate["id"].as_str().unwrap(), "1234");
    assert_eq!(
        locate["start_time"].as_str().unwrap(),
        "2020-09-13T12:26:40Z"
    );

    // only the route knows where along its shape the incident is and which country it is in
    for key in [
        "geometry_index_start",
        "geometry_index_end",
        "iso_3166_1_alpha2",
        "iso_3166_1_alpha3",
    ] {
        let route = route.as_object_mut().unwrap();
        assert!(route.contains_key(key), "{key}");
        route.shift_remove(key);
    }
    assert_eq!(locate, route, "locate: {locate}\nroute:  {route}");
}

#[test]
fn standalone_vector_tiles() {
    let ascii_map = r"
    A----------0----------B----------1----------C
    |                     |
    |                     |
    |                     |
    2                     3
    |                     |
    |                     |
    |                     |
    D----------4----------E----------5----------F
    |                     |
    |                     |
    |                     |
    6                     7
    |                     |
    |                     |
    |                     |
    G----------8----------H----------9----------I";
    let map = build_map(ascii_map, 50.0, "test/data/incidents_mvt");

    // mark the edges with incidents
    let mut edge_ids = Vec::new();
    let mut reader = setup_test(&map, &["AB", "BE", "DE", "AD"], &mut edge_ids);
    eprintln!("Doone!");

    // modify the incident tile to have incidents on this edge
    reader.add(
        edge_ids[0],
        create_incident_location(edge_ids[0].id(), 0.0, 0.0),
        123,
        "snow storm",
    );
    reader.add(
        edge_ids[1],
        create_incident_location(edge_ids[1].id(), 0.0, 0.7),
        666,
        "scorching heat",
    );
    reader.add(
        edge_ids[2],
        create_incident_location(edge_ids[2].id(), 0.0, 1.0),
        456,
        "raining frogs",
    );
    reader.add(
        edge_ids[3],
        create_incident_location(edge_ids[3].id(), 0.0, 0.0),
        2,
        "locusts",
    );
    reader.sort();

    let description_map: HashSet<&str> =
        ["snow storm", "scorching heat", "raining frogs", "locusts"].into();

    {
        let tile_data = render_tile(&map, "A", 14, reader.reader());
        let tile = mvt::decode(&tile_data).unwrap();

        // and the lines layer
        let incidents_layer = tile.layers.iter().find(|l| l.name == "incidents");
        assert!(incidents_layer.is_some());
        let incidents_layer = incidents_layer.unwrap();
        assert_eq!(incidents_layer.features.len(), 6);

        let (mut num_lines, mut num_points) = (0, 0);

        for feat in &incidents_layer.features {
            match feat.r#type() {
                GeomType::Linestring => num_lines += 1,
                GeomType::Point => num_points += 1,
                _ => panic!("Unknown geometry type"),
            }

            assert_eq!(feat.tags.len() / 2, 17);

            let mut found_description = false;
            for kv in feat.tags.chunks(2) {
                if incidents_layer.keys[kv[0] as usize] == "description" {
                    let s = incidents_layer.values[kv[1] as usize]
                        .string_value
                        .clone()
                        .unwrap_or_default();
                    eprintln!(
                        "found {s}{}",
                        if feat.r#type() == GeomType::Point {
                            " p"
                        } else {
                            " l"
                        }
                    );
                    assert!(
                        description_map.contains(s.as_str()),
                        "Unexpected description: {s}"
                    );
                    found_description = true;
                }
            }

            assert!(found_description);
        }

        assert_eq!(num_lines, 3);
        assert_eq!(num_points, 3);
    }
}

/// `gurka::do_action(Options::tile, map, center, zoom, ...)` keeping the binary body.
fn render_tile(map: &Map, center: &str, zoom: u32, reader: Arc<GraphReader>) -> Vec<u8> {
    let c = to_ll(&map.nodes, center);
    let n = 2f64.powi(zoom as i32);
    let x = ((c.lng() + 180.0) / 360.0 * n) as u32;
    let y = ((1.0
        - (c.lat() * midgard::constants::K_PI_DOUBLE / 180.0)
            .tan()
            .asinh()
            / midgard::constants::K_PI_DOUBLE)
        / 2.0
        * n) as u32;
    let opts = [
        ("/tile/x".to_owned(), x.to_string()),
        ("/tile/y".to_owned(), y.to_string()),
        ("/tile/z".to_owned(), zoom.to_string()),
    ];
    let request = build_valhalla_request(&[], &[], "auto", opts, "break");
    let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
    actor.tile(&request, None, None).unwrap()
}
