//! Port of the costing part of `test/hierarchylimits.cc`: user hierarchy limits from a json or
//! pbf request end up on the auto costing. The `StandAlone` clamp and warning cases exercise
//! `check_hierarchy_limits`/`parse_hierarchy_limits_from_config` (worker.cc) and gurka, and
//! belong with those ports.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::cast_sign_loss,
    clippy::unreadable_literal,
    clippy::float_cmp
)]

use std::sync::Arc;

use baldr::{ConditionalEvaluator, ConditionalTime};
use proto::costing::Type;
use proto::{Costing, HierarchyLimits, Options};
use serde_json::{Value, json};
use sif::autocost::AutoCost;
use sif::{CostingExt, DynamicCost, costing_enum_parse, parse_costing_options};

struct NeverActive;
impl ConditionalEvaluator for NeverActive {
    fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
        false
    }
}

/// `makeJsonRequest`: the values are set as strings, as `build_valhalla_request` does.
fn make_json_request(hl_values: &[(u32, Option<f32>)]) -> Value {
    let mut limits = serde_json::Map::new();
    for (i, (max_up, exp)) in hl_values.iter().enumerate() {
        let mut level = serde_json::Map::new();
        level.insert(
            "max_up_transitions".into(),
            Value::String(max_up.to_string()),
        );
        if let Some(exp) = exp {
            level.insert(
                "expand_within_distance".into(),
                Value::String(format!("{:.6}", f64::from(*exp))),
            );
        }
        limits.insert(i.to_string(), Value::Object(level));
    }
    json!({
        "sources": [{"lat": 52.106337, "lon": 5.101728}],
        "targets": [{"lat": 52.111276, "lon": 5.089717}],
        "costing": "auto",
        "costing_options": {"auto": {"hierarchy_limits": limits}},
    })
}

/// `makePbfRequest`: hierarchy limits set straight on the costing options.
fn make_pbf_request(hl_values: &[(u32, Option<f32>)]) -> Options {
    let mut options = Options {
        costing_type: Type::Auto as i32,
        ..Default::default()
    };
    let mut costing = Costing::default();
    for (i, (max_up, exp)) in hl_values.iter().enumerate() {
        let mut hl = HierarchyLimits {
            max_up_transitions: *max_up,
            ..Default::default()
        };
        if let Some(exp) = exp {
            hl.expand_within_dist = *exp;
        }
        costing
            .mutable_options()
            .hierarchy_limits
            .entry(i as u32)
            .or_insert(hl);
    }
    options.costings.insert(Type::Auto as i32, costing);
    options
}

/// The costing part of `ParseApi`.
fn parse_api(doc: &Value) -> Options {
    let mut options = Options {
        costing_type: costing_enum_parse(doc["costing"].as_str().unwrap()).unwrap() as i32,
        ..Default::default()
    };
    let mut warnings = Vec::new();
    parse_costing_options(doc, "/costing_options", &mut options, &mut warnings).unwrap();
    options
}

fn from_request(hl_values: &[(u32, Option<f32>)], pbf: bool) {
    let expected: Vec<HierarchyLimits> = hl_values
        .iter()
        .map(|(max_up, exp)| HierarchyLimits {
            max_up_transitions: *max_up,
            expand_within_dist: exp.unwrap_or(0.0),
            ..Default::default()
        })
        .collect();
    let options = if pbf {
        make_pbf_request(hl_values)
    } else {
        parse_api(&make_json_request(hl_values))
    };
    let costing = options.costings.get(&options.costing_type).unwrap();
    let auto = AutoCost::new(costing, Arc::new(NeverActive));
    let actual = auto.base().hierarchy_limits();
    assert_eq!(expected.len(), actual.len());
    for (e, a) in expected.iter().zip(actual) {
        assert_eq!(a.max_up_transitions, e.max_up_transitions);
        assert_eq!(a.expand_within_dist, e.expand_within_dist);
    }
}

#[test]
fn test_hierarchy_limits_from_request() {
    from_request(&[(12, Some(12.)), (23, Some(23.)), (24, Some(24.))], true);
    from_request(&[(12, Some(12.)), (23, Some(23.)), (24, Some(24.))], false);
    from_request(&[(7, Some(35.)), (11, Some(39.)), (20, Some(45.))], true);
    from_request(&[(7, Some(35.)), (11, Some(39.)), (20, Some(45.))], false);
    from_request(&[(1, Some(1.)), (2, Some(2.)), (3, Some(3.))], true);
}
