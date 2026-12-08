//! `src/tyr/locate_serializer.cc`: `/locate`, with the verbose edge, edge info, node, traffic
//! and restriction details (through the `json()` methods of the baldr types).

use baldr::graphconstants::{K_PREDICTED_FLOW_MASK, K_VEHICULAR_ACCESS, RoadClass, Use};
use baldr::openlr::{FormOfWay, LocationReferencePoint, OpenLr, Orientation, SideOfTheRoad};
use baldr::time_info::TimeInfo;
use baldr::traffic_tile::{TrafficSpeed, UNKNOWN_TRAFFIC_SPEED_KPH};
use baldr::{DirectedEdge, EdgeInfo, GraphId};
use graph_reader::GraphReader;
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
        res.json(writer);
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
    edge_info.json(writer).map_err(|e| e.to_string())?;
    writer.end_object();

    writer.start_object_named("edge");
    directed_edge.json(writer);
    writer.end_object();

    writer.start_object_named("edge_id");
    id.json(writer);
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
            node_info.json(&tile, writer).map_err(|e| e.to_string())?;
            writer.start_object_named("node_id");
            n.json(writer);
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
