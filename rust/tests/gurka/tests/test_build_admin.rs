//! Port of `test/gurka/test_build_admin.cc`.
//!
//! The admin db is read back through [`mjolnir::admin::open_admin_source`] instead of SQL: the
//! Rust admin builder writes `FlatGeobuf`.
#![allow(clippy::too_many_lines)]

use std::collections::{BTreeSet, HashMap};

use baldr::AdminInfo;
use graph_reader::GraphReader;
use gurka::detail::{build_pbf, map_to_coordinates_default};
use gurka::{Map, Relation, RelationMember, find_edge, find_node, way_member};
use mjolnir::admin::{Aabb, open_admin_source};

fn boundary(members: &[(&str, &str)], admin_level: &str, name: &str) -> Relation {
    Relation {
        members: members
            .iter()
            .map(|(m, role)| RelationMember::new(way_member, m, role))
            .collect(),
        tags: gurka::tags! {
            "type" => "boundary",
            "boundary" => "administrative",
            "admin_level" => admin_level,
            "name" => name,
        },
    }
}

// GetAdminInfo() requires a sqlite db handle and tiles. This creates a mock
// graph with two states part of the same country - with a highway between them.
fn build_pbf_map(workdir: &str) -> Map {
    let ascii_map = r"
        A-------B-------C-------I-------J
        |       |       |   W   |       |
        |       |       |   |   |       |
        |   G---|---H---|---X---|---Y   |
        |       |       |   |   |       |
        |       |       |   Z   |       |
        F-------E-------D-------L-------K



        M-------N-------O           d
        |    S-----T    |           |
        |    |     |    |           |
        |  a-|--b--|-c  |           |
        |    |     |    |           |
        |    U-----V    |           |
        Q-------R-------P           e-----f

        g----h----i
         \       /
          \     /
           \   /
            \ /
             j


        k-------------l
        |             |
        |   o     q   |
        |   |\   /|   |
        |   |0\ /1|   |
        |   || p ||   |
        |   |2/ \3|   |
        |   |/   \|   |
        |   s     r   |
        |             |
        n-------------m
  ";

    // To define an administrative boundary, the nodes must form a closed polygon.
    let ways = gurka::ways! {
        "AB" => {},
        "AF" => {},
        "EF" => {},
        "EB" => {},
        "BCDE" => {},
        "CIJKLDC" => {},
        "CILDC" => {},
        "IJKLI" => {},
        "MNOPRQM" => {},
        "STVUS" => {},
        "de" => {}, // not a closed ring
        "ef" => {}, // not a closed ring
        "gh" => {}, // not a closed ring
        "hi" => {}, // not a closed ring
        "ij" => {}, // not a closed ring
        "klmnk" => {},
        "opqrpso" => {},
        "opso" => {},
        "GH" => {"highway" => "primary"},
        "HX" => {"highway" => "primary"},
        "XY" => {"highway" => "primary"},
        "WX" => {"highway" => "primary"},
        "XZ" => {"highway" => "primary"},
        "ab" => {"highway" => "primary"},
        "bc" => {"highway" => "primary"},
        "02" => {"highway" => "primary"},
        "13" => {"highway" => "primary"},
    };

    // X lives in Japan which allows named intersections - and is named.
    // gurka automatically names the nodes by their name in the ascii map
    // if you want to make sure there is no name you need to send empty string
    let nodes = gurka::nodes! {
        "X" => {"junction" => "named", "name" => "namae wa nan desu ka"},
        "Y" => {"junction" => "yes", "name" => ""},
    };

    let relations = vec![
        boundary(
            &[
                ("AB", "outer"),
                ("EB", "outer"),
                ("EF", "outer"),
                ("AF", "outer"),
            ],
            "4",
            "Colorado",
        ),
        boundary(&[("BCDE", "outer"), ("EB", "outer")], "4", "Utah"),
        boundary(
            &[
                ("AB", "outer"),
                ("BCDE", "outer"),
                ("EF", "outer"),
                ("AF", "outer"),
            ],
            "2",
            "USA",
        ),
        boundary(&[("CILDC", "outer")], "4", "Hyogo"),
        boundary(&[("IJKLI", "outer")], "4", "Kyoto"),
        boundary(&[("CIJKLDC", "outer")], "2", "Japan"),
        // austrian enclave, wound wrong
        boundary(&[("MNOPRQM", "outer"), ("STVUS", "inner")], "2", "Germany"),
        boundary(&[("STVUS", "outer")], "2", "Austria"),
        boundary(&[("de", "outer"), ("ef", "outer")], "2", "Mexico"),
        // way jg is missing from extract
        boundary(
            &[
                ("gh", "outer"),
                ("hi", "outer"),
                ("ij", "outer"),
                ("jg", "outer"),
            ],
            "2",
            "Madagasgar",
        ),
        boundary(
            &[("klmnk", "outer"), ("opqrpso", "inner")],
            "2",
            "Netherlands",
        ),
        boundary(&[("opso", "outer")], "2", "Belgium"),
    ];

    let gridsize = 100_000.0;
    let node_layout = map_to_coordinates_default(ascii_map, gridsize);

    let pbf_filename = format!("{workdir}/map.pbf");
    build_pbf(
        &node_layout,
        &ways,
        &nodes,
        &relations,
        &pbf_filename,
        false,
    )
    .unwrap();

    Map {
        config: config::Config::from_value(serde_json::json!({})).unwrap(),
        nodes: node_layout,
        node_osm_ids: HashMap::new(),
        way_osm_ids: HashMap::new(),
    }
}

