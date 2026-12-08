//! Port of `test/factory.cc`.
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
use proto::Options;
use proto::costing::Type;
use serde_json::Value;
use sif::{CostFactory, TravelMode, parse_costing_options};

struct NeverActive;
impl ConditionalEvaluator for NeverActive {
    fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
        false
    }
}

#[test]
fn factory_register() {
    let mut options = Options::default();
    let doc = Value::Null;
    let mut warnings = Vec::new();
    let factory = CostFactory::new(Arc::new(NeverActive));
    options.costing_type = Type::Auto as i32;
    parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings).unwrap();
    let car = factory.create_from_options(&options).unwrap();
    options.costing_type = Type::Bicycle as i32;
    parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings).unwrap();
    let bike = factory.create_from_options(&options).unwrap();
    let truck = factory.create_type(Type::Truck).unwrap();

    assert_eq!(car.travel_mode(), TravelMode::Drive);
    assert_eq!(bike.travel_mode(), TravelMode::Bicycle);
    assert_eq!(truck.travel_mode(), TravelMode::Drive);
    assert!(truck.base().is_hgv());
}
