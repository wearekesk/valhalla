//! `src/tyr/matrix_serializer.cc`: `/sources_to_targets` as Valhalla JSON, OSRM JSON or pbf.

use json::WriterWrapper;
use midgard::constants::{K_KM_PER_METER, K_MILE_PER_METER};
use midgard::pointll::{INVALID_LL, PointLL};
use proto::matrix::Algorithm;
use proto::options::{Action, Format, HasId, HasShapeFormat, HasVerbose, Units};
use proto::{Api, Location, Matrix, Options, ShapeFormat};
use thor::matrixalgorithm::{K_INVALID_HEADING, K_MAX_COST};

use worker::conversions::{matrix_algo_to_string, options_units_enum_name};
use crate::pbx::{self, Msg};
use crate::serializers::{
    K_COORDINATE_PRECISION, K_DEFAULT_PRECISION, geojson_shape, osrm, serialize_pbf,
    serialize_warnings,
};

/// `options.shape_format()`: unset reads as the enum default.
pub(crate) fn shape_format(options: &Options) -> ShapeFormat {
    match options.has_shape_format {
        Some(HasShapeFormat::ShapeFormat(f)) => ShapeFormat::try_from(f).unwrap_or_default(),
        None => ShapeFormat::default(),
    }
}

pub(crate) fn verbose(options: &Options) -> bool {
    matches!(options.has_verbose, Some(HasVerbose::Verbose(true)))
}

/// `options.has_id_case()` / `options.id()`.
pub(crate) fn id(options: &Options) -> Option<&str> {
    match &options.has_id {
        Some(HasId::Id(id)) => Some(id),
        None => None,
    }
}

fn decode_shape(encoded: &str) -> Vec<PointLL> {
    crate::serializers::decode_shape(encoded)
}

fn serialize_duration(
    matrix: &Matrix,
    writer: &mut WriterWrapper,
    start_td: usize,
    td_count: usize,
) {
    for &time in &matrix.times[start_td..start_td + td_count] {
        if time == K_MAX_COST {
            writer.value(&());
        } else {
            writer.value(&(time as u64));
        }
    }
}

fn serialize_distance(
    matrix: &Matrix,
    writer: &mut WriterWrapper,
    start_td: usize,
    td_count: usize,
    distance_scale: f64,
) {
    for &distance in &matrix.distances[start_td..start_td + td_count] {
        if distance as f32 == K_MAX_COST {
            writer.value(&());
        } else {
            writer.value(&(u64::from(distance) as f64 * distance_scale));
        }
    }
}

fn serialize_shape(
    matrix: &Matrix,
    writer: &mut WriterWrapper,
    start_td: usize,
    td_count: usize,
    shape_format: ShapeFormat,
) {
    if shape_format == ShapeFormat::NoShape || matrix.algorithm() != Algorithm::CostMatrix {
        return;
    }
    for shape in &matrix.shapes[start_td..start_td + td_count] {
        if shape_format == ShapeFormat::Geojson {
            if shape.is_empty() {
                writer.value(&());
            } else {
                writer.start_object();
                geojson_shape(&decode_shape(shape), writer);
                writer.end_object();
            }
        } else {
            writer.value(shape);
        }
    }
}

fn serialize_osrm(request: &Api) -> String {
    let mut writer = WriterWrapper::new(4096);
    writer.start_object();
    let options = request.options.get();
    let matrix = request.matrix.get();
    let targets = options.targets.len();

    writer.kv("code", "Ok");
    writer.start_array_named("sources");
    osrm::waypoints(&options.sources, &mut writer, false);
    writer.end_array();
    writer.start_array_named("destinations");
    osrm::waypoints(&options.targets, &mut writer, false);
    writer.end_array();
    writer.start_array_named("durations");
    for source_index in 0..options.sources.len() {
        writer.start_array();
        serialize_duration(matrix, &mut writer, source_index * targets, targets);
        writer.end_array();
    }
    writer.end_array();

    writer.start_array_named("distances");
    for source_index in 0..options.sources.len() {
        writer.start_array();
        serialize_distance(matrix, &mut writer, source_index * targets, targets, 1.0);
        writer.end_array();
    }
    writer.end_array();
    writer.kv("algorithm", matrix_algo_to_string(matrix.algorithm));

    writer.end_object();
    writer.into_string()
}

fn locations(locations: &[Location], writer: &mut WriterWrapper) {
    for location in locations {
        let correlation = location.correlation.get();
        if correlation.edges.is_empty() {
            // upstream closes an object it never opened here and its writer throws
            writer.value(&());
            continue;
        }
        let corr_ll = correlation.edges[0].ll.get();
        writer.start_object();
        writer.set_precision(K_COORDINATE_PRECISION);
        writer.kv("lat", &pbx::lat(corr_ll));
        writer.kv("lon", &pbx::lng(corr_ll));
        if !location.name.is_empty() {
            writer.kv("name", &location.name);
        }
        writer.end_object();
    }
}

