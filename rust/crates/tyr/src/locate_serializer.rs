//! `src/tyr/locate_serializer.cc`: `/locate`, with the verbose edge, edge info, node, traffic
//! and restriction details (the `json()` methods of the baldr types).

use baldr::graphconstants::{
    AccessType, CycleLane, HOVEdgeType, IntersectionType, K_AUTO_ACCESS, K_BICYCLE_ACCESS,
    K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_HOV_ACCESS, K_LCN, K_MCN, K_MOPED_ACCESS,
    K_MOTORCYCLE_ACCESS, K_NCN, K_NO_ELEVATION_DATA, K_PEDESTRIAN_ACCESS, K_PREDICTED_FLOW_MASK,
    K_RCN, K_TAXI_ACCESS, K_TRUCK_ACCESS, K_UNLIMITED_SPEED_LIMIT, K_VEHICULAR_ACCESS,
    K_WHEELCHAIR_ACCESS, NodeType, RoadClass, SacScale, SpeedType, Surface, TaggedValue, Use,
};
use baldr::openlr::{FormOfWay, LocationReferencePoint, OpenLr, Orientation, SideOfTheRoad};
use baldr::time_domain::TimeDomain;
use baldr::time_info::TimeInfo;
use baldr::traffic_tile::{TrafficSpeed, UNKNOWN_TRAFFIC_SPEED_KPH};
use baldr::{AccessRestriction, ConditionalSpeedLimit, DirectedEdge, EdgeInfo, GraphId, NodeInfo};
use graph_reader::{GraphReader, GraphTilePtr};
use json::WriterWrapper;
use midgard::constants::K_SECONDS_PER_WEEK;
use midgard::util::tangent_angle;
use proto::location::SideOfStreet;
use proto::{Api, LatLng, Location, PathEdge};

use crate::matrix_serializer::verbose;
use crate::pbx::{self, Msg};
use crate::serializers::{
    K_COORDINATE_PRECISION, K_DEFAULT_PRECISION, serialize_incident_properties, street_hint,
};

type Failure = String;

fn get_fow(de: &DirectedEdge) -> FormOfWay {
    let vehicular = u32::from(K_VEHICULAR_ACCESS);
    if de.classification() == RoadClass::Motorway {
        FormOfWay::Motorway
    } else if de.roundabout() {
        FormOfWay::Roundabout
    } else if de.use_type() == Use::Ramp || de.use_type() == Use::TurnChannel {
        FormOfWay::SlipRoad
    } else if de.forwardaccess() & vehicular != 0 && de.reverseaccess() & vehicular != 0 {
        FormOfWay::MultipleCarriageway
    } else if de.forwardaccess() & vehicular != 0 || de.reverseaccess() & vehicular != 0 {
        FormOfWay::SingleCarriageway
    } else {
        FormOfWay::Other
    }
}

fn linear_reference(
    de: &DirectedEdge,
    percent_along: f32,
    edgeinfo: &EdgeInfo,
) -> Result<String, Failure> {
    let fow = get_fow(de);
    let frc = de.classification().0;

    let mut shape = edgeinfo.shape().map_err(|e| e.to_string())?;
    if !de.forward() {
        shape.reverse();
    }
    let (Some(&front), Some(&back)) = (shape.first(), shape.last()) else {
        return Err("empty edge shape".into());
    };
    let forward_heading = tangent_angle(0, &front, &shape, 20.0, true, 0, usize::MAX);
    let reverse_heading = tangent_angle(shape.len() - 1, &back, &shape, 20.0, false, 0, usize::MAX);

    let first = LocationReferencePoint::new(
        front.lng(),
        front.lat(),
        f64::from(forward_heading),
        frc,
        fow,
        None,
        f64::from(de.length()),
        frc,
    );
    let last = LocationReferencePoint::new(
        back.lng(),
        back.lat(),
        f64::from(reverse_heading),
        frc,
        fow,
        Some(&first),
        0.0,
        0,
    );
    let poff = (percent_along * 255.0 + 0.5).min(255.0) as u8;
    let openlr = OpenLr::new(
        vec![first, last],
        poff,
        0,
        true,
        Orientation::FirstLrpTowardsSecond,
        SideOfTheRoad::DirectlyOnRoadOrNotApplicable,
    )
    .map_err(|e| e.to_string())?;
    Ok(openlr.to_base64())
}

