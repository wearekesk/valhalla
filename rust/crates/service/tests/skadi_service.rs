//! Port of the http round trip of `test/skadi_service.cc`: `/height` over GET and POST, with
//! a shape or an encoded polyline, with and without `range`, through the service's request
//! handling. The stand-in backend reports the raw heights and ranges; tyr's json of them is
//! D2's (`skadi/tests/skadi_service.rs` checks the heights against the sampler directly).
#![allow(clippy::cast_possible_truncation, clippy::unreadable_literal)]

#[path = "../../valhalla/tests/common/mod.rs"]
mod common;
#[path = "../../skadi/tests/common/pixels.rs"]
mod pixels;

use bytes::Bytes;
use common::{ProtoBackend, make_config};
use serde_json::Value;
use service::{Actor, Request, Stats, handle};

const SHAPE: &str = r#"[{"lat":40.712431, "lon":-76.504916},{"lat":40.712275, "lon":-76.605259},{"lat":40.712122, "lon":-76.805694},{"lat":40.722431, "lon":-76.884916},{"lat":40.812275, "lon":-76.905259},{"lat":40.912122, "lon":-76.965694}]"#;

const POLYLINE: &str = concat!(
    r"s{cplAfiz{pCa]xBxBx`AhC|gApBrz@{[hBsZhB_c@rFodDbRaG\\ypAfDec@l@",
    r"mrBnHg|@?}TzAia@dFw^xKqWhNe^hWegBfvAcGpG{dAdy@_`CpoBqGfC_SnI{KrFgx@?ofA_Tus@c[qfAgw@s_Agc@",
    r"}^}JcF{@_Dz@eFfEsArEs@pHm@pg@wDpkEx\\vjT}Djj@eUppAeKzj@eZpuE_IxaIcF~|@cBngJiMjj@_I`",
    r"HwXlJuO^kKj@gJkAeaBy`AgNoHwDkAeELwD|@uDfC_i@bq@mOjUaCvDqBrEcAbGWbG|@jVd@",
    r"rPkAbGsAfDqBvCaIrFsP~RoNjWajBlnD{OtZoNfXyBtE{B~HyAtEsFhL_DvDsGrF_I`HwDpGoH|T_",
    r"IzLaMzKuOrFqfAbPwCl@_h@fN}OnI",
);

const SHAPE_RANGE_HEIGHT: [[i64; 2]; 6] = [
    [0, 307],
    [8467, 272],
    [25380, 204],
    [32162, 204],
    [42309, 180],
    [54533, 198],
];

const POLYLINE_RANGE_HEIGHT: &[[i64; 2]] = &[
    [0, 258],
    [54, 258],
    [143, 259],
    [242, 257],
    [323, 255],
    [374, 253],
    [424, 246],
    [489, 245],
    [785, 233],
    [799, 233],
    [945, 221],
    [1009, 216],
    [1215, 223],
    [1324, 227],
    [1364, 227],
    [1426, 228],
    [1485, 230],
    [1533, 232],
    [1598, 236],
    [1817, 251],
    [1836, 251],
    [1983, 251],
    [2259, 251],
    [2275, 251],
    [2313, 254],
    [2339, 258],
    [2441, 267],
    [2571, 283],
    [2672, 289],
    [2821, 298],
    [2946, 308],
    [3005, 316],
    [3018, 318],
    [3027, 320],
    [3042, 322],
    [3052, 323],
    [3066, 324],
    [3121, 328],
    [3397, 359],
    [4322, 445],
    [4382, 452],
    [4499, 463],
    [4562, 463],
    [4856, 448],
    [5292, 405],
    [5377, 393],
    [5864, 336],
    [5928, 329],
    [5949, 326],
    [5998, 316],
    [6028, 311],
    [6050, 309],
    [6070, 308],
    [6266, 289],
    [6296, 291],
    [6307, 292],
    [6318, 292],
    [6329, 291],
    [6340, 289],
    [6441, 278],
    [6483, 279],
    [6494, 279],
    [6505, 280],
    [6516, 281],
    [6527, 281],
    [6559, 280],
    [6583, 281],
    [6595, 281],
    [6603, 282],
    [6612, 282],
    [6633, 282],
    [6674, 280],
    [6717, 276],
    [7022, 251],
    [7070, 248],
    [7113, 247],
    [7125, 246],
    [7140, 244],
    [7150, 243],
    [7173, 240],
    [7185, 239],
    [7203, 239],
    [7225, 238],
    [7240, 239],
    [7274, 241],
    [7300, 241],
    [7331, 239],
    [7362, 236],
    [7492, 221],
    [7500, 221],
    [7576, 225],
    [7610, 224],
];

