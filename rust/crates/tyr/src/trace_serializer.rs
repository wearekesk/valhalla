//! `src/tyr/trace_serializer.cc`: the `/trace_attributes` response.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp
)]

use baldr::attributes_controller as keys;
use baldr::attributes_controller::AttributesController;
use baldr::graphconstants::{
    CycleLane, HOVEdgeType, K_NO_ELEVATION_DATA, K_UNLIMITED_SPEED_LIMIT, NodeType, RoadClass,
    SpeedType, Surface, Use,
};
use json::WriterWrapper;
use meili::match_result::{MatchResult, MatchResultType};
use midgard::constants::{
    K_DECIMETER_PER_SEC_TO_KPH, K_FEET_PER_METER, K_KM_PER_DECIMETER, K_MILE_PER_KM,
    K_SEC_PER_MILLISECOND,
};
use proto::options::{DateTimeType, Format, Units};
use proto::trip_leg::{Edge, Speeds, Traversability, closure, edge, node};
use proto::trip_route::matched_point::{
    self, HasDistanceAlongEdge, HasDistanceFromTracePoint, HasEdgeIndex, HasLatlng,
};
use proto::{Api, LatLng, Options, TripLeg, lat_lng};

use odin::enhanced_trip_path::{
    bicycle_type_to_string, pedestrian_type_to_string, sidewalk_to_string, travel_mode_to_string,
    traversability_to_string, vehicle_type_to_string,
};
use worker::conversions::options_units_enum_name;
use crate::pbx::Msg;
use crate::route_serializer_valhalla::options_id;
use crate::serializers::{
    K_COORDINATE_PRECISION, K_DEFAULT_PRECISION, get_elevation, serialize_pbf, serialize_warnings,
};

/// `(confidence score, raw score, match results)` of one map matching result.
pub type MapMatchResult = (f32, f32, Vec<MatchResult>);

fn on(controller: &AttributesController, key: &str) -> bool {
    controller.enabled(key)
}

fn serialize_admins(trip_path: &TripLeg, writer: &mut WriterWrapper) {
    writer.start_array_named("admins");
    for admin in &trip_path.admin {
        writer.start_object();
        if !admin.country_code.is_empty() {
            writer.kv("country_code", &admin.country_code);
        }
        if !admin.country_text.is_empty() {
            writer.kv("country_text", &admin.country_text);
        }
        if !admin.state_code.is_empty() {
            writer.kv("state_code", &admin.state_code);
        }
        if !admin.state_text.is_empty() {
            writer.kv("state_text", &admin.state_text);
        }
        writer.end_object();
    }
    writer.end_array();
}

fn speeds(edge: &Edge, is_faded: bool) -> Speeds {
    if is_faded {
        match edge.has_speeds_faded {
            Some(edge::HasSpeedsFaded::SpeedsFaded(s)) => s,
            None => Speeds::default(),
        }
    } else {
        match edge.has_speeds_non_faded {
            Some(edge::HasSpeedsNonFaded::SpeedsNonFaded(s)) => s,
            None => Speeds::default(),
        }
    }
}

fn serialize_speeds(
    edge: &Edge,
    is_faded: bool,
    speed_serializer: &dyn Fn(f32) -> u64,
    writer: &mut WriterWrapper,
) {
    let speeds = speeds(edge, is_faded);
    writer.start_object_named(if is_faded {
        "speeds_faded"
    } else {
        "speeds_non_faded"
    });
    if speeds.current_flow != 0.0 {
        writer.kv("current_flow", &speed_serializer(speeds.current_flow));
    }
    if speeds.predicted_flow != 0.0 {
        writer.kv("predicted_flow", &speed_serializer(speeds.predicted_flow));
    }
    if speeds.constrained_flow != 0.0 {
        writer.kv(
            "constrained_flow",
            &speed_serializer(speeds.constrained_flow),
        );
    }
    if speeds.free_flow != 0.0 {
        writer.kv("free_flow", &speed_serializer(speeds.free_flow));
    }
    writer.kv("no_flow", &speed_serializer(speeds.no_flow));
    writer.end_object();
}

fn sign_texts(name: &str, elements: &[proto::TripSignElement], writer: &mut WriterWrapper) {
    if elements.is_empty() {
        return;
    }
    writer.start_array_named(name);
    for element in elements {
        writer.value(&element.text);
    }
    writer.end_array();
}