fn serialize_traffic_speed(traffic_speed: TrafficSpeed, writer: &mut WriterWrapper) {
    if !traffic_speed.speed_valid() {
        return;
    }
    writer.set_precision(2);
    writer.kv(
        "overall_speed",
        &u64::from(traffic_speed.get_overall_speed()),
    );
    let subsegments = [
        (
            traffic_speed.congestion1(),
            Some(traffic_speed.breakpoint1()),
        ),
        (
            traffic_speed.congestion2(),
            Some(traffic_speed.breakpoint2()),
        ),
        (traffic_speed.congestion3(), None),
    ];
    for (i, (congestion, breakpoint)) in subsegments.into_iter().enumerate() {
        let speed = u64::from(traffic_speed.get_speed(i).unwrap_or(0));
        if speed == u64::from(UNKNOWN_TRAFFIC_SPEED_KPH) {
            writer.kv(&format!("speed_{i}"), &());
        } else {
            writer.kv(&format!("speed_{i}"), &speed);
        }
        let congestion = (f64::from(congestion) - 1.0) / 62.0;
        if congestion < 0.0 {
            writer.kv(&format!("congestion_{i}"), &());
        } else {
            writer.kv(&format!("congestion_{i}"), &congestion);
        }
        if let Some(breakpoint) = breakpoint {
            writer.kv(&format!("breakpoint_{i}"), &(f64::from(breakpoint) / 255.0));
        }
    }
    writer.set_precision(K_DEFAULT_PRECISION);
}

const ACCESS_RESTRICTION_TYPES: [&str; 10] = [
    "hazmat",
    "max_height",
    "max_width",
    "max_length",
    "max_weight",
    "max_axle_load",
    "timed_allowed",
    "timed_denied",
    "destination_allowed",
    "max_axles",
];

/// `AccessRestriction::json`
fn access_restriction_json(res: &AccessRestriction, writer: &mut WriterWrapper) {
    let access_type = res.access_type();
    let restriction_type = ACCESS_RESTRICTION_TYPES
        .get(usize::from(access_type.0))
        .copied()
        .unwrap_or("unsupported");
    let modes = res.modes();
    let has = |mask: u16| modes & u32::from(mask) != 0;

    writer.start_object();
    writer.kv("type", restriction_type);
    writer.kv("edge_index", &u64::from(res.edgeindex()));
    writer.kv("bus", &has(K_BUS_ACCESS));
    writer.kv("car", &has(K_AUTO_ACCESS));
    writer.kv("emergency", &has(K_EMERGENCY_ACCESS));
    writer.kv("HOV", &has(K_HOV_ACCESS));
    writer.kv("pedestrian", &has(K_PEDESTRIAN_ACCESS));
    writer.kv("taxi", &has(K_TAXI_ACCESS));
    writer.kv("truck", &has(K_TRUCK_ACCESS));
    writer.kv("wheelchair", &has(K_WHEELCHAIR_ACCESS));
    writer.kv("moped", &has(K_MOPED_ACCESS));
    writer.kv("motorcycle", &has(K_MOTORCYCLE_ACCESS));
    writer.kv("except_destination", &res.except_destination());

    match access_type {
        AccessType::TimedAllowed | AccessType::TimedDenied | AccessType::DestinationAllowed => {
            writer.start_object_named("value");
            writer.kv("time_domain", &res.value());
            writer.end_object();
        }
        AccessType::MaxAxles => writer.kv("value", &res.value()),
        AccessType::Hazmat => writer.kv("value", &(res.value() != 0)),
        _ => {
            writer.set_precision(2);
            writer.kv("value", &(res.value() as f64 * 0.01));
            writer.set_precision(3);
        }
    }
    writer.end_object();
}

