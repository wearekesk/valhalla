//! The GeoTIFF cases of `test/isochrone.cc`, decoded with the `tiff` crate instead of GDAL.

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

use loki::worker::{LokiDeps, LokiWorker};
use proto::options::{Action, Format, HasDenoise};
use proto::{Api, Contour, LatLng, Location, Options, lat_lng};
use std::io::Cursor;
use thor::worker::ThorWorker;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;
use tyr::isochrone_serializer::serialize_isochrones;

fn contour_time(minutes: f32) -> Contour {
    Contour {
        has_time: Some(proto::contour::HasTime::Time(minutes)),
        ..Default::default()
    }
}

fn contour_distance(km: f32) -> Contour {
    Contour {
        has_distance: Some(proto::contour::HasDistance::Distance(km)),
        ..Default::default()
    }
}

/// `{"costing":"auto","locations":[{"lon":5.042799,"lat":52.093199}],"contours":[...],
/// "format":"geotiff"}` through loki and thor, serialized.
fn geotiff(contours: Vec<Contour>) -> Vec<u8> {
    let reader = common::utrecht_reader();
    let config = common::make_config();

    let mut options = Options {
        action: Action::Isochrone as i32,
        format: Format::Geotiff as i32,
        costing_type: proto::costing::Type::Auto as i32,
        locations: vec![Location {
            ll: Some(LatLng {
                has_lat: Some(lat_lng::HasLat::Lat(52.093199)),
                has_lng: Some(lat_lng::HasLng::Lng(5.042799)),
            }),
            ..Default::default()
        }],
        contours,
        has_denoise: Some(HasDenoise::Denoise(1.0)),
        ..Default::default()
    };
    let mut warnings = Vec::new();
    sif::parse_costing_options(
        &serde_json::json!({}),
        "/costing_options",
        &mut options,
        &mut warnings,
    )
    .expect("costing options");
    let mut request = Api {
        options: Some(options),
        ..Default::default()
    };

    let deps = LokiDeps::from_config(&config, &reader, None);
    let mut loki = LokiWorker::new(&config, reader.clone(), deps).expect("loki");
    loki.isochrones(&mut request).expect("loki isochrones");
    let mut thor = ThorWorker::new(&config, Some(reader)).expect("thor");
    let mut result = thor
        .isochrones(&mut request)
        .expect("thor isochrones")
        .expect("isochrone result");
    serialize_isochrones(&mut request, &mut result.intervals, &result.grid).expect("geotiff")
}

struct Raster {
    x: usize,
    y: usize,
    bands: Vec<Vec<u16>>,
    nodata: f64,
    /// GDAL geotransform: west, pixel width, 0, north, 0, pixel height
    geo_transform: [f64; 6],
}

fn decode(bytes: &[u8]) -> Raster {
    let mut decoder = Decoder::new(Cursor::new(bytes)).expect("tiff");
    let (x, y) = decoder.dimensions().expect("dimensions");
    let samples = decoder.get_tag_u32(Tag::SamplesPerPixel).expect("samples") as usize;
    let rows_per_strip = decoder
        .get_tag_u32(Tag::RowsPerStrip)
        .expect("rows per strip");
    let strips_per_band = y.div_ceil(rows_per_strip);
    let mut bands = Vec::new();
    for b in 0..samples {
        let mut band: Vec<u16> = Vec::with_capacity((x * y) as usize);
        for s in 0..strips_per_band {
            match decoder
                .read_chunk(b as u32 * strips_per_band + s)
                .expect("strip")
            {
                DecodingResult::U16(v) => band.extend(v),
                _ => panic!("expected 16 bit samples"),
            }
        }
        bands.push(band);
    }
    let nodata = decoder
        .get_tag_ascii_string(Tag::GdalNodata)
        .expect("nodata")
        .trim_end_matches('\0')
        .parse::<f64>()
        .expect("nodata value");
    let scale = decoder
        .get_tag_f64_vec(Tag::ModelPixelScaleTag)
        .expect("scale");
    let tie = decoder
        .get_tag_f64_vec(Tag::ModelTiepointTag)
        .expect("tiepoint");
    Raster {
        x: x as usize,
        y: y as usize,
        bands,
        nodata,
        geo_transform: [
            tie[3] - tie[0] * scale[0],
            scale[0],
            0.0,
            tie[4] + tie[1] * scale[1],
            0.0,
            -scale[1],
        ],
    }
}

/// `check_raster_edges`, with the out of range reads of the C++ skipped.
fn check_raster_edges(x: usize, y: usize, data: &[u16]) {
    for i in 0..y {
        if let Some(v) = data.get(i * y) {
            assert_ne!(*v, 0);
        }
        if let Some(v) = data.get(i * y + x) {
            assert_ne!(*v, 0);
        }
    }
}

