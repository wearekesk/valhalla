//! `src/tyr/serializers.cc`: status, `OpenLR` references, warnings, pbf, `GeoJSON` shapes,
//! incidents and the OSRM waypoint helpers shared by the other serializers.

use baldr::openlr::{FormOfWay, LocationReferencePoint, OpenLr};
use json::{Array, Fixed, Map, Value, WriterWrapper};
use midgard::pointll::PointLL;
use midgard::util::tangent_angle;
use prost::Message;
use proto::incidents_tile::Metadata;
use proto::options::{Action, Format};
use proto::trip_leg::{Edge, Traversability, Use};
use proto::{Api, Options, PbfFieldSelector, RoadClass, TripLeg, TripRoute};

use crate::conversions::{incident_impact_to_string, incident_type_to_string};
use crate::pbx::Msg;

pub const K_DEFAULT_PRECISION: i32 = 3;
pub const K_COORDINATE_PRECISION: i32 = 6;

/// `road_class_to_fow`
#[must_use]
pub fn road_class_to_fow(edge: &Edge) -> FormOfWay {
    if edge.roundabout {
        FormOfWay::Roundabout
    } else if edge.r#use == Use::KRampUse as i32 || edge.r#use == Use::KTurnChannelUse as i32 {
        FormOfWay::SlipRoad
    } else if edge.road_class == RoadClass::KMotorway as i32 {
        FormOfWay::Motorway
    } else if edge.traversability == Traversability::KBoth as i32 {
        FormOfWay::MultipleCarriageway
    } else if edge.traversability != Traversability::KNone as i32 {
        FormOfWay::SingleCarriageway
    } else {
        FormOfWay::Other
    }
}

/// Base64 `OpenLR` line references, one per edge of the leg.
///
/// # Panics
/// When an edge's shape indices are outside the leg shape.
#[must_use]
pub fn openlr_edges(leg: &TripLeg) -> Vec<String> {
    let shape = decode_shape(&leg.shape);
    let mut openlrs = Vec::with_capacity(leg.node.len());
    for node in &leg.node {
        // the last trip node is the end, it has no openlr
        let Some(edge) = node.edge.as_ref() else {
            break;
        };

        let fow = road_class_to_fow(edge);
        let frc = edge.road_class as u8;

        let begin_index = edge.begin_shape_index as usize;
        let end_index = edge.end_shape_index as usize;

        let start = shape[begin_index];
        let forward_heading = tangent_angle(
            begin_index,
            &start,
            &shape,
            20.0,
            true,
            begin_index,
            end_index,
        );
        let end = shape[end_index];
        let reverse_heading =
            tangent_angle(end_index, &end, &shape, 20.0, false, begin_index, end_index);

        let first = LocationReferencePoint::new(
            start.lng(),
            start.lat(),
            f64::from(forward_heading),
            frc,
            fow,
            None,
            f64::from(edge.length_km * midgard::constants::K_METERS_PER_KM),
            frc,
        );
        let last = LocationReferencePoint::new(
            end.lng(),
            end.lat(),
            f64::from(reverse_heading),
            frc,
            fow,
            Some(&first),
            0.0,
            0,
        );
        let openlr = OpenLr::line(vec![first, last], 0, 0).expect("two point line reference");
        openlrs.push(openlr.to_base64());
    }
    openlrs
}

/// A trip leg shape as points; an undecodable shape is empty, like a C++ decode that stops.
pub(crate) fn decode_shape(encoded: &str) -> Vec<PointLL> {
    midgard::encoded::decode_default::<PointLL>(encoded).unwrap_or_default()
}

