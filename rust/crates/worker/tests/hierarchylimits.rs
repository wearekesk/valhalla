//! Port of the `StandAlone` clamp cases of `test/hierarchylimits.cc`: user limits parsed by
//! `ParseApi` and clamped by `check_hierarchy_limits` against the service limits of the default
//! config (`tests/data/default_config.json` is `valhalla_build_config`'s output, which
//! `test::make_config` starts from) with `allow_modification` on. The `Warnings` case is a gurka
//! test.
#![allow(clippy::float_cmp, clippy::unreadable_literal)]

use std::sync::Arc;

use proto::options::Action;
use proto::{Api, HierarchyLimits};
use sif::DynamicCost;
use sif::autocost::AutoCost;
use thor::worker::{check_hierarchy_limits, parse_hierarchy_limits_from_config};

const K_MAX_DISTANCE: f32 = 1e8;

fn make_config() -> config::Config {
    let mut config: config::Config = include_str!("data/default_config.json").parse().unwrap();
    config
        .put("service_limits.hierarchy_limits.allow_modification", "1")
        .unwrap();
    config
}

/// `makeJsonRequest`: `build_valhalla_request` writes the values as strings.
fn make_json_request(hl_values: &[(u32, f32)]) -> String {
    let mut levels = Vec::new();
    for (i, (max_up, exp)) in hl_values.iter().enumerate() {
        levels.push(format!(
            r#""{i}":{{"max_up_transitions":"{max_up}","expand_within_distance":"{:.6}"}}"#,
            f64::from(*exp)
        ));
    }
    format!(
        r#"{{"sources":[{{"lat":52.106337,"lon":5.101728}}],"targets":[{{"lat":52.111276,"lon":5.089717}}],"costing":"auto","costing_options":{{"auto":{{"hierarchy_limits":{{{}}}}}}}}}"#,
        levels.join(",")
    )
}

fn hl(max_up: u32, exp: f32) -> HierarchyLimits {
    HierarchyLimits {
        max_up_transitions: max_up,
        expand_within_dist: exp,
        ..Default::default()
    }
}

fn clamp(hl_values: &[(u32, f32)], algorithm: &str, uses_dist: bool, expected: &[HierarchyLimits]) {
    let mut request = Api::default();
    worker::parse_api(
        &make_json_request(hl_values),
        Action::SourcesToTargets,
        &mut request,
    )
    .unwrap();
    let options = request.options.unwrap();
    let costing = &options.costings[&options.costing_type];
    let mut cost = AutoCost::new(costing, Arc::new(baldr::TzConditionalEvaluator));

    let opts = proto::costing::Options::default();
    let config = parse_hierarchy_limits_from_config(&make_config(), algorithm, uses_dist);
    let mut limits = std::mem::take(cost.base_mut().hierarchy_limits_mut());
    assert!(check_hierarchy_limits(
        &mut limits,
        &mut cost,
        &opts,
        &config,
        true,
        true
    ));
    *cost.base_mut().hierarchy_limits_mut() = limits;
    assert!(!cost.base().default_hierarchy_limits());

    let actual = cost.base().hierarchy_limits();
    assert_eq!(expected.len(), actual.len());
    for (e, a) in expected.iter().zip(actual) {
        assert_eq!(a.max_up_transitions, e.max_up_transitions);
        assert_eq!(a.expand_within_dist, e.expand_within_dist);
    }
}

#[test]
fn stand_alone_clamp_hierarchy_limits_matrix() {
    clamp(
        &[(1200, 1200000.), (23000, 23000.), (240000, 240000.)],
        "costmatrix",
        false,
        &[hl(0, 0.), hl(400, 0.), hl(100, 0.)],
    );
}

#[test]
fn stand_alone_clamp_hierarchy_limits_bidir_a_star() {
    clamp(
        &[(0, K_MAX_DISTANCE), (23000, 23000.), (240000, 240000.)],
        "bidirectional_astar",
        true,
        &[hl(0, 1e8), hl(400, 20000.), hl(100, 5000.)],
    );
}

#[test]
fn stand_alone_clamp_hierarchy_limits_unidir_a_star() {
    clamp(
        &[(0, K_MAX_DISTANCE), (23000, 230000.), (240000, 240000.)],
        "unidirectional_astar",
        true,
        &[hl(0, 1e8), hl(400, 100000.), hl(100, 5000.)],
    );
}
