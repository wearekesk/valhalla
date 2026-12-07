//! `Isochrones.Basic` of `test/isochrone.cc` through loki, thor and the GeoJSON serializer.

#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::doc_markdown
)]

mod common;

#[path = "common/iso_cases.rs"]
mod iso_cases;

use loki::worker::{LokiDeps, LokiWorker};
use midgard::pointll::PointLL;
use midgard::polyline2::Polyline2;
use proto::options::{Action, Format, HasDenoise, HasGeneralize};
use proto::{Api, Contour, LatLng, Location, Options, lat_lng};
use serde_json::Value;
use thor::worker::ThorWorker;
use tyr::isochrone_serializer::serialize_isochrones;

/// The parts of `ParseApi` the isochrone requests of the test use.
fn parse_request(text: &str) -> Api {
    let doc: Value = serde_json::from_str(text).expect("request json");
    let costing = match doc["costing"].as_str() {
        Some("bicycle") => proto::costing::Type::Bicycle,
        _ => proto::costing::Type::Auto,
    };
    let locations = doc["locations"]
        .as_array()
        .expect("locations")
        .iter()
        .map(|l| Location {
            ll: Some(LatLng {
                has_lat: Some(lat_lng::HasLat::Lat(l["lat"].as_f64().unwrap())),
                has_lng: Some(lat_lng::HasLng::Lng(l["lon"].as_f64().unwrap())),
            }),
            ..Default::default()
        })
        .collect();
    let contours = doc["contours"]
        .as_array()
        .expect("contours")
        .iter()
        .map(|c| Contour {
            has_time: c["time"]
                .as_f64()
                .map(|t| proto::contour::HasTime::Time(t as f32)),
            has_distance: c["distance"]
                .as_f64()
                .map(|d| proto::contour::HasDistance::Distance(d as f32)),
            ..Default::default()
        })
        .collect();
    let mut options = Options {
        action: Action::Isochrone as i32,
        format: Format::Json as i32,
        costing_type: costing as i32,
        locations,
        contours,
        polygons: doc["polygons"].as_bool().unwrap_or(false),
        show_locations: doc["show_locations"].as_bool().unwrap_or(false),
        has_denoise: Some(HasDenoise::Denoise(
            (doc["denoise"].as_f64().unwrap_or(1.0) as f32).clamp(0.0, 1.0),
        )),
        has_generalize: doc["generalize"]
            .as_f64()
            .map(|g| HasGeneralize::Generalize(g as f32)),
        ..Default::default()
    };
    let mut warnings = Vec::new();
    sif::parse_costing_options(&doc, "/costing_options", &mut options, &mut warnings)
        .expect("costing options");
    Api {
        options: Some(options),
        ..Default::default()
    }
}

fn coords(v: &Value) -> Vec<PointLL> {
    v.as_array()
        .expect("ring")
        .iter()
        .map(|c| PointLL::new(c[0].as_f64().unwrap(), c[1].as_f64().unwrap()))
        .collect()
}

/// `test_iso_shape_equality`
fn assert_shape_equality(actual: &Value, expected: &Value) {
    let tolerance = if cfg!(target_arch = "aarch64") {
        200.0
    } else {
        41.0
    };
    let (actual, expected) = (coords(actual), coords(expected));
    let hd = Polyline2::<PointLL>::hausdorff_distance(&expected, &actual);
    assert!(
        hd <= tolerance,
        "shape exceeds tolerance by {}",
        hd - tolerance
    );
}

/// `try_isochrone`
fn try_isochrone(request: &str, expected: &str) {
    let reader = common::utrecht_reader();
    let config = common::make_config();
    let mut api = parse_request(request);
    let deps = LokiDeps::from_config(&config, &reader, None);
    let mut loki = LokiWorker::new(&config, reader.clone(), deps).expect("loki");
    loki.isochrones(&mut api).expect("loki isochrones");
    let mut thor = ThorWorker::new(&config, Some(reader)).expect("thor");
    let mut result = thor
        .isochrones(&mut api)
        .expect("thor isochrones")
        .expect("isochrone result");
    let bytes = serialize_isochrones(&mut api, &mut result.intervals, &result.grid).expect("json");

    let response: Value = serde_json::from_slice(&bytes).expect("response json");
    let expected: Value = serde_json::from_str(expected).expect("expected json");
    let features = expected["features"].as_array().unwrap();
    assert_eq!(
        response["features"].as_array().unwrap().len(),
        features.len()
    );

    for (i, expected_feature) in features.iter().enumerate() {
        let actual_feature = &response["features"][i];
        assert_eq!(actual_feature["properties"], expected_feature["properties"]);

        let actual_type = actual_feature["geometry"]["type"].as_str().unwrap();
        let expected_type = expected_feature["geometry"]["type"].as_str().unwrap();
        assert_eq!(actual_type, expected_type);

        let actual_coords = &actual_feature["geometry"]["coordinates"];
        let expected_coords = &expected_feature["geometry"]["coordinates"];
        match expected_type {
            "Point" => {
                for k in 0..2 {
                    let d =
                        actual_coords[k].as_f64().unwrap() - expected_coords[k].as_f64().unwrap();
                    assert!(d.abs() <= 0.00002);
                }
            }
            "LineString" | "MultiPoint" => assert_shape_equality(actual_coords, expected_coords),
            "Polygon" => {
                for j in 0..actual_coords.as_array().unwrap().len() {
                    assert_shape_equality(&actual_coords[j], &expected_coords[j]);
                }
            }
            _ => {
                let polys = actual_coords.as_array().unwrap();
                assert_eq!(polys.len(), expected_coords.as_array().unwrap().len());
                for (j, poly) in polys.iter().enumerate() {
                    for k in 0..poly.as_array().unwrap().len() {
                        assert_shape_equality(&actual_coords[j][k], &expected_coords[j][k]);
                    }
                }
            }
        }
    }
}

#[test]
fn isochrones_basic() {
    for (request, expected) in iso_cases::CASES {
        try_isochrone(request, expected);
    }
}
