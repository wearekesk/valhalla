//! Port of `test/countryaccess.cc`.
#![allow(clippy::unreadable_literal)]
//!
//! The C++ test parses `test/data/amsterdam.osm.pbf`, builds tiles (`GraphBuilder`), checks the
//! default access of some ways in tile 2/820099, runs `GraphEnhancer::Enhance` (which applies
//! `SetCountryAccess` with the Netherlands overrides from `netherlands_admin.sqlite`) and checks
//! the access again. That needs the graph build stages, checked by [`basic`]; the
//! enhancer-side expectations are also reproduced on single edges below.

use baldr::DirectedEdge;
use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_HOV_ACCESS, K_MOPED_ACCESS,
    K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS, K_WHEELCHAIR_ACCESS,
    RoadClass, Use,
};
use mjolnir::countryaccess::{
    AccessTypes, country_access, get_access, process_access, set_country_access,
};
use mjolnir::osmaccess::OSMAccess;

const AUTO: u32 = K_AUTO_ACCESS as u32;
const PED: u32 = K_PEDESTRIAN_ACCESS as u32;
const WHEEL: u32 = K_WHEELCHAIR_ACCESS as u32;
const BIKE: u32 = K_BICYCLE_ACCESS as u32;
const MOPED: u32 = K_MOPED_ACCESS as u32;
const HOV: u32 = K_HOV_ACCESS as u32;
const TAXI: u32 = K_TAXI_ACCESS as u32;
const TRUCK: u32 = K_TRUCK_ACCESS as u32;
const BUS: u32 = K_BUS_ACCESS as u32;
const MOTORCYCLE: u32 = K_MOTORCYCLE_ACCESS as u32;

/// `(wayid, forward, forward access, reverse access)` of every edge in tile 2/820099.
fn edge_access(tile_dir: &std::path::Path) -> Vec<(u64, bool, u32, u32)> {
    let id = baldr::GraphId::new(820_099, 2, 0);
    let b = mjolnir::graphtilebuilder::GraphTileBuilder::new(tile_dir, id, true, true).unwrap();
    let tile = b.tile().unwrap();
    let mut out = Vec::new();
    for node in tile.nodes() {
        for j in 0..node.edge_count() as usize {
            let e = b.directededges_ref()[node.edge_index() as usize + j];
            let wayid = tile.edgeinfo(&e).unwrap().wayid();
            out.push((wayid, e.forward(), e.forwardaccess(), e.reverseaccess()));
        }
    }
    out
}

#[test]
#[allow(clippy::too_many_lines)]
fn country_access_basic() {
    let dir = tempfile::tempdir().unwrap();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let tile_dir = dir.path().join("amsterdam_tiles");
    let conf = config::Config::from_value(serde_json::json!({"mjolnir": {
        "concurrency": 1,
        "id_table_size": 1000,
        "tile_dir": tile_dir.to_str().unwrap(),
        "admin": src.join("test/data/netherlands_admin.sqlite").to_str().unwrap(),
        "timezone": src.join("test/data/not_needed.sqlite").to_str().unwrap(),
    }}))
    .unwrap();
    let mj = conf.get_child("mjolnir").unwrap();
    let f = |n: &str| dir.path().join(n);
    let s = |p: &std::path::Path| p.to_str().unwrap().to_string();
    let pbf = vec![s(&src.join("test/data/amsterdam.osm.pbf"))];
    let mut osmdata = mjolnir::pbfgraphparser::PBFGraphParser::parse_ways(
        &mj,
        &pbf,
        &s(&f("ways.bin")),
        &s(&f("way_nodes.bin")),
        &s(&f("access.bin")),
    )
    .unwrap();
    mjolnir::pbfgraphparser::PBFGraphParser::parse_relations(
        &mj,
        &pbf,
        &s(&f("cr_from.bin")),
        &s(&f("cr_to.bin")),
        &mut osmdata,
    )
    .unwrap();
    mjolnir::pbfgraphparser::PBFGraphParser::parse_nodes(
        &mj,
        &pbf,
        &s(&f("way_nodes.bin")),
        &s(&f("bss.bin")),
        &s(&f("ling.bin")),
        &mut osmdata,
    )
    .unwrap();
    let tiles = mjolnir::graphbuilder::build_edges(
        &conf,
        &f("ways.bin"),
        &f("way_nodes.bin"),
        &f("nodes.bin"),
        &f("edges.bin"),
    )
    .unwrap();
    mjolnir::graphbuilder::build(
        &conf,
        &osmdata,
        &f("ways.bin"),
        &f("way_nodes.bin"),
        &f("nodes.bin"),
        &f("edges.bin"),
        &f("shapes.bin"),
        &f("node_ids.bin"),
        &f("cr_from.bin"),
        &f("cr_to.bin"),
        &f("ling.bin"),
        &tiles,
    )
    .unwrap();

    let mut seen = 0;
    for (wayid, fwd, forward, reverse) in edge_access(&tile_dir) {
        let (along, against) = if fwd {
            (forward, reverse)
        } else {
            (reverse, forward)
        };
        match wayid {
            7047088 => {
                assert_eq!(
                    forward,
                    BIKE | MOPED,
                    "Defaults: Access is not correct for way 7047088."
                );
                assert_eq!(
                    reverse,
                    BIKE | MOPED,
                    "Defaults: Access is not correct for way 7047088."
                );
            }
            35600238 => {
                assert_eq!(
                    along, BIKE,
                    "Defaults: access is not correct for way 35600238."
                );
                assert_eq!(
                    against, 0,
                    "Defaults: access is not correct for way 35600238."
                );
            }
            139156014 => {
                assert_eq!(
                    along,
                    AUTO | HOV | TAXI | PED | WHEEL | BIKE | TRUCK | BUS | MOPED | MOTORCYCLE
                );
                assert_eq!(against, PED | WHEEL);
            }
            512688404 => {
                assert_eq!(along, AUTO | HOV | TAXI | TRUCK | BUS);
                assert_eq!(against, 0);
            }
            _ => continue,
        }
        seen += 1;
    }
    assert!(seen > 0, "none of the test ways is in tile 2/820099");

    mjolnir::graphenhancer::enhance(&conf, &osmdata, &f("access.bin")).unwrap();
    let mut seen = 0;
    for (wayid, fwd, forward, reverse) in edge_access(&tile_dir) {
        let (along, against) = if fwd {
            (forward, reverse)
        } else {
            (reverse, forward)
        };
        match wayid {
            7047088 => {
                assert_eq!(
                    forward,
                    PED | WHEEL | BIKE | MOPED,
                    "Enhanced: Access is not correct for way 7047088."
                );
                assert_eq!(
                    reverse,
                    PED | WHEEL | BIKE | MOPED,
                    "Enhanced: Access is not correct for way 7047088."
                );
            }
            31976259 => {
                assert_eq!(along, PED | WHEEL | BIKE | MOPED);
                assert_eq!(against, PED | WHEEL);
            }
            139156014 => {
                assert_eq!(along, AUTO | HOV | TAXI | TRUCK | BUS | MOTORCYCLE);
                assert_eq!(against, 0);
            }
            _ => continue,
        }
        seen += 1;
    }
    assert!(seen > 0);
}