/// `serializeStatus`
#[must_use]
pub fn serialize_status(request: &mut Api) -> Vec<u8> {
    use proto::status::{
        HasBbox, HasHasAdmins, HasHasLiveTraffic, HasHasTiles, HasHasTimezones, HasHasTransitTiles,
        HasOsmChangeset,
    };
    if request.options.get().format() == Format::Pbf {
        return serialize_pbf(request);
    }
    let status = request.status.get();
    let mut w = json::Writer::new();
    w.start_object();
    w.string("version");
    w.string(&status.version);
    w.string("tileset_last_modified");
    // rapidjson SetInt on the uint32
    w.int(status.tileset_last_modified as i32);
    w.string("available_actions");
    w.start_array();
    for action in &status.available_actions {
        w.string(action);
    }
    w.end_array();
    if let Some(HasHasTiles::HasTiles(v)) = status.has_has_tiles {
        w.string("has_tiles");
        w.bool(v);
    }
    if let Some(HasHasAdmins::HasAdmins(v)) = status.has_has_admins {
        w.string("has_admins");
        w.bool(v);
    }
    if let Some(HasHasTimezones::HasTimezones(v)) = status.has_has_timezones {
        w.string("has_timezones");
        w.bool(v);
    }
    if let Some(HasHasLiveTraffic::HasLiveTraffic(v)) = status.has_has_live_traffic {
        w.string("has_live_traffic");
        w.bool(v);
    }
    if let Some(HasHasTransitTiles::HasTransitTiles(v)) = status.has_has_transit_tiles {
        w.string("has_transit_tiles");
        w.bool(v);
    }
    // a 0 changeset means there is none
    if let Some(HasOsmChangeset::OsmChangeset(v)) = status.has_osm_changeset
        && v != 0
    {
        w.string("osm_changeset");
        w.uint64(v);
    }
    if let Some(HasBbox::Bbox(bbox)) = &status.has_bbox {
        w.string("bbox");
        crate::rawjson::reemit(bbox, &mut w);
    }
    w.end_object();
    w.into_string().into_bytes()
}

/// `route_references`: adds `linear_references` to `route_json` when requested.
pub fn route_references(route_json: &mut Map, route: &TripRoute, options: &Options) {
    let linear_reference = options.linear_references
        && (options.action() == Action::TraceRoute || options.action() == Action::Route);
    if !linear_reference {
        return;
    }
    let mut references = Array::new();
    for leg in &route.legs {
        for openlr in openlr_edges(leg) {
            references.push(openlr);
        }
    }
    route_json.emplace("linear_references", references);
}

/// `openlr`: writes `linear_references` for one route of the trip when requested.
pub fn openlr(api: &Api, route_index: usize, writer: &mut WriterWrapper) {
    let options = api.options.get();
    if !options.linear_references
        || (options.action() != Action::TraceRoute && options.action() != Action::Route)
    {
        return;
    }
    writer.start_array_named("linear_references");
    for leg in &api.trip.get().routes[route_index].legs {
        for openlr in openlr_edges(leg) {
            writer.value(&openlr);
        }
    }
    writer.end_array();
}

/// `serializeWarnings` into a writer.
pub fn serialize_warnings(api: &Api, writer: &mut WriterWrapper) {
    writer.start_array_named("warnings");
    for warning in &api.info.get().warnings {
        writer.start_object();
        writer.kv("code", &warning.code);
        writer.kv("text", &warning.description);
        writer.end_object();
    }
    writer.end_array();
}

/// `serializeWarnings` as a DOM array.
#[must_use]
pub fn serialize_warnings_json(api: &Api) -> Array {
    api.info
        .get()
        .warnings
        .iter()
        .map(|w| {
            json::map([
                ("code", Value::from(w.code)),
                ("text", Value::from(w.description.as_str())),
            ])
        })
        .collect()
}

/// `serializePbf`: the bytes of the request without the parts the field selector excludes.
///
/// # Panics
/// For an action that has no pbf output and no explicit field selector.
#[must_use]
pub fn serialize_pbf(request: &mut Api) -> Vec<u8> {
    let options = request.options.get();
    let mut selection = options.pbf_field_selector.unwrap_or_default();
    if options.pbf_field_selector.is_none() {
        match options.action() {
            Action::Route | Action::Centroid | Action::OptimizedRoute | Action::TraceRoute => {
                selection.directions = true;
            }
            Action::TraceAttributes => selection.trip = true,
            Action::Status => selection.status = true,
            Action::SourcesToTargets => selection.matrix = true,
            Action::Isochrone => selection.isochrone = true,
            Action::Expansion => selection.expansion = true,
            _ => panic!("Requested action is not yet serializable as pbf"),
        }
    }

    // a service request still needs its options after serialization
    let skip_options = !options.pbf_field_selector.get().options
        && request.info.as_ref().is_some_and(|i| i.is_service);
    let saved_options = if skip_options {
        request.options.take()
    } else {
        None
    };

    clear_unselected(request, selection);
    let bytes = request.encode_to_vec();

    if skip_options {
        request.options = saved_options;
    }
    bytes
}