/// `access_json` of `directededge.cc`
fn access_json(access: u32, writer: &mut WriterWrapper) {
    let has = |mask: u16| access & u32::from(mask) != 0;
    writer.kv("bicycle", &has(K_BICYCLE_ACCESS));
    writer.kv("bus", &has(K_BUS_ACCESS));
    writer.kv("car", &has(K_AUTO_ACCESS));
    writer.kv("emergency", &has(K_EMERGENCY_ACCESS));
    writer.kv("HOV", &has(K_HOV_ACCESS));
    writer.kv("pedestrian", &has(K_PEDESTRIAN_ACCESS));
    writer.kv("taxi", &has(K_TAXI_ACCESS));
    writer.kv("truck", &has(K_TRUCK_ACCESS));
    writer.kv("wheelchair", &has(K_WHEELCHAIR_ACCESS));
    writer.kv("moped", &has(K_MOPED_ACCESS));
    writer.kv("motorcycle", &has(K_MOTORCYCLE_ACCESS));
}

/// `DirectedEdge::json`
fn directed_edge_json(de: &DirectedEdge, writer: &mut WriterWrapper) {
    writer.start_object_named("end_node");
    graph_id_json(de.endnode(), writer);
    writer.end_object();

    writer.start_object_named("speeds");
    writer.kv("default", &u64::from(de.speed()));
    writer.kv("type", SpeedType::as_str(de.speed_type()));
    writer.kv("free_flow", &u64::from(de.free_flow_speed()));
    writer.kv("constrained_flow", &u64::from(de.constrained_flow_speed()));
    writer.kv("predicted", &de.has_predicted_speed());
    writer.end_object();

    writer.kv("access_restriction", &(de.access_restriction() != 0));

    writer.start_object_named("start_restriction");
    access_json(de.start_restriction(), writer);
    writer.end_object();
    writer.start_object_named("end_restriction");
    access_json(de.end_restriction(), writer);
    writer.end_object();

    writer.kv(
        "part_of_complex_restriction",
        &de.part_of_complex_restriction(),
    );
    writer.kv("has_sign", &de.sign());
    writer.kv("toll", &de.toll());
    writer.kv("destination_only", &de.destonly());
    writer.kv("destination_only_hgv", &de.destonly_hgv());
    writer.kv("tunnel", &de.tunnel());
    writer.kv("bridge", &de.bridge());
    writer.kv("round_about", &de.roundabout());
    writer.kv("traffic_signal", &de.traffic_signal());
    writer.kv("forward", &de.forward());
    writer.kv("not_thru", &de.not_thru());
    writer.kv("stop_sign", &de.stop_sign());
    writer.kv("yield_sign", &de.yield_sign());
    writer.kv("cycle_lane", CycleLane::as_str(de.cyclelane()));
    writer.kv("bike_network", &de.bike_network());
    writer.kv("truck_route", &de.truck_route());
    writer.kv("lane_count", &u64::from(de.lanecount()));
    writer.kv("country_crossing", &de.ctry_crossing());
    writer.kv("sidewalk_left", &de.sidewalk_left());
    writer.kv("sidewalk_right", &de.sidewalk_right());
    writer.kv("sac_scale", SacScale::as_str(de.sac_scale()));
    writer.kv("deadend", &de.deadend());

    writer.start_object_named("geo_attributes");
    writer.kv("length", &u64::from(de.length()));
    writer.set_precision(2);
    writer.kv(
        "weighted_grade",
        &((f64::from(de.weighted_grade()) - 6.0) / 0.6),
    );
    writer.kv("max_up_slope", &f64::from(de.max_up_slope()));
    writer.kv("max_down_slope", &f64::from(de.max_down_slope()));
    writer.set_precision(3);
    writer.kv("curvature", &u64::from(de.curvature()));
    writer.end_object();

    writer.start_object_named("access");
    access_json(de.forwardaccess(), writer);
    writer.end_object();

    writer.start_object_named("classification");
    writer.kv("classification", RoadClass::as_str(de.classification()));
    writer.kv("use", Use::as_str(de.use_type()));
    writer.kv("surface", Surface::as_str(de.surface()));
    writer.kv("link", &de.link());
    writer.kv("internal", &de.internal());
    writer.end_object();

    if de.is_hov_only() {
        writer.kv("hov_type", HOVEdgeType::as_str(de.hov_type()));
    }
}

