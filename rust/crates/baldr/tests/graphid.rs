//! Port of test/graphid.cc.

use baldr::graph_id::K_MAX_GRAPH_HIERARCHY;
use baldr::{GraphId, K_MAX_GRAPH_ID, K_MAX_GRAPH_TILE_ID};

#[test]
fn graph_id_test_values() {
    let mut target = GraphId::new(123, 2, 8);
    assert_eq!(target.tileid(), 123);
    assert_eq!(target.level(), 2);
    assert_eq!(target.id(), 8);
    let target2 = GraphId::new(5689, 1, 1_234_567);
    assert_eq!(target2.tileid(), 5689);
    assert_eq!(target2.level(), 1);
    assert_eq!(target2.id(), 1_234_567);
    assert_eq!(target2.tile_base().value, u64::from(target2.tile_value()));
    target.set_id(5678);
    assert_eq!(target.id(), 5678);
    assert_eq!(target.tileid(), 123);
    assert_eq!(target.level(), 2);
}

#[test]
fn graph_id_test_invalid_values() {
    assert_eq!(
        GraphId::try_new(111, K_MAX_GRAPH_HIERARCHY + 1, 222),
        Err("Level out of valid range")
    );
    assert_eq!(
        GraphId::try_new(K_MAX_GRAPH_TILE_ID + 1, 0, 222),
        Err("Tile id out of valid range")
    );
    assert_eq!(
        GraphId::try_new(111, 1, K_MAX_GRAPH_ID + 1),
        Err("Id out of valid range")
    );
    assert!(std::panic::catch_unwind(|| GraphId::new(111, 1, K_MAX_GRAPH_ID + 1)).is_err());
}

#[test]
fn graph_id_test_ctor_default() {
    let target = GraphId::default();
    assert!(!target.is_valid());
}

#[test]
fn graph_id_test_ctor_uint_uint_uint() {
    assert_eq!(GraphId::new(10, 2, 1), GraphId::new(10, 2, 1));
    assert_eq!(GraphId::new(5, 1, 50), GraphId::new(5, 1, 50));
}

#[test]
fn graph_id_test_ctor_copy() {
    let a = GraphId::new(10, 2, 1);
    let b = a;
    assert_eq!(a, b);
    let c = GraphId::new(5, 1, 50);
    let d = c;
    assert_eq!(d, GraphId::new(5, 1, 50));
}

#[test]
fn graph_id_get_tileid() {
    assert_eq!(GraphId::new(10, 2, 1).tileid(), 10);
    assert_eq!(GraphId::new(5, 1, 50).tileid(), 5);
}

#[test]
fn graph_id_get_level() {
    assert_eq!(GraphId::new(10, 2, 1).level(), 2);
    assert_eq!(GraphId::new(5, 1, 50).level(), 1);
}

#[test]
fn graph_id_get_id() {
    assert_eq!(GraphId::new(10, 2, 1).id(), 1);
    assert_eq!(GraphId::new(5, 1, 50).id(), 50);
}

#[test]
fn graph_id_test_is_valid() {
    let mut id = GraphId::new(1, 2, 3);
    assert!(id.is_valid());
    id = GraphId::default();
    assert!(
        !id.is_valid(),
        "Default constructor should never return valid graphid"
    );
}

fn try_op_post_increment(gid: &mut GraphId, expected: u32) {
    let old = *gid;
    gid.increment();
    assert_eq!(expected, gid.id());
    assert_eq!(expected - 1, old.id());
}

#[test]
fn graph_id_test_op_post_increment() {
    try_op_post_increment(&mut GraphId::new(10, 5, 0), 1);
    try_op_post_increment(&mut GraphId::new(10, 5, 1), 2);
    try_op_post_increment(&mut GraphId::new(5, 1, 50), 51);
}

#[test]
fn graph_id_test_op_less_than() {
    assert!(GraphId::new(0, 0, 0) < GraphId::new(0, 0, 1));
    assert!(GraphId::new(10, 5, 1) < GraphId::new(10, 6, 1));
    assert!(GraphId::new(5, 1, 50) < GraphId::new(6, 1, 50));
    assert!(GraphId::new(111, 6, 333) < GraphId::new(112, 7, 334));
}

#[test]
fn graph_id_test_op_equal_to() {
    for g in [
        GraphId::new(0, 0, 0),
        GraphId::new(10, 5, 1),
        GraphId::new(5, 1, 50),
    ] {
        let e = g;
        assert_eq!(e, g);
        assert_eq!(g, e);
    }
}

#[test]
fn graph_id_test_format() {
    assert_eq!(format!("{}", GraphId::new(123, 2, 8)), "2/123/8");
    assert_eq!(
        format!(
            "edge {} of {}",
            GraphId::new(0, 0, 7),
            GraphId::new(1, 1, 2)
        ),
        "edge 0/0/7 of 1/1/2"
    );
    assert_eq!(format!("{:>9}", GraphId::new(0, 0, 7)), "    0/0/7");
    assert_eq!(
        format!(
            "{}",
            GraphId::new(K_MAX_GRAPH_TILE_ID, K_MAX_GRAPH_HIERARCHY, K_MAX_GRAPH_ID)
        ),
        "7/4194303/2097151"
    );
    assert_eq!(GraphId::new(123, 2, 8).to_string(), "2/123/8");
}

#[test]
fn graph_id_from_string_and_hash() {
    assert_eq!(
        "2/123/8".parse::<GraphId>().unwrap(),
        GraphId::new(123, 2, 8)
    );
    assert!("2/123".parse::<GraphId>().is_err());
    assert!("2/x/8".parse::<GraphId>().is_err());
    let mut h = GraphId::new(123, 2, 8).value;
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^= h >> 33;
    assert_eq!(GraphId::new(123, 2, 8).hash_value(), h);
    assert_eq!(
        GraphId::cache_cmp(&GraphId::new(5, 0, 9), &GraphId::new(1, 1, 0)),
        std::cmp::Ordering::Less
    );
}

#[test]
fn graph_id_json() {
    let mut w = json::WriterWrapper::new(64);
    w.start_object();
    GraphId::new(746_317, 2, 0).json(&mut w);
    GraphId::default().json(&mut w);
    w.end_object();
    assert_eq!(
        w.get_buffer(),
        r#"{"level":2,"tile_id":746317,"id":0,"value":5970538}"#
    );
}
