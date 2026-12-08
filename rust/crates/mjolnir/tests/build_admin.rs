//! Port of part I of `test/gurka/test_build_admin.cc` (`AdminTest.TestBuildAdminFromPBF`): the
//! admin database built from a mock PBF has the expected countries and states. Part II needs the
//! full tile build; here the same per-node expectations are checked against the admin polygons
//! read back through [`mjolnir::admin::open_admin_source`].

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::doc_markdown,
    clippy::needless_lifetimes,
    clippy::struct_field_names
)]

mod common;

use std::collections::{BTreeSet, HashMap};

use common::pbf_writer::{self, Member, MemberType, Node, Relation, Way};
use mjolnir::admin::{Aabb, AdminFeature, multipolygon_intersects_point, open_admin_source};

const ASCII_MAP: &str = r"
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

/// Node name -> (lon, lat): 0.1 degrees per character, rows going south.
fn layout() -> HashMap<char, (f64, f64)> {
    let mut out = HashMap::new();
    for (row, line) in ASCII_MAP.lines().enumerate() {
        for (col, ch) in line.chars().enumerate() {
            if ch.is_ascii_alphanumeric() {
                out.insert(ch, (5.0 + col as f64 * 0.1, 50.0 - row as f64 * 0.1));
            }
        }
    }
    out
}

fn tags(kv: &[(&str, &str)]) -> Vec<(String, String)> {
    kv.iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

fn build_pbf(path: &std::path::Path) -> HashMap<char, (f64, f64)> {
    let layout = layout();
    let node_id = |c: char| i64::from(u32::from(c));
    let mut nodes: Vec<Node> = layout
        .iter()
        .map(|(&c, &(lon, lat))| Node {
            id: node_id(c),
            lon,
            lat,
            tags: match c {
                'X' => tags(&[("junction", "named"), ("name", "namae wa nan desu ka")]),
                'Y' => tags(&[("junction", "yes"), ("name", "")]),
                _ => vec![],
            },
        })
        .collect();
    nodes.sort_by_key(|n| n.id);

    let highway = tags(&[("highway", "primary")]);
    let way_defs: Vec<(&str, Vec<(String, String)>)> = vec![
        ("AB", vec![]),
        ("AF", vec![]),
        ("EF", vec![]),
        ("EB", vec![]),
        ("BCDE", vec![]),
        ("CIJKLDC", vec![]),
        ("CILDC", vec![]),
        ("IJKLI", vec![]),
        ("MNOPRQM", vec![]),
        ("STVUS", vec![]),
        ("de", vec![]),
        ("ef", vec![]),
        ("gh", vec![]),
        ("hi", vec![]),
        ("ij", vec![]),
        ("klmnk", vec![]),
        ("opqrpso", vec![]),
        ("opso", vec![]),
        ("GH", highway.clone()),
        ("HX", highway.clone()),
        ("XY", highway.clone()),
        ("WX", highway.clone()),
        ("XZ", highway.clone()),
        ("ab", highway.clone()),
        ("bc", highway.clone()),
        ("02", highway.clone()),
        ("13", highway),
    ];
    let mut way_ids: HashMap<&str, i64> = HashMap::new();
    let mut ways = Vec::new();
    for (i, (name, t)) in way_defs.into_iter().enumerate() {
        let id = 100 + i as i64;
        way_ids.insert(name, id);
        ways.push(Way {
            id,
            nodes: name.chars().map(node_id).collect(),
            tags: t,
        });
    }
    // a member that is missing from the extract
    way_ids.insert("jg", 9999);

    let boundary = |level: &str, name: &str| {
        tags(&[
            ("type", "boundary"),
            ("boundary", "administrative"),
            ("admin_level", level),
            ("name", name),
        ])
    };
    let rel_defs: Vec<(Vec<(&str, &str)>, Vec<(String, String)>)> = vec![
        (
            vec![
                ("AB", "outer"),
                ("EB", "outer"),
                ("EF", "outer"),
                ("AF", "outer"),
            ],
            boundary("4", "Colorado"),
        ),
        (
            vec![("BCDE", "outer"), ("EB", "outer")],
            boundary("4", "Utah"),
        ),
        (
            vec![
                ("AB", "outer"),
                ("BCDE", "outer"),
                ("EF", "outer"),
                ("AF", "outer"),
            ],
            boundary("2", "USA"),
        ),
        (vec![("CILDC", "outer")], boundary("4", "Hyogo")),
        (vec![("IJKLI", "outer")], boundary("4", "Kyoto")),
        (vec![("CIJKLDC", "outer")], boundary("2", "Japan")),
        (
            // austrian enclave, wound wrong
            vec![("MNOPRQM", "outer"), ("STVUS", "inner")],
            boundary("2", "Germany"),
        ),
        (vec![("STVUS", "outer")], boundary("2", "Austria")),
        (
            vec![("de", "outer"), ("ef", "outer")],
            boundary("2", "Mexico"),
        ),
        (
            vec![
                ("gh", "outer"),
                ("hi", "outer"),
                ("ij", "outer"),
                ("jg", "outer"),
            ],
            boundary("2", "Madagasgar"),
        ),
        (
            vec![("klmnk", "outer"), ("opqrpso", "inner")],
            boundary("2", "Netherlands"),
        ),
        (vec![("opso", "outer")], boundary("2", "Belgium")),
    ];
    let relations: Vec<Relation> = rel_defs
        .into_iter()
        .enumerate()
        .map(|(i, (members, t))| Relation {
            id: 1000 + i as i64,
            members: members
                .into_iter()
                .map(|(w, role)| Member {
                    member_type: MemberType::Way,
                    id: way_ids[w],
                    role: role.to_string(),
                })
                .collect(),
            tags: t,
        })
        .collect();

    pbf_writer::write(path, &nodes, &ways, &relations);
    layout
}

fn covering<'a>(admins: &'a [AdminFeature], p: (f64, f64)) -> Vec<&'a AdminFeature> {
    admins
        .iter()
        .filter(|a| multipolygon_intersects_point(&a.geometry, geo_types::Coord { x: p.0, y: p.1 }))
        .collect()
}