fn clear_unselected(request: &mut Api, selection: PbfFieldSelector) {
    if !selection.trip {
        request.trip = None;
    }
    if !selection.directions {
        request.directions = None;
    }
    if !selection.status {
        request.status = None;
    }
    if !selection.options {
        request.options = None;
    }
    if !selection.matrix {
        request.matrix = None;
    }
    if !selection.isochrone {
        request.isochrone = None;
    }
    if !selection.expansion {
        request.expansion = None;
    }
}

/// `geojson_shape` as a DOM map.
#[must_use]
pub fn geojson_shape_json(shape: &[PointLL]) -> Map {
    let coords: Array = shape
        .iter()
        .map(|p| {
            json::array([
                Value::from(fixed(p.lng(), 6)),
                Value::from(fixed(p.lat(), 6)),
            ])
        })
        .collect();
    let mut geojson = Map::new();
    geojson.emplace("type", "LineString");
    geojson.emplace("coordinates", coords);
    geojson
}

/// `geojson_shape` into a writer.
pub fn geojson_shape(shape: &[PointLL], writer: &mut WriterWrapper) {
    writer.kv("type", "LineString");
    writer.start_array_named("coordinates");
    let before = writer.get_precision();
    writer.set_precision(K_COORDINATE_PRECISION);
    for p in shape {
        writer.start_array();
        writer.value(&p.lng());
        writer.value(&p.lat());
        writer.end_array();
    }
    writer.set_precision(before);
    writer.end_array();
}

/// `street_hint`: the location's street score and whether it was used.
pub fn street_hint(location: &proto::Location, writer: &mut WriterWrapper) {
    let before = writer.get_precision();
    writer.set_precision(K_DEFAULT_PRECISION);
    let correlation = location.correlation.get();
    writer.kv("street_score", &correlation.street_score);
    writer.kv("street_matched", &correlation.street_matched);
    writer.set_precision(before);
}