#[test]
fn process_access_adds_and_removes() {
    assert_eq!(process_access(AUTO | BIKE, PED, BIKE), AUTO);
    assert_eq!(process_access(AUTO, BIKE, BIKE), AUTO | BIKE);
    assert_eq!(process_access(AUTO, AUTO, AUTO), AUTO);
    // a multi-bit type needs every bit on both sides
    assert_eq!(process_access(PED, PED | WHEEL, PED | WHEEL), PED | WHEEL);
    assert_eq!(process_access(PED | WHEEL, PED, PED | WHEEL), 0);
}

#[test]
fn get_access_keeps_user_tags_and_oneways() {
    let mut user = OSMAccess::new(1);
    user.set_bike_tag(true);
    // the user set bicycle access, so the country can't take it away
    assert_eq!(
        get_access(BIKE | AUTO, AUTO, false, false, false, &user),
        BIKE | AUTO
    );
    // oneway against the vehicle direction: vehicles are left alone
    let none = OSMAccess::new(1);
    assert_eq!(
        get_access(0, AUTO | PED | WHEEL, true, false, false, &none),
        PED | WHEEL
    );
    assert_eq!(
        get_access(0, AUTO | PED | WHEEL, false, false, false, &none),
        AUTO | PED | WHEEL
    );
}

#[test]
fn netherlands_motorroad_trunk() {
    // way 139156014 of the C++ test: a trunk with motorroad=yes in the Netherlands
    let nl = country_access("Netherlands").unwrap();
    assert_eq!(nl[AccessTypes::Motorroad as usize], -1);
    let mut user = OSMAccess::new(139156014);
    user.set_motorroad_tag(true);

    let along = AUTO | HOV | TAXI | PED | WHEEL | BIKE | TRUCK | BUS | MOPED | MOTORCYCLE;
    let mut edge = DirectedEdge::default();
    edge.set_classification(RoadClass::Trunk);
    edge.set_use(Use::Road);
    edge.set_forwardaccess(along);
    edge.set_reverseaccess(PED | WHEEL);
    set_country_access(&mut edge, nl, &user);
    assert_eq!(
        edge.forwardaccess(),
        AUTO | HOV | TAXI | TRUCK | BUS | MOTORCYCLE
    );
    assert_eq!(edge.reverseaccess(), 0);
}

#[test]
fn netherlands_cycleway() {
    // Netherlands opens cycleways to pedestrians
    let nl = country_access("Netherlands").unwrap();
    let mut edge = DirectedEdge::default();
    edge.set_classification(RoadClass::ServiceOther);
    edge.set_use(Use::Cycleway);
    edge.set_forwardaccess(BIKE);
    edge.set_reverseaccess(BIKE);
    set_country_access(&mut edge, nl, &OSMAccess::new(7047088));
    assert_eq!(edge.forwardaccess(), PED | WHEEL | BIKE);
    assert_eq!(edge.reverseaccess(), PED | WHEEL | BIKE);

    // oneway for bicycles: the reverse direction only gains pedestrians
    let mut edge = DirectedEdge::default();
    edge.set_classification(RoadClass::ServiceOther);
    edge.set_use(Use::Cycleway);
    edge.set_forwardaccess(BIKE);
    edge.set_reverseaccess(0);
    set_country_access(&mut edge, nl, &OSMAccess::new(31976259));
    assert_eq!(edge.forwardaccess(), PED | WHEEL | BIKE);
    assert_eq!(edge.reverseaccess(), PED | WHEEL);
}