fn check_band(raster: &Raster, band: usize, expected_max: u16) {
    let data = &raster.bands[band];
    assert_ne!(raster.x, 0);
    assert_ne!(raster.y, 0);
    let min = *data.iter().min().expect("pixels");
    let max = *data
        .iter()
        .filter(|&&v| f64::from(v) != raster.nodata)
        .max()
        .expect("valid pixels");
    assert_eq!(min, 0);
    assert_eq!(max, expected_max);
    assert_eq!(raster.nodata, f64::from(u16::MAX));
    check_raster_edges(raster.x, raster.y, data);
    assert!(data.iter().any(|&v| v > 0 && v < max));
}

#[test]
fn isochrones_test_geotiff_output_distance() {
    let raster = decode(&geotiff(vec![contour_distance(1.0)]));
    assert_eq!(raster.bands.len(), 1);
    check_band(&raster, 0, 1197);
}

#[test]
fn isochrones_test_geotiff_output_time() {
    let raster = decode(&geotiff(vec![contour_time(1.0)]));
    assert!(raster.x > 0);
    assert!(raster.y > 0);
    check_band(&raster, 0, 2768);
}

#[test]
fn isochrones_test_geotiff_output_time_distance() {
    let raster = decode(&geotiff(vec![contour_time(1.0), contour_distance(2.0)]));
    assert_eq!(raster.bands.len(), 2);
    // upstream iterates iota(1, 2), i.e. only the time band
    check_band(&raster, 0, 2768);
}

#[test]
fn isochrones_test_geotiff_vertical_orientation() {
    let raster = decode(&geotiff(vec![contour_distance(1.0)]));
    let gt = raster.geo_transform;
    let top_y = gt[3];
    let bottom_y = gt[3] + raster.y as f64 * gt[5];
    assert!(top_y > bottom_y);
}

#[test]
fn isochrones_test_geotiff_start_point_is_zero() {
    let raster = decode(&geotiff(vec![contour_time(1.0)]));
    let gt = raster.geo_transform;
    let (west, pixel_width, north, pixel_height) = (gt[0], gt[1], gt[3], gt[5]);
    let (lon, lat) = (5.042799, 52.093199);
    let col = ((lon - west) / pixel_width).floor() as usize;
    let row = ((lat - north) / pixel_height).floor() as usize;
    assert_eq!(raster.bands[0][row * raster.x + col], 0);
}

/// One raw IFD entry: (tag, type, count, value bytes).
type IfdEntry = (u16, u16, u32, Vec<u8>);