/// `create_tile`: the N40W077 tile of the recorded pixels in the elevation directory.
fn create_tile(elevation_dir: &std::path::Path) {
    let mut tile = vec![0i16; skadi::HGT_PIXELS];
    for &(i, v) in pixels::PIXELS {
        tile[i] = v;
    }
    let bytes: Vec<u8> = tile.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::create_dir_all(elevation_dir).unwrap();
    std::fs::write(elevation_dir.join("N40W077.hgt"), bytes).unwrap();
}

fn request(method: &str, json: &str) -> Request {
    match method {
        "GET" => Request::new(
            "GET",
            "/height",
            Some(&format!(
                "json={}",
                form_urlencoded::byte_serialize(json.as_bytes()).collect::<String>()
            )),
            None,
            Bytes::new(),
        ),
        _ => Request::new("POST", "/height", None, None, Bytes::from(json.to_string())),
    }
}

#[test]
fn skadi_service_test_requests() {
    let run_dir = std::env::temp_dir().join(format!("skadi_service_tmp_{}", std::process::id()));
    let config = make_config(run_dir.to_str().unwrap(), &[]);
    create_tile(&run_dir.join("elevation"));
    std::fs::create_dir_all(&run_dir).unwrap();
    let mut actor = Actor::with_backend(&config, None, Box::new(ProtoBackend), false).unwrap();
    let stats = Stats::new(&config);

    let shape = format!(r#"{{"range":true,"shape":{SHAPE}}}"#);
    let polyline = format!(r#"{{"range":true,"encoded_polyline":"{POLYLINE}"}}"#);
    let shape_no_range = format!(r#"{{"shape":{SHAPE}}}"#);
    let polyline_no_range = format!(r#"{{"encoded_polyline":"{POLYLINE}"}}"#);
    let cases: [(&str, &str, &[[i64; 2]]); 8] = [
        ("POST", &shape, &SHAPE_RANGE_HEIGHT),
        ("POST", &polyline, POLYLINE_RANGE_HEIGHT),
        ("GET", &shape, &SHAPE_RANGE_HEIGHT),
        ("GET", &polyline, POLYLINE_RANGE_HEIGHT),
        ("POST", &shape_no_range, &SHAPE_RANGE_HEIGHT),
        ("POST", &polyline_no_range, POLYLINE_RANGE_HEIGHT),
        ("GET", &shape_no_range, &SHAPE_RANGE_HEIGHT),
        ("GET", &polyline_no_range, POLYLINE_RANGE_HEIGHT),
    ];
    for (i, (method, json, expected)) in cases.into_iter().enumerate() {
        let response = handle(&mut actor, &stats, &request(method, json), None, false);
        assert_eq!(
            response.status,
            200,
            "case {i}: {}",
            String::from_utf8_lossy(&response.body)
        );
        assert_eq!(
            response.header("Content-type"),
            Some("application/json;charset=utf-8")
        );
        let body: Value = serde_json::from_slice(&response.body).unwrap();
        let heights: Vec<i64> = body["height"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h.as_f64().unwrap().round() as i64)
            .collect();
        let expected_heights: Vec<i64> = expected.iter().map(|p| p[1]).collect();
        assert_eq!(heights, expected_heights, "case {i}");
        let ranges = body["range"].as_array().unwrap();
        if i < 4 {
            let ranges: Vec<i64> = ranges
                .iter()
                .map(|r| r.as_f64().unwrap().round() as i64)
                .collect();
            let expected_ranges: Vec<i64> = expected.iter().map(|p| p[0]).collect();
            assert_eq!(ranges, expected_ranges, "case {i}");
        } else {
            assert!(ranges.is_empty(), "case {i}");
        }
    }
    std::fs::remove_dir_all(&run_dir).unwrap();
}
