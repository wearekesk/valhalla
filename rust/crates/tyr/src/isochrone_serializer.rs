//! `src/tyr/isochrone_serializer.cc`: isochrone contours as `GeoJSON` or pbf, and the isochrone
//! grid as a `GeoTIFF`.

use std::fmt::Write as _;

use errors::ValhallaError;
use json::WriterWrapper;
use midgard::gridded_data::{ContourInterval, Contours, GriddedData, NODATA_VALUE};
use midgard::pointll::PointLL;
use proto::Api;
use proto::contour::{HasDistance, HasTime};
use proto::options::Format;
use thor::isochrone::{fill_isochrone_pbf, generate_contours, group_contours, interval_color};

use crate::matrix_serializer::id;
use crate::pbx::{self, Msg};
use crate::serializers::{K_COORDINATE_PRECISION, serialize_pbf, serialize_warnings};

fn add_locations(request: &Api, writer: &mut WriterWrapper) {
    for (idx, location) in request.options.get().locations.iter().enumerate() {
        writer.start_object();
        writer.start_object_named("geometry");
        writer.start_array_named("coordinates");
        // the snapped points as one MultiPoint, without the duplicates of a snapped node
        let mut snapped_points: Vec<PointLL> = Vec::new();
        writer.set_precision(K_COORDINATE_PRECISION);
        for path_edge in &location.correlation.get().edges {
            let ll = path_edge.ll.get();
            let snapped = PointLL::new(pbx::lng(ll), pbx::lat(ll));
            if !snapped_points.contains(&snapped) {
                snapped_points.push(snapped);
                writer.start_array();
                writer.value(&snapped.lng());
                writer.value(&snapped.lat());
                writer.end_array();
            }
        }
        writer.end_array();
        writer.kv("type", "MultiPoint");
        writer.end_object();
        writer.start_object_named("properties");
        writer.kv("location_index", &(idx as u64));
        writer.kv("type", "snapped");
        writer.end_object();
        writer.kv("type", "Feature");
        writer.end_object();

        let input_latlng = location.ll.get();
        writer.start_object();
        writer.start_object_named("geometry");
        writer.start_array_named("coordinates");
        writer.value(&pbx::lng(input_latlng));
        writer.value(&pbx::lat(input_latlng));
        writer.end_array();
        writer.kv("type", "Point");
        writer.end_object();
        writer.start_object_named("properties");
        writer.kv("location_index", &(idx as u64));
        writer.kv("type", "input");
        writer.end_object();
        writer.kv("type", "Feature");
        writer.end_object();
    }
}

fn serialize_isochrone_json(
    request: &Api,
    intervals: &[ContourInterval],
    contours: &Contours,
    show_locations: bool,
    polygons: bool,
) -> String {
    let mut writer = WriterWrapper::new(4096);
    writer.start_object();
    writer.start_array_named("features");
    for (i, (interval, interval_contours)) in intervals.iter().zip(contours).enumerate() {
        let hex = interval_color(intervals, i);

        for feature in interval_contours {
            writer.start_object();

            writer.set_precision(2);
            writer.start_object_named("properties");
            writer.kv("fill-opacity", &0.33f32);
            writer.kv("fillColor", &hex);
            writer.kv("opacity", &0.33f32);
            writer.kv("fill", &hex);
            writer.kv("fillOpacity", &0.33f32);
            writer.kv("color", &hex);
            writer.kv("contour", &interval.1);
            writer.kv("metric", &interval.2);
            writer.end_object();

            writer.start_object_named("geometry");
            writer.start_array_named("coordinates");
            let groups = group_contours(polygons, feature);
            writer.set_precision(K_COORDINATE_PRECISION);
            let multi = polygons && groups.len() > 1;
            for group in &groups {
                if multi {
                    writer.start_array();
                }
                for &ring in group {
                    if polygons {
                        writer.start_array();
                    }
                    for pair in &feature[ring] {
                        writer.start_array();
                        writer.value(&pair.lng());
                        writer.value(&pair.lat());
                        writer.end_array();
                    }
                    if polygons {
                        writer.end_array();
                    }
                }
                if multi {
                    writer.end_array();
                }
            }
            writer.end_array();
            let geometry_type = if !polygons {
                "LineString"
            } else if groups.len() > 1 {
                "MultiPolygon"
            } else {
                "Polygon"
            };
            writer.kv("type", geometry_type);
            writer.end_object();

            writer.kv("type", "Feature");
            writer.end_object();
        }
    }

    if show_locations {
        add_locations(request, &mut writer);
    }
    writer.end_array();

    writer.kv("type", "FeatureCollection");

    if let Some(id) = id(request.options.get()) {
        writer.kv("id", id);
    }

    if !request.info.get().warnings.is_empty() {
        serialize_warnings(request, &mut writer);
    }

    writer.end_object();
    writer.into_string()
}

