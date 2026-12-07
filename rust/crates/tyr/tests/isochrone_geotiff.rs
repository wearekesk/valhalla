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
