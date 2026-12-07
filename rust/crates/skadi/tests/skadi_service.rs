//! Library-level part of `test/skadi_service.cc`: the `height` arrays of its responses.
//!
//! The HTTP round trip, request parsing and `range_height` (distance accumulation) belong to
//! loki/tyr and are ported with them.
#![allow(clippy::cast_possible_truncation, clippy::float_cmp)]

mod common;

use common::{path_str, tile_bytes, write_raw};
use skadi::{Sample, get_no_data_value};

const SHAPE: [(f64, f64); 6] = [
    (-76.504_916, 40.712_431),
    (-76.605_259, 40.712_275),
    (-76.805_694, 40.712_122),
    (-76.884_916, 40.722_431),
    (-76.905_259, 40.812_275),
    (-76.965_694, 40.912_122),
];

const ENCODED_POLYLINE: &str = concat!(
    r"s{cplAfiz{pCa]xBxBx`AhC|gApBrz@{[hBsZhB_c@rFodDbRaG\ypAfDec@l@",
    r"mrBnHg|@?}TzAia@dFw^xKqWhNe^hWegBfvAcGpG{dAdy@_`CpoBqGfC_SnI{KrFgx@?ofA_Tus@c[qfAgw@s_Agc@",
    r"}^}JcF{@_Dz@eFfEsArEs@pHm@pg@wDpkEx\vjT}Djj@eUppAeKzj@eZpuE_IxaIcF~|@cBngJiMjj@_I`",
    r"HwXlJuO^kKj@gJkAeaBy`AgNoHwDkAeELwD|@uDfC_i@bq@mOjUaCvDqBrEcAbGWbG|@jVd@",
    r"rPkAbGsAfDqBvCaIrFsP~RoNjWajBlnD{OtZoNfXyBtE{B~HyAtEsFhL_DvDsGrF_I`HwDpGoH|T_",
    r"IzLaMzKuOrFqfAbPwCl@_h@fN}OnI",
);

const POLYLINE_HEIGHTS: &[i64] = &[
    258, 258, 259, 257, 255, 253, 246, 245, 233, 233, 221, 216, 223, 227, 227, 228, 230, 232, 236,
    251, 251, 251, 251, 251, 254, 258, 267, 283, 289, 298, 308, 316, 318, 320, 322, 323, 324, 328,
    359, 445, 452, 463, 463, 448, 405, 393, 336, 329, 326, 316, 311, 309, 308, 289, 291, 292, 292,
    291, 289, 278, 279, 279, 280, 281, 281, 280, 281, 281, 282, 282, 282, 280, 276, 251, 248, 247,
    246, 244, 243, 240, 239, 239, 238, 239, 241, 241, 239, 236, 221, 221, 225, 224,
];

/// midgard `Shape5Decoder` at 1e-6 precision, yielding `(lon, lat)`.
fn decode6(encoded: &str) -> Vec<(f64, f64)> {
    let mut bytes = encoded.bytes();
    let mut read_varint = || -> Option<i32> {
        let (mut result, mut shift) = (0i32, 0);
        loop {
            let byte = i32::from(bytes.next()?) - 63;
            result |= (byte & 0x1f) << shift;
            shift += 5;
            if byte < 0x20 {
                break;
            }
        }
        Some(if result & 1 == 1 {
            !(result >> 1)
        } else {
            result >> 1
        })
    };
    let (mut lat, mut lon) = (0i32, 0i32);
    let mut points = Vec::new();
    while let (Some(dlat), Some(dlon)) = (read_varint(), read_varint()) {
        lat += dlat;
        lon += dlon;
        points.push((f64::from(lon) * 1e-6, f64::from(lat) * 1e-6));
    }
    points
}

/// tyr `serialize_height` with `height_precision` 0: rounded, `None` for voids.
fn serialize(heights: &[f64]) -> Vec<Option<i64>> {
    heights
        .iter()
        .map(|&h| (h != get_no_data_value()).then(|| h.round() as i64))
        .collect()
}

fn sample() -> (tempfile::TempDir, Sample) {
    let dir = tempfile::tempdir().unwrap();
    // the service test stores the tile at the root of the elevation directory
    write_raw(&dir.path().join("N40W077.hgt"), &tile_bytes());
    let config = serde_json::json!({ "additional_data": { "elevation": path_str(dir.path()) } });
    let s = Sample::from_config(&config);
    (dir, s)
}

#[test]
fn test_requests_shape_heights() {
    let (_dir, s) = sample();
    let heights = serialize(&s.get_all(SHAPE));
    let expected: Vec<_> = [307, 272, 204, 204, 180, 198]
        .into_iter()
        .map(Some)
        .collect();
    assert_eq!(heights, expected);
}

#[test]
fn test_requests_encoded_polyline_heights() {
    let (_dir, s) = sample();
    let shape = decode6(ENCODED_POLYLINE);
    let heights = serialize(&s.get_all(&shape));
    let expected: Vec<_> = POLYLINE_HEIGHTS.iter().copied().map(Some).collect();
    assert_eq!(heights, expected);
}