/// `serializeIsochrones`: the contours of `grid` at `intervals` (sorted in place, larger values
/// first) as `GeoJSON` or pbf, or the grid itself as a `GeoTIFF`.
///
/// # Errors
/// Error 599 when the `GeoTIFF` can't be written.
///
/// # Panics
/// For a format isochrones have no output for (upstream rethrows with no active exception).
pub fn serialize_isochrones(
    request: &mut Api,
    intervals: &mut [ContourInterval],
    grid: &GriddedData<2>,
) -> Result<Vec<u8>, ValhallaError> {
    let options = request.options.get();
    match options.format() {
        Format::Json | Format::Pbf => {
            let contours = generate_contours(options, intervals, grid);
            if options.format() == Format::Json {
                let (show_locations, polygons) = (options.show_locations, options.polygons);
                Ok(serialize_isochrone_json(
                    request,
                    intervals,
                    &contours,
                    show_locations,
                    polygons,
                )
                .into_bytes())
            } else {
                fill_isochrone_pbf(request, intervals, &contours);
                Ok(serialize_pbf(request))
            }
        }
        Format::Geotiff => Ok(serialize_geotiff(request, grid)),
        f => panic!("isochrones have no {} output", f.as_str_name()),
    }
}

/// `serializeGeoTIFF`: one uint16 band per requested metric (seconds, decameters) over the
/// smallest extent of reached cells, north up.
fn serialize_geotiff(request: &Api, grid: &GriddedData<2>) -> Vec<u8> {
    const SCALE_FACTORS: [f32; 2] = [60.0, 100.0];
    // time, distance
    let mut metrics = [false, false];
    for contour in &request.options.get().contours {
        metrics[0] = metrics[0] || matches!(contour.has_time, Some(HasTime::Time(_)));
        metrics[1] = metrics[1] || matches!(contour.has_distance, Some(HasDistance::Distance(_)));
    }

    let bbox = grid.min_extent();
    let ext_x = bbox[2] - bbox[0];
    let ext_y = bbox[3] - bbox[1];

    let mut planes: Vec<Vec<u16>> = Vec::new();
    for (metric_idx, _) in metrics.iter().enumerate().filter(|(_, m)| **m) {
        let mut plane = vec![0u16; (ext_x.max(0) * ext_y.max(0)) as usize];
        for i in 0..ext_y {
            for j in 0..ext_x {
                let tileid = grid.tile_id_col_row(j + bbox[0], i + bbox[1]);
                // flip Y so the first row is the top
                let idx = ((ext_y - 1 - i) * ext_x + j) as usize;
                let mut data = grid.data_at(tileid as usize, metric_idx);
                data *= if data == NODATA_VALUE {
                    1.0
                } else {
                    SCALE_FACTORS[metric_idx]
                };
                plane[idx] = data as u16;
            }
        }
        planes.push(plane);
    }

    let mut gdal_xml = String::from("<GDALMetadata>\n");
    if metrics[0] {
        gdal_xml.push_str("  <Item name=\"time_seconds\" sample=\"0\">Time (seconds)</Item>\n");
    }
    if metrics[1] {
        let _ = writeln!(
            gdal_xml,
            "  <Item name=\"distance_decameters\" sample=\"{}\">Distance (10m)</Item>",
            u8::from(metrics[0])
        );
    }
    gdal_xml.push_str("</GDALMetadata>");

    let description = if planes.len() == 2 {
        "Band 1: Time (seconds)\nBand 2: Distance (10m)"
    } else if metrics[0] {
        "Band 1: Time (seconds)"
    } else {
        "Band 1: Distance (10m)"
    };

    let tile_size = f64::from(grid.tile_size());
    let upper_left_tile = grid.tile_bounds_id(grid.tile_id_col_row(bbox[0], bbox[3] - 1));

    tiff::GeoTiff {
        width: ext_x.max(0) as u32,
        height: ext_y.max(0) as u32,
        planes: &planes,
        description,
        gdal_metadata: &gdal_xml,
        // std::to_string of the float no data value
        gdal_nodata: &format!("{NODATA_VALUE:.6}"),
        pixel_scale: [tile_size, tile_size, 0.0],
        tiepoint: [
            0.0,
            0.0,
            0.0,
            upper_left_tile.minx(),
            upper_left_tile.maxy(),
            0.0,
        ],
    }
    .encode()
}

/// A little-endian classic TIFF laid out the way libtiff writes one strip-by-strip through
/// `TIFFWriteScanline`: the header, the `PackBits` strips in write order, then the directory at
/// the next even offset followed by the values that don't fit in their entries.
mod tiff {
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const ASCII: u16 = 2;
    const RATIONAL: u16 = 5;
    const DOUBLE: u16 = 12;
    /// `STRIPSIZE_DEFAULT` of `TIFFDefaultStripSize`
    const STRIP_SIZE_DEFAULT: u32 = 8192;