/// `GraphId::json`
fn graph_id_json(id: GraphId, writer: &mut WriterWrapper) {
    if id.is_valid() {
        writer.kv("level", &u64::from(id.level()));
        writer.kv("tile_id", &u64::from(id.tileid()));
        writer.kv("id", &u64::from(id.id()));
        writer.kv("value", &id.value);
    }
}

/// `parse_varint` of `edgeinfo.cc`: a zigzag 7-bit varint.
fn parse_varint(encoded: &mut &[u8]) -> i32 {
    let mut byte: i32 = 0;
    let mut shift: u32 = 0;
    let mut result: i32 = 0;
    while byte & 0x80 != 0 || shift == 0 {
        let Some((&b, rest)) = encoded.split_first() else {
            break;
        };
        byte = i32::from(b as i8);
        result |= (byte & 0x7f).wrapping_shl(shift);
        shift += 7;
        *encoded = rest;
    }
    (if result & 1 != 0 { !result } else { result }) >> 1
}

/// `EdgeInfo::json`
#[allow(clippy::float_cmp)]
fn edge_info_json(edge_info: &EdgeInfo, writer: &mut WriterWrapper) -> Result<(), Failure> {
    writer.kv("way_id", &edge_info.wayid());

    let mask = edge_info.bike_network();
    let has = |m: u8| mask & u32::from(m) != 0;
    writer.start_object_named("bike_network");
    writer.kv("national", &has(K_NCN));
    writer.kv("regional", &has(K_RCN));
    writer.kv("local", &has(K_LCN));
    writer.kv("mountain", &has(K_MCN));
    writer.end_object();

    writer.start_array_named("names");
    for name in edge_info.get_names().map_err(|e| e.to_string())? {
        writer.value(&name);
    }
    writer.end_array();

    let shape = edge_info.shape().map_err(|e| e.to_string())?;
    writer.kv("shape", &midgard::encoded::encode_default(&shape));

    let elev = edge_info.mean_elevation();
    if elev == K_NO_ELEVATION_DATA {
        writer.kv("mean_elevation", &());
    } else {
        writer.kv("mean_elevation", &(elev as i64));
    }

    if edge_info.speed_limit() == u32::from(K_UNLIMITED_SPEED_LIMIT) {
        writer.kv("speed_limit", "unlimited");
    } else {
        writer.kv("speed_limit", &u64::from(edge_info.speed_limit()));
    }

    let mut conditional_speed_limits: Vec<(String, u64)> = Vec::new();
    for (tag, value) in edge_info.get_tags().map_err(|e| e.to_string())? {
        match tag {
            TaggedValue::Levels => {
                writer.start_array_named("levels");
                let (decoded, precision) = baldr::edge_info::decode_levels(&value);
                if precision != 0 {
                    writer.set_precision(precision as i32);
                }
                for (first, second) in decoded {
                    if first == second {
                        writer.value(&first);
                    } else {
                        writer.start_array();
                        writer.value(&first);
                        writer.value(&second);
                        writer.end_array();
                    }
                }
                writer.end_array();
            }
            TaggedValue::OSMNodeIds => {
                let mut ptr: &[u8] = &value;
                let size = usize::try_from(parse_varint(&mut ptr)).unwrap_or(0);
                let ids = midgard::encoded::decode7int::<u64>(&ptr[..size.min(ptr.len())])
                    .map_err(|_| "failed to decode osm node ids".to_string())?;
                writer.start_array_named("osm_node_ids");
                for id in ids {
                    writer.value(&id);
                }
                writer.end_array();
            }
            TaggedValue::ConditionalSpeedLimits => {
                let mut bytes = [0u8; 8];
                let n = value.len().min(8);
                bytes[..n].copy_from_slice(&value[..n]);
                let limit: ConditionalSpeedLimit = bytemuck::pod_read_unaligned(&bytes);
                conditional_speed_limits.push((
                    TimeDomain::from_value(limit.time_domain_value()).to_string(),
                    u64::from(limit.speed()),
                ));
            }
            _ => {}
        }
    }

    if !conditional_speed_limits.is_empty() {
        writer.start_object_named("conditional_speed_limits");
        for (condition, speed) in &conditional_speed_limits {
            writer.kv(condition, speed);
        }
        writer.end_object();
    }
    Ok(())
}

