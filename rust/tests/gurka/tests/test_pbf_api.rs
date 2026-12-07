//! Port of `test/gurka/test_pbf_api.cc`.
#![allow(clippy::too_many_lines)]

use std::collections::HashSet;

use gurka::detail::map_to_coordinates_default;
use gurka::{
    Map, Nodes, Relations, buildtiles, do_action_api, do_action_matrix, do_action_tile,
    do_action_waypoints,
};
use prost::Message;
use proto::options::{Action, Format};
use proto::{Api, PbfFieldSelector};

fn trip_bytes(api: &Api) -> Vec<u8> {
    api.trip.clone().unwrap_or_default().encode_to_vec()
}

#[test]
fn pbf_api_pbf_in_out() {
    let ascii_map = r"
    A-1--B--2-C
    |    |    |
    3    4    5
    |    |    |
    D-6--E--7-F
    |    |    |
    8    9    0
    |    |    |
    G-a--H--b-I";

    let ways = gurka::ways! {
        "AB" => {"highway" => "motorway"},    "BC" => {"highway" => "primary"},
        "AD" => {"highway" => "residential"}, "BE" => {"highway" => "motorway_link"},
        "CF" => {"highway" => "pedestrian"},  "DE" => {"highway" => "trunk"},
        "EF" => {"highway" => "secondary"},   "DG" => {"highway" => "trunk_link"},
        "EH" => {"highway" => "cycleway"},    "FI" => {"highway" => "service"},
        "GH" => {"highway" => "tertiary"},    "HI" => {"highway" => "unclassified"},
    };
    let layout = map_to_coordinates_default(ascii_map, 10.0);
    let map = buildtiles(
        &layout,
        &ways,
        &Nodes::new(),
        &Relations::new(),
        "test/data/gurka_api_minimal",
    );

    let pbf_actions: HashSet<Action> = [
        Action::Route,
        Action::TraceRoute,
        Action::OptimizedRoute,
        Action::Centroid,
        Action::TraceAttributes,
        Action::Status,
        Action::SourcesToTargets,
        Action::Isochrone,
    ]
    .into_iter()
    .collect();

    let select_all = PbfFieldSelector {
        directions: true,
        trip: true,
        status: true,
        options: true,
        matrix: true,
        isochrone: true,
        ..Default::default()
    };

    let no_options = Vec::<(&str, &str)>::new();
    for action in (Action::NoAction as i32 + 1)..=(Action::Tile as i32) {
        let action = Action::try_from(action).unwrap();
        // don't have convenient support of these in gurka yet
        if action == Action::Expansion {
            continue;
        }

        // do the regular request with json in and out
        let mut expected_json = String::new();
        let mut request_json = String::new();
        let expected_pbf = match action {
            Action::SourcesToTargets => do_action_matrix(
                action,
                &map,
                &["A", "C"],
                &["I", "G"],
                "pedestrian",
                no_options.clone(),
                None,
                Some(&mut expected_json),
                Some(&mut request_json),
            ),
            Action::Isochrone => do_action_waypoints(
                action,
                &map,
                &["A"],
                "pedestrian",
                [("/contours/0/time", "10")],
                None,
                Some(&mut expected_json),
                "break",
                Some(&mut request_json),
            ),
            Action::Tile => do_action_tile(
                action,
                &map,
                "E",
                8,
                "pedestrian",
                no_options.clone(),
                None,
                Some(&mut expected_json),
                Some(&mut request_json),
            ),
            _ => do_action_waypoints(
                action,
                &map,
                &["A", "C", "I", "G"],
                "pedestrian",
                no_options.clone(),
                None,
                Some(&mut expected_json),
                "break",
                Some(&mut request_json),
            ),
        };

        // get some clean input options for pbf requests
        let mut clean_pbf = Api::default();
        valhalla::worker::parse_api(&request_json, action, &mut clean_pbf)
            .unwrap_or_else(|e| panic!("{e:?}"));
        let clean_options = || {
            let mut o = clean_pbf.options.clone().unwrap_or_default();
            o.costings.clear();
            o
        };

        // do the request still with json out but with pbf in
        let mut json_out = Api {
            options: Some(clean_options()),
            ..Default::default()
        };
        let actual_json = do_action_api(&map, &mut json_out, None);
        assert_eq!(
            String::from_utf8_lossy(&actual_json),
            expected_json,
            "{action:?}"
        );

        // if this action supports pbf out so try that
        if pbf_actions.contains(&action) {
            let mut options = clean_options();
            options.format = Format::Pbf as i32;
            options.pbf_field_selector = Some(select_all);
            let mut pbf_out = Api {
                options: Some(options),
                ..Default::default()
            };

            let pbf_bytes = do_action_api(&map, &mut pbf_out, None);
            let actual_pbf = Api::decode(&pbf_bytes[..]);
            assert!(actual_pbf.is_ok(), "{action:?}");
            let actual_pbf = actual_pbf.unwrap_or_default();
            assert_eq!(
                trip_bytes(&actual_pbf),
                trip_bytes(&expected_pbf),
                "{action:?}"
            );
            assert!(actual_pbf.options.is_some());
            assert!(
                actual_pbf.trip.is_some()
                    || action == Action::Status
                    || action == Action::SourcesToTargets
                    || action == Action::Isochrone
            );
            assert!(
                actual_pbf.directions.is_some()
                    || action != Action::TraceRoute
                    || action != Action::Route
            );
            assert!(actual_pbf.status.is_some() || action != Action::Status);
            assert!(actual_pbf.info.is_some() || action == Action::Status);
            assert!(actual_pbf.matrix.is_some() || action != Action::SourcesToTargets);
            assert!(actual_pbf.isochrone.is_some() || action != Action::Isochrone);

            // lets try it again but this time we'll disable all the fields but one
            let mut options = clean_options();
            options.format = Format::Pbf as i32;
            options.pbf_field_selector = Some(PbfFieldSelector {
                trip: true,
                ..Default::default()
            });
            let mut slimmed = Api {
                options: Some(options),
                ..Default::default()
            };
            let pbf_bytes = do_action_api(&map, &mut slimmed, None);
            let actual_slimmed = Api::decode(&pbf_bytes[..]);
            assert!(actual_slimmed.is_ok(), "{action:?}");
            let actual_slimmed = actual_slimmed.unwrap_or_default();
            assert!(actual_slimmed.options.is_none());
            assert!(
                actual_slimmed.trip.is_some()
                    || action == Action::Status
                    || action == Action::SourcesToTargets
                    || action == Action::Isochrone
            );
            assert!(actual_slimmed.directions.is_none());
            assert!(actual_slimmed.status.is_none());
            assert!(actual_slimmed.info.is_some() || action == Action::Status);

            // lets try it one more time but this time we'll let it default to the right output
            let mut options = clean_options();
            options.format = Format::Pbf as i32;
            let mut slimmed = Api {
                options: Some(options),
                ..Default::default()
            };
            let pbf_bytes = do_action_api(&map, &mut slimmed, None);
            let actual_slimmed = Api::decode(&pbf_bytes[..]);
            assert!(actual_slimmed.is_ok(), "{action:?}");
            let actual_slimmed = actual_slimmed.unwrap_or_default();
            assert!(actual_slimmed.options.is_none());
            assert!(
                actual_slimmed.trip.is_some()
                    || action != Action::TraceAttributes
                    || action != Action::Isochrone
            );
            assert!(
                actual_slimmed.directions.is_some()
                    || action != Action::TraceRoute
                    || action != Action::Route
            );
            assert!(actual_slimmed.status.is_some() || action != Action::Status);
            assert!(actual_slimmed.info.is_some() || action == Action::Status);
            assert!(actual_slimmed.matrix.is_some() || action != Action::SourcesToTargets);
        }
    }
}

