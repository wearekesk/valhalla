//! Port of test/directededge.cc.

use baldr::{DirectedEdge, TurnType};

#[test]
fn directed_edge_test_sizeof() {
    assert_eq!(std::mem::size_of::<DirectedEdge>(), 48);
}

#[test]
fn directed_edge_test_write_read() {
    let mut e = DirectedEdge::default();
    e.set_turntype(0, TurnType::Straight);
    e.set_turntype(1, TurnType::Left);
    e.set_turntype(3, TurnType::Right);
    e.set_turntype(2, TurnType::SharpRight);
    e.set_turntype(5, TurnType::SharpLeft);

    assert_eq!(e.turntype(0), TurnType::Straight);
    assert_eq!(e.turntype(3), TurnType::Right);
    assert_eq!(e.turntype(5), TurnType::SharpLeft);
    assert_eq!(e.turntype(1), TurnType::Left);
    assert_eq!(e.turntype(2), TurnType::SharpRight);

    e.set_stopimpact(5, 7);
    e.set_stopimpact(1, 4);
    e.set_stopimpact(3, 0);
    assert_eq!(e.stopimpact(3), 0);
    assert_eq!(e.stopimpact(5), 7);
    assert_eq!(e.stopimpact(1), 4);

    assert!(!e.name_consistency_at(2));
    e.set_name_consistency_at(4, true);
    e.set_name_consistency_at(1, false);
    e.set_name_consistency_at(7, true);
    e.set_name_consistency_at(6, true);
    assert!(e.name_consistency_at(4));
    assert!(!e.name_consistency_at(1));
    assert!(e.name_consistency_at(7));
    assert!(e.name_consistency_at(6));

    e.set_name_consistency_at(6, false);
    assert!(!e.name_consistency_at(6), "overwrite test failed");
}

#[test]
fn directed_edge_test_max_slope() {
    let mut edge = DirectedEdge::default();
    for (s, want) in [
        (5.0, 5),
        (15.0, 15),
        (-5.0, 0),
        (25.0, 28),
        (71.5, 72),
        (88.0, 76),
        (15.7, 16),
    ] {
        edge.set_max_up_slope(s);
        assert_eq!(edge.max_up_slope(), want, "up {s}");
    }
    for (s, want) in [
        (-5.5, -6),
        (-15.0, -15),
        (5.0, 0),
        (-25.0, -28),
        (-71.5, -72),
        (-88.0, -76),
        (-15.7, -16),
    ] {
        edge.set_max_down_slope(s);
        assert_eq!(edge.max_down_slope(), want, "down {s}");
    }
}

#[test]
fn directed_edge_test_length() {
    let mut edge = DirectedEdge::default();
    edge.set_length(0.0).unwrap();
    assert_eq!(edge.length(), 1);
    edge.set_length(3.0).unwrap();
    assert_eq!(edge.length(), 3);
    edge.set_length(3.3).unwrap();
    assert_eq!(edge.length(), 3);
    edge.set_length(3.5).unwrap();
    assert_eq!(edge.length(), 4);
    assert!(edge.set_length(16_777_215.9).is_err());
    assert!(edge.set_length(333.0e20).is_err());
}

#[test]
fn directed_edge_defaults() {
    let e = DirectedEdge::default();
    assert_eq!(e.weighted_grade(), 6);
    assert_eq!(e.length(), 0);
    let raw: [u8; 48] = bytemuck::cast(e);
    // weighted_grade_ occupies bits 56..60 of the 5th word
    assert_eq!(u64::from_le_bytes(raw[32..40].try_into().unwrap()), 6 << 56);
}