#[allow(clippy::too_many_arguments)]
fn serialize_row(
    matrix: &Matrix,
    writer: &mut WriterWrapper,
    start_td: usize,
    td_count: usize,
    source_index: usize,
    target_index: usize,
    distance_scale: f64,
    shape_format: ShapeFormat,
) {
    writer.start_array();
    for i in start_td..start_td + td_count {
        let time = matrix.times[i];
        writer.start_object();
        writer.kv("from_index", &(source_index as u64));
        writer.kv("to_index", &((target_index + (i - start_td)) as u64));
        if time == K_MAX_COST {
            writer.kv("time", &());
            writer.kv("distance", &());
            writer.kv("cost", &());
            writer.end_object();
            continue;
        }
        writer.kv("time", &(time as u64));
        writer.kv(
            "distance",
            &(f64::from(matrix.distances[i]) * distance_scale),
        );
        writer.kv("cost", &f64::from(matrix.costs[i]));
        let date_time = &matrix.date_times[i];
        if !date_time.is_empty() {
            writer.kv("date_time", date_time);
        }
        let time_zone_offset = &matrix.time_zone_offsets[i];
        if !time_zone_offset.is_empty() {
            writer.kv("time_zone_offset", time_zone_offset);
        }
        let time_zone_name = &matrix.time_zone_names[i];
        if !time_zone_name.is_empty() {
            writer.kv("time_zone_name", time_zone_name);
        }

        writer.set_precision(1);
        if matrix.begin_heading[i] != K_INVALID_HEADING {
            writer.kv("begin_heading", &matrix.begin_heading[i]);
        }
        if matrix.end_heading[i] != K_INVALID_HEADING {
            writer.kv("end_heading", &matrix.end_heading[i]);
        }
        writer.set_precision(K_COORDINATE_PRECISION);
        for (key, value) in [
            ("begin_lat", matrix.begin_lat[i]),
            ("begin_lon", matrix.begin_lon[i]),
            ("end_lat", matrix.end_lat[i]),
            ("end_lon", matrix.end_lon[i]),
        ] {
            if value != INVALID_LL {
                writer.kv(key, &value);
            }
        }
        writer.set_precision(K_DEFAULT_PRECISION);
        if !matrix.shapes.is_empty()
            && shape_format != ShapeFormat::NoShape
            && !matrix.shapes[i].is_empty()
        {
            if shape_format == ShapeFormat::Geojson {
                writer.start_object_named("shape");
                geojson_shape(&decode_shape(&matrix.shapes[i]), writer);
                writer.end_object();
            } else {
                writer.kv("shape", &matrix.shapes[i]);
            }
        }
        writer.end_object();
    }
    writer.end_array();
}

fn serialize_valhalla(request: &Api, distance_scale: f64) -> String {
    let mut writer = WriterWrapper::new(4096);
    writer.set_precision(K_DEFAULT_PRECISION);
    writer.start_object();
    let options = request.options.get();
    let matrix = request.matrix.get();
    let targets = options.targets.len();
    let shape_format = shape_format(options);

    if verbose(options) {
        writer.start_array_named("sources_to_targets");
        for source_index in 0..options.sources.len() {
            serialize_row(
                matrix,
                &mut writer,
                source_index * targets,
                targets,
                source_index,
                0,
                distance_scale,
                shape_format,
            );
        }
        writer.end_array();

        writer.start_array_named("sources");
        locations(&options.sources, &mut writer);
        writer.end_array();
        writer.start_array_named("targets");
        locations(&options.targets, &mut writer);
        writer.end_array();
    } else {
        writer.start_object_named("sources_to_targets");

        writer.start_array_named("durations");
        for source_index in 0..options.sources.len() {
            writer.start_array();
            serialize_duration(matrix, &mut writer, source_index * targets, targets);
            writer.end_array();
        }
        writer.end_array();

        writer.start_array_named("distances");
        for source_index in 0..options.sources.len() {
            writer.start_array();
            serialize_distance(
                matrix,
                &mut writer,
                source_index * targets,
                targets,
                distance_scale,
            );
            writer.end_array();
        }
        writer.end_array();

        if !(shape_format == ShapeFormat::NoShape || matrix.algorithm() != Algorithm::CostMatrix) {
            writer.start_array_named("shapes");
            for source_index in 0..options.sources.len() {
                writer.start_array();
                serialize_shape(
                    matrix,
                    &mut writer,
                    source_index * targets,
                    targets,
                    shape_format,
                );
                writer.end_array();
            }
            writer.end_array();
        }

        writer.end_object();
    }
    writer.kv("units", options_units_enum_name(options.units));
    writer.kv("algorithm", matrix_algo_to_string(matrix.algorithm));

    if let Some(id) = id(options) {
        writer.kv("id", id);
    }

    if !request.info.get().warnings.is_empty() {
        serialize_warnings(request, &mut writer);
    }

    writer.end_object();
    writer.into_string()
}

/// `serializeMatrix`: nothing for an `/expansion` request.
///
/// # Panics
/// For a format the matrix has no output for (upstream rethrows with no active exception).
#[must_use]
pub fn serialize_matrix(request: &mut Api) -> Vec<u8> {
    let options = request.options.get();
    let distance_scale = if options.units() == Units::Miles {
        f64::from(K_MILE_PER_METER)
    } else {
        f64::from(K_KM_PER_METER)
    };

    if options.action() == Action::Expansion {
        return Vec::new();
    }

    match options.format() {
        Format::Osrm => serialize_osrm(request).into_bytes(),
        Format::Json => serialize_valhalla(request, distance_scale).into_bytes(),
        Format::Pbf => serialize_pbf(request),
        f => panic!("matrix has no {} output", f.as_str_name()),
    }
}