#[test]
fn pbf_api_pbf_error() {
    // we set nothing so we should get an error about having not selecting an action
    let mut api = Api::default();
    let map = Map {
        config: test_utils::make_config_default("./foobar"),
        nodes: gurka::NodeLayout::new(),
        node_osm_ids: std::collections::HashMap::new(),
        way_osm_ids: std::collections::HashMap::new(),
    };

    for _ in 0..2 {
        api.options.get_or_insert_with(Default::default).format = Format::Pbf as i32;
        let reader = test_utils::make_clean_graphreader(&map.config.get_child("mjolnir").unwrap());
        let mut actor = valhalla::Actor::new(&map.config, Some(reader)).unwrap();
        let result = actor.act(&mut api, None);
        let Err(valhalla::worker::Error::Valhalla(e)) = result else {
            panic!("We should not get to here");
        };
        let pbf_bytes = tyr::serialize_error(&e, &mut api);
        let actual = Api::decode(&pbf_bytes[..]);
        assert!(actual.is_ok());
        let actual = actual.unwrap_or_default();
        assert!(actual.options.is_none());
        assert!(actual.trip.is_none());
        assert!(actual.directions.is_none());
        assert!(actual.status.is_none());
        assert!(actual.matrix.is_none());
        assert_eq!(actual.info.unwrap_or_default().errors.len(), 1);

        // try again with an action but no locations
        api = Api::default();
        api.options.get_or_insert_with(Default::default).action = Action::Route as i32;
    }
}
