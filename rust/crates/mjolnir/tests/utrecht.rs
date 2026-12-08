//! Port of `test/utrecht.cc`: parse `utrecht_netherlands.osm.pbf` and check way access.
#![allow(clippy::unreadable_literal, clippy::too_many_lines)]

use std::path::PathBuf;
use std::sync::OnceLock;

use config::Config;
use mjolnir::osmway::OSMWay;
use mjolnir::pbfgraphparser::PBFGraphParser;
use mjolnir::seq::Sequence;

/// The suite environment: the three parse passes run once, the ways are kept sorted by id.
fn ways() -> &'static Vec<OSMWay> {
    static WAYS: OnceLock<Vec<OSMWay>> = OnceLock::new();
    WAYS.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let p = |n: &str| dir.path().join(n).to_string_lossy().into_owned();
        let conf = Config::from_value(serde_json::json!({
            "mjolnir": {"tile_dir": "test/data/parser_tiles", "id_table_size": 1000}
        }))
        .unwrap();
        let pt = conf.get_child("mjolnir").unwrap();
        let pbf = vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../test/data/utrecht_netherlands.osm.pbf")
                .to_string_lossy()
                .into_owned(),
        ];
        let mut osmdata = PBFGraphParser::parse_ways(
            &pt,
            &pbf,
            &p("ways.bin"),
            &p("way_nodes.bin"),
            &p("access.bin"),
        )
        .unwrap();
        PBFGraphParser::parse_relations(&pt, &pbf, &p("from.bin"), &p("to.bin"), &mut osmdata)
            .unwrap();
        PBFGraphParser::parse_nodes(
            &pt,
            &pbf,
            &p("way_nodes.bin"),
            &p("bss.bin"),
            &p("ling.bin"),
            &mut osmdata,
        )
        .unwrap();
        let ways: Sequence<OSMWay> = Sequence::open(&p("ways.bin"), false).unwrap();
        let mut v: Vec<OSMWay> = ways.iter().collect();
        v.sort_by_key(OSMWay::way_id);
        v
    })
}

fn get_way(way_id: u64) -> OSMWay {
    let w = ways();
    let i = w.partition_point(|x| x.way_id() < way_id);
    assert!(
        i < w.len() && w[i].way_id() == way_id,
        "Couldn't find way: {way_id}"
    );
    w[i]
}

