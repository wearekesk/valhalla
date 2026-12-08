//! Port of test/nodeinfo.cc.

// literals and casts are transcribed from the C++ test
#![allow(
    clippy::cast_possible_truncation,
    clippy::excessive_precision,
    clippy::inconsistent_digit_grouping
)]

use baldr::{NodeInfo, Traversability};
use midgard::PointLL;

fn ll(lng: f32, lat: f32) -> PointLL {
    PointLL::new(f64::from(lng), f64::from(lat))
}

fn near(a: f64, b: f64, eps: f64) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn node_info_sizeof() {
    assert_eq!(std::mem::size_of::<NodeInfo>(), 32);
}

#[test]
fn node_info_ll() {
    let eps = f64::from(0.00001f32);
    let base_ll = ll(-70.0, 40.0);
    let n = NodeInfo::default();
    let node_ll = n.latlng(base_ll);
    assert!(near(node_ll.lng(), -70.0, eps));
    assert!(near(node_ll.lat(), 40.0, eps));

    let mut t = NodeInfo::default();
    let nodell0 = ll(-69.5, 40.25);
    t.set_latlng(base_ll, nodell0);
    let node_ll = t.latlng(base_ll);
    assert!(near(node_ll.lng(), nodell0.lng(), eps));
    assert!(near(node_ll.lat(), nodell0.lat(), eps));

    let nodell1 = ll(-70.000_005, 40.25);
    t.set_latlng(base_ll, nodell1);
    let node_ll = t.latlng(base_ll);
    assert!(near(node_ll.lng(), base_ll.lng(), eps));
    assert!(near(node_ll.lat(), nodell1.lat(), eps));

    let nodell2 = ll(-69.5, 39.999_995);
    t.set_latlng(base_ll, nodell2);
    let node_ll = t.latlng(base_ll);
    assert!(near(node_ll.lng(), nodell2.lng(), eps));
    assert!(near(node_ll.lat(), base_ll.lat(), eps));
}

#[test]
fn node_info_write_read() {
    let mut n = NodeInfo::default();
    for (i, h) in [266, 90, 32, 180, 185, 270, 145, 0].into_iter().enumerate() {
        n.set_heading(i as u32, h);
    }
    for (i, h) in [266, 90, 32, 180, 184, 270, 145, 0].into_iter().enumerate() {
        assert_eq!(n.heading(i as u32), h, "heading {i}");
    }

    n.set_local_driveability(3, Traversability::Both);
    n.set_local_driveability(5, Traversability::None);
    n.set_local_driveability(7, Traversability::Forward);
    n.set_local_driveability(1, Traversability::Backward);
    assert_eq!(n.local_driveability(3), Traversability::Both);
    assert_eq!(n.local_driveability(5), Traversability::None);
    assert_eq!(n.local_driveability(7), Traversability::Forward);
    assert_eq!(n.local_driveability(1), Traversability::Backward);
}

#[test]
fn node_info_elevation() {
    let mut node = NodeInfo::default();
    node.set_elevation(0.0);
    assert!(node.elevation().abs() <= 0.25);
    node.set_elevation(-700.0);
    assert!((node.elevation() - -500.0).abs() <= 0.25);
    node.set_elevation(700.0);
    assert!((node.elevation() - 700.0).abs() <= 0.25);
    node.set_elevation(1426.511_963);
    assert!((node.elevation() - 1426.511_963).abs() <= 0.25);
    node.set_elevation(6000.0);
    assert!((node.elevation() - 6000.0).abs() <= 0.25);
}

#[test]
fn node_info_timezone_and_connections() {
    let mut n = NodeInfo::default();
    n.set_timezone(700).unwrap();
    assert_eq!(n.timezone(), 700);
    assert!(n.set_timezone(1024).is_err());

    n.set_connecting_wayid(123_456).unwrap();
    assert_eq!(n.connecting_wayid(), 123_456);
    assert!(!n.connecting_point().is_valid());
    assert!(n.set_connecting_wayid(1 << 63).is_err());

    n.set_connecting_point(PointLL::new(-76.5, 40.25)).unwrap();
    assert_eq!(n.connecting_wayid(), 0);
    let p = n.connecting_point();
    assert!((p.lng() - -76.5).abs() < 1e-7 && (p.lat() - 40.25).abs() < 1e-7);
    assert!(n.set_connecting_point(PointLL::new(200.0, 0.0)).is_err());

    n.set_local_edge_count(3);
    assert_eq!(n.local_edge_count(), 3);
    n.set_local_edge_count(20);
    assert_eq!(n.local_edge_count(), 8);
}