/// `NodeInfo::json`
fn node_info_json(
    node: &NodeInfo,
    tile: &GraphTilePtr,
    writer: &mut WriterWrapper,
) -> Result<(), Failure> {
    let ll = node.latlng(tile.header().base_ll());

    writer.set_precision(6);
    writer.kv("lon", &ll.first);
    writer.kv("lat", &ll.second);
    writer.set_precision(2);
    writer.kv("elevation", &node.elevation());
    writer.set_precision(3);

    writer.kv("edge_count", &u64::from(node.edge_count()));

    let access = node.access();
    let has = |mask: u16| access & mask != 0;
    writer.start_object_named("access");
    writer.kv("bicycle", &has(K_BICYCLE_ACCESS));
    writer.kv("bus", &has(K_BUS_ACCESS));
    writer.kv("car", &has(K_AUTO_ACCESS));
    writer.kv("emergency", &has(K_EMERGENCY_ACCESS));
    writer.kv("HOV", &has(K_HOV_ACCESS));
    writer.kv("pedestrian", &has(K_PEDESTRIAN_ACCESS));
    writer.kv("taxi", &has(K_TAXI_ACCESS));
    writer.kv("truck", &has(K_TRUCK_ACCESS));
    writer.kv("wheelchair", &has(K_WHEELCHAIR_ACCESS));
    writer.end_object();

    writer.kv("tagged_access", &node.tagged_access());
    writer.kv(
        "intersection_type",
        IntersectionType::as_str(node.intersection()),
    );

    let admin = tile
        .admininfo(node.admin_index() as usize)
        .map_err(|e| e.to_string())?;
    writer.start_object_named("administrative");
    writer.kv("iso_3166-1", admin.country_iso());
    writer.kv("country", admin.country_text());
    writer.kv("iso_3166-2", admin.state_iso());
    writer.kv("state", admin.state_text());
    if let Some(tz) = baldr::datetime::get_tz_db().from_index(node.timezone() as usize) {
        writer.kv("time_zone_name", tz.name());
    }
    writer.end_object();

    writer.kv("density", &u64::from(node.density()));
    writer.kv("local_edge_count", &u64::from(node.local_edge_count()));
    writer.kv("drive_on_right", &node.drive_on_right());
    writer.kv("mode_change", &node.mode_change());
    writer.kv("private_access", &node.private_access());
    writer.kv("traffic_signal", &node.traffic_signal());
    writer.kv("type", NodeType::as_str(node.node_type()));
    writer.kv("transition_count", &u64::from(node.transition_count()));
    writer.kv("named_intersection", &node.named_intersection());

    if node.is_transit() {
        writer.kv("stop_index", &u64::from(node.stop_index()));
    }
    Ok(())
}

