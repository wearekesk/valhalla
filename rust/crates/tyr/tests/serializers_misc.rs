//! Byte-exact outputs of the matrix, height, transit_available and expansion serializers on
//! hand-built responses, with the expectations derived from the C++ writer calls (rapidjson
//! truncates to the max decimal places and drops trailing zeros).

#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::float_cmp,
    clippy::doc_markdown
)]

use midgard::pointll::INVALID_LL;
use proto::matrix::Algorithm;
use proto::options::{
    Action, ExpansionProperties, Format, HasEncodedPolyline, HasHeightPrecision, HasId,
    HasShapeFormat, HasVerbose,
};
use proto::{
    Api, CodedDescription, Correlation, Expansion, Info, LatLng, Location, Matrix, Options,
    PathEdge, ShapeFormat, lat_lng,
};
use thor::matrixalgorithm::{K_INVALID_HEADING, K_MAX_COST};
use tyr::expansion_serializer::serialize_expansion;
use tyr::height_serializer::serialize_height;
use tyr::matrix_serializer::serialize_matrix;
use tyr::transit_available_serializer::serialize_transit_available;

fn ll(lng: f64, lat: f64) -> LatLng {
    LatLng {
        has_lat: Some(lat_lng::HasLat::Lat(lat)),
        has_lng: Some(lat_lng::HasLng::Lng(lng)),
    }
}

