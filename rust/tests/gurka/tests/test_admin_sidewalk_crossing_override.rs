//! Port of `test/gurka/test_admin_sidewalk_crossing_override.cc`.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use baldr::{K_BICYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_WHEELCHAIR_ACCESS};
use config::Config;
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates_default};
use gurka::{BuildStage, Map, Nodes, Relation, RelationMember, find_edge, way_member};
use mjolnir::admin::{Aabb, open_admin_source};

// GetAdminInfo() requires a sqlite db handle and tiles. This creates a mock
// graph with two states part of the same country - with a highway between them.
fn build_pbf_map(workdir: &str) -> Map {
    let ascii_map = r"
        A-------B-------C
        |               |
        |  G--------H   |
        |               |
        |  I--------J   |
        |               |
        |  K--------L   |
        |               |
        F-------E-------D
  ";

    // To define an administrative boundary, the nodes must form a closed polygon.
    let ways = gurka::ways! {
        "ABCDEFA" => {},
        "GH" => {"highway" => "footway"},
        "IJ" => {"highway" => "footway", "footway" => "sidewalk"},
        "KL" => {"highway" => "footway", "crossing" => "zebra", "footway" => "crossing"},
    };

    let relations = vec![Relation {
        members: vec![RelationMember::new(way_member, "ABCDEFA", "outer")],
        tags: gurka::tags! {
            "type" => "boundary",
            "boundary" => "administrative",
            "admin_level" => "2",
            "name" => "Belarus",
        },
    }];

    let gridsize = 10.0;
    let node_layout = map_to_coordinates_default(ascii_map, gridsize);

    let pbf_filename = format!("{workdir}/map.pbf");
    build_pbf(
        &node_layout,
        &ways,
        &Nodes::new(),
        &relations,
        &pbf_filename,
        true,
    )
    .unwrap();

    Map {
        config: Config::default(),
        nodes: node_layout,
        node_osm_ids: HashMap::new(),
        way_osm_ids: HashMap::new(),
    }
}

fn get_admin_data(dbname: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut countries = BTreeSet::new();
    let mut states = BTreeSet::new();

    // Load the admin.sqlite table we just created
    let source = open_admin_source(Path::new(dbname)).expect("admin db opens");
    let admins = source
        .admins_in_bbox(&Aabb::new(-180.0, -90.0, 180.0, 90.0))
        .unwrap();

    for a in &admins {
        let admin_level = a.attributes.admin_level;
        assert!(admin_level == 4 || admin_level == 2);

        let name = a.attributes.name.clone().unwrap_or_default();
        assert!(!name.is_empty());

        if admin_level == 4 {
            states.insert(name);
        } else {
            countries.insert(name);
        }
    }
    (countries, states)
}

#[test]
fn admin_test_test_build_admin_from_pbf() {
    //======================================================================
    // part I: create a mock graph, build a pbf from it, build a sqlite
    // from that pbf, read a few bits from the sqlite to prove its there
    // and has the things we'd expect.
    //======================================================================

    // Create test/data/admin/map.pbf
    let workdir = test_utils::resolve("test/data/admin_belarus");

    if !Path::new(&workdir).exists() {
        std::fs::create_dir_all(&workdir).unwrap();
    }

    let mut admin_map = build_pbf_map(&workdir);

    let pt = &mut admin_map.config;
    pt.put("mjolnir.concurrency", &1).unwrap();
    pt.put("mjolnir.id_table_size", &1000).unwrap();
    pt.put("mjolnir.tile_dir", &format!("{workdir}/tiles"))
        .unwrap();
    pt.put("mjolnir.admin", &format!("{workdir}/admin.sqlite"))
        .unwrap();
    pt.put("mjolnir.timezone", &format!("{workdir}/not_needed.sqlite"))
        .unwrap();

    let dbname: String = pt.get("mjolnir.admin").unwrap();

    // Given map.pbf, BuildAdminFromPBF() creates test/data/admin.sqlite.
    let input_files = vec![format!("{workdir}/map.pbf")];
    let ret = mjolnir::adminbuilder::build_admin_from_pbf(
        &pt.get_child("mjolnir").unwrap(),
        &input_files,
    )
    .unwrap();
    assert!(ret);

    // Load the sqlite and read the countries/states from the admin table
    let (countries, states) = get_admin_data(&dbname);

    let exp_countries: BTreeSet<String> = BTreeSet::from(["Belarus".to_owned()]);
    assert_eq!(countries, exp_countries);

    let exp_states: BTreeSet<String> = BTreeSet::new();
    assert_eq!(states, exp_states);

    //======================================================================
    // part II: build the tile data. Query/assert things about the highway
    // nodes that span the two countries.
    //======================================================================
    mjolnir::build_tile_set::build_tile_set(
        &admin_map.config,
        &input_files,
        BuildStage::Initialize,
        BuildStage::Validate,
    )
    .unwrap();

    let graph_reader = GraphReader::new(&admin_map.config.get_child("mjolnir").unwrap()).unwrap();

    let foot_access = u32::from(K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS);
    let check = |way: &str, end: &str| {
        let (_, edge, _, opp) = find_edge(&graph_reader, &admin_map.nodes, way, end);
        assert!(edge.is_some());
        assert!(opp.is_some());
        let (edge, opp) = (edge.unwrap(), opp.unwrap());
        assert_eq!(edge.forwardaccess(), foot_access);
        assert_eq!(edge.reverseaccess(), foot_access);
        assert_eq!(opp.forwardaccess(), foot_access);
        assert_eq!(opp.reverseaccess(), foot_access);
    };

    //----------------------------
    // Get/assert info on G & H
    //----------------------------
    // footway only
    check("GH", "H");

    //----------------------------
    // Get/assert info on I & J
    //----------------------------
    // sidewalk
    check("IJ", "J");

    //----------------------------
    // Get/assert info on K & L
    //----------------------------
    // sidewalk
    check("KL", "L");
}