/// Reads the first IFD of a little-endian classic TIFF checking the TIFF 6.0 layout rules: the
/// IFD and every out-of-line value start on a word boundary, entries ascend by tag, and the IFD
/// is the only one.
fn read_ifd(bytes: &[u8]) -> Vec<IfdEntry> {
    let u16_at = |o: usize| u16::from_le_bytes([bytes[o], bytes[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()) as usize;
    assert_eq!(&bytes[0..4], b"II\x2a\x00");
    let ifd = u32_at(4);
    assert_eq!(ifd % 2, 0, "IFD offset must be even");
    let n = u16_at(ifd) as usize;
    let mut entries = Vec::with_capacity(n);
    for i in 0..n {
        let e = ifd + 2 + i * 12;
        let (tag, typ, count) = (u16_at(e), u16_at(e + 2), u32_at(e + 4));
        let size = match typ {
            1 | 2 | 6 | 7 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => panic!("tag {tag}: unknown type {typ}"),
        } * count;
        let at = if size <= 4 {
            e + 8
        } else {
            let o = u32_at(e + 8);
            assert_eq!(o % 2, 0, "tag {tag}: value offset must be even");
            assert!(o + size <= bytes.len(), "tag {tag}: value out of the file");
            o
        };
        entries.push((tag, typ, count as u32, bytes[at..at + size].to_vec()));
    }
    assert_eq!(u32_at(ifd + 2 + n * 12), 0, "a single IFD");
    let tags: Vec<u16> = entries.iter().map(|e| e.0).collect();
    assert!(
        tags.windows(2).all(|w| w[0] < w[1]),
        "IFD entries must ascend: {tags:?}"
    );
    entries
}

fn shorts_of(entries: &[IfdEntry], tag: u16) -> Vec<u16> {
    let e = entries
        .iter()
        .find(|e| e.0 == tag)
        .unwrap_or_else(|| panic!("tag {tag} missing"));
    assert_eq!(e.1, 3, "tag {tag} is SHORT");
    e.3.chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect()
}

fn check_tiff_and_geotiff_spec(bytes: &[u8], bands: u16) {
    let entries = read_ifd(bytes);
    let has = |tag: u16| entries.iter().any(|e| e.0 == tag);

    // TIFF 6.0 grayscale baseline: required fields
    for tag in [256, 257, 258, 259, 262, 273, 277, 278, 279, 282, 283, 296] {
        assert!(has(tag), "required tag {tag} missing");
    }
    assert_eq!(shorts_of(&entries, 262), [1], "MinIsBlack");
    assert_eq!(shorts_of(&entries, 259), [32773], "PackBits");
    assert_eq!(shorts_of(&entries, 277), [bands]);
    assert_eq!(shorts_of(&entries, 258), vec![16; bands as usize]);
    assert_eq!(shorts_of(&entries, 339), vec![1; bands as usize]);
    assert_eq!(shorts_of(&entries, 284), [2], "separate planes");
    for tag in [282, 283] {
        let e = entries.iter().find(|e| e.0 == tag).unwrap();
        assert_eq!((e.1, e.2), (5, 1), "tag {tag} is one RATIONAL");
        assert_ne!(u32::from_le_bytes(e.3[4..8].try_into().unwrap()), 0);
    }
    // one photometric channel, so every further sample is an extra sample
    if bands > 1 {
        assert_eq!(shorts_of(&entries, 338), vec![0; bands as usize - 1]);
    } else {
        assert!(!has(338));
    }

    // a strip per RowsPerStrip rows, per plane, each in the file
    let mut decoder = Decoder::new(Cursor::new(bytes)).expect("tiff");
    let (_, height) = decoder.dimensions().expect("dimensions");
    let rows = decoder
        .get_tag_u32(Tag::RowsPerStrip)
        .expect("rows per strip");
    let offsets = decoder.get_tag_u32_vec(Tag::StripOffsets).expect("offsets");
    let counts = decoder
        .get_tag_u32_vec(Tag::StripByteCounts)
        .expect("counts");
    let strips = (height.div_ceil(rows) * u32::from(bands)) as usize;
    assert_eq!((offsets.len(), counts.len()), (strips, strips));
    for (o, c) in offsets.iter().zip(&counts) {
        assert!((o + c) as usize <= bytes.len());
    }

    // ASCII values are NUL terminated
    for tag in [270, 42112, 42113] {
        let e = entries.iter().find(|e| e.0 == tag).unwrap();
        assert_eq!(e.1, 2);
        assert_eq!(e.3.last(), Some(&0), "tag {tag} NUL");
        assert!(
            !e.3[..e.3.len() - 1].contains(&0),
            "tag {tag} single string"
        );
    }

    // GeoTIFF 1.1: header {1, 1, 0|1, n}, n sorted keys of 4 shorts, all inline SHORTs
    let keys = shorts_of(&entries, 34735);
    assert_eq!(&keys[0..2], &[1, 1]);
    assert!(keys[2] <= 1);
    let n = keys[3] as usize;
    assert_eq!(keys.len(), 4 + 4 * n);
    let ids: Vec<u16> = keys[4..].chunks(4).map(|k| k[0]).collect();
    assert!(
        ids.windows(2).all(|w| w[0] < w[1]),
        "geokeys must ascend: {ids:?}"
    );
    for key in keys[4..].chunks(4) {
        assert_eq!(
            (key[1], key[2]),
            (0, 1),
            "key {} is an inline SHORT",
            key[0]
        );
    }
    let value = |id: u16| keys[4..].chunks(4).find(|k| k[0] == id).map(|k| k[3]);
    assert_eq!(value(1024), Some(2), "ModelTypeGeographic");
    assert_eq!(value(2048), Some(4326), "GCS_WGS_84");
    assert_eq!(value(2054), Some(9102), "Angular_Degree");
    let scale = decoder
        .get_tag_f64_vec(Tag::ModelPixelScaleTag)
        .expect("scale");
    assert_eq!(scale.len(), 3);
    assert!(scale[0] > 0.0 && scale[1] > 0.0);
    assert_eq!(
        decoder
            .get_tag_f64_vec(Tag::ModelTiepointTag)
            .expect("tie")
            .len(),
        6
    );
}

#[test]
fn isochrones_geotiff_follows_tiff_and_geotiff_specs() {
    check_tiff_and_geotiff_spec(&geotiff(vec![contour_time(1.0)]), 1);
    check_tiff_and_geotiff_spec(&geotiff(vec![contour_distance(1.0)]), 1);
    check_tiff_and_geotiff_spec(&geotiff(vec![contour_time(1.0), contour_distance(2.0)]), 2);
}
