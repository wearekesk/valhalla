//! `OdinWorker::narrate` over a committed pinpoint request (no C++ test file covers `odin_worker_t`).

mod common;

use odin::OdinWorker;
use proto::DirectionsType;

fn worker() -> OdinWorker {
    OdinWorker::new(&config::Config::from_value(serde_json::json!({})).unwrap())
}

fn request() -> proto::Api {
    common::decode_api(&common::load_pinpoint(
        "test/pinpoints/instructions/turn_left_at.pbf",
    ))
}

#[test]
fn narrate_instructions() {
    let mut api = request();
    api.options
        .as_mut()
        .unwrap()
        .set_directions_type(DirectionsType::Instructions);
    worker().narrate(&mut api).unwrap();
    let leg = &api.directions.as_ref().unwrap().routes[0].legs[0];
    assert_eq!(leg.maneuver.len(), 3);
    assert_eq!(leg.maneuver[1].text_instruction, "Turn left at 銀座七丁目.");
}

#[test]
fn narrate_maneuvers_only() {
    let mut api = request();
    api.options
        .as_mut()
        .unwrap()
        .set_directions_type(DirectionsType::Maneuvers);
    worker().narrate(&mut api).unwrap();
    let leg = &api.directions.as_ref().unwrap().routes[0].legs[0];
    assert_eq!(leg.maneuver.len(), 3);
    assert!(leg.maneuver.iter().all(|m| m.text_instruction.is_empty()));
}

#[test]
fn narrate_directions_type_none() {
    let mut api = request();
    api.options
        .as_mut()
        .unwrap()
        .set_directions_type(DirectionsType::None);
    worker().narrate(&mut api).unwrap();
    let leg = &api.directions.as_ref().unwrap().routes[0].legs[0];
    assert_eq!(leg.maneuver.len(), 0);
    assert!(leg.summary.is_some());
}

#[test]
fn narrate_without_nodes_is_202() {
    let mut api = request();
    api.trip.as_mut().unwrap().routes[0].legs[0].node.clear();
    let err = worker().narrate(&mut api).unwrap_err();
    assert_eq!(err.code, 202);
    assert_eq!(
        err.message,
        "Could not build directions for TripLeg: Trip path does not have any nodes"
    );
}

#[test]
fn narrate_invalid_language_is_202() {
    let mut api = request();
    let options = api.options.as_mut().unwrap();
    options.set_directions_type(DirectionsType::Instructions);
    options.has_language = Some(proto::options::HasLanguage::Language("xx-XX".into()));
    let err = worker().narrate(&mut api).unwrap_err();
    assert_eq!(err.code, 202);
    assert_eq!(
        err.message,
        "Could not build directions for TripLeg: Invalid language tag."
    );
}
