//! Port of `test/countryaccess.cc`.
#![allow(clippy::unreadable_literal)]
//!
//! The C++ test parses `test/data/amsterdam.osm.pbf`, builds tiles (`GraphBuilder`), checks the
//! default access of some ways in tile 2/820099, runs `GraphEnhancer::Enhance` (which applies
//! `SetCountryAccess` with the Netherlands overrides from `netherlands_admin.sqlite`) and checks
//! the access again. That needs the graph build stages, so [`basic`] is ignored until then; the
//! enhancer-side expectations it checks are reproduced on single edges below.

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

#[test]
#[ignore = "needs Wave 3 graph build"]
fn basic() {
    // Defaults after GraphBuilder::Build (tile 2/820099):
    //   way 7047088 (cycleway): forward = reverse = Bicycle|Moped
    //   way 35600238 (oneway cycleway): Bicycle in the edge direction, 0 against it
    //   way 139156014 (trunk, motorroad): Auto|HOV|Taxi|Pedestrian|Wheelchair|Bicycle|Truck|Bus|
    //     Moped|Motorcycle along, Pedestrian|Wheelchair against
    //   way 512688404 (motorroad): Auto|HOV|Taxi|Truck|Bus along, 0 against
    // After GraphEnhancer::Enhance:
    //   way 7047088: forward = reverse = Pedestrian|Wheelchair|Bicycle|Moped
    //   way 31976259 (oneway cycleway): Pedestrian|Wheelchair|Bicycle|Moped along,
    //     Pedestrian|Wheelchair against
    //   way 139156014: Auto|HOV|Taxi|Truck|Bus|Motorcycle along, 0 against
    panic!("GraphBuilder / GraphEnhancer are not part of the parse stage");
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