#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
fn serialize_edges(
    controller: &AttributesController,
    options: &Options,
    trip_path: &TripLeg,
    writer: &mut WriterWrapper,
) {
    writer.start_array_named("edges");

    // length and speed default to kilometers
    let scale = if options.units() == Units::Miles {
        f64::from(K_MILE_PER_KM)
    } else {
        1.0
    };
    let serialize_speed = move |speed: f32| -> u64 { (f64::from(speed) * scale).round() as u64 };

    for i in 1..trip_path.node.len() {
        let Some(edge) = trip_path.node[i - 1].edge.as_ref() else {
            continue;
        };

        writer.start_object();
        if on(controller, keys::K_EDGE_TRUCK_ROUTE) {
            writer.kv("truck_route", &edge.truck_route);
        }
        if on(controller, keys::K_EDGE_TRUCK_SPEED) && edge.truck_speed > 0.0 {
            writer.kv("truck_speed", &serialize_speed(edge.truck_speed));
        }
        if on(controller, keys::K_EDGE_SPEED_LIMIT) && edge.speed_limit > 0 {
            if edge.speed_limit == u32::from(K_UNLIMITED_SPEED_LIMIT) {
                writer.kv("speed_limit", "unlimited");
            } else {
                writer.kv("speed_limit", &serialize_speed(edge.speed_limit as f32));
            }
        }
        if on(controller, keys::K_EDGE_DENSITY) {
            writer.kv("density", &edge.density);
        }
        if on(controller, keys::K_EDGE_SAC_SCALE) {
            writer.kv("sac_scale", &(edge.sac_scale as u64));
        }
        if on(controller, keys::K_EDGE_SHOULDER) {
            writer.kv("shoulder", &edge.shoulder);
        }
        if on(controller, keys::K_EDGE_SIDEWALK) {
            writer.kv("sidewalk", sidewalk_to_string(edge.sidewalk));
        }
        if on(controller, keys::K_EDGE_BICYCLE_NETWORK) {
            writer.kv("bicycle_network", &u64::from(edge.bicycle_network));
        }
        if on(controller, keys::K_EDGE_CYCLE_LANE) {
            writer.kv("cycle_lane", CycleLane(edge.cycle_lane as u8).as_str());
        }
        if on(controller, keys::K_EDGE_LANE_COUNT) {
            writer.kv("lane_count", &edge.lane_count);
        }
        if !edge.lane_connectivity.is_empty() {
            writer.start_array_named("lane_connectivity");
            for l in &edge.lane_connectivity {
                writer.start_object();
                writer.kv("from", &l.from_way_id);
                writer.kv("to_lanes", &l.to_lanes);
                writer.kv("from_lanes", &l.from_lanes);
                writer.end_object();
            }
            writer.end_array();
        }
        if on(controller, keys::K_EDGE_MAX_DOWNWARD_GRADE) {
            writer.kv("max_downward_grade", &edge.max_downward_grade);
        }
        if on(controller, keys::K_EDGE_MAX_UPWARD_GRADE) {
            writer.kv("max_upward_grade", &edge.max_upward_grade);
        }
        if on(controller, keys::K_EDGE_WEIGHTED_GRADE) {
            writer.set_precision(K_DEFAULT_PRECISION);
            writer.kv("weighted_grade", &edge.weighted_grade);
        }
        if on(controller, keys::K_EDGE_MEAN_ELEVATION) {
            let mut mean = edge.mean_elevation as f32;
            if mean != K_NO_ELEVATION_DATA {
                if options.units() == Units::Miles {
                    mean *= K_FEET_PER_METER;
                }
                writer.kv("mean_elevation", &(mean as i64));
            }
        }
        if on(controller, keys::K_EDGE_WAY_ID) {
            writer.kv("way_id", &edge.way_id);
        }
        if let (true, Some(edge::HasBeginOsmNodeId::BeginOsmNodeId(id))) = (
            on(controller, keys::K_EDGE_BEGIN_OSM_NODE_ID),
            edge.has_begin_osm_node_id,
        ) {
            writer.kv("node_id", &id);
        }
        if on(controller, keys::K_EDGE_ID) {
            writer.kv("id", &edge.id);
        }
        if on(controller, keys::K_EDGE_TRAVEL_MODE) {
            writer.kv("travel_mode", travel_mode_to_string(edge.travel_mode));
        }
        if on(controller, keys::K_EDGE_VEHICLE_TYPE) && edge.travel_mode == 0 {
            writer.kv("vehicle_type", vehicle_type_to_string(edge.vehicle_type));
        }
        if on(controller, keys::K_EDGE_PEDESTRIAN_TYPE) && edge.travel_mode == 1 {
            writer.kv(
                "pedestrian_type",
                pedestrian_type_to_string(edge.pedestrian_type),
            );
        }
        if on(controller, keys::K_EDGE_BICYCLE_TYPE) && edge.travel_mode == 2 {
            writer.kv("bicycle_type", bicycle_type_to_string(edge.bicycle_type));
        }
        if on(controller, keys::K_EDGE_SURFACE) {
            writer.kv("surface", Surface(edge.surface as u8).as_str());
        }
        if on(controller, keys::K_EDGE_CURVATURE) {
            writer.kv("curvature", &u64::from(edge.curvature));
        }
        if on(controller, keys::K_EDGE_DRIVE_ON_RIGHT) {
            writer.kv("drive_on_right", &!edge.drive_on_left);
        }
        if on(controller, keys::K_EDGE_INTERNAL_INTERSECTION) {
            writer.kv("internal_intersection", &edge.internal_intersection);
        }
        if on(controller, keys::K_EDGE_ROUNDABOUT) {
            writer.kv("roundabout", &edge.roundabout);
        }
        if on(controller, keys::K_EDGE_BRIDGE) {
            writer.kv("bridge", &edge.bridge);
        }
        if on(controller, keys::K_EDGE_TUNNEL) {
            writer.kv("tunnel", &edge.tunnel);
        }
        if on(controller, keys::K_EDGE_UNPAVED) {
            writer.kv("unpaved", &edge.unpaved);
        }
        if on(controller, keys::K_EDGE_TOLL) {
            writer.kv("toll", &edge.toll);
        }
        if on(controller, keys::K_EDGE_USE) {
            writer.kv("use", Use(edge.r#use as u8).as_str());
        }
        if on(controller, keys::K_EDGE_TRAVERSABILITY) {
            writer.kv(
                "traversability",
                traversability_to_string(edge.traversability),
            );
        }
        if on(controller, keys::K_EDGE_END_SHAPE_INDEX) {
            writer.kv("end_shape_index", &edge.end_shape_index);
        }
        if on(controller, keys::K_EDGE_BEGIN_SHAPE_INDEX) {
            writer.kv("begin_shape_index", &edge.begin_shape_index);
        }
        if on(controller, keys::K_EDGE_END_HEADING) {
            writer.kv("end_heading", &edge.end_heading);
        }
        if on(controller, keys::K_EDGE_BEGIN_HEADING) {
            writer.kv("begin_heading", &edge.begin_heading);
        }
        if on(controller, keys::K_EDGE_ROAD_CLASS) {
            writer.kv("road_class", RoadClass(edge.road_class as u8).as_str());
        }
        if on(controller, keys::K_EDGE_SPEED) {
            writer.kv("speed", &serialize_speed(edge.speed));
        }
        if on(controller, keys::K_EDGE_SPEED_TYPE) {
            writer.kv("speed_type", SpeedType(edge.speed_type as u8).as_str());
        }
        if on(controller, keys::K_EDGE_SPEEDS_FADED)
            && options.date_time_type() == DateTimeType::Current
            && edge.has_speeds_faded.is_some()
        {
            serialize_speeds(edge, true, &serialize_speed, writer);
        }
        if on(controller, keys::K_EDGE_SPEEDS_NON_FADED) {
            serialize_speeds(edge, false, &serialize_speed, writer);
        }
        if on(controller, keys::K_EDGE_COUNTRY_CROSSING) {
            writer.kv("country_crossing", &edge.country_crossing);
        }
        if on(controller, keys::K_EDGE_FORWARD) {
            writer.kv("forward", &edge.forward);
        }
        if on(controller, keys::K_EDGE_TRAFFIC_SIGNAL) {
            writer.kv("traffic_signal", &edge.traffic_signal);
        }
        if on(controller, keys::K_EDGE_HOV_TYPE) {
            writer.kv("hov_type", HOVEdgeType(edge.hov_type as u8).as_str());
        }
        if on(controller, keys::K_EDGE_LEVELS) && !edge.levels.is_empty() {
            writer.start_array_named("levels");
            writer.set_precision(edge.level_precision as i32);
            for level in &edge.levels {
                writer.start_array();
                writer.value(&level.start);
                writer.value(&level.end);
                writer.end_array();
            }
            writer.end_array();
            writer.set_precision(K_DEFAULT_PRECISION);
        }
        if on(controller, keys::K_EDGE_LENGTH) {
            writer.set_precision(K_DEFAULT_PRECISION);
            writer.kv("length", &(f64::from(edge.length_km) * scale));
            if edge.source_along_edge != 0.0 {
                writer.kv("source_percent_along", &edge.source_along_edge);
            }
            if edge.target_along_edge != 1.0 {
                writer.kv("target_percent_along", &edge.target_along_edge);
            }
        }
        if !edge.name.is_empty() {
            writer.start_array_named("names");
            for name in &edge.name {
                writer.value(&name.value);
            }
            writer.end_array();
        }
        if !edge.traffic_segment.is_empty() {
            writer.start_array_named("traffic_segments");
            for segment in &edge.traffic_segment {
                writer.start_object();
                writer.set_precision(K_DEFAULT_PRECISION);
                writer.kv("segment_id", &segment.segment_id);
                writer.kv("begin_percent", &segment.begin_percent);
                writer.kv("end_percent", &segment.end_percent);
                writer.kv("starts_segment", &segment.starts_segment);
                writer.kv("ends_segment", &segment.ends_segment);
                writer.end_object();
            }
            writer.end_array();
        }

        if let Some(sign) = &edge.sign {
            writer.start_object_named("sign");
            sign_texts("exit_number", &sign.exit_numbers, writer);
            sign_texts("exit_branch", &sign.exit_onto_streets, writer);
            sign_texts("exit_toward", &sign.exit_toward_locations, writer);
            sign_texts("exit_name", &sign.exit_names, writer);
            writer.end_object();
        }

        if controller.category_attribute_enabled(keys::K_NODE_CATEGORY) {
            serialize_end_node(controller, edge, &trip_path.node[i], writer);
        }

        writer.end_object();
    }
    writer.end_array();
}

fn serialize_end_node(
    controller: &AttributesController,
    edge: &Edge,
    node: &proto::trip_leg::Node,
    writer: &mut WriterWrapper,
) {
    let no_access = Traversability::KNone as i32;
    writer.start_object_named("end_node");
    if !node.intersecting_edge.is_empty() {
        writer.start_array_named("intersecting_edges");
        for xedge in &node.intersecting_edge {
            writer.start_object();
            if on(controller, keys::K_NODE_INTERSECTING_EDGE_WALKABILITY)
                && xedge.walkability != no_access
            {
                writer.kv("walkability", traversability_to_string(xedge.walkability));
            }
            if on(controller, keys::K_NODE_INTERSECTING_EDGE_CYCLABILITY)
                && xedge.cyclability != no_access
            {
                writer.kv("cyclability", traversability_to_string(xedge.cyclability));
            }
            if on(controller, keys::K_NODE_INTERSECTING_EDGE_DRIVEABILITY)
                && xedge.driveability != no_access
            {
                writer.kv("driveability", traversability_to_string(xedge.driveability));
            }
            if on(
                controller,
                keys::K_NODE_INTERSECTING_EDGE_FROM_EDGE_NAME_CONSISTENCY,
            ) {
                writer.kv("from_edge_name_consistency", &xedge.prev_name_consistency);
            }
            if on(
                controller,
                keys::K_NODE_INTERSECTING_EDGE_TO_EDGE_NAME_CONSISTENCY,
            ) {
                writer.kv("to_edge_name_consistency", &xedge.curr_name_consistency);
            }
            if on(controller, keys::K_NODE_INTERSECTING_EDGE_BEGIN_HEADING) {
                writer.kv("begin_heading", &xedge.begin_heading);
            }
            if on(controller, keys::K_NODE_INTERSECTING_EDGE_USE) {
                writer.kv("use", Use(xedge.r#use as u8).as_str());
            }
            if on(controller, keys::K_NODE_INTERSECTING_EDGE_ROAD_CLASS) {
                writer.kv("road_class", RoadClass(xedge.road_class as u8).as_str());
            }
            writer.end_object();
        }
        writer.end_array();
    }

    let cost = node.cost.get();
    if on(controller, keys::K_NODE_ELAPSED_TIME) {
        writer.set_precision(K_DEFAULT_PRECISION);
        writer.kv("elapsed_time", &cost.elapsed_cost.get().seconds);
        writer.kv("elapsed_cost", &cost.elapsed_cost.get().cost);
    }
    if let (true, Some(edge::HasEndOsmNodeId::EndOsmNodeId(id))) = (
        on(controller, keys::K_EDGE_END_OSM_NODE_ID),
        edge.has_end_osm_node_id,
    ) {
        writer.kv("node_id", &id);
    }
    if on(controller, keys::K_NODE_ADMIN_INDEX) {
        writer.kv("admin_index", &node.admin_index);
    }
    if on(controller, keys::K_NODE_TYPE) {
        writer.kv("type", NodeType(node.r#type as u8).as_str());
    }
    if on(controller, keys::K_NODE_TRAFFIC_SIGNAL) {
        writer.kv("traffic_signal", &node.traffic_signal);
    }
    if on(controller, keys::K_NODE_FORK) {
        writer.kv("fork", &node.fork);
    }
    if on(controller, keys::K_NODE_TIME_ZONE) && !node.time_zone.is_empty() {
        writer.kv("time_zone", &node.time_zone);
    }
    if on(controller, keys::K_NODE_TRANSITION_TIME) {
        writer.set_precision(K_DEFAULT_PRECISION);
        writer.kv("transition_time", &cost.transition_cost.get().seconds);
    }
    if let (true, Some(node::HasStopImpact::StopImpact(v))) = (
        on(controller, keys::K_NODE_STOP_IMPACT),
        node.has_stop_impact,
    ) {
        writer.kv("stop_impact", &v);
    }
    writer.end_object();
}

fn serialize_matched_points(
    controller: &AttributesController,
    match_results: &[MatchResult],
    writer: &mut WriterWrapper,
) {
    writer.start_array_named("matched_points");
    for match_result in match_results {
        writer.start_object();
        let match_type = match_result.get_type();

        if on(controller, keys::K_MATCHED_POINT) {
            writer.set_precision(K_COORDINATE_PRECISION);
            writer.kv("lon", &match_result.lnglat.first);
            writer.kv("lat", &match_result.lnglat.second);
        }
        if on(controller, keys::K_MATCHED_TYPE) {
            writer.kv(
                "type",
                match match_type {
                    MatchResultType::Matched => "matched",
                    MatchResultType::Interpolated => "interpolated",
                    MatchResultType::Unmatched => "unmatched",
                },
            );
        }
        if on(controller, keys::K_MATCHED_EDGE_INDEX) && match_result.edgeid.is_valid() {
            writer.kv("edge_index", &(match_result.edge_index as u64));
        }
        if on(controller, keys::K_MATCHED_BEGIN_ROUTE_DISCONTINUITY)
            && match_result.begins_discontinuity
        {
            writer.kv(
                "begin_route_discontinuity",
                &match_result.begins_discontinuity,
            );
        }
        if on(controller, keys::K_MATCHED_END_ROUTE_DISCONTINUITY)
            && match_result.ends_discontinuity
        {
            writer.kv("end_route_discontinuity", &match_result.ends_discontinuity);
        }
        if on(controller, keys::K_MATCHED_DISTANCE_ALONG_EDGE)
            && match_type != MatchResultType::Unmatched
        {
            writer.set_precision(K_COORDINATE_PRECISION);
            writer.kv("distance_along_edge", &match_result.distance_along);
        }
        if on(controller, keys::K_MATCHED_DISTANCE_FROM_TRACE_POINT)
            && match_type != MatchResultType::Unmatched
        {
            writer.set_precision(K_COORDINATE_PRECISION);
            writer.kv("distance_from_trace_point", &match_result.distance_from);
        }
        writer.end_object();
    }
    writer.end_array();
}

fn serialize_shape_attributes(
    controller: &AttributesController,
    trip_path: &TripLeg,
    writer: &mut WriterWrapper,
) {
    let shape_attributes = trip_path.shape_attributes.get();
    writer.start_object_named("shape_attributes");
    writer.set_precision(K_DEFAULT_PRECISION);
    if on(controller, keys::K_SHAPE_ATTRIBUTES_TIME) {
        writer.start_array_named("time");
        for time in &shape_attributes.time {
            // milliseconds to seconds
            writer.value(&(f64::from(*time) * K_SEC_PER_MILLISECOND));
        }
        writer.end_array();
    }
    if on(controller, keys::K_SHAPE_ATTRIBUTES_LENGTH) {
        writer.start_array_named("length");
        for length in &shape_attributes.length {
            // decimeters to kilometers
            writer.value(&(f64::from(*length) * K_KM_PER_DECIMETER));
        }
        writer.end_array();
    }
    if on(controller, keys::K_SHAPE_ATTRIBUTES_SPEED) {
        writer.start_array_named("speed");
        for speed in &shape_attributes.speed {
            // dm/s to km/h
            writer.value(&(f64::from(*speed) * K_DECIMETER_PER_SEC_TO_KPH));
        }
        writer.end_array();
    }
    if on(controller, keys::K_SHAPE_ATTRIBUTES_CONGESTION) {
        writer.start_array_named("congestion");
        for congestion in &shape_attributes.congestion {
            writer.value(congestion);
        }
        writer.end_array();
    }
    if on(controller, keys::K_SHAPE_ATTRIBUTES_CLOSURE) {
        writer.start_array_named("closure");
        for c in &trip_path.closures {
            let begin = match c.has_begin_shape_index {
                Some(closure::HasBeginShapeIndex::BeginShapeIndex(v)) => v,
                None => 0,
            };
            let end = match c.has_end_shape_index {
                Some(closure::HasEndShapeIndex::EndShapeIndex(v)) => v,
                None => 0,
            };
            writer.start_object();
            writer.kv("begin_shape_index", &u64::from(begin));
            writer.kv("end_shape_index", &u64::from(end));
            writer.end_object();
        }
        writer.end_array();
    }
    if on(controller, keys::K_SHAPE_ATTRIBUTES_SPEED_LIMIT) {
        writer.start_array_named("speed_limit");
        for speed_limit in &shape_attributes.speed_limit {
            writer.value(speed_limit);
        }
        writer.end_array();
    }
    writer.end_object();
}

fn append_trace_info(
    writer: &mut WriterWrapper,
    controller: &AttributesController,
    options: &Options,
    map_match_result: &MapMatchResult,
    trip_path: &TripLeg,
) {
    let match_results = &map_match_result.2;

    if on(controller, keys::K_OSM_CHANGESET) {
        writer.kv("osm_changeset", &trip_path.osm_changeset);
    }
    if on(controller, keys::K_SHAPE) {
        writer.kv("shape", &trip_path.shape);
    }
    if on(controller, keys::K_CONFIDENCE_SCORE) {
        writer.set_precision(K_DEFAULT_PRECISION);
        writer.kv("confidence_score", &map_match_result.0);
    }
    if on(controller, keys::K_RAW_SCORE) {
        writer.set_precision(K_DEFAULT_PRECISION);
        writer.kv("raw_score", &map_match_result.1);
    }
    if !trip_path.admin.is_empty() {
        serialize_admins(trip_path, writer);
    }

    serialize_edges(controller, options, trip_path, writer);

    if options.elevation_interval > 0.0 {
        let unit_factor = if options.units() == Units::Miles {
            K_FEET_PER_METER
        } else {
            1.0
        };
        let interval = options.elevation_interval;
        writer.set_precision(1);
        writer.kv("elevation_interval", &(interval * unit_factor));
        writer.start_array_named("elevation");
        for h in get_elevation(trip_path, interval, 0.0) {
            writer.value(&(h * unit_factor));
        }
        writer.end_array();
    }

    if controller.category_attribute_enabled(keys::K_MATCHED_CATEGORY) && !match_results.is_empty()
    {
        serialize_matched_points(controller, match_results, writer);
    }

    if controller.category_attribute_enabled(keys::K_SHAPE_ATTRIBUTES_CATEGORY) {
        serialize_shape_attributes(controller, trip_path, writer);
    }
}

/// Copies the map matching results into the trip routes for pbf output.
fn fill_trace_attributes(
    request: &mut Api,
    controller: &AttributesController,
    map_match_results: &[MapMatchResult],
) {
    let trip = request.trip.get_or_insert_with(Default::default);
    for (i, map_match_result) in map_match_results.iter().enumerate() {
        let route = &mut trip.routes[i];
        if on(controller, keys::K_CONFIDENCE_SCORE) {
            route.confidence_score = map_match_result.0;
        }
        if on(controller, keys::K_RAW_SCORE) {
            route.raw_score = map_match_result.1;
        }

        for m in &map_match_result.2 {
            let mut p = proto::trip_route::MatchedPoint::default();
            let match_type = m.get_type();
            if on(controller, keys::K_MATCHED_POINT) {
                p.has_latlng = Some(HasLatlng::Latlng(LatLng {
                    has_lat: Some(lat_lng::HasLat::Lat(m.lnglat.lat())),
                    has_lng: Some(lat_lng::HasLng::Lng(m.lnglat.lng())),
                }));
            }
            if on(controller, keys::K_MATCHED_TYPE) {
                p.r#type = match match_type {
                    MatchResultType::Matched => matched_point::MatchType::KMatched,
                    MatchResultType::Interpolated => matched_point::MatchType::KInterpolated,
                    MatchResultType::Unmatched => matched_point::MatchType::KUnmatched,
                } as i32;
            }
            if on(controller, keys::K_MATCHED_EDGE_INDEX) && m.edgeid.is_valid() {
                p.has_edge_index = Some(HasEdgeIndex::EdgeIndex(m.edge_index as u32));
            }
            if on(controller, keys::K_MATCHED_DISTANCE_ALONG_EDGE)
                && match_type != MatchResultType::Unmatched
            {
                p.has_distance_along_edge =
                    Some(HasDistanceAlongEdge::DistanceAlongEdge(m.distance_along));
            }
            if on(controller, keys::K_MATCHED_BEGIN_ROUTE_DISCONTINUITY) {
                p.begins_discontinuity = m.begins_discontinuity;
            }
            if on(controller, keys::K_MATCHED_END_ROUTE_DISCONTINUITY) {
                p.ends_discontinuity = m.ends_discontinuity;
            }
            if on(controller, keys::K_MATCHED_DISTANCE_FROM_TRACE_POINT)
                && match_type != MatchResultType::Unmatched
            {
                p.has_distance_from_trace_point = Some(
                    HasDistanceFromTracePoint::DistanceFromTracePoint(m.distance_from),
                );
            }
            route.matched_points.push(p);
        }
    }
}

/// `serializeTraceAttributes`: pbf (the trip with the match results filled in) or the
/// `/trace_attributes` JSON of the best path and its alternates.
#[must_use]
pub fn serialize_trace_attributes(
    request: &mut Api,
    controller: &AttributesController,
    map_match_results: &mut [MapMatchResult],
) -> Vec<u8> {
    fill_trace_attributes(request, controller, map_match_results);

    if request.options.get().format() == Format::Pbf {
        return serialize_pbf(request);
    }

    let request: &Api = request;
    let options = request.options.get();
    let mut writer = WriterWrapper::new(4096);
    writer.start_object();

    if let Some(id) = options_id(options).filter(|id| !id.is_empty()) {
        writer.kv("id", id);
    }

    writer.kv("units", options_units_enum_name(options.units));

    let routes = &request.trip.get().routes;
    for (i, map_match_result) in map_match_results.iter().enumerate() {
        let leg = &routes[i].legs[0];
        if i == 0 {
            append_trace_info(&mut writer, controller, options, map_match_result, leg);
            writer.start_array_named("alternate_paths");
        } else {
            writer.start_object();
            append_trace_info(&mut writer, controller, options, map_match_result, leg);
            writer.end_object();
        }
    }
    writer.end_array();

    if !request.info.get().warnings.is_empty() {
        serialize_warnings(request, &mut writer);
    }

    writer.end_object();
    writer.into_string().into_bytes()
}
