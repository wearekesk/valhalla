#![allow(clippy::too_many_lines)]
use baldr::{DirectedEdge, GraphId, RoadClass, Use};
use sif::{BDEdgeLabel, Cost, EdgeLabel, InternalTurn, MMEdgeLabel, PathEdgeLabel, TravelMode};

fn edge() -> DirectedEdge {
    let mut e = DirectedEdge::default();
    e.set_endnode(GraphId::new(501_522, 2, 7));
    e.set_restrictions(0xff);
    e.set_opp_index(5);
    e.set_opp_local_idx(3);
    e.set_use(Use::Ferry);
    e.set_classification(RoadClass::Secondary);
    e.set_shortcut(2);
    e.set_toll(true);
    e.set_deadend(true);
    e.set_end_restriction(1);
    e.set_bridge(true);
    e
}

#[test]
fn edge_label_packing_matches_cpp() {
    assert_eq!(std::mem::size_of::<EdgeLabel>(), 40);
    let l = EdgeLabel::default();
    assert_eq!(l.predecessor(), baldr::K_INVALID_LABEL);
    assert!(!l.edgeid().is_valid());
    assert!(!l.endnode().is_valid());

    let e = edge();
    let id = GraphId::new(501_522, 2, 3);
    let l = EdgeLabel::new(
        9,
        id,
        &e,
        Cost::new(10.0, 5.0),
        12.0,
        TravelMode::Drive,
        1234,
        2,
        true,
        true,
        InternalTurn::LeftTurn,
        3,
        false,
        true,
        0x55,
    );
    assert_eq!(l.predecessor(), 9);
    assert_eq!(l.edgeid(), id);
    assert_eq!(l.endnode(), GraphId::new(501_522, 2, 7));
    // 8-bit restriction mask stored in 7 bits, as the C++ bitfield does
    assert_eq!(l.restrictions(), 0x7f);
    // the shortcut mask (1 << 1) lands in a 1-bit field: only bit 0 survives
    assert!(!l.shortcut());
    assert_eq!(l.opp_index(), 5);
    assert_eq!(l.opp_local_idx(), 3);
    assert_eq!(l.use_type(), Use::Ferry);
    assert_eq!(l.classification(), RoadClass::Secondary);
    assert!(l.toll() && l.deadend() && l.bridge() && !l.tunnel());
    assert!(l.on_complex_rest());
    assert!(l.closure_pruning() && l.has_measured_speed() && l.has_hgv_access());
    assert_eq!(l.internal_turn(), InternalTurn::LeftTurn);
    assert_eq!(l.path_id(), 3);
    assert_eq!(l.restriction_idx(), 2);
    assert_eq!(l.destonly_access_restr_mask(), 0x55);
    assert_eq!(l.path_distance(), 1234);
    assert_eq!(*l.cost(), Cost::new(10.0, 5.0));
    assert_eq!(l.sortcost(), 12.0);
    assert!(!l.destonly());

    let mut l2 = l;
    l2.update(1, Cost::new(1.0, 1.0), 2.0, 3, 4);
    assert_eq!(
        (l2.predecessor(), l2.path_distance(), l2.restriction_idx()),
        (1, 3, 4)
    );
    assert!(l2.sorts_before(&l));
    l2.set_origin();
    l2.set_destination();
    assert!(l2.origin() && l2.destination());

    let mut destonly_edge = e;
    destonly_edge.set_dest_only(true);
    let l3 = EdgeLabel::new(
        0,
        id,
        &destonly_edge,
        Cost::default(),
        0.0,
        TravelMode::Drive,
        0,
        0,
        false,
        false,
        InternalTurn::NoTurn,
        0,
        false,
        false,
        0,
    );
    assert!(l3.destonly());
}

#[test]
fn derived_labels() {
    let e = edge();
    let id = GraphId::new(1, 2, 3);
    let opp = GraphId::new(1, 2, 4);
    let p = PathEdgeLabel::new(
        0,
        id,
        &e,
        Cost::new(1.0, 1.0),
        1.0,
        TravelMode::Pedestrian,
        10,
        Cost::new(2.0, 3.0),
        0,
        false,
        false,
        InternalTurn::NoTurn,
        0,
        false,
        false,
    );
    assert_eq!(p.transition_cost(), Cost::new(2.0, 3.0));
    assert_eq!(p.mode(), TravelMode::Pedestrian);

    let bd = BDEdgeLabel::new(
        0,
        id,
        opp,
        &e,
        Cost::new(1.0, 1.0),
        5.0,
        77.0,
        TravelMode::Drive,
        Cost::new(0.5, 0.5),
        true,
        false,
        false,
        InternalTurn::NoTurn,
        0,
        0,
        false,
        false,
        0,
    );
    assert_eq!(bd.opp_edgeid(), opp);
    assert!(bd.not_thru_pruning());
    assert_eq!(bd.distance(), 77.0);
    assert_eq!(bd.path_distance(), 0);

    let bd2 = BDEdgeLabel::with_path_distance(
        0,
        id,
        opp,
        &e,
        Cost::new(4.0, 1.0),
        TravelMode::Drive,
        Cost::default(),
        99,
        false,
        false,
        false,
        InternalTurn::NoTurn,
        0,
        0,
        false,
        false,
        0,
    );
    assert_eq!(bd2.sortcost(), 4.0);
    assert_eq!(bd2.path_distance(), 99);
    assert_eq!(bd2.distance(), 0.0);

    let mut bd3 = BDEdgeLabel::without_opposing(
        0,
        id,
        &e,
        Cost::default(),
        0.0,
        3.0,
        TravelMode::Drive,
        0,
        false,
        false,
        InternalTurn::NoTurn,
        0,
        false,
        false,
        0,
    );
    assert_eq!(bd3.opp_edgeid(), GraphId::from_value(0));
    assert_eq!(bd3.not_thru_pruning(), !e.not_thru());
    bd3.set_path_distance(12.9);
    assert_eq!(bd3.path_distance(), 12);
    bd3.update_with_distance(5, Cost::new(1.0, 2.0), 3.0, Cost::new(0.1, 0.2), 44, 1);
    assert_eq!(
        (
            bd3.predecessor(),
            bd3.path_distance(),
            bd3.transition_cost()
        ),
        (5, 44, Cost::new(0.1, 0.2))
    );

    let mm = MMEdgeLabel::new(
        0,
        id,
        &e,
        Cost::default(),
        0.0,
        9.0,
        TravelMode::PublicTransit,
        1,
        2,
        3,
        opp,
        (1 << 21) + 5,
        1023,
        true,
        Cost::default(),
        0,
        0,
        false,
    );
    assert_eq!(mm.blockid(), 5);
    assert_eq!(mm.transit_operator(), 1023);
    assert!(mm.has_transit());
    assert_eq!(mm.prior_stopid(), opp);
    assert!(mm.closure_pruning());
    assert_eq!(
        (mm.tripid(), mm.walking_distance(), mm.distance()),
        (3, 2, 9.0)
    );
}

#[test]
fn edge_label_test_sizeof() {
    assert_eq!(std::mem::size_of::<EdgeLabel>(), 40);
    assert_eq!(std::mem::size_of::<PathEdgeLabel>(), 48);
    assert_eq!(std::mem::size_of::<BDEdgeLabel>(), 64);
    assert_eq!(std::mem::size_of::<MMEdgeLabel>(), 72);
}