fn side_of_street(edge: &PathEdge) -> &'static str {
    if edge.side_of_street == SideOfStreet::KLeft as i32 {
        "left"
    } else if edge.side_of_street == SideOfStreet::KRight as i32 {
        "right"
    } else {
        "neither"
    }
}

fn serialize_edge_verbose(
    location: &Location,
    edge: &PathEdge,
    reader: &GraphReader,
    writer: &mut WriterWrapper,
) -> Result<(), Failure> {
    let id = GraphId::from_value(edge.graph_id);
    let tile = reader
        .get_graph_tile(id)
        .ok_or_else(|| format!("no tile for edge {id}"))?;
    let directed_edge = tile
        .directededge(id.id() as usize)
        .map_err(|e| e.to_string())?;
    let edge_info = tile.edgeinfo(directed_edge).map_err(|e| e.to_string())?;

    let traffic = tile.trafficspeed(directed_edge);

    if traffic.has_incidents() {
        writer.start_array_named("incidents");
        let mut tile_slot = Some(tile.clone());
        let inc_result = reader.get_incidents(id, &mut tile_slot);
        if let Some(incidents) = &inc_result.tile {
            for index in inc_result.start_index..inc_result.end_index {
                writer.start_object();
                let loc = &incidents.locations[index];
                let meta = &incidents.metadata[loc.metadata_index as usize];
                serialize_incident_properties(writer, meta, -1, -1, "", "");
                writer.end_object();
            }
        }
        writer.end_array();
    }
    writer.start_array_named("access_restrictions");
    for res in tile.get_access_restrictions_all(id.id()).0 {
        access_restriction_json(res, writer);
    }
    writer.end_array();
    writer.start_object_named("live_speed");
    serialize_traffic_speed(traffic, writer);
    writer.end_object();

    let ll = edge.ll.get();
    writer.set_precision(K_COORDINATE_PRECISION);
    writer.kv("correlated_lat", &pbx::lat(ll));
    writer.kv("correlated_lon", &pbx::lng(ll));
    writer.kv("side_of_street", side_of_street(edge));

    let circle = edge.bounding_circle.get();
    let circle_ll = circle.latlng.get();
    writer.start_object_named("bounding_circle");
    writer.kv("lat", &pbx::lat(circle_ll));
    writer.kv("lon", &pbx::lng(circle_ll));
    writer.kv("radius", &u64::from(circle.radius));
    writer.end_object();

    let reference = linear_reference(directed_edge, edge.percent_along as f32, &edge_info)?;
    writer.kv("linear_reference", &reference);
    writer.set_precision(5);
    writer.kv("percent_along", &edge.percent_along);
    writer.set_precision(1);
    writer.kv("distance", &edge.distance);
    writer.kv("shoulder", &directed_edge.shoulder());
    writer.kv("heading", &edge.heading);
    writer.set_precision(K_DEFAULT_PRECISION);
    writer.kv("outbound_reach", &i64::from(edge.outbound_reach));
    writer.kv("inbound_reach", &i64::from(edge.inbound_reach));

    writer.start_object_named("edge_info");
    edge_info_json(&edge_info, writer)?;
    writer.end_object();

    writer.start_object_named("edge");
    directed_edge_json(directed_edge, writer);
    writer.end_object();

    writer.start_object_named("edge_id");
    graph_id_json(id, writer);
    writer.end_object();

    if !location.date_time.is_empty() && directed_edge.has_predicted_speed() {
        let mut dt = location.date_time.clone();
        let time_info = TimeInfo::make(&mut dt, 0, None);
        let speed = tile.get_speed(
            directed_edge,
            K_PREDICTED_FLOW_MASK,
            time_info.second_of_week,
            false,
            None,
            0,
        );
        writer.kv("timed_predicted_speed", &u64::from(speed));
    }

    writer.start_array_named("predicted_speeds");
    if directed_edge.has_predicted_speed() {
        for sec in (0..K_SECONDS_PER_WEEK).step_by(300) {
            let speed = tile.get_speed(
                directed_edge,
                K_PREDICTED_FLOW_MASK,
                u64::from(sec),
                false,
                None,
                0,
            );
            writer.value(&u64::from(speed));
        }
    }
    writer.end_array();
    Ok(())
}

