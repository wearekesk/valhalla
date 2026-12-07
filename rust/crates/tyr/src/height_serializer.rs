//! `src/tyr/height_serializer.cc`: `/height` with the shape and its heights or range/heights.

use json::WriterWrapper;
use proto::options::{HasEncodedPolyline, HasHeightPrecision};
use proto::{Api, Location};

use crate::matrix_serializer::id;
use crate::pbx::{self, Msg};
use crate::serializers::{K_COORDINATE_PRECISION, serialize_warnings};

fn write_with_precision(writer: &mut WriterWrapper, value: f64, precision: u32) {
    if precision == 0 {
        writer.value(&(value.round() as i64));
    } else {
        writer.value(&value);
    }
}

#[allow(clippy::float_cmp)]
fn serialize_range_height(
    writer: &mut WriterWrapper,
    ranges: &[f64],
    heights: &[f64],
    precision: u32,
    no_data_value: f64,
) {
    writer.start_array_named("range_height");
    // the writer can't do 0 decimal places
    writer.set_precision(precision.max(1) as i32);
    for (&height, &range) in heights.iter().zip(ranges) {
        writer.start_array();
        write_with_precision(writer, range, precision);
        if height == no_data_value {
            writer.value(&());
        } else {
            write_with_precision(writer, height, precision);
        }
        writer.end_array();
    }
    writer.end_array();
}

#[allow(clippy::float_cmp)]
fn serialize_heights(
    writer: &mut WriterWrapper,
    heights: &[f64],
    precision: u32,
    no_data_value: f64,
) {
    writer.start_array_named("height");
    writer.set_precision(precision.max(1) as i32);
    for &height in heights {
        if height == no_data_value {
            writer.value(&());
        } else {
            write_with_precision(writer, height, precision);
        }
    }
    writer.end_array();
}

fn serialize_shape(writer: &mut WriterWrapper, shape: &[Location]) {
    writer.start_array_named("shape");
    writer.set_precision(K_COORDINATE_PRECISION);
    for p in shape {
        let ll = p.ll.get();
        writer.start_object();
        writer.kv("lat", &pbx::lat(ll));
        writer.kv("lon", &pbx::lng(ll));
        writer.end_object();
    }
    writer.end_array();
}

/// `serializeHeight`: `ranges` empty serializes only the heights.
#[must_use]
pub fn serialize_height(request: &Api, heights: &[f64], ranges: &[f64]) -> String {
    let mut writer = WriterWrapper::new(4096);
    writer.start_object();
    let options = request.options.get();

    let precision = match options.has_height_precision {
        Some(HasHeightPrecision::HeightPrecision(p)) => p,
        None => 0,
    };

    if let Some(HasEncodedPolyline::EncodedPolyline(encoded)) = &options.has_encoded_polyline {
        writer.kv("encoded_polyline", encoded);
    } else {
        serialize_shape(&mut writer, &options.shape);
    }
    let no_data_value = skadi::get_no_data_value();
    if ranges.is_empty() {
        serialize_heights(&mut writer, heights, precision, no_data_value);
    } else {
        serialize_range_height(&mut writer, ranges, heights, precision, no_data_value);
    }

    if let Some(id) = id(options) {
        writer.kv("id", id);
    }

    if !request.info.get().warnings.is_empty() {
        serialize_warnings(request, &mut writer);
    }
    writer.end_object();
    writer.into_string()
}
