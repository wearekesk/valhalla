//! Port of `test/gurka/test_64bit_wayid.cc`.

use std::collections::BTreeMap;

use graph_reader::GraphReader;
use gurka::detail::{map_to_coordinates, map_to_coordinates_default};
use gurka::{Relation, RelationMember, buildtiles_with, node_member, way_member};
use midgard::pointll::PointLL;

/// Every non-shortcut edge's way id must be one of `osm_way_ids` (a multiset), using all of them.
fn find_ids(reader: &GraphReader, mut osm_way_ids: BTreeMap<u64, usize>) {
    for tile_id in reader.get_tile_set() {
        let tile = reader.get_graph_tile(tile_id).unwrap();
        for edge in tile.directed_edges() {
            // we should find every way id in the tile set, unless it's a shortcut, no way id there
            if edge.is_shortcut() {
                continue;
            }
            let id = tile.edgeinfo(edge).unwrap().wayid();
            let count = osm_way_ids
                .get_mut(&id)
                .unwrap_or_else(|| panic!(" couldnt find {id}"));
            *count -= 1;
            if *count == 0 {
                osm_way_ids.remove(&id);
            }
        }
    }
    // and because we found them all there should be none left
    assert!(
        osm_way_ids.is_empty(),
        " some expected osm way ids were not found: {osm_way_ids:?}"
    );
}

#[test]
fn way_ids_way_ids() {
    // build a very simple graph
    let ascii_map = "ABCDFGHIJKLMNOPQRSTUVWXYZ";
    let mut ways = gurka::Ways::new();
    let mut node = 0;
    let mut osm_way_ids: BTreeMap<u64, usize> = BTreeMap::new();
    for highway in ["motorway", "secondary", "residential"] {
        for i in 0..8u64 {
            // compute way name and id
            let name = &ascii_map[node..node + 2];
            node += 1;
            let osm_id = (1u64 << (i * 8)) + u64::from(highway.as_bytes()[0]);
            // we'll see the ids twice, one for each direction of the edge
            *osm_way_ids.entry(osm_id).or_default() += 2;
            // add the way
            ways.insert(
                name.to_owned(),
                gurka::tags! {"highway" => highway, "osm_id" => osm_id},
            );
        }
    }
    assert_eq!(osm_way_ids.values().sum::<usize>(), 48);
    let layout = map_to_coordinates(ascii_map, 100.0, PointLL::new(0.1, 0.1));
    let map = buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &Vec::new(),
        "test/data/gurka_64bit_wayid",
        [("mjolnir.timezone", "/path/to/timezone.sqlite")],
    );

    // need to access the tiles
    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    find_ids(&reader, osm_way_ids);
}

#[test]
fn way_ids_way_ids1() {
    let ascii_map = r"
    A---1B----C
    |    |
    D----E----F
    |
    G----H---2I";

    let ids = ["121", "122", "123", "124", "6472927700900931484", "125"];
    let ways = gurka::ways! {
        "AB" => {"highway" => "primary", "osm_id" => ids[0]},
        "BC" => {"highway" => "primary", "osm_id" => ids[1]},
        "DEF" => {"highway" => "primary", "osm_id" => ids[2]},
        "GHI" => {"highway" => "primary", "osm_id" => ids[3]},
        "ADG" => {"highway" => "primary", "osm_id" => ids[4]},
        "BE" => {"highway" => "primary", "osm_id" => ids[5]},
    };
    // keep one for each directed edge
    let mut osm_way_ids: BTreeMap<u64, usize> = BTreeMap::new();
    for (i, id) in ids.iter().enumerate() {
        let id: u64 = id.parse().unwrap();
        *osm_way_ids.entry(id).or_default() += 2;
        // these are ways that become 2 edges
        if i == 2 || i == 4 {
            *osm_way_ids.entry(id).or_default() += 2;
        }
    }

    let relations = vec![
        Relation {
            members: vec![
                RelationMember::new(way_member, "BC", "from"),
                RelationMember::new(way_member, "BE", "to"),
                RelationMember::new(node_member, "B", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "no_left_turn"},
        },
        Relation {
            members: vec![
                RelationMember::new(way_member, "GHI", "from"),
                RelationMember::new(way_member, "AB", "to"),
                RelationMember::new(way_member, "ADG", "via"),
            ],
            tags: gurka::tags! {"type" => "restriction", "restriction" => "no_entry"},
        },
    ];

    let layout = map_to_coordinates_default(ascii_map, 100.0);
    let map = buildtiles_with(
        &layout,
        &ways,
        &gurka::Nodes::new(),
        &relations,
        "test/data/gurka_64bit_wayid1",
        [("mjolnir.hierarchy", "false"), ("mjolnir.concurrency", "1")],
    );

    // need to access the tiles
    let reader = GraphReader::new(&map.config.get_child("mjolnir").unwrap()).unwrap();
    find_ids(&reader, osm_way_ids);
}