    pub(super) struct GeoTiff<'a> {
        pub width: u32,
        pub height: u32,
        pub planes: &'a [Vec<u16>],
        pub description: &'a str,
        pub gdal_metadata: &'a str,
        pub gdal_nodata: &'a str,
        pub pixel_scale: [f64; 3],
        pub tiepoint: [f64; 6],
    }

    struct Entry {
        tag: u16,
        field_type: u16,
        count: u32,
        data: Vec<u8>,
    }

    fn shorts(tag: u16, values: &[u16]) -> Entry {
        Entry {
            tag,
            field_type: SHORT,
            count: values.len() as u32,
            data: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        }
    }

    /// `TIFFWriteDirectoryTagShortLong`: SHORT when the value fits.
    fn short_long(tag: u16, value: u32) -> Entry {
        match u16::try_from(value) {
            Ok(v) => shorts(tag, &[v]),
            Err(_) => longs(tag, &[value]),
        }
    }

    fn longs(tag: u16, values: &[u32]) -> Entry {
        Entry {
            tag,
            field_type: LONG,
            count: values.len() as u32,
            data: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        }
    }

    fn ascii(tag: u16, text: &str) -> Entry {
        let mut data = text.as_bytes().to_vec();
        data.push(0);
        Entry {
            tag,
            field_type: ASCII,
            count: data.len() as u32,
            data,
        }
    }

    fn rational(tag: u16, numerator: u32, denominator: u32) -> Entry {
        let mut data = numerator.to_le_bytes().to_vec();
        data.extend_from_slice(&denominator.to_le_bytes());
        Entry {
            tag,
            field_type: RATIONAL,
            count: 1,
            data,
        }
    }

    fn doubles(tag: u16, values: &[f64]) -> Entry {
        Entry {
            tag,
            field_type: DOUBLE,
            count: values.len() as u32,
            data: values.iter().flat_map(|v| v.to_le_bytes()).collect(),
        }
    }

    /// libtiff's `PackBitsEncode` over one row.
    pub(super) fn packbits(row: &[u8], out: &mut Vec<u8>) {
        #[derive(PartialEq)]
        enum State {
            Base,
            Literal,
            Run,
            LiteralRun,
        }
        let mut state = State::Base;
        let mut last_literal = 0usize;
        let mut i = 0usize;
        while i < row.len() {
            let b = row[i];
            i += 1;
            let mut n: usize = 1;
            while i < row.len() && row[i] == b {
                n += 1;
                i += 1;
            }
            loop {
                match state {
                    State::Base | State::Run => {
                        if n > 1 {
                            if state == State::Base {
                                state = State::Run;
                            }
                            if n > 128 {
                                out.push((-127i8) as u8);
                                out.push(b);
                                n -= 128;
                                continue;
                            }
                            out.push((-((n - 1) as i32)) as u8);
                            out.push(b);
                        } else {
                            last_literal = out.len();
                            out.push(0);
                            out.push(b);
                            state = State::Literal;
                        }
                    }
                    State::Literal => {
                        if n > 1 {
                            state = State::LiteralRun;
                            if n > 128 {
                                out.push((-127i8) as u8);
                                out.push(b);
                                n -= 128;
                                continue;
                            }
                            out.push((-((n - 1) as i32)) as u8);
                            out.push(b);
                        } else {
                            out[last_literal] += 1;
                            if out[last_literal] == 127 {
                                state = State::Base;
                            }
                            out.push(b);
                        }
                    }
                    State::LiteralRun => {
                        // a 2-byte run after a literal folds back into the literal
                        let len = out.len();
                        if n == 1 && out[len - 2] == (-1i8) as u8 && out[last_literal] < 126 {
                            out[last_literal] += 2;
                            state = if out[last_literal] == 127 {
                                State::Base
                            } else {
                                State::Literal
                            };
                            out[len - 2] = out[len - 1];
                        } else {
                            state = State::Run;
                        }
                        continue;
                    }
                }
                break;
            }
        }
    }

    impl GeoTiff<'_> {
        pub(super) fn encode(&self) -> Vec<u8> {
            let bands = self.planes.len() as u32;
            let scanline = self.width * 2;
            let mut rows_per_strip = (STRIP_SIZE_DEFAULT / scanline.max(1)).max(1);
            if rows_per_strip > self.height {
                rows_per_strip = self.height;
            }

            let mut out: Vec<u8> = b"II\x2a\x00\x00\x00\x00\x00".to_vec();
            let mut offsets: Vec<u32> = Vec::new();
            let mut byte_counts: Vec<u32> = Vec::new();
            for plane in self.planes {
                for strip_rows in plane.chunks((rows_per_strip.max(1) * self.width).max(1) as usize)
                {
                    let start = out.len();
                    let mut row_bytes = Vec::with_capacity(scanline as usize);
                    for row in strip_rows.chunks(self.width.max(1) as usize) {
                        row_bytes.clear();
                        row_bytes.extend(row.iter().flat_map(|v| v.to_le_bytes()));
                        packbits(&row_bytes, &mut out);
                    }
                    offsets.push(start as u32);
                    byte_counts.push((out.len() - start) as u32);
                }
            }

            // geo keys: GTModelType geographic, GeographicType WGS 84, GeogAngularUnits degree
            let geo_keys: [u16; 16] = [
                1, 1, 0, 3, 1024, 0, 1, 2, 2048, 0, 1, 4326, 2054, 0, 1, 9102,
            ];

            // in libtiff's write order: the fixed fields, then the custom ones as they were set.
            // TIFF 6.0 requires the resolution fields for grayscale images and ExtraSamples for
            // samples beyond the photometric's one channel; C++ leaves all four out.
            let mut entries = vec![
                short_long(256, self.width),
                short_long(257, self.height),
                rational(282, 1, 1),
                rational(283, 1, 1),
                shorts(258, &vec![16; bands as usize]),
                shorts(259, &[32773]),
                shorts(262, &[1]),
                shorts(274, &[1]),
                shorts(277, &[bands as u16]),
                short_long(278, rows_per_strip),
                shorts(284, &[2]),
                shorts(296, &[1]),
                longs(279, &byte_counts),
                longs(273, &offsets),
            ];
            if bands > 1 {
                // EXTRASAMPLE_UNSPECIFIED
                entries.push(shorts(338, &vec![0; bands as usize - 1]));
            }
            entries.extend([
                shorts(339, &vec![1; bands as usize]),
                ascii(42112, self.gdal_metadata),
                ascii(42113, self.gdal_nodata),
                ascii(270, self.description),
                shorts(34735, &geo_keys),
                doubles(33550, &self.pixel_scale),
                doubles(33922, &self.tiepoint),
            ]);

            let dir_offset = (out.len() + 1) & !1;
            out.resize(dir_offset, 0);
            let mut data_offset = dir_offset + 2 + entries.len() * 12 + 4;
            if data_offset & 1 != 0 {
                data_offset += 1;
            }

            let mut placed: Vec<(u16, [u8; 12])> = Vec::with_capacity(entries.len());
            let mut extra: Vec<(usize, &[u8])> = Vec::new();
            for e in &entries {
                let mut raw = [0u8; 12];
                raw[0..2].copy_from_slice(&e.tag.to_le_bytes());
                raw[2..4].copy_from_slice(&e.field_type.to_le_bytes());
                raw[4..8].copy_from_slice(&e.count.to_le_bytes());
                if e.data.len() <= 4 {
                    raw[8..8 + e.data.len()].copy_from_slice(&e.data);
                } else {
                    raw[8..12].copy_from_slice(&(data_offset as u32).to_le_bytes());
                    extra.push((data_offset, &e.data));
                    data_offset += e.data.len();
                    if data_offset & 1 != 0 {
                        data_offset += 1;
                    }
                }
                placed.push((e.tag, raw));
            }
            placed.sort_by_key(|(tag, _)| *tag);

            out.extend_from_slice(&(placed.len() as u16).to_le_bytes());
            for (_, raw) in &placed {
                out.extend_from_slice(raw);
            }
            out.extend_from_slice(&0u32.to_le_bytes());
            for (offset, data) in extra {
                out.resize(offset, 0);
                out.extend_from_slice(data);
            }
            out[4..8].copy_from_slice(&(dir_offset as u32).to_le_bytes());
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tiff::packbits;

    #[test]
    fn packbits_matches_libtiff() {
        // the example of the PackBits spec (Apple TN1023) as libtiff encodes it
        let row = [
            0xAA, 0xAA, 0xAA, 0x80, 0x00, 0x2A, 0xAA, 0xAA, 0xAA, 0xAA, 0x80, 0x00, 0x2A, 0x22,
            0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA,
        ];
        let mut out = Vec::new();
        packbits(&row, &mut out);
        assert_eq!(
            out,
            [
                0xFE, 0xAA, 0x02, 0x80, 0x00, 0x2A, 0xFD, 0xAA, 0x03, 0x80, 0x00, 0x2A, 0x22, 0xF7,
                0xAA
            ]
        );

        // a 2-byte run between literals folds into one literal
        let mut out = Vec::new();
        packbits(&[1, 2, 2, 3], &mut out);
        assert_eq!(out, [3, 1, 2, 2, 3]);

        let mut out = Vec::new();
        packbits(&[7; 130], &mut out);
        assert_eq!(out, [0x81, 7, 0xFF, 7]);
    }
}
