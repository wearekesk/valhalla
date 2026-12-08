//! `src/tyr/expansion_serializer.cc`: the `/expansion` edges as `GeoJSON` or pbf.

use baldr::graphconstants::{
    K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK, K_FREE_FLOW_MASK, K_PREDICTED_FLOW_MASK,
};
use json::WriterWrapper;
use proto::Api;
use proto::options::{ExpansionProperties, Format};

use crate::pbx::Msg;
use crate::serializers::{K_COORDINATE_PRECISION, serialize_pbf};
use worker::conversions::{expansion_edge_status_enum_name, travel_mode_enum_name};

/// `serializeExpansion`: `GeoJSON` `LineStrings` with the requested properties, or pbf.
#[must_use]
pub fn serialize_expansion(request: &mut Api, algo: &str) -> Vec<u8> {
    if request.options.get().format() == Format::Pbf {
        return serialize_pbf(request);
    }

    let mut writer = WriterWrapper::new(1024 * 1024);
    writer.start_object();
    writer.kv("type", "FeatureCollection");
    writer.start_array_named("features");
    writer.set_precision(K_COORDINATE_PRECISION);

    let props = &request.options.get().expansion_properties;
    let has = |p: ExpansionProperties| props.contains(&(p as i32));
    let expansion = request.expansion.get();
    for (i, geom) in expansion.geometries.iter().enumerate() {
        writer.start_object();
        writer.kv("type", "Feature");

        writer.start_object_named("geometry");
        writer.kv("type", "LineString");
        writer.start_array_named("coordinates");
        for [lng, lat] in geom.coords.as_chunks::<2>().0 {
            writer.start_array();
            writer.value(&(f64::from(*lng) / 1e6));
            writer.value(&(f64::from(*lat) / 1e6));
            writer.end_array();
        }
        writer.end_array();
        writer.end_object();

        writer.start_object_named("properties");
        if props.is_empty() {
            writer.end_object();
            writer.end_object();
            continue;
        }

        if has(ExpansionProperties::Duration) {
            writer.kv("duration", &expansion.durations[i]);
        }
        if has(ExpansionProperties::Distance) {
            writer.kv("distance", &expansion.distances[i]);
        }
        if has(ExpansionProperties::Cost) {
            writer.kv("cost", &expansion.costs[i]);
        }
        if has(ExpansionProperties::EdgeStatus) {
            writer.kv(
                "edge_status",
                expansion_edge_status_enum_name(expansion.edge_status[i]),
            );
        }
        if has(ExpansionProperties::EdgeId) {
            writer.kv("edge_id", &expansion.edge_id[i]);
        }
        if has(ExpansionProperties::PredEdgeId) {
            writer.kv("pred_edge_id", &expansion.pred_edge_id[i]);
        }
        if has(ExpansionProperties::ExpansionType) {
            writer.kv("expansion_type", &(expansion.expansion_type[i] as u64));
        }
        if has(ExpansionProperties::FlowSources) {
            let flow_sources = expansion.flow_sources[i];
            let set = |mask: u8| flow_sources & u32::from(mask) != 0;
            writer.kv("flow_mask_current", &set(K_CURRENT_FLOW_MASK));
            writer.kv("flow_mask_predicted", &set(K_PREDICTED_FLOW_MASK));
            writer.kv("flow_mask_free_flow", &set(K_FREE_FLOW_MASK));
            writer.kv("flow_mask_constrained", &set(K_CONSTRAINED_FLOW_MASK));
        }
        if has(ExpansionProperties::TravelMode) {
            writer.kv(
                "travel_mode",
                travel_mode_enum_name(expansion.travel_modes[i]),
            );
        }
        if has(ExpansionProperties::ExpansionIndex) {
            writer.kv("expansion_index", &u64::from(expansion.expansion_index[i]));
        }

        writer.end_object();
        writer.end_object();
    }

    writer.end_array();
    writer.start_object_named("properties");
    writer.kv("algorithm", algo);
    writer.end_object();
    writer.end_object();

    writer.into_string().into_bytes()
}
