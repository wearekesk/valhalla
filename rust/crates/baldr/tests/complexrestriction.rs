mod common;

use baldr::complex_restriction::{ComplexRestrictionRef, K_MAX_VIAS_PER_RESTRICTION, WalkingVia};
use baldr::*;
use common::ComplexRestrictionBuilder;

#[test]
fn complex_restriction_sizeof() {
    assert_eq!(std::mem::size_of::<ComplexRestriction>(), 24);
}

#[test]
fn complex_restriction_walk_vias_builder() {
    // The C++ builder refuses to walk; in Rust walking is only offered on the stored form,
    // so an empty via list serializes to a record with nothing to walk.
    let mut builder = ComplexRestrictionBuilder::default();
    builder.set_via_list(&[]);
    let bytes = builder.serialize();
    let r = ComplexRestrictionRef::parse(&bytes).unwrap();
    let mut walked = Vec::new();
    r.walk_vias(|v| {
        walked.push(v);
        WalkingVia::KeepWalking
    });
    assert_eq!(walked, Vec::<GraphId>::new());
}

#[test]
fn complex_restriction_write_read() {
    let r = ComplexRestriction::default();
    assert!(!r.from_graphid().is_valid());

    let mut res = ComplexRestrictionBuilder::default();
    res.head.set_from_id(GraphId::new(1234, 1, 111));
    assert_eq!(res.head.from_graphid(), GraphId::new(1234, 1, 111));
    res.head.set_to_id(GraphId::new(2345, 1, 2222));
    assert_eq!(res.head.to_graphid(), GraphId::new(2345, 1, 2222));
    res.set_via_list(&[GraphId::default(); 5]);
    assert_eq!(res.head.via_count(), 5);
    res.set_via_list(&vec![GraphId::default(); K_MAX_VIAS_PER_RESTRICTION + 7]);
    assert_eq!(res.head.via_count(), 5);
    res.head.set_type(RestrictionType::NoLeftTurn);
    assert_eq!(res.head.restriction_type(), RestrictionType::NoLeftTurn);
    res.head.set_modes(2224);
    assert_eq!(res.head.modes(), 2224);
    res.head.set_dt(true);
    assert!(res.head.has_dt());
    res.head.set_begin_day_dow(3);
    assert_eq!(res.head.begin_day_dow(), 3);
    res.head.set_begin_month(7);
    assert_eq!(res.head.begin_month(), 7);
    res.head.set_begin_week(4);
    assert_eq!(res.head.begin_week(), 4);
    res.head.set_begin_hrs(5);
    assert_eq!(res.head.begin_hrs(), 5);
    res.head.set_dt_type(true);
    assert!(res.head.dt_type());
    res.head.set_end_day_dow(2);
    assert_eq!(res.head.end_day_dow(), 2);
    res.head.set_end_month(4);
    assert_eq!(res.head.end_month(), 4);
    res.head.set_end_week(5);
    assert_eq!(res.head.end_week(), 5);
    res.head.set_end_hrs(15);
    assert_eq!(res.head.end_hrs(), 15);
    res.head.set_dow(53);
    assert_eq!(res.head.dow(), 53);
    res.head.set_begin_mins(5);
    assert_eq!(res.head.begin_mins(), 5);
    res.head.set_end_mins(55);
    assert_eq!(res.head.end_mins(), 55);

    // the stored form round-trips the head and the vias
    let vias = [GraphId::new(1, 2, 3), GraphId::new(4, 2, 6)];
    res.set_via_list(&vias);
    let bytes = res.serialize();
    let stored = ComplexRestrictionRef::parse(&bytes).unwrap();
    assert_eq!(stored.size_of(), 24 + 16);
    assert_eq!(stored.vias().collect::<Vec<_>>(), vias);
    assert_eq!(stored.end_mins(), 55);
    let mut first_only = Vec::new();
    stored.walk_vias(|v| {
        first_only.push(v);
        WalkingVia::StopWalking
    });
    assert_eq!(first_only, vec![vias[0]]);
}