/// `serializeIncidentProperties`
#[allow(clippy::too_many_lines)]
pub fn serialize_incident_properties(
    writer: &mut WriterWrapper,
    incident_metadata: &Metadata,
    begin_shape_index: i32,
    end_shape_index: i32,
    road_class: &str,
    key_prefix: &str,
) {
    let k = |name: &str| format!("{key_prefix}{name}");
    writer.kv(&k("id"), &incident_metadata.id.to_string());
    writer.kv(
        &k("type"),
        incident_type_to_string(incident_metadata.r#type),
    );
    if !incident_metadata.iso_3166_1_alpha2.is_empty() {
        writer.kv(
            &k("iso_3166_1_alpha2"),
            &incident_metadata.iso_3166_1_alpha2,
        );
    }
    if !incident_metadata.iso_3166_1_alpha3.is_empty() {
        writer.kv(
            &k("iso_3166_1_alpha3"),
            &incident_metadata.iso_3166_1_alpha3,
        );
    }
    if !incident_metadata.description.is_empty() {
        writer.kv(&k("description"), &incident_metadata.description);
    }
    if !incident_metadata.long_description.is_empty() {
        writer.kv(&k("long_description"), &incident_metadata.long_description);
    }
    if incident_metadata.creation_time != 0 {
        writer.kv(
            &k("creation_time"),
            &baldr::datetime::seconds_to_date_utc(incident_metadata.creation_time),
        );
    }
    if incident_metadata.start_time > 0 {
        writer.kv(
            &k("start_time"),
            &baldr::datetime::seconds_to_date_utc(incident_metadata.start_time),
        );
    }
    if incident_metadata.end_time != 0 {
        writer.kv(
            &k("end_time"),
            &baldr::datetime::seconds_to_date_utc(incident_metadata.end_time),
        );
    }
    if incident_metadata.impact != 0 {
        writer.kv(
            &k("impact"),
            incident_impact_to_string(incident_metadata.impact),
        );
    }
    if !incident_metadata.sub_type.is_empty() {
        writer.kv(&k("sub_type"), &incident_metadata.sub_type);
    }
    if !incident_metadata.sub_type_description.is_empty() {
        writer.kv(
            &k("sub_type_description"),
            &incident_metadata.sub_type_description,
        );
    }
    if !incident_metadata.alertc_codes.is_empty() {
        writer.value(&k("alertc_codes"));
        writer.start_array();
        for code in &incident_metadata.alertc_codes {
            writer.value(&u64::from(*code));
        }
        writer.end_array();
    }
    writer.value(&k("lanes_blocked"));
    writer.start_array();
    for lane in &incident_metadata.lanes_blocked {
        writer.value(lane);
    }
    writer.end_array();
    if incident_metadata.num_lanes_blocked != 0 {
        writer.kv(
            &k("num_lanes_blocked"),
            &incident_metadata.num_lanes_blocked,
        );
    }
    if !incident_metadata.clear_lanes.is_empty() {
        writer.kv(&k("clear_lanes"), &incident_metadata.clear_lanes);
    }
    if incident_metadata.length > 0 {
        writer.kv(&k("length"), &incident_metadata.length);
    }
    if incident_metadata.road_closed {
        writer.kv(&k("closed"), &incident_metadata.road_closed);
    }
    if !road_class.is_empty() {
        writer.kv(&k("class"), road_class);
    }
    if let Some(congestion) = &incident_metadata.congestion {
        writer.value(&k("congestion"));
        writer.start_object();
        writer.kv("value", &congestion.value);
        writer.end_object();
    }
    if begin_shape_index >= 0 {
        writer.kv(&k("geometry_index_start"), &begin_shape_index);
    }
    if end_shape_index >= 0 {
        writer.kv(&k("geometry_index_end"), &end_shape_index);
    }
    if let Some(ll) = &incident_metadata.display_ll {
        use proto::incidents_tile::metadata::lat_lng::{HasLat, HasLng};
        if let (Some(HasLat::Lat(lat)), Some(HasLng::Lng(lng))) = (ll.has_lat, ll.has_lng) {
            writer.start_object_named("display_ll");
            writer.kv("lat", &lat);
            writer.kv("lon", &lng);
            writer.end_object();
        }
    }
}

/// `update_bridge_elevations`: linear interpolation over runs of bridge/tunnel postings.
pub fn update_bridge_elevations(elevation: &mut [f32], bridges: &[(u32, u32)]) {
    for &(first, second) in bridges {
        let n = second as i32 - first as i32;
        let (first, second) = (first as usize, second as usize);
        if n > 0 && first < elevation.len() && second < elevation.len() {
            let start_elevation = if first > 0 {
                elevation[first - 1]
            } else {
                elevation[0]
            };
            let end_elevation = if second < elevation.len() - 1 {
                elevation[second + 1]
            } else {
                elevation[elevation.len() - 1]
            };
            let delta = (end_elevation - start_elevation) / n as f32;
            let mut elev = start_elevation + delta;
            for e in &mut elevation[first..=second] {
                *e = elev;
                elev += delta;
            }
        }
    }
}

/// `get_elevation`: elevation postings every `interval` meters along the leg.
#[must_use]
pub fn get_elevation(path_leg: &TripLeg, interval: f32, start_distance: f32) -> Vec<f32> {
    let Some(first_node) = path_leg.node.first() else {
        return Vec::new();
    };

    let mut elevation: Vec<f32> = Vec::new();
    let first_elevation = first_node
        .edge
        .get()
        .elevation
        .first()
        .copied()
        .unwrap_or(0.0);
    if start_distance == 0.0 {
        elevation.push(first_elevation);
    }

    let mut bridge_edge_count = 0u32;
    let mut first_bridge_index = 0u32;
    let mut remaining = -start_distance;
    let mut prior_elevation = first_elevation;
    let mut bridges: Vec<(u32, u32)> = Vec::new();
    for node in &path_leg.node {
        let path_edge = node.edge.get();
        let edge_interval = path_edge.elevation_sampling_interval;

        if path_edge.bridge || path_edge.tunnel {
            if bridge_edge_count == 0 {
                first_bridge_index = elevation.len() as u32;
            }
            bridge_edge_count += 1;
        } else {
            if bridge_edge_count > 1 && !elevation.is_empty() {
                bridges.push((first_bridge_index, elevation.len() as u32 - 1));
            }
            bridge_edge_count = 0;
        }

        for &elev in path_edge.elevation.iter().skip(1) {
            let mut distance = interval - remaining;
            remaining += edge_interval;

            while remaining > interval {
                let p1 = distance / edge_interval;
                elevation.push(prior_elevation * (1.0 - p1) + elev * p1);
                remaining -= interval;
                distance += interval;
            }
            prior_elevation = elev;
        }
    }

    elevation.push(prior_elevation);

    if bridge_edge_count > 1 {
        bridges.push((first_bridge_index, elevation.len() as u32 - 1));
    }
    update_bridge_elevations(&mut elevation, &bridges);
    elevation
}

pub(crate) fn fixed(value: f64, precision: usize) -> Fixed {
    Fixed { value, precision }
}

/// The JSON body of `serialize_error` for the valhalla format.
#[must_use]
pub fn jsonify_error(err: &errors::ValhallaError) -> Map {
    let mut json_error = Map::new();
    json_error.emplace("status", err.http_message.as_str());
    json_error.emplace("status_code", u64::from(err.http_code));
    json_error.emplace("error", err.message.as_str());
    json_error.emplace("error_code", u64::from(err.code));
    json_error
}

/// `serialize_error` (`src/worker.cc`): the error body for the request's format, with the error
/// and an error statistic recorded in `request.info`.
#[must_use]
pub fn serialize_error(err: &errors::ValhallaError, request: &mut Api) -> Vec<u8> {
    let format = request.options.get().format();
    let body = match format {
        Format::Osrm => err.osrm_error.clone(),
        Format::Pbf => String::new(),
        _ => jsonify_error(err).to_string(),
    };

    let action = crate::conversions::options_action_enum_name(request.options.get().action);
    let info = request.info.get_or_insert_with(Default::default);
    info.errors.push(proto::CodedDescription {
        description: err.message.clone(),
        code: u64::from(err.code),
    });

    let worker = if err.code < 200 || (300..400).contains(&err.code) {
        ".loki."
    } else if (400..=500).contains(&err.code) {
        ".thor."
    } else {
        ".odin."
    };
    let level = if (500..600).contains(&err.http_code) {
        ".error"
    } else {
        ".warn"
    };
    info.statistics.push(proto::Statistic {
        key: format!("{action}{level}{worker}{}", err.statsd_key),
        value: 1.0,
        frequency: 0.0,
        r#type: proto::StatisticType::Count as i32,
    });

    if format == Format::Pbf {
        let error_only = Api {
            info: request.info.take(),
            ..Default::default()
        };
        let bytes = error_only.encode_to_vec();
        if error_only.info.get().is_service {
            request.info = error_only.info;
        } else {
            *request = error_only;
        }
        return bytes;
    }
    body.into_bytes()
}

/// The OSRM waypoint helpers of `serializers.h`.
pub mod osrm {
    use super::{K_COORDINATE_PRECISION, K_DEFAULT_PRECISION, fixed, street_hint};
    use crate::pbx::{self, Msg};
    use json::{Array, Map, Value, WriterWrapper};
    use proto::location::Type as LocationType;
    use proto::{Location, Trip, TripLeg};

    fn snapped_ll(location: &Location) -> &proto::LatLng {
        location.correlation.get().edges[0].ll.get()
    }

    fn input_distance(location: &Location) -> f64 {
        let edge_ll = &location.correlation.get().edges[0].ll;
        pbx::to_ll(&location.ll).distance(&pbx::to_ll(edge_ll))
    }

    fn first_name(location: &Location) -> String {
        let edges = &location.correlation.get().edges;
        edges
            .first()
            .and_then(|e| e.names.first())
            .cloned()
            .unwrap_or_default()
    }

    /// `osrm::waypoint` as a DOM map.
    #[must_use]
    pub fn waypoint_json(location: &Location, is_tracepoint: bool, is_optimized: bool) -> Map {
        let mut waypoint = Map::new();
        let ll = snapped_ll(location);
        waypoint.emplace(
            "location",
            json::array([
                Value::from(fixed(pbx::lng(ll), 6)),
                Value::from(fixed(pbx::lat(ll), 6)),
            ]),
        );
        waypoint.emplace("name", first_name(location));
        waypoint.emplace("distance", fixed(input_distance(location), 3));

        let correlation = location.correlation.get();
        if !location.street.is_empty() {
            waypoint.emplace("street", location.street.as_str());
            waypoint.emplace(
                "street_score",
                fixed(f64::from(correlation.street_score), 3),
            );
            waypoint.emplace("street_matched", correlation.street_matched);
        }

        if is_tracepoint {
            waypoint.emplace(
                "alternatives_count",
                (correlation.edges.len() as u64).wrapping_sub(1),
            );
            if correlation.waypoint_index == u32::MAX {
                waypoint.emplace("waypoint_index", ());
            } else {
                waypoint.emplace("waypoint_index", u64::from(correlation.waypoint_index));
            }
            waypoint.emplace("matchings_index", u64::from(correlation.route_index));
        }

        if is_optimized {
            waypoint.emplace("trips_index", 0u64);
            waypoint.emplace("waypoint_index", u64::from(correlation.waypoint_index));
        }
        waypoint
    }

    /// `osrm::waypoint` into a writer.
    pub fn waypoint(
        location: &Location,
        writer: &mut WriterWrapper,
        is_tracepoint: bool,
        is_optimized: bool,
    ) {
        writer.start_object();
        writer.start_array_named("location");
        writer.set_precision(K_COORDINATE_PRECISION);
        let ll = snapped_ll(location);
        writer.value(&pbx::lng(ll));
        writer.value(&pbx::lat(ll));
        writer.end_array();
        writer.set_precision(K_DEFAULT_PRECISION);

        writer.kv("name", &first_name(location));
        writer.kv("distance", &input_distance(location));

        if !location.street.is_empty() {
            writer.kv("street", &location.street);
            street_hint(location, writer);
        }

        let correlation = location.correlation.get();
        if is_tracepoint {
            // edges_size() - 1 is an int
            writer.kv("alternatives_count", &(correlation.edges.len() as i32 - 1));
            if correlation.waypoint_index == u32::MAX {
                writer.kv("waypoint_index", &());
            } else {
                writer.kv("waypoint_index", &correlation.waypoint_index);
            }
            writer.kv("matchings_index", &correlation.route_index);
        }

        if is_optimized {
            writer.kv("trips_index", &0i32);
            writer.kv("waypoint_index", &correlation.waypoint_index);
        }
        writer.end_object();
    }

    /// `osrm::waypoints` over request locations as a DOM array.
    #[must_use]
    pub fn waypoints_json(locations: &[Location], is_tracepoint: bool) -> Array {
        locations
            .iter()
            .map(|location| {
                if location.correlation.get().edges.is_empty() {
                    Value::Null
                } else {
                    Value::from(waypoint_json(location, is_tracepoint, false))
                }
            })
            .collect()
    }

    /// `osrm::waypoints` over request locations into a writer.
    pub fn waypoints(locations: &[Location], writer: &mut WriterWrapper, is_tracepoint: bool) {
        for location in locations {
            if location.correlation.get().edges.is_empty() {
                writer.value(&());
            } else {
                waypoint(location, writer, is_tracepoint, false);
            }
        }
    }

    /// `osrm::waypoints(Trip)`: the waypoints of the first route's legs without repeating
    /// the shared leg ends.
    #[must_use]
    pub fn waypoints_trip(trip: &Trip) -> Array {
        let mut waypoints = Array::new();
        for leg in &trip.routes[0].legs {
            for (i, location) in leg.location.iter().enumerate() {
                if i == 0 && !waypoints.is_empty() {
                    continue;
                }
                waypoints.push(waypoint_json(location, false, false));
            }
        }
        waypoints
    }

    /// `osrm::intermediate_waypoints`: the via/through locations of a leg.
    #[must_use]
    pub fn intermediate_waypoints(leg: &TripLeg) -> Array {
        let mut via_waypoints = Array::new();
        for loc in &leg.location {
            if loc.r#type == LocationType::KVia as i32
                || loc.r#type == LocationType::KThrough as i32
            {
                let correlation = loc.correlation.get();
                let mut via_waypoint = Map::new();
                via_waypoint.emplace("geometry_index", u64::from(correlation.leg_shape_index));
                via_waypoint.emplace(
                    "distance_from_start",
                    fixed(correlation.distance_from_leg_origin, 3),
                );
                via_waypoint.emplace("waypoint_index", u64::from(correlation.original_index));
                via_waypoints.push(via_waypoint);
            }
        }
        via_waypoints
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_elevations_interpolate() {
        let mut e = vec![0.0, 5.0, 5.0, 5.0, 10.0];
        update_bridge_elevations(&mut e, &[(1, 3)]);
        assert_eq!(e, vec![0.0, 5.0, 10.0, 15.0, 10.0]);
    }

    #[test]
    fn warnings_shape() {
        let mut api = Api::default();
        api.info
            .get_or_insert_with(Default::default)
            .warnings
            .push(proto::CodedDescription {
                description: "x".into(),
                code: 100,
            });
        let mut w = WriterWrapper::new(0);
        w.start_object();
        serialize_warnings(&api, &mut w);
        w.end_object();
        assert_eq!(w.get_buffer(), r#"{"warnings":[{"code":100,"text":"x"}]}"#);
        assert_eq!(
            serialize_warnings_json(&api).to_string(),
            r#"[{"code":100,"text":"x"}]"#
        );
    }
}