fn serialize_edge_lean(
    edge: &PathEdge,
    reader: &GraphReader,
    writer: &mut WriterWrapper,
) -> Result<(), Failure> {
    let id = GraphId::from_value(edge.graph_id);
    let tile = reader
        .get_graph_tile(id)
        .ok_or_else(|| format!("no tile for edge {id}"))?;
    let directed_edge = tile
        .directededge(id.id() as usize)
        .map_err(|e| e.to_string())?;
    let edge_info = tile.edgeinfo(directed_edge).map_err(|e| e.to_string())?;

    writer.kv("way_id", &edge_info.wayid());
    let ll = edge.ll.get();
    writer.set_precision(K_COORDINATE_PRECISION);
    writer.kv("correlated_lat", &pbx::lat(ll));
    writer.kv("correlated_lon", &pbx::lng(ll));
    writer.kv("side_of_street", side_of_street(edge));
    writer.set_precision(5);
    writer.kv("percent_along", &edge.percent_along);
    writer.set_precision(K_DEFAULT_PRECISION);
    Ok(())
}

fn serialize_edges(
    location: &Location,
    reader: &GraphReader,
    writer: &mut WriterWrapper,
    verbose: bool,
) {
    let serialize_edge = |edge: &PathEdge, writer: &mut WriterWrapper| {
        writer.start_object();
        let result = if verbose {
            serialize_edge_verbose(location, edge, reader, writer)
        } else {
            serialize_edge_lean(edge, reader, writer)
        };
        if result.is_err() {
            tracing::warn!("Expected edge not found in graph but found by loki::search!");
        }
        writer.end_object();
    };

    let correlation = location.correlation.get();
    writer.start_array_named("edges");
    for edge in &correlation.edges {
        serialize_edge(edge, writer);
    }
    writer.end_array();
    if !correlation.filtered_edges.is_empty() {
        writer.start_array_named("filtered_edges");
        for edge in &correlation.filtered_edges {
            serialize_edge(edge, writer);
        }
        writer.end_array();
    }
}

/// The iteration order of a libstdc++ `std::unordered_set<uint64_t>` filled with `keys` in
/// order: identity hash, prime bucket counts, each new key put first in its bucket or, for an
/// empty bucket, first in the list.
fn unordered_set_order(keys: &[u64]) -> Vec<u64> {
    fn next_prime(n: usize) -> usize {
        let mut c = n.max(2);
        while (2..c)
            .take_while(|d| d * d <= c)
            .any(|d| c.is_multiple_of(d))
        {
            c += 1;
        }
        c
    }
    fn insert(list: &mut Vec<u64>, key: u64, buckets: usize) {
        let bkt = |k: u64| (k % buckets as u64) as usize;
        let pos = list.iter().position(|&k| bkt(k) == bkt(key)).unwrap_or(0);
        list.insert(pos, key);
    }

    let mut list: Vec<u64> = Vec::new();
    let mut buckets = 1usize;
    let mut next_resize = 0usize;
    for &key in keys {
        if list.contains(&key) {
            continue;
        }
        let n = list.len() + 1;
        if n > next_resize {
            let min_bkts = n.max(if next_resize == 0 { 11 } else { 0 });
            if min_bkts >= buckets {
                let target = (min_bkts + 1).max(buckets * 2);
                buckets = if target < 14 {
                    [2, 2, 2, 3, 5, 5, 7, 7, 11, 11, 11, 11, 13, 13][target]
                } else {
                    next_prime(target)
                };
                next_resize = buckets;
                let old = std::mem::take(&mut list);
                for k in old {
                    insert(&mut list, k, buckets);
                }
            } else {
                next_resize = buckets;
            }
        }
        insert(&mut list, key, buckets);
    }
    list
}