/// (state, country, drive_on_right of the most specific admin) the way `GetAdminInfo` resolves
/// a node: the state is the level-4 admin, the country its parent (or the level-2 admin).
fn admin_of(admins: &[AdminFeature], p: (f64, f64)) -> (String, String, Option<i64>) {
    let hits = covering(admins, p);
    let state = hits.iter().find(|a| a.attributes.admin_level == 4);
    let country = hits.iter().find(|a| a.attributes.admin_level == 2);
    let name = |a: Option<&&AdminFeature>| {
        a.map_or("None".to_string(), |a| {
            a.attributes.name.clone().unwrap_or_default()
        })
    };
    let dor = state.or(country).and_then(|a| a.attributes.drive_on_right);
    (name(state), name(country), dor)
}

#[test]
fn admin_test_build_admin_from_pbf() {
    let dir = tempfile::tempdir().unwrap();
    let pbf = dir.path().join("map.pbf");
    let layout = build_pbf(&pbf);
    let db = dir.path().join("admin.sqlite");

    let pt = config::Config::from_value(serde_json::json!({
        "concurrency": 1,
        "id_table_size": 1000,
        "tile_dir": dir.path().join("tiles").display().to_string(),
        "admin": db.display().to_string(),
        "timezone": dir.path().join("not_needed.sqlite").display().to_string(),
    }))
    .unwrap();
    let ret =
        mjolnir::adminbuilder::build_admin_from_pbf(&pt, &[pbf.display().to_string()]).unwrap();
    assert!(ret);

    // read the countries/states back from the admin table
    let source = open_admin_source(&db).expect("admin db opens");
    let admins = source
        .admins_in_bbox(&Aabb::new(-180.0, -90.0, 180.0, 90.0))
        .unwrap();
    let mut countries = BTreeSet::new();
    let mut states = BTreeSet::new();
    for a in &admins {
        let level = a.attributes.admin_level;
        assert!(level == 4 || level == 2);
        let name = a.attributes.name.clone().unwrap_or_default();
        assert_ne!(name, "");
        if level == 4 {
            states.insert(name);
        } else {
            countries.insert(name);
        }
    }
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

    // states got their country as parent and inherited drive_on_right from it
    for a in &admins {
        if a.attributes.admin_level == 4 {
            let parent = a.attributes.parent_admin.expect("state has a parent");
            let p = admins
                .iter()
                .find(|x| x.attributes.rowid == parent)
                .unwrap();
            let expected = match a.attributes.name.as_deref() {
                Some("Colorado" | "Utah") => "USA",
                _ => "Japan",
            };
            assert_eq!(p.attributes.name.as_deref(), Some(expected));
            assert_eq!(a.attributes.drive_on_right, p.attributes.drive_on_right);
        }
    }

    // part II's per-node expectations, against the polygons
    let at = |c: char| layout[&c];
    assert_eq!(
        admin_of(&admins, at('H')),
        ("Utah".into(), "USA".into(), Some(1))
    );
    assert_eq!(
        admin_of(&admins, at('G')),
        ("Colorado".into(), "USA".into(), Some(1))
    );
    assert_eq!(
        admin_of(&admins, at('Y')),
        ("Kyoto".into(), "Japan".into(), Some(0))
    );
    // X is on the Hyogo/Kyoto border: Hyogo has the lower rowid
    let (x_state, x_country, x_dor) = admin_of(&admins, at('X'));
    assert_eq!(
        (x_state.as_str(), x_country.as_str(), x_dor),
        ("Hyogo", "Japan", Some(0))
    );
    for c in ['a', 'c'] {
        assert_eq!(
            admin_of(&admins, at(c)),
            ("None".into(), "Germany".into(), Some(1))
        );
    }
    // b is in an austrian enclave
    assert_eq!(
        admin_of(&admins, at('b')),
        ("None".into(), "Austria".into(), Some(1))
    );
    // 0 is in a belgian enclave
    assert_eq!(
        admin_of(&admins, at('0')),
        ("None".into(), "Belgium".into(), Some(1))
    );
    // 1 is orphaned in an enclave of the netherlands with no admin coverage
    assert_eq!(
        admin_of(&admins, at('1')),
        ("None".into(), "None".into(), None)
    );

    // admin_access rows exist for the countries in kCountryAccess that are present
    let access = source.country_access_records().unwrap();
    let names: BTreeSet<i64> = access.iter().map(|r| r.admin_id).collect();
    let expected: BTreeSet<i64> = admins
        .iter()
        .filter(|a| {
            ["Austria", "Netherlands", "Belgium"]
                .contains(&a.attributes.name.as_deref().unwrap_or(""))
        })
        .map(|a| a.attributes.rowid)
        .collect();
    assert_eq!(names, expected);
}
