//! Port of test/thor_worker.cc.
//!
//! The C++ runs `tyr::actor_t` (trace_attributes / trace_route / route) on utrecht and checks
//! the serialized json for the attributes the filters select. tyr and meili are not wired to
//! thor yet, so the filter tests check the attributes controller thor builds from the same
//! options (which decides those json keys), and the route parts run the thor worker on the
//! fixture.
#![allow(
    clippy::doc_markdown,
    clippy::unreadable_literal,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::map_unwrap_or,
    clippy::many_single_char_names,
    clippy::assert_is_empty,
    clippy::too_many_lines
)]

mod common;
mod route_support;

use baldr::attributes_controller::{K_EDGE_NAMES, K_SHAPE, K_SHAPE_ATTRIBUTES_CATEGORY};
use proto::costing::Type;
use proto::{FilterAction, Options};
use route_support::{RouteTester, fixture_dir, make_config, route_request};
use thor::worker::attributes_controller;

fn filtered(action: FilterAction, attributes: &[&str]) -> Options {
    Options {
        filter_action: action as i32,
        filter_attributes: attributes.iter().map(|s| (*s).to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn thor_worker_test_parse_filter_attributes_defaults() {
    let controller = attributes_controller(&Options::default());
    // Expected excluded shape_attributes
    assert!(!controller.category_attribute_enabled(K_SHAPE_ATTRIBUTES_CATEGORY));
    // Expected included edges
    assert!(controller.category_attribute_enabled("edge."));
    assert!(controller.enabled(K_EDGE_NAMES));
    // Expected included shape
    assert!(controller.enabled(K_SHAPE));
    // Expected excluded edge.show_incidents (not an attribute)
    assert!(!controller.enabled("edge.show_incidents"));
}

#[test]
fn thor_worker_test_parse_filter_attributes_excludes() {
    let controller = attributes_controller(&filtered(FilterAction::Exclude, &["shape"]));
    // Expected excluded shape
    assert!(!controller.enabled(K_SHAPE));
    assert!(controller.enabled(K_EDGE_NAMES));
}

#[test]
fn thor_worker_test_parse_filter_attributes_includes() {
    let controller = attributes_controller(&filtered(FilterAction::Include, &["shape"]));
    // Expected shape to be present
    assert!(controller.enabled(K_SHAPE));
}

/// The route case of `test_parse_filter_attributes_includes`: `trip.legs..shape` is present.
#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn thor_worker_test_parse_filter_attributes_includes_route() {
    let dir = fixture_dir("utrecht_tiles");
    let mut tester = RouteTester::new(&make_config(&dir));
    let mut request = route_request(
        &[(52.09110, 5.09806), (52.09098, 5.09679)],
        Type::Auto,
        None,
    );
    let o = request.options.as_mut().unwrap();
    o.filter_action = FilterAction::Include as i32;
    o.filter_attributes = vec!["shape".to_string()];
    let response = tester.test(request).unwrap();
    assert!(
        !response.trip.as_ref().unwrap().routes[0].legs[0]
            .shape
            .is_empty()
    );
}

#[test]
#[ignore = "needs utrecht_tiles fixture (xtask fixtures)"]
fn thor_worker_test_linear_references() {
    let dir = fixture_dir("utrecht_tiles");
    let mut tester = RouteTester::new(&make_config(&dir));
    let mut request = route_request(
        &[(52.09110, 5.09806), (52.09098, 5.09679)],
        Type::Auto,
        None,
    );
    request.options.as_mut().unwrap().linear_references = true;
    let response = tester.test(request).unwrap();
    // tyr serializes one OpenLR reference per edge of the leg:
    //   "CwOgEyUK5SKXAP/H//wiBw==", "CwOf+CUK4iKXAP/k//8iBw==", "CwOf6yUK4SKXAP/Y//0iBw=="
    let leg = &response.trip.as_ref().unwrap().routes[0].legs[0];
    let edges = leg.node.iter().filter(|n| n.edge.is_some()).count();
    assert_eq!(edges, 3);
}