fn serialize_nodes(
    location: &Location,
    reader: &GraphReader,
    writer: &mut WriterWrapper,
    verbose: bool,
) -> Result<(), Failure> {
    let mut end_nodes: Vec<u64> = Vec::new();
    for e in &location.correlation.get().edges {
        if e.end_node {
            let id = GraphId::from_value(e.graph_id);
            let tile = reader
                .get_graph_tile(id)
                .ok_or_else(|| format!("no tile for edge {id}"))?;
            let de = tile
                .directededge(id.id() as usize)
                .map_err(|err| err.to_string())?;
            end_nodes.push(de.endnode().value);
        }
    }
    writer.start_array_named("nodes");
    for node_id in unordered_set_order(&end_nodes) {
        writer.start_object();
        let n = GraphId::from_value(node_id);
        let tile = reader
            .get_graph_tile(n)
            .ok_or_else(|| format!("no tile for node {n}"))?;
        let node_info = tile.node(n.id() as usize).map_err(|e| e.to_string())?;

        if verbose {
            node_info_json(node_info, &tile, writer)?;
            writer.start_object_named("node_id");
            graph_id_json(n, writer);
            writer.end_object();
        } else {
            let node_ll = node_info.latlng(tile.header().base_ll());
            writer.set_precision(K_COORDINATE_PRECISION);
            writer.kv("lon", &node_ll.first);
            writer.kv("lat", &node_ll.second);
            writer.set_precision(K_DEFAULT_PRECISION);
        }
        writer.end_object();
    }
    writer.end_array();
    Ok(())
}

fn serialize_location(
    writer: &mut WriterWrapper,
    location: &Location,
    reader: &GraphReader,
    verbose: bool,
) -> Result<(), Failure> {
    writer.start_object();
    let ll = location.ll.get();
    writer.set_precision(K_COORDINATE_PRECISION);
    writer.kv("input_lat", &pbx::lat(ll));
    writer.kv("input_lon", &pbx::lng(ll));
    writer.set_precision(K_DEFAULT_PRECISION);
    if !location.street.is_empty() {
        writer.kv("street", &location.street);
        street_hint(location, writer);
    }
    serialize_edges(location, reader, writer, verbose);
    serialize_nodes(location, reader, writer, verbose)?;
    writer.end_object();
    Ok(())
}

fn serialize_no_data(writer: &mut WriterWrapper, ll: &LatLng, reason: &str, verbose: bool) {
    writer.start_object();
    writer.set_precision(K_COORDINATE_PRECISION);
    writer.kv("input_lat", &pbx::lat(ll));
    writer.kv("input_lon", &pbx::lng(ll));
    writer.set_precision(K_DEFAULT_PRECISION);
    writer.kv("edges", &());
    writer.kv("nodes", &());
    if verbose {
        writer.kv("reason", reason);
    }
    writer.end_object();
}

/// `serializeLocate`: the correlated edges and nodes of each location.
#[must_use]
pub fn serialize_locate(request: &Api, reader: &GraphReader) -> String {
    let mut writer = WriterWrapper::new(4096);
    writer.start_array();
    let options = request.options.get();
    let verbose = verbose(options);
    for location in &options.locations {
        // a location that fails part way is replaced by the no data object
        let before = writer.clone();
        if serialize_location(&mut writer, location, reader, verbose).is_err() {
            writer = before;
            serialize_no_data(
                &mut writer,
                location.ll.get(),
                "No data found for location",
                verbose,
            );
        }
    }
    writer.end_array();
    writer.into_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unordered_set_matches_libstdcxx() {
        // 13 buckets: 1 and 14 share bucket 1, the newer goes first in it
        assert_eq!(unordered_set_order(&[1, 2, 14]), vec![2, 14, 1]);
        assert_eq!(unordered_set_order(&[5, 5, 3]), vec![3, 5]);
    }
}