fn correlated(lng: f64, lat: f64, name: &str) -> Location {
    Location {
        ll: Some(ll(lng, lat)),
        name: name.to_string(),
        correlation: Some(Correlation {
            edges: vec![PathEdge {
                ll: Some(ll(lng, lat)),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn matrix_api(verbose: bool, format: Format) -> Api {
    let n = 2;
    Api {
        options: Some(Options {
            action: Action::SourcesToTargets as i32,
            format: format as i32,
            sources: vec![correlated(5.25, 52.5, "src")],
            targets: vec![correlated(5.125, 52.75, ""), Location::default()],
            has_verbose: Some(HasVerbose::Verbose(verbose)),
            has_shape_format: Some(HasShapeFormat::ShapeFormat(ShapeFormat::NoShape as i32)),
            has_id: Some(HasId::Id("abc".into())),
            ..Default::default()
        }),
        matrix: Some(Matrix {
            algorithm: Algorithm::CostMatrix as i32,
            times: vec![10.7, K_MAX_COST],
            distances: vec![1500, K_MAX_COST as u32],
            costs: vec![12.5, 0.0],
            date_times: vec![String::new(); n],
            time_zone_offsets: vec![String::new(); n],
            time_zone_names: vec![String::new(); n],
            begin_heading: vec![90.25, K_INVALID_HEADING],
            end_heading: vec![K_INVALID_HEADING; n],
            begin_lat: vec![52.123_456_7, INVALID_LL],
            begin_lon: vec![INVALID_LL; n],
            end_lat: vec![INVALID_LL; n],
            end_lon: vec![INVALID_LL; n],
            ..Default::default()
        }),
        info: Some(Info {
            warnings: vec![CodedDescription {
                description: "w".into(),
                code: 1,
            }],
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("utf8")
}

#[test]
fn matrix_slim_json() {
    let mut api = matrix_api(false, Format::Json);
    assert_eq!(
        text(serialize_matrix(&mut api)),
        r#"{"sources_to_targets":{"durations":[[10,null]],"distances":[[1.5,null]]},"units":"kilometers","algorithm":"costmatrix","id":"abc","warnings":[{"code":1,"text":"w"}]}"#
    );
}

#[test]
fn matrix_verbose_json() {
    let mut api = matrix_api(true, Format::Json);
    api.options.as_mut().unwrap().targets[1] = correlated(5.0, 52.0, "t");
    assert_eq!(
        text(serialize_matrix(&mut api)),
        concat!(
            r#"{"sources_to_targets":[[{"from_index":0,"to_index":0,"time":10,"distance":1.5,"cost":12.5,"begin_heading":90.2,"begin_lat":52.123456},"#,
            r#"{"from_index":0,"to_index":1,"time":null,"distance":null,"cost":null}]],"#,
            r#""sources":[{"lat":52.5,"lon":5.25,"name":"src"}],"targets":[{"lat":52.75,"lon":5.125},{"lat":52.0,"lon":5.0,"name":"t"}],"#,
            r#""units":"kilometers","algorithm":"costmatrix","id":"abc","warnings":[{"code":1,"text":"w"}]}"#
        )
    );
}

#[test]
fn matrix_osrm() {
    let mut api = matrix_api(false, Format::Osrm);
    let out = text(serialize_matrix(&mut api));
    assert!(out.starts_with(r#"{"code":"Ok","sources":[{"location":[5.25,52.5],"name":"","distance":0.0}],"destinations":[{"location":[5.125,52.75],"name":"","distance":0.0},null],"#));
    assert!(out.ends_with(
        r#""durations":[[10,null]],"distances":[[1500.0,null]],"algorithm":"costmatrix"}"#
    ));
}

#[test]
fn matrix_expansion_is_empty() {
    let mut api = matrix_api(false, Format::Json);
    api.options.as_mut().unwrap().action = Action::Expansion as i32;
    assert_eq!(serialize_matrix(&mut api), Vec::<u8>::new());
}

#[test]
fn height_postings() {
    let api = Api {
        options: Some(Options {
            shape: vec![Location {
                ll: Some(ll(5.5, 52.25)),
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        serialize_height(&api, &[12.5, -32768.0], &[]),
        r#"{"shape":[{"lat":52.25,"lon":5.5}],"height":[13,null]}"#
    );
}

#[test]
fn height_ranges() {
    let api = Api {
        options: Some(Options {
            has_encoded_polyline: Some(HasEncodedPolyline::EncodedPolyline("abc".into())),
            has_height_precision: Some(HasHeightPrecision::HeightPrecision(1)),
            has_id: Some(HasId::Id("x".into())),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        serialize_height(&api, &[12.46, -32768.0], &[0.0, 8467.0]),
        r#"{"encoded_polyline":"abc","range_height":[[0.0,12.4],[8467.0,null]],"id":"x"}"#
    );
}

#[test]
fn transit_available() {
    let api = Api {
        options: Some(Options {
            locations: vec![Location {
                ll: Some(ll(5.1, 52.2)),
                has_radius: Some(proto::location::HasRadius::Radius(10)),
                transit_available: true,
                ..Default::default()
            }],
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        serialize_transit_available(&api),
        r#"[{"input_lat":52.2,"input_lon":5.1,"radius":10,"istransit":true}]"#
    );
}

#[test]
fn expansion_geojson() {
    let geometry = proto::expansion::Geometry {
        coords: vec![5_000_000, 52_000_000, 5_100_000, 52_100_000],
    };
    let mut api = Api {
        options: Some(Options {
            expansion_properties: vec![
                ExpansionProperties::Duration as i32,
                ExpansionProperties::EdgeStatus as i32,
                ExpansionProperties::FlowSources as i32,
                ExpansionProperties::TravelMode as i32,
            ],
            ..Default::default()
        }),
        expansion: Some(Expansion {
            geometries: vec![geometry],
            durations: vec![7],
            edge_status: vec![1],
            flow_sources: vec![5],
            travel_modes: vec![0],
            ..Default::default()
        }),
        ..Default::default()
    };
    assert_eq!(
        text(serialize_expansion(&mut api, "bidirectional_a*")),
        concat!(
            r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"LineString","#,
            r#""coordinates":[[5.0,52.0],[5.1,52.1]]},"properties":{"duration":7,"edge_status":"s","#,
            r#""flow_mask_current":false,"flow_mask_predicted":true,"flow_mask_free_flow":true,"#,
            r#""flow_mask_constrained":false,"travel_mode":"drive"}}],"properties":{"algorithm":"bidirectional_a*"}}"#
        )
    );

    api.options.as_mut().unwrap().expansion_properties.clear();
    assert_eq!(
        text(serialize_expansion(&mut api, "dijkstras")),
        r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"LineString","coordinates":[[5.0,52.0],[5.1,52.1]]},"properties":{}}],"properties":{"algorithm":"dijkstras"}}"#
    );
}