/// `GetAdminData`: the country (level 2) and state (level 4) names of the admin db.
fn get_admin_data(dbname: &str, countries: &mut BTreeSet<String>, states: &mut BTreeSet<String>) {
    countries.clear();
    states.clear();

    let source = open_admin_source(std::path::Path::new(dbname)).expect("admin db opens");
    let admins = source
        .admins_in_bbox(&Aabb::new(-180.0, -90.0, 180.0, 90.0))
        .unwrap();
    for a in &admins {
        let admin_level = a.attributes.admin_level;
        assert!(admin_level == 4 || admin_level == 2);
        let name = a.attributes.name.clone().unwrap_or_default();
        assert_ne!(name, "");
        if admin_level == 4 {
            states.insert(name);
        } else {
            countries.insert(name);
        }
    }
}

fn node_admin(reader: &GraphReader, node_id: baldr::GraphId) -> (baldr::NodeInfo, AdminInfo) {
    let tile = reader.get_graph_tile(node_id).unwrap();
    let node = *tile.node(node_id.id() as usize).unwrap();
    let admin = tile.admininfo(node.admin_index() as usize).unwrap();
    (node, admin)
}

#[test]
fn admin_test_test_build_admin_from_pbf() {
    //======================================================================
    // part I: create a mock graph, build a pbf from it, build a sqlite
    // from that pbf, read a few bits from the sqlite to prove its there
    // and has the things we'd expect.
    //======================================================================

    let workdir = test_utils::resolve("test/data/admin");
    if !std::path::Path::new(&workdir).exists() {
        std::fs::create_dir_all(&workdir).unwrap();
    }

    let mut admin_map = build_pbf_map(&workdir);

    let pt = &mut admin_map.config;
    pt.put("mjolnir.concurrency", "1").unwrap();
    pt.put("mjolnir.id_table_size", "1000").unwrap();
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
    let mut countries = BTreeSet::new();
    let mut states = BTreeSet::new();
    get_admin_data(&dbname, &mut countries, &mut states);

    let exp_countries: BTreeSet<String> = [
        "Austria",
        "Germany",
        "Japan",
        "USA",
        "Netherlands",
        "Belgium",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(countries, exp_countries);

    let exp_states: BTreeSet<String> = ["Colorado", "Hyogo", "Kyoto", "Utah"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(states, exp_states);

    //======================================================================
    // part II: build the tile data. Query/assert things about the highway
    // nodes that span the two countries.
    //======================================================================
    mjolnir::build_tile_set::build_tile_set(
        &admin_map.config,
        &input_files,
        gurka::BuildStage::Initialize,
        gurka::BuildStage::Validate,
    )
    .unwrap();

    let graph_reader = GraphReader::new(&admin_map.config.get_child("mjolnir").unwrap()).unwrap();

    //----------------------------
    // Get/assert info on G & H
    //----------------------------
    let (_, gh_edge, _, hg_edge) = find_edge(&graph_reader, &admin_map.nodes, "GH", "H");
    assert!(gh_edge.is_some());
    assert!(hg_edge.is_some());

    // H is the end node of edge GH
    {
        let (h_node, h_admin) = node_admin(&graph_reader, gh_edge.as_ref().unwrap().endnode());
        assert!(h_node.drive_on_right());
        assert!(!h_node.named_intersection());
        assert_eq!(h_admin.state_text(), "Utah");
        assert_eq!(h_admin.country_text(), "USA");
    }

    // G is the end node of edge HG
    {
        let (g_node, g_admin) = node_admin(&graph_reader, hg_edge.as_ref().unwrap().endnode());
        assert!(g_node.drive_on_right());
        assert!(!g_node.named_intersection());
        assert_eq!(g_admin.state_text(), "Colorado");
        assert_eq!(g_admin.country_text(), "USA");
    }

    //----------------------------
    // Get/assert info on X & Y
    //----------------------------
    let (_, xy_edge, _, yx_edge) = find_edge(&graph_reader, &admin_map.nodes, "XY", "Y");
    assert!(xy_edge.is_some());
    assert!(yx_edge.is_some());

    // Y is the end node of edge XY
    {
        let (y_node, y_admin) = node_admin(&graph_reader, xy_edge.as_ref().unwrap().endnode());
        assert!(!y_node.drive_on_right());
        assert!(!y_node.named_intersection());
        assert_eq!(y_admin.state_text(), "Kyoto");
        assert_eq!(y_admin.country_text(), "Japan");
    }

    // X is the end node of edge YX
    {
        let x_node_id = yx_edge.as_ref().unwrap().endnode();
        let (x_node, x_admin) = node_admin(&graph_reader, x_node_id);
        assert!(!x_node.drive_on_right());
        assert!(x_node.named_intersection());
        let x_tile = graph_reader.get_graph_tile(x_node_id).unwrap();
        let signs = x_tile
            .get_signs(
                x_node_id.id(),
                &mut baldr::graph_tile::LinguisticMap::new(),
                true,
            )
            .unwrap();
        assert_eq!(signs[0].text(), "namae wa nan desu ka");
        assert_eq!(x_admin.state_text(), "Hyogo");
        assert_eq!(x_admin.country_text(), "Japan");
    }

    let check_node = |name: &str, drive_on_right: bool, state: &str, country: &str| {
        let id = find_node(&graph_reader, &admin_map.nodes, name);
        assert!(id.is_valid(), "{name}");
        let (node, admin) = node_admin(&graph_reader, id);
        assert_eq!(node.drive_on_right(), drive_on_right, "{name}");
        assert!(!node.named_intersection(), "{name}");
        assert_eq!(admin.state_text(), state, "{name}");
        assert_eq!(admin.country_text(), country, "{name}");
    };

    // check a and c are in Germany
    check_node("a", true, "", "Germany");
    check_node("c", true, "", "Germany");

    // b is in an austrian enclave
    check_node("b", true, "", "Austria");

    // 0 is in a belgian enclave
    check_node("0", true, "", "Belgium");

    // 1 is orphaned in an enclave of the netherlands with no admin coverage
    check_node("1", false, "None", "None");
}