#[test]
fn utrecth_test_bike() {
    let way_127361688 = get_way(127361688);
    assert!(way_127361688.auto_forward(), "way_127361688.auto_forward");
    assert!(way_127361688.moped_forward(), "way_127361688.moped_forward");
    assert!(way_127361688.bus_forward(), "way_127361688.bus_forward");
    assert!(way_127361688.bike_forward(), "way_127361688.bike_forward");
    assert!(
        way_127361688.pedestrian_forward(),
        "way_127361688.pedestrian_forward"
    );
    assert!(
        way_127361688.pedestrian_backward(),
        "way_127361688.pedestrian_backward"
    );
    assert!(way_127361688.auto_backward(), "way_127361688.auto_backward");
    assert!(
        way_127361688.moped_backward(),
        "way_127361688.moped_backward"
    );
    assert!(way_127361688.bus_backward(), "way_127361688.bus_backward");
    assert!(way_127361688.bike_backward(), "way_127361688.bike_backward");
    let way_7062008 = get_way(7062008);
    assert!(way_7062008.auto_forward(), "way_7062008.auto_forward");
    assert!(way_7062008.moped_forward(), "way_7062008.moped_forward");
    assert!(way_7062008.bus_forward(), "way_7062008.bus_forward");
    assert!(way_7062008.bike_forward(), "way_7062008.bike_forward");
    assert!(
        way_7062008.pedestrian_forward(),
        "way_7062008.pedestrian_forward"
    );
    assert!(
        way_7062008.pedestrian_backward(),
        "way_7062008.pedestrian_backward"
    );
    assert!(!way_7062008.auto_backward(), "way_7062008.auto_backward");
    assert!(!way_7062008.moped_backward(), "way_7062008.moped_backward");
    assert!(!way_7062008.bus_backward(), "way_7062008.bus_backward");
    assert!(way_7062008.bike_backward(), "way_7062008.bike_backward");
    let way_48672084 = get_way(48672084);
    assert!(way_48672084.auto_forward(), "way_48672084.auto_forward");
    assert!(way_48672084.moped_forward(), "way_48672084.moped_forward");
    assert!(way_48672084.bus_forward(), "way_48672084.bus_forward");
    assert!(way_48672084.bike_forward(), "way_48672084.bike_forward");
    assert!(
        way_48672084.pedestrian_forward(),
        "way_48672084.pedestrian_forward"
    );
    assert!(
        way_48672084.pedestrian_backward(),
        "way_48672084.pedestrian_backward"
    );
    assert!(!way_48672084.auto_backward(), "way_48672084.auto_backward");
    assert!(
        !way_48672084.moped_backward(),
        "way_48672084.moped_backward"
    );
    assert!(!way_48672084.bus_backward(), "way_48672084.bus_backward");
    assert!(way_48672084.bike_backward(), "way_48672084.bike_backward");
    let way_7053107 = get_way(7053107);
    assert!(way_7053107.auto_forward(), "way_7053107.auto_forward");
    assert!(way_7053107.bus_forward(), "way_7053107.bus_forward");
    assert!(way_7053107.bike_forward(), "way_7053107.bike_forward");
    assert!(
        way_7053107.pedestrian_forward(),
        "way_7053107.pedestrian_forward"
    );
    assert!(
        way_7053107.pedestrian_backward(),
        "way_7053107.pedestrian_backward"
    );
    assert!(!way_7053107.auto_backward(), "way_7053107.auto_backward");
    assert!(!way_7053107.bus_backward(), "way_7053107.bus_backward");
    assert!(way_7053107.bike_backward(), "way_7053107.bike_backward");
    let way_7053048 = get_way(7053048);
    assert!(way_7053048.auto_forward(), "way_7053048.auto_forward");
    assert!(way_7053048.moped_forward(), "way_7053048.moped_forward");
    assert!(way_7053048.bus_forward(), "way_7053048.bus_forward");
    assert!(way_7053048.bike_forward(), "way_7053048.bike_forward");
    assert!(
        way_7053048.pedestrian_forward(),
        "way_7053048.pedestrian_forward"
    );
    assert!(
        way_7053048.pedestrian_backward(),
        "way_7053048.pedestrian_backward"
    );
    assert!(!way_7053048.auto_backward(), "way_7053048.auto_backward");
    assert!(!way_7053048.moped_backward(), "way_7053048.moped_backward");
    assert!(way_7053048.bike_backward(), "way_7053048.bike_backward");
    assert!(!way_7053048.bus_backward(), "way_7053048.bus_backward");
    let way_221051138 = get_way(221051138);
    assert!(way_221051138.auto_forward(), "way_221051138.auto_forward");
    assert!(way_221051138.moped_forward(), "way_221051138.moped_forward");
    assert!(way_221051138.bus_forward(), "way_221051138.bus_forward");
    assert!(way_221051138.bike_forward(), "way_221051138.bike_forward");
    assert!(
        way_221051138.pedestrian_forward(),
        "way_221051138.pedestrian_forward"
    );
    assert!(
        way_221051138.pedestrian_backward(),
        "way_221051138.pedestrian_backward"
    );
    assert!(
        !way_221051138.auto_backward(),
        "way_221051138.auto_backward"
    );
    assert!(
        !way_221051138.moped_backward(),
        "way_221051138.moped_backward"
    );
    assert!(!way_221051138.bus_backward(), "way_221051138.bus_backward");
    assert!(
        !way_221051138.bike_backward(),
        "way_221051138.bike_backward"
    );
    let way_23544607 = get_way(23544607);
    assert!(way_23544607.auto_forward(), "way_23544607.auto_forward");
    assert!(way_23544607.moped_forward(), "way_23544607.moped_forward");
    assert!(way_23544607.bus_forward(), "way_23544607.bus_forward");
    assert!(way_23544607.bike_forward(), "way_23544607.bike_forward");
    assert!(
        way_23544607.pedestrian_forward(),
        "way_23544607.pedestrian_forward"
    );
    assert!(
        way_23544607.pedestrian_backward(),
        "way_23544607.pedestrian_backward"
    );
    assert!(way_23544607.auto_backward(), "way_23544607.auto_backward");
    assert!(way_23544607.moped_backward(), "way_23544607.moped_backward");
    assert!(way_23544607.bus_backward(), "way_23544607.bus_backward");
    assert!(way_23544607.bike_backward(), "way_23544607.bike_backward");
    let way_221051142 = get_way(221051142);
    assert!(!way_221051142.auto_forward(), "way_221051142.auto_forward");
    assert!(way_221051142.moped_forward(), "way_221051142.moped_forward");
    assert!(!way_221051142.bus_forward(), "way_221051142.bus_forward");
    assert!(way_221051142.bike_forward(), "way_221051142.bike_forward");
    assert!(
        !way_221051142.pedestrian_forward(),
        "way_221051142.pedestrian_forward"
    );
    assert!(
        !way_221051142.pedestrian_backward(),
        "way_221051142.pedestrian_backward"
    );
    assert!(
        !way_221051142.auto_backward(),
        "way_221051142.auto_backward"
    );
    assert!(
        !way_221051142.moped_backward(),
        "way_221051142.moped_backward"
    );
    assert!(!way_221051142.bus_backward(), "way_221051142.bus_backward");
    assert!(
        !way_221051142.bike_backward(),
        "way_221051142.bike_backward"
    );
    let way_72906238 = get_way(72906238);
    assert!(way_72906238.auto_forward(), "way_72906238.auto_forward");
    assert!(way_72906238.moped_forward(), "way_72906238.moped_forward");
    assert!(way_72906238.bus_forward(), "way_72906238.bus_forward");
    assert!(way_72906238.bike_forward(), "way_72906238.bike_forward");
    assert!(
        way_72906238.pedestrian_forward(),
        "way_72906238.pedestrian_forward"
    );
    assert!(
        way_72906238.pedestrian_backward(),
        "way_72906238.pedestrian_backward"
    );
    assert!(!way_72906238.auto_backward(), "way_72906238.auto_backward");
    assert!(
        !way_72906238.moped_backward(),
        "way_72906238.moped_backward"
    );
    assert!(!way_72906238.bus_backward(), "way_72906238.bus_backward");
    assert!(way_72906238.bike_backward(), "way_72906238.bike_backward");
    let way_7010549 = get_way(7010549);
    assert!(way_7010549.auto_forward(), "way_7010549.auto_forward");
    assert!(way_7010549.moped_forward(), "way_7010549.moped_forward");
    assert!(way_7010549.bus_forward(), "way_7010549.bus_forward");
    assert!(way_7010549.bike_forward(), "way_7010549.bike_forward");
    assert!(
        way_7010549.pedestrian_forward(),
        "way_7010549.pedestrian_forward"
    );
    assert!(
        way_7010549.pedestrian_backward(),
        "way_7010549.pedestrian_backward"
    );
    assert!(!way_7010549.auto_backward(), "way_7010549.auto_backward");
    assert!(!way_7010549.moped_backward(), "way_7010549.moped_backward");
    assert!(!way_7010549.bus_backward(), "way_7010549.bus_backward");
    assert!(way_7010549.bike_backward(), "way_7010549.bike_backward");
    let way_7007629 = get_way(7007629);
    assert!(way_7007629.auto_forward(), "way_7007629.auto_forward");
    assert!(way_7007629.moped_forward(), "way_7007629.moped_forward");
    assert!(way_7007629.bus_forward(), "way_7007629.bus_forward");
    assert!(way_7007629.bike_forward(), "way_7007629.bike_forward");
    assert!(
        way_7007629.pedestrian_forward(),
        "way_7007629.pedestrian_forward"
    );
    assert!(
        way_7007629.pedestrian_backward(),
        "way_7007629.pedestrian_backward"
    );
    assert!(!way_7007629.auto_backward(), "way_7007629.auto_backward");
    assert!(!way_7007629.moped_backward(), "way_7007629.moped_backward");
    assert!(!way_7007629.bus_backward(), "way_7007629.bus_backward");
    assert!(way_7007629.bike_backward(), "way_7007629.bike_backward");
}

#[test]
fn utrecht_test_bus() {
    let way_33648196 = get_way(33648196);
    assert!(way_33648196.auto_forward(), "way_33648196.auto_forward");
    assert!(way_33648196.moped_forward(), "way_33648196.moped_forward");
    assert!(way_33648196.bus_forward(), "way_33648196.bus_forward");
    assert!(way_33648196.bike_forward(), "way_33648196.bike_forward");
    assert!(
        way_33648196.pedestrian_forward(),
        "way_33648196.pedestrian_forward"
    );
    assert!(
        way_33648196.pedestrian_backward(),
        "way_33648196.pedestrian_backward"
    );
    assert!(!way_33648196.auto_backward(), "way_33648196.auto_backward");
    assert!(way_33648196.moped_backward(), "way_33648196.moped_backward");
    assert!(way_33648196.bus_backward(), "way_33648196.bus_backward");
    assert!(way_33648196.bike_backward(), "way_33648196.bike_backward");
}
