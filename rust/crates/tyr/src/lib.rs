//! Response serialization (`valhalla/tyr/serializers.h`): Valhalla JSON, OSRM JSON,
//! `GeoJSON`, GPX, `GeoTIFF` and pbf output of every action.

// Numeric casts reproduce the C++ implicit conversions between proto and writer types.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

pub mod conversions;
pub mod etp;
pub mod expansion_serializer;
pub mod height_serializer;
pub mod isochrone_serializer;
pub mod locate_serializer;
pub mod matrix_serializer;
pub mod pbx;
mod rawjson;
pub mod route_serializer;
pub mod route_serializer_osrm;
pub mod route_serializer_valhalla;
pub mod route_summary_cache;
pub mod serializers;
pub mod trace_serializer;
pub mod transit_available_serializer;

pub use serializers::{
    K_COORDINATE_PRECISION, K_DEFAULT_PRECISION, geojson_shape, geojson_shape_json, get_elevation,
    jsonify_error, openlr, openlr_edges, osrm, road_class_to_fow, route_references,
    serialize_error, serialize_incident_properties, serialize_pbf, serialize_status,
    serialize_warnings, serialize_warnings_json, street_hint, update_bridge_elevations,
};
