//! `src/tyr/route_serializer_osrm.{h,cc}`: route, optimized route and map matching responses
//! in the OSRM v5 format (<http://project-osrm.org/docs/v5.5.1/api/>).
// The numeric casts reproduce the C++ implicit conversions.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_lines,
    clippy::fn_params_excessive_bools
)]

use std::collections::HashSet;

use baldr::attributes_controller::AttributesController;
use baldr::attributes_controller::{K_EDGE_IS_URBAN, K_NODE_ADMIN_INDEX};
use baldr::turn::TurnType;
use baldr::turn_lanes::{
    K_TURN_LANE_EMPTY, K_TURN_LANE_LEFT, K_TURN_LANE_NONE, K_TURN_LANE_REVERSE, K_TURN_LANE_RIGHT,
    K_TURN_LANE_SHARP_LEFT, K_TURN_LANE_SHARP_RIGHT, K_TURN_LANE_SLIGHT_LEFT,
    K_TURN_LANE_SLIGHT_RIGHT, K_TURN_LANE_THROUGH,
};
use json::{Array, Map, RawJson, Value, WriterWrapper};
use midgard::pointll::PointLL;
use midgard::polyline2::Polyline2;
use midgard::util::{get_turn_degree, units_to_meters};
use proto::directions_leg::Maneuver;
use proto::directions_leg::maneuver::Type as MType;
use proto::options::{Action, HasGeneralize, HasLanguage, HasShapeFormat};
use proto::trip_leg::{Edge, IntersectingEdge, Traversability, Use};
use proto::{
    Api, DirectionsLeg, DirectionsRoute, Options, RoadClass, ShapeFormat, StreetName, TravelMode,
    TripLeg, TripSign, TripSignElement, turn_lane,
};

use crate::etp;
use crate::pbx::{Msg, default_instance};
use crate::route_summary_cache::RouteSummaryCache;
use crate::serializers::{
    decode_shape, fixed, geojson_shape_json, osrm, route_references, serialize_incident_properties,
    serialize_warnings_json,
};

const K_SIGN_ELEMENT_DELIMITER: &str = ", ";
const K_DESTINATIONS_DELIMITER: &str = ": ";
const K_SPEED_LIMIT_SIGN_VIENNA: &str = "vienna";
const K_SPEED_LIMIT_SIGN_MUTCD: &str = "mutcd";
const K_SPEED_LIMIT_UNITS_KPH: &str = "km/h";
const K_SPEED_LIMIT_UNITS_MPH: &str = "mph";

const K_MODIFIER_STRAIGHT: &str = "straight";
const K_MODIFIER_UTURN: &str = "uturn";
const K_MODIFIER_SLIGHT_LEFT: &str = "slight left";
const K_MODIFIER_LEFT: &str = "left";
const K_MODIFIER_SHARP_LEFT: &str = "sharp left";
const K_MODIFIER_SLIGHT_RIGHT: &str = "slight right";
const K_MODIFIER_RIGHT: &str = "right";
const K_MODIFIER_SHARP_RIGHT: &str = "sharp right";

const MAX_USED_SEGMENTS: usize = 2;

const TILE_SIZE: f64 = 256.0;
const MAX_ZOOM: u32 = 18;
const MIN_ZOOM: u32 = 1;
// an upper bound to current display sizes
const VIEWPORT_WIDTH: f64 = 8.0 * TILE_SIZE;
const VIEWPORT_HEIGHT: f64 = 5.0 * TILE_SIZE;
const DEGREE_TO_RAD: f64 = 0.017_453_292_519_943_295;
const RAD_TO_DEGREE: f64 = 1.0 / DEGREE_TO_RAD;
const EPSG3857_MAX_LATITUDE: f64 = 85.051_128_779_806_59;

const DOUGLAS_PEUCKER_THRESHOLDS: [f64; 19] = [
    703_125.0, 351_562.5, 175_781.2, 87890.6, 43945.3, 21972.6, 10986.3, 5493.1, 2746.5, 1373.2,
    686.6, 343.3, 171.6, 85.8, 42.9, 21.4, 10.7, 5.3, 2.6,
];

const SECONDS_BEFORE_VERBAL_TRANSITION_ALERT_INSTRUCTION: f64 = 35.0;
const SECONDS_BEFORE_VERBAL_PRE_TRANSITION_INSTRUCTION: f64 = 10.0;
const MIN_DISTANCE_VERBAL_PRE_TRANSITION_INSTRUCTION: f64 = 40.0;
const APPROXIMATE_VERBAL_POSTRANSITION_LENGTH: f64 = 110.0;
const APPROXIMATE_VERBAL_PRERANSITION_SECONDS: f64 = 3.0;

#[derive(Clone, Copy)]
struct Coordinate {
    lng: i32,
    lat: i32,
}

fn to_fixed(floating: f32) -> i32 {
    (f64::from(floating) * 1e6).round() as i32
}

fn to_floating(fixed: i32) -> f64 {
    f64::from(fixed) * 1e-6
}

// min/max rather than clamp: a NaN latitude clamps to the bounds like std::min/std::max
#[allow(clippy::manual_clamp)]
fn clamp_lat(lat: f64) -> f64 {
    lat.min(EPSG3857_MAX_LATITUDE).max(-EPSG3857_MAX_LATITUDE)
}

fn lat_to_y(latitude: f64) -> f64 {
    let f = (DEGREE_TO_RAD * clamp_lat(latitude)).sin();
    RAD_TO_DEGREE * 0.5 * ((1.0 + f) / (1.0 - f)).ln()
}

fn lng_to_pixel(lon: f64, zoom: u32) -> f64 {
    let shift = f64::from(1u32 << zoom) * TILE_SIZE;
    let b = shift / 2.0;
    b * (1.0 + lon / 180.0)
}

fn lat_to_pixel(lat: f64, zoom: u32) -> f64 {
    let shift = f64::from(1u32 << zoom) * TILE_SIZE;
    let b = shift / 2.0;
    b * (1.0 - lat_to_y(lat) / 180.0)
}

fn get_fitted_zoom(south_west: Coordinate, north_east: Coordinate) -> u32 {
    let min_x = lng_to_pixel(to_floating(south_west.lng), MAX_ZOOM);
    let max_y = lat_to_pixel(to_floating(south_west.lat), MAX_ZOOM);
    let max_x = lng_to_pixel(to_floating(north_east.lng), MAX_ZOOM);
    let min_y = lat_to_pixel(to_floating(north_east.lat), MAX_ZOOM);
    let width_ratio = (max_x - min_x) / VIEWPORT_WIDTH;
    let height_ratio = (max_y - min_y) / VIEWPORT_HEIGHT;
    let inv_log_2 = 1.0 / 2f64.ln();
    let zoom = f64::from(MAX_ZOOM) - width_ratio.ln().max(height_ratio.ln()) * inv_log_2;
    if zoom.is_finite() {
        MIN_ZOOM.max(zoom as u32)
    } else {
        MIN_ZOOM
    }
}

/// Sign style and speed units of the countries that do not use Vienna style and km/h.
fn speed_limit_info(country_code: &str) -> Option<(&'static str, &'static str)> {
    Some(match country_code {
        "AG" | "AI" | "AS" | "BS" | "BZ" | "DM" | "FK" | "GB" | "GD" | "GG" | "GS" | "IM"
        | "JE" | "KN" | "KY" | "LC" | "MP" | "MS" | "SH" | "TC" | "VC" | "VG" | "WS" => {
            (K_SPEED_LIMIT_SIGN_VIENNA, K_SPEED_LIMIT_UNITS_MPH)
        }
        "CA" | "LR" => (K_SPEED_LIMIT_SIGN_MUTCD, K_SPEED_LIMIT_UNITS_KPH),
        "GU" | "PR" | "US" | "VI" => (K_SPEED_LIMIT_SIGN_MUTCD, K_SPEED_LIMIT_UNITS_MPH),
        _ => return None,
    })
}

fn shape_format(options: &Options) -> ShapeFormat {
    match options.has_shape_format {
        Some(HasShapeFormat::ShapeFormat(f)) => ShapeFormat::try_from(f).unwrap_or_default(),
        None => ShapeFormat::Polyline6,
    }
}

fn generalize(options: &Options) -> Option<f32> {
    options.has_generalize.map(|HasGeneralize::Generalize(g)| g)
}

fn language(options: &Options) -> &str {
    match &options.has_language {
        Some(HasLanguage::Language(l)) => l,
        None => "",
    }
}

fn costing_name(costing: &proto::Costing) -> &str {
    match &costing.has_name {
        Some(proto::costing::HasName::Name(n)) => n,
        None => "",
    }
}

fn mtype(maneuver: &Maneuver) -> MType {
    MType::try_from(maneuver.r#type).unwrap_or_default()
}

fn edge_or_default(edge: Option<&Edge>) -> &Edge {
    edge.unwrap_or_else(|| default_instance::<Edge>())
}

fn drive_on_right(edge: &Edge) -> bool {
    !edge.drive_on_left
}

/// `EnhancedTripLeg_Edge::HasActiveTurnLane`
fn has_active_turn_lane(edge: &Edge) -> bool {
    edge.turn_lanes
        .iter()
        .any(|l| l.state == turn_lane::State::KActive as i32)
}

/// `EnhancedTripLeg_Edge::HasNonDirectionalTurnLane`
fn has_non_directional_turn_lane(edge: &Edge) -> bool {
    edge.turn_lanes.iter().any(|l| {
        l.directions_mask == u32::from(K_TURN_LANE_EMPTY)
            || l.directions_mask & u32::from(K_TURN_LANE_NONE) != 0
    })
}

/// `EnhancedTripLeg_IntersectingEdge::IsTraversableOutbound`
fn is_traversable_outbound(xedge: &IntersectingEdge, travel_mode: i32) -> bool {
    let traversability = if travel_mode == TravelMode::KDrive as i32 {
        xedge.driveability
    } else if travel_mode == TravelMode::KBicycle as i32 {
        xedge.cyclability
    } else {
        xedge.walkability
    };
    traversability == Traversability::KForward as i32
        || traversability == Traversability::KBoth as i32
}

/// odin `turn_lane_direction`
fn turn_lane_direction(turn_lane: u32) -> &'static str {
    match u16::try_from(turn_lane) {
        Ok(K_TURN_LANE_REVERSE) => K_MODIFIER_UTURN,
        Ok(K_TURN_LANE_SHARP_LEFT) => K_MODIFIER_SHARP_LEFT,
        Ok(K_TURN_LANE_LEFT) => K_MODIFIER_LEFT,
        Ok(K_TURN_LANE_SLIGHT_LEFT) => K_MODIFIER_SLIGHT_LEFT,
        Ok(K_TURN_LANE_THROUGH) => K_MODIFIER_STRAIGHT,
        Ok(K_TURN_LANE_SLIGHT_RIGHT) => K_MODIFIER_SLIGHT_RIGHT,
        Ok(K_TURN_LANE_RIGHT) => K_MODIFIER_RIGHT,
        Ok(K_TURN_LANE_SHARP_RIGHT) => K_MODIFIER_SHARP_RIGHT,
        _ => "",
    }
}

fn fixed_value(value: f64, precision: usize) -> Value {
    Value::from(fixed(value, precision))
}

fn location_value(ll: &PointLL) -> Value {
    Value::from(json::array([
        fixed_value(ll.lng(), 6),
        fixed_value(ll.lat(), 6),
    ]))
}

/// OSRM route summary: distance, duration, weight and the recosted durations/weights.
fn route_summary(route: &mut Map, api: &Api, imperial: bool, route_index: usize) {
    let options = api.options.get();
    let mut duration = 0.0f64;
    let mut distance = 0.0f64;
    let mut weight = 0.0f64;
    let mut recosts: Vec<(f64, f64)> = vec![(0.0, 0.0); options.recostings.len()];
    let trip_legs = &api.trip.get().routes[route_index].legs;
    for (leg, trip_leg) in api.directions.get().routes[route_index]
        .legs
        .iter()
        .zip(trip_legs)
    {
        let summary = leg.summary.get();
        distance += f64::from(summary.length);
        duration += summary.time;
        let last = trip_leg.node.last().expect("trip leg nodes");
        weight += last.cost.get().elapsed_cost.get().cost;
        for (i, recost) in last.recosts.iter().enumerate() {
            let Some(acc) = recosts.get_mut(i) else {
                continue;
            };
            match &recost.elapsed_cost {
                Some(elapsed) if acc.0 >= 0.0 => {
                    acc.0 += elapsed.seconds;
                    acc.1 += elapsed.cost;
                }
                _ => *acc = (-1.0, -1.0),
            }
        }
    }

    let distance = f64::from(units_to_meters(distance as f32, !imperial));
    route.emplace("distance", fixed(distance, 3));
    route.emplace("duration", fixed(duration, 3));
    route.emplace("weight", fixed(weight, 3));
    let weight_name = options
        .costings
        .get(&options.costing_type)
        .map_or("", costing_name);
    route.emplace("weight_name", weight_name);

    for (recost, costing) in recosts.iter().zip(&options.recostings) {
        let name = costing_name(costing);
        if recost.0 < 0.0 {
            route.emplace(format!("duration_{name}"), ());
            route.emplace(format!("weight_{name}"), ());
        } else {
            route.emplace(format!("duration_{name}"), fixed(recost.0, 3));
            route.emplace(format!("weight_{name}"), fixed(recost.1, 3));
        }
    }
}

/// The full shape of the route, legs joined without repeating their shared points.
fn full_shape(directions: &DirectionsRoute, options: &Options) -> Vec<PointLL> {
    if directions.legs.len() == 1 && shape_format(options) == ShapeFormat::Polyline6 {
        return decode_shape(&directions.legs[0].shape);
    }
    let mut decoded: Vec<PointLL> = Vec::new();
    for leg in &directions.legs {
        let decoded_leg = decode_shape(&leg.shape);
        let skip = usize::from(!decoded.is_empty());
        decoded.extend(decoded_leg.into_iter().skip(skip));
    }
    decoded
}

/// The route shape generalized for a viewport fitted to it, keeping the maneuver points.
fn simplified_shape(directions: &DirectionsRoute) -> Vec<PointLL> {
    let mut south_west = Coordinate {
        lng: i32::MAX,
        lat: i32::MAX,
    };
    let mut north_east = Coordinate {
        lng: i32::MIN,
        lat: i32::MIN,
    };
    let mut simple_shape: Vec<PointLL> = Vec::new();
    let mut indices: HashSet<usize> = HashSet::new();
    for leg in &directions.legs {
        let decoded_leg = decode_shape(&leg.shape);
        for coord in &decoded_leg {
            south_west.lng = south_west.lng.min(to_fixed(coord.lng() as f32));
            south_west.lat = south_west.lat.min(to_fixed(coord.lat() as f32));
            north_east.lng = north_east.lng.max(to_fixed(coord.lng() as f32));
            north_east.lat = north_east.lat.max(to_fixed(coord.lat() as f32));
        }

        for maneuver in &leg.maneuver {
            let begin = maneuver.begin_shape_index as usize;
            indices.insert(if simple_shape.is_empty() {
                begin
            } else {
                simple_shape.len() - 1 + begin
            });
        }

        let skip = usize::from(!simple_shape.is_empty());
        simple_shape.extend(decoded_leg.into_iter().skip(skip));
    }

    let zoom_level = MAX_ZOOM.min(get_fitted_zoom(south_west, north_east));
    Polyline2::generalize_points(
        &mut simple_shape,
        DOUGLAS_PEUCKER_THRESHOLDS[zoom_level as usize],
        &indices,
        false,
    );
    simple_shape
}

fn encode_shape(shape: &[PointLL], options: &Options) -> Value {
    if shape_format(options) == ShapeFormat::Geojson {
        Value::from(geojson_shape_json(shape))
    } else {
        let precision = if shape_format(options) == ShapeFormat::Polyline6 {
            1_000_000
        } else {
            100_000
        };
        Value::from(midgard::encoded::encode(shape, precision))
    }
}

fn route_geometry(route: &mut Map, directions: &DirectionsRoute, options: &Options) {
    if shape_format(options) == ShapeFormat::NoShape {
        return;
    }
    let shape = match generalize(options) {
        Some(0.0) => simplified_shape(directions),
        None => full_shape(directions, options),
        Some(g) if g > 0.0 => full_shape(directions, options),
        Some(_) => Vec::new(),
    };
    route.emplace("geometry", encode_shape(&shape, options));
}

/// The leg's per shape point annotations.
#[must_use]
pub fn serialize_annotations(trip_leg: &TripLeg) -> Map {
    let mut attributes_map = Map::new();
    let attrs = trip_leg.shape_attributes.get();

    if !attrs.time.is_empty() {
        let durations: Array = attrs
            .time
            .iter()
            .map(|&t| fixed_value(f64::from(t) * midgard::constants::K_SEC_PER_MILLISECOND, 3))
            .collect();
        attributes_map.emplace("duration", durations);
    }

    if !attrs.length.is_empty() {
        let distances: Array = attrs
            .length
            .iter()
            .map(|&l| fixed_value(f64::from(l) * midgard::constants::K_METER_PER_DECIMETER, 1))
            .collect();
        attributes_map.emplace("distance", distances);
    }

    if !attrs.congestion.is_empty() {
        let congestion: Array = attrs.congestion.iter().map(|&c| u64::from(c)).collect();
        attributes_map.emplace("congestion", congestion);
    }

    if !attrs.speed.is_empty() {
        let speeds: Array = attrs
            .speed
            .iter()
            .map(|&s| fixed_value(f64::from(s) * midgard::constants::K_METER_PER_DECIMETER, 1))
            .collect();
        attributes_map.emplace("speed", speeds);
    }

    if !attrs.speed_limit.is_empty() {
        let speed_limits: Array = attrs
            .speed_limit
            .iter()
            .map(|&speed_limit| {
                let mut annotation = Map::new();
                if speed_limit == u32::from(baldr::graphconstants::K_UNLIMITED_SPEED_LIMIT) {
                    annotation.emplace("none", true);
                } else if speed_limit > 0 {
                    annotation.emplace("unit", K_SPEED_LIMIT_UNITS_KPH);
                    annotation.emplace("speed", u64::from(speed_limit));
                } else {
                    annotation.emplace("unknown", true);
                }
                annotation
            })
            .collect();
        attributes_map.emplace("maxspeed", speed_limits);
    }

    attributes_map
}

/// Optimized route waypoints in the original location order, each with its index in the
/// optimized order.
fn optimized_waypoints(locs: &mut [proto::Location]) -> Array {
    let mut indexes: Vec<usize> = (0..locs.len()).collect();
    indexes.sort_by_key(|&i| locs[i].correlation.get().original_index);

    let mut waypoints = Array::new();
    for index in indexes {
        locs[index]
            .correlation
            .get_or_insert_with(Default::default)
            .waypoint_index = index as u32;
        waypoints.push(osrm::waypoint_json(&locs[index], false, true));
    }
    waypoints
}

#[derive(Clone, Copy)]
struct IntersectionEdges {
    bearing: u32,
    routeable: bool,
    in_edge: bool,
    out_edge: bool,
}

/// The lane `indications` from left to right.
#[must_use]
pub fn lane_indications(drive_on_right: bool, mask: u16) -> Array {
    let mut indications = Array::new();
    if mask & K_TURN_LANE_REVERSE != 0 && drive_on_right {
        indications.push(K_MODIFIER_UTURN);
    }
    if mask & K_TURN_LANE_SHARP_LEFT != 0 {
        indications.push(K_MODIFIER_SHARP_LEFT);
    }
    if mask & K_TURN_LANE_LEFT != 0 {
        indications.push(K_MODIFIER_LEFT);
    }
    if mask & K_TURN_LANE_SLIGHT_LEFT != 0 {
        indications.push(K_MODIFIER_SLIGHT_LEFT);
    }
    if mask & K_TURN_LANE_THROUGH != 0 {
        indications.push(K_MODIFIER_STRAIGHT);
    }
    if mask & K_TURN_LANE_SLIGHT_RIGHT != 0 {
        indications.push(K_MODIFIER_SLIGHT_RIGHT);
    }
    if mask & K_TURN_LANE_RIGHT != 0 {
        indications.push(K_MODIFIER_RIGHT);
    }
    if mask & K_TURN_LANE_SHARP_RIGHT != 0 {
        indications.push(K_MODIFIER_SHARP_RIGHT);
    }
    if mask & K_TURN_LANE_REVERSE != 0 && !drive_on_right {
        indications.push(K_MODIFIER_UTURN);
    }
    indications
}

fn usable_turn_lanes(edge: Option<&Edge>) -> Option<&Edge> {
    edge.filter(|e| {
        !e.turn_lanes.is_empty() && has_active_turn_lane(e) && !has_non_directional_turn_lane(e)
    })
}

/// The intersections along a step. `count` receives the number of intersections.
fn intersections(
    maneuver: &Maneuver,
    leg: &TripLeg,
    shape: &[PointLL],
    count: &mut u32,
    arrive_maneuver: bool,
    controller: &AttributesController,
) -> Array {
    *count = 0;
    let mut intersections = Array::new();
    let n = if arrive_maneuver {
        maneuver.end_path_index + 1
    } else {
        maneuver.end_path_index
    };
    for i in maneuver.begin_path_index..n {
        let idx = i64::from(i);
        let mut intersection = Map::new();

        // the arrive maneuver has no current edge
        let node = &leg.node[i as usize];
        let curr_edge = etp::curr_edge(leg, idx);
        let prev_edge = etp::prev_edge(leg, idx, 1);
        let curr = edge_or_default(curr_edge);

        let shape_index = if arrive_maneuver {
            shape.len() - 1
        } else {
            curr.begin_shape_index as usize
        };
        intersection.emplace("location", location_value(&shape[shape_index]));
        intersection.emplace("geometry_index", shape_index as u64);

        if controller.enabled(K_NODE_ADMIN_INDEX) {
            intersection.emplace("admin_index", u64::from(node.admin_index));
        }

        if !arrive_maneuver && controller.enabled(K_EDGE_IS_URBAN) {
            intersection.emplace("is_urban", curr.is_urban);
        }

        let mut toll_collection = Map::new();
        if node.r#type == proto::trip_leg::node::Type::KTollBooth as i32 {
            toll_collection.emplace("type", "toll_booth");
        } else if node.r#type == proto::trip_leg::node::Type::KTollGantry as i32 {
            toll_collection.emplace("type", "toll_gantry");
        }
        if !toll_collection.is_empty() {
            intersection.emplace("toll_collection", toll_collection);
        }

        let cost = node.cost.get();
        let transition = cost.transition_cost.get();
        if transition.seconds > 0.0 {
            intersection.emplace("turn_duration", fixed(transition.seconds, 3));
        }
        if transition.cost > 0.0 {
            intersection.emplace("turn_weight", fixed(transition.cost, 3));
        }
        if i + 1 < n {
            let next_node = &leg.node[i as usize + 1];
            let next = next_node.cost.get().elapsed_cost.get();
            let here = cost.elapsed_cost.get();
            let secs = next.seconds - here.seconds;
            let c = next.cost - here.cost;
            if secs > 0.0 {
                intersection.emplace("duration", fixed(secs, 3));
            }
            if c > 0.0 {
                intersection.emplace("weight", fixed(c, 3));
            }
        }

        // rest_stop when passing by a rest or service area
        if i > 0 && !arrive_maneuver {
            for xedge in &node.intersecting_edge {
                let routeable = is_traversable_outbound(xedge, curr.travel_mode);
                let sign_text = xedge.sign.as_ref().map_or_else(String::new, destinations);
                let rest_type = if xedge.r#use == Use::KRestAreaUse as i32 {
                    "rest_area"
                } else if xedge.r#use == Use::KServiceAreaUse as i32 {
                    "service_area"
                } else {
                    continue;
                };
                if !routeable {
                    continue;
                }
                let mut rest_stop = Map::new();
                rest_stop.emplace("type", rest_type);
                if !sign_text.is_empty() {
                    rest_stop.emplace("name", sign_text);
                }
                intersection.emplace("rest_stop", rest_stop);
                break;
            }
        }

        // outgoing edges are not listed for the depart intersection and the arrival
        let mut edges: Vec<IntersectionEdges> = Vec::new();
        if !arrive_maneuver {
            edges.push(IntersectionEdges {
                bearing: curr.begin_heading,
                routeable: true,
                in_edge: false,
                out_edge: true,
            });
            if i > 0 {
                for xedge in &node.intersecting_edge {
                    edges.push(IntersectionEdges {
                        bearing: xedge.begin_heading,
                        routeable: is_traversable_outbound(xedge, curr.travel_mode),
                        in_edge: false,
                        out_edge: false,
                    });
                }
            }
        }

        // the incoming edge is only routeable on arrival
        if i > 0 {
            let prior_heading = edge_or_default(prev_edge).end_heading;
            edges.push(IntersectionEdges {
                bearing: (prior_heading + 180) % 360,
                routeable: arrive_maneuver,
                in_edge: true,
                out_edge: false,
            });
        }

        edges.sort_by_key(|e| e.bearing);
        let mut incoming_index = 0u64;
        let mut outgoing_index = 0u64;
        let mut bearings = Array::new();
        let mut entries = Array::new();
        for (k, e) in edges.iter().enumerate() {
            if e.in_edge {
                incoming_index = k as u64;
            }
            if e.out_edge {
                outgoing_index = k as u64;
            }
            bearings.push(u64::from(e.bearing));
            entries.push(e.routeable);
        }

        if i > 0 {
            intersection.emplace("in", incoming_index);
        }
        if !arrive_maneuver {
            intersection.emplace("out", outgoing_index);
        }
        intersection.emplace("entry", entries);
        intersection.emplace("bearings", bearings);

        if !arrive_maneuver && curr.tunnel {
            for e in &curr.tagged_value {
                if e.r#type == proto::tagged_value::Type::KTunnel as i32 {
                    intersection.emplace(
                        "tunnel_name",
                        String::from_utf8_lossy(&e.value).into_owned(),
                    );
                }
            }
        }

        if !arrive_maneuver {
            let mut classes = Array::new();
            if curr.tunnel {
                classes.push("tunnel");
            }
            if maneuver.portions_toll || curr.toll {
                classes.push("toll");
            }
            if curr.road_class == RoadClass::KMotorway as i32 {
                classes.push("motorway");
            }
            if curr.r#use == Use::KFerryUse as i32 {
                classes.push("ferry");
            }
            if curr.destination_only {
                classes.push("restricted");
            }
            if !classes.is_empty() {
                intersection.emplace("classes", classes);
            }
        }

        // turn lanes are stored on the edge entering the node
        if let Some(prev) = usable_turn_lanes(prev_edge) {
            let mut lanes = Array::new();
            for turn_lane in &prev.turn_lanes {
                let mut lane = Map::new();
                let is_active = turn_lane.state == turn_lane::State::KActive as i32;
                let is_valid = is_active || turn_lane.state == turn_lane::State::KValid as i32;
                lane.emplace("active", is_active);
                lane.emplace("valid", is_valid);
                if turn_lane.state != turn_lane::State::KInvalid as i32 {
                    lane.emplace(
                        "valid_indication",
                        turn_lane_direction(turn_lane.active_direction),
                    );
                }
                lane.emplace(
                    "indications",
                    lane_indications(drive_on_right(prev), turn_lane.directions_mask as u16),
                );
                lanes.push(lane);
            }
            intersection.emplace("lanes", lanes);
        }

        intersections.push(intersection);
        *count += 1;
    }
    intersections
}

/// The exit numbers of a sign.
fn exits(sign: &TripSign) -> String {
    sign.exit_numbers
        .iter()
        .map(|n| n.text.as_str())
        .collect::<Vec<_>>()
        .join("; ")
}

fn serialize_incident(incident: &proto::trip_leg::Incident) -> RawJson {
    let mut writer = WriterWrapper::new(0);
    writer.start_object();
    serialize_incident_properties(
        &mut writer,
        incident.metadata.get(),
        incident.begin_shape_index as i32,
        incident.end_shape_index as i32,
        "",
        "",
    );
    writer.end_object();
    RawJson {
        data: writer.into_string(),
    }
}

/// Appends the leg's incidents to `incidents` of `doc`.
///
/// # Panics
/// When `doc` holds an `incidents` member that is not an array.
pub fn serialize_incidents(incidents: &[proto::trip_leg::Incident], doc: &mut Map) {
    if incidents.is_empty() {
        return;
    }
    let mut serialized = match doc.remove("incidents") {
        Some(Value::Array(existing)) => existing,
        Some(_) => panic!("Invalid state: stored ptr should not be null"),
        None => Array::new(),
    };
    for incident in incidents {
        serialized.push(serialize_incident(incident));
    }
    doc.insert("incidents", serialized);
}

fn serialize_closures(leg: &TripLeg, doc: &mut Map) {
    use proto::trip_leg::closure::{HasBeginShapeIndex, HasEndShapeIndex};
    if leg.closures.is_empty() {
        return;
    }
    let mut closures = Array::new();
    for closure in &leg.closures {
        let begin = match closure.has_begin_shape_index {
            Some(HasBeginShapeIndex::BeginShapeIndex(v)) => v,
            None => 0,
        };
        let end = match closure.has_end_shape_index {
            Some(HasEndShapeIndex::EndShapeIndex(v)) => v,
            None => 0,
        };
        let mut obj = Map::new();
        obj.emplace("geometry_index_start", u64::from(begin));
        obj.emplace("geometry_index_end", u64::from(end));
        closures.push(obj);
    }
    doc.emplace("closures", closures);
}

fn join_elements<'a>(
    elements: impl Iterator<Item = &'a TripSignElement>,
    delimiter: &str,
) -> String {
    elements
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join(delimiter)
}

fn get_sign_element_refs(elements: &[TripSignElement]) -> String {
    join_elements(
        elements.iter().filter(|e| e.is_route_number),
        K_SIGN_ELEMENT_DELIMITER,
    )
}

fn get_sign_element_nonrefs(elements: &[TripSignElement]) -> String {
    join_elements(
        elements.iter().filter(|e| !e.is_route_number),
        K_SIGN_ELEMENT_DELIMITER,
    )
}

fn get_sign_elements(elements: &[TripSignElement]) -> String {
    join_elements(elements.iter(), K_SIGN_ELEMENT_DELIMITER)
}

fn append_delimited(target: &mut String, delimiter: &str, other: &str) {
    if !target.is_empty() && !other.is_empty() {
        target.push_str(delimiter);
    }
    target.push_str(other);
}

fn exit_destinations_exist(sign: &TripSign) -> bool {
    !sign.exit_onto_streets.is_empty()
        || !sign.exit_toward_locations.is_empty()
        || !sign.exit_names.is_empty()
}

fn exit_destinations(sign: &TripSign) -> String {
    let mut refs = get_sign_element_refs(&sign.exit_onto_streets);
    append_delimited(
        &mut refs,
        K_SIGN_ELEMENT_DELIMITER,
        &get_sign_element_refs(&sign.exit_toward_locations),
    );

    let branch_nonrefs = get_sign_element_nonrefs(&sign.exit_onto_streets);
    let toward_nonrefs = get_sign_element_nonrefs(&sign.exit_toward_locations);
    let name_nonrefs = if branch_nonrefs.is_empty() && toward_nonrefs.is_empty() {
        get_sign_element_nonrefs(&sign.exit_names)
    } else {
        String::new()
    };
    let mut nonrefs = branch_nonrefs;
    append_delimited(&mut nonrefs, K_SIGN_ELEMENT_DELIMITER, &toward_nonrefs);
    append_delimited(&mut nonrefs, K_SIGN_ELEMENT_DELIMITER, &name_nonrefs);

    let mut destinations = refs;
    append_delimited(&mut destinations, K_DESTINATIONS_DELIMITER, &nonrefs);
    destinations
}

fn guide_destinations(sign: &TripSign) -> String {
    let mut refs = get_sign_element_refs(&sign.guide_onto_streets);
    append_delimited(
        &mut refs,
        K_SIGN_ELEMENT_DELIMITER,
        &get_sign_element_refs(&sign.guide_toward_locations),
    );

    let mut nonrefs = get_sign_element_nonrefs(&sign.guide_onto_streets);
    append_delimited(
        &mut nonrefs,
        K_SIGN_ELEMENT_DELIMITER,
        &get_sign_element_nonrefs(&sign.guide_toward_locations),
    );

    let mut destinations = refs;
    append_delimited(&mut destinations, K_DESTINATIONS_DELIMITER, &nonrefs);
    destinations
}

/// The destinations of a sign: `<ref>`, `<non-ref>` or `<ref>: <non-ref>`, each a `, ` list.
fn destinations(sign: &TripSign) -> String {
    if exit_destinations_exist(sign) {
        exit_destinations(sign)
    } else {
        guide_destinations(sign)
    }
}

fn turn_type(in_brg: u32, out_brg: u32) -> TurnType {
    TurnType::from_degree(get_turn_degree(in_brg, out_brg))
}

fn turn_modifier_bearings(in_brg: u32, out_brg: u32) -> &'static str {
    match turn_type(in_brg, out_brg) {
        TurnType::Straight => K_MODIFIER_STRAIGHT,
        TurnType::SlightRight => K_MODIFIER_SLIGHT_RIGHT,
        TurnType::Right => K_MODIFIER_RIGHT,
        TurnType::SharpRight => K_MODIFIER_SHARP_RIGHT,
        TurnType::Reverse => K_MODIFIER_UTURN,
        TurnType::SharpLeft => K_MODIFIER_SHARP_LEFT,
        TurnType::Left => K_MODIFIER_LEFT,
        _ => K_MODIFIER_SLIGHT_LEFT,
    }
}

fn turn_modifier(
    maneuver: &Maneuver,
    in_brg: u32,
    out_brg: u32,
    arrive_maneuver: bool,
) -> &'static str {
    match mtype(maneuver) {
        MType::KStart | MType::KDestination => "",
        MType::KSlightRight | MType::KStayRight | MType::KExitRight | MType::KMergeRight => {
            K_MODIFIER_SLIGHT_RIGHT
        }
        MType::KRight | MType::KStartRight | MType::KDestinationRight => K_MODIFIER_RIGHT,
        MType::KSharpRight => K_MODIFIER_SHARP_RIGHT,
        MType::KUturnRight | MType::KUturnLeft => {
            if arrive_maneuver {
                ""
            } else {
                K_MODIFIER_UTURN
            }
        }
        MType::KSharpLeft => K_MODIFIER_SHARP_LEFT,
        MType::KLeft | MType::KStartLeft | MType::KDestinationLeft => K_MODIFIER_LEFT,
        MType::KSlightLeft | MType::KStayLeft | MType::KExitLeft | MType::KMergeLeft => {
            K_MODIFIER_SLIGHT_LEFT
        }
        MType::KRampRight => {
            if turn_type(in_brg, out_brg) == TurnType::Right {
                K_MODIFIER_RIGHT
            } else {
                K_MODIFIER_SLIGHT_RIGHT
            }
        }
        MType::KRampLeft => {
            if turn_type(in_brg, out_brg) == TurnType::Left {
                K_MODIFIER_LEFT
            } else {
                K_MODIFIER_SLIGHT_LEFT
            }
        }
        MType::KRoundaboutEnter
        | MType::KRoundaboutExit
        | MType::KFerryEnter
        | MType::KFerryExit => turn_modifier_bearings(in_brg, out_brg),
        _ => K_MODIFIER_STRAIGHT,
    }
}

/// Off ramps leave a motorway, on ramps end in one.
fn ramp_type(maneuver: &Maneuver) -> &'static str {
    match mtype(maneuver) {
        MType::KExitRight | MType::KExitLeft => "off ramp",
        MType::KRampStraight | MType::KRampRight | MType::KRampLeft => {
            if maneuver.turn_degree > 329 || maneuver.turn_degree < 31 {
                "on ramp"
            } else {
                "turn"
            }
        }
        _ => "",
    }
}

/// The OSRM maneuver type of a step and its bannerInstructions.
#[allow(clippy::too_many_arguments)]
fn maneuver_type(
    maneuver: &Maneuver,
    leg: &TripLeg,
    depart_maneuver: bool,
    arrive_maneuver: bool,
    modifier: &str,
    prev_intersection_count: u32,
    mode: &str,
    prev_mode: &str,
    rotary: bool,
    prev_rotary: bool,
) -> String {
    let t = mtype(maneuver);
    let mut maneuver_type: &str = if depart_maneuver {
        "depart"
    } else if arrive_maneuver {
        "arrive"
    } else if mode != prev_mode {
        "notification"
    } else if t == MType::KRoundaboutEnter {
        if rotary { "rotary" } else { "roundabout" }
    } else if t == MType::KRoundaboutExit {
        if prev_rotary {
            "exit rotary"
        } else {
            "exit roundabout"
        }
    } else {
        ""
    };
    if !maneuver_type.is_empty() {
        return maneuver_type.to_owned();
    }

    let idx = maneuver.begin_path_index;
    let prev_edge = edge_or_default(etp::prev_edge(leg, i64::from(idx), 1));
    let curr_edge = edge_or_default(etp::curr_edge(leg, i64::from(idx)));
    let ramp = matches!(
        t,
        MType::KRampStraight
            | MType::KRampRight
            | MType::KRampLeft
            | MType::KExitRight
            | MType::KExitLeft
    );
    let fork = matches!(
        t,
        MType::KStayStraight | MType::KStayRight | MType::KStayLeft
    );
    if matches!(t, MType::KMerge | MType::KMergeLeft | MType::KMergeRight) {
        maneuver_type = "merge";
    } else if fork {
        maneuver_type = "fork";
    } else if ramp {
        maneuver_type = ramp_type(maneuver);
    } else if matches!(t, MType::KContinue | MType::KBecomes) {
        maneuver_type = "new name";
    }

    let node = &leg.node[idx as usize];
    let false_node = node.intersecting_edge.is_empty();

    if maneuver_type.is_empty() {
        // the road ends at a T after passing more than one intersection
        let mut road_ends = prev_intersection_count > 1
            && prev_edge.r#use != Use::KRampUse as i32
            && node.intersecting_edge.len() == 1;
        if road_ends {
            let intsct_edge = &node.intersecting_edge[0];
            if intsct_edge.prev_name_consistency {
                road_ends = false;
            } else {
                let turn_type1 = turn_type(prev_edge.end_heading, curr_edge.begin_heading);
                let turn_type2 = turn_type(prev_edge.end_heading, intsct_edge.begin_heading);
                let at_t = (turn_type1 == TurnType::Right && turn_type2 == TurnType::Left)
                    || (turn_type2 == TurnType::Right && turn_type1 == TurnType::Left);
                if !at_t {
                    road_ends = false;
                }
            }
        }

        let new_name = !prev_edge.name.is_empty()
            && prev_edge.name.len() == curr_edge.name.len()
            && prev_edge.name[0].value != curr_edge.name[0].value;

        maneuver_type = if prev_intersection_count > 1 && road_ends {
            "end of road"
        } else if false_node && new_name {
            "new name"
        } else if modifier != K_MODIFIER_UTURN && !maneuver.to_stay_on {
            "turn"
        } else {
            "continue"
        };
    }
    maneuver_type.to_owned()
}

/// The OSRM maneuver record of a step.
fn osrm_maneuver(
    maneuver: &Maneuver,
    maneuver_type: &str,
    modifier: &str,
    in_brg: u32,
    out_brg: u32,
    man_ll: &PointLL,
    emplace_instructions: bool,
) -> Map {
    let mut osrm_man = Map::new();
    osrm_man.emplace("location", location_value(man_ll));
    osrm_man.emplace("bearing_before", u64::from(in_brg));
    osrm_man.emplace("bearing_after", u64::from(out_brg));
    osrm_man.emplace("type", maneuver_type);
    if emplace_instructions {
        osrm_man.emplace("instruction", maneuver.text_instruction.as_str());
    }
    if !modifier.is_empty() {
        osrm_man.emplace("modifier", modifier);
    }
    if mtype(maneuver) == MType::KRoundaboutEnter && maneuver.roundabout_exit_count > 0 {
        osrm_man.emplace("exit", u64::from(maneuver.roundabout_exit_count));
    }
    osrm_man
}

fn banner_component(component_type: &str, text: &str) -> Map {
    let mut component = Map::new();
    component.emplace("type", component_type);
    component.emplace("text", text);
    component
}

#[allow(clippy::too_many_arguments)]
fn primary_banner_instruction(
    primary_text: &str,
    reference: &str,
    exit: &str,
    arrive_maneuver: bool,
    maneuver_type: &str,
    modifier: &str,
    roundabout: bool,
    roundabout_turn_degrees: u32,
    drive_side: &str,
) -> Map {
    let mut components = Array::new();
    if !exit.is_empty() && !arrive_maneuver {
        components.push(banner_component("exit", "Exit"));
        components.push(banner_component("exit-number", exit));
    }
    components.push(banner_component("text", primary_text));
    if !reference.is_empty() && !arrive_maneuver {
        components.push(banner_component("delimiter", "/"));
        components.push(banner_component("text", reference));
    }
    let mut instruction = Map::new();
    instruction.emplace("components", components);
    instruction.emplace("text", primary_text);
    if !maneuver_type.is_empty() {
        instruction.emplace("type", maneuver_type);
    }
    if !modifier.is_empty() {
        instruction.emplace("modifier", modifier);
    }
    if roundabout {
        instruction.emplace("degrees", u64::from(roundabout_turn_degrees));
        instruction.emplace("driving_side", drive_side);
    }
    instruction
}

fn secondary_banner_instruction(secondary_text: &str) -> Map {
    let mut instruction = Map::new();
    instruction.emplace(
        "components",
        json::array([banner_component("text", secondary_text).into()]),
    );
    instruction.emplace("text", secondary_text);
    instruction
}

/// The lanes to use, from the edge right before the end of the maneuver.
fn sub_banner_instruction(prev_maneuver: &Maneuver, leg: &TripLeg) -> Option<Map> {
    let edge = usable_turn_lanes(etp::prev_edge(
        leg,
        i64::from(prev_maneuver.end_path_index),
        1,
    ))?;
    let mut lanes = Array::new();
    for turn_lane in &edge.turn_lanes {
        let mut lane = banner_component("lane", "");
        lane.emplace(
            "active",
            turn_lane.state == turn_lane::State::KActive as i32,
        );
        if turn_lane.state != turn_lane::State::KInvalid as i32 {
            lane.emplace(
                "active_direction",
                turn_lane_direction(turn_lane.active_direction),
            );
        }
        lane.emplace(
            "directions",
            lane_indications(drive_on_right(edge), turn_lane.directions_mask as u16),
        );
        lanes.push(lane);
    }
    let mut instruction = Map::new();
    instruction.emplace("components", lanes);
    instruction.emplace("text", "");
    Some(instruction)
}

fn bearing_before_maneuver(leg: &TripLeg, begin_index: u32) -> u32 {
    if begin_index > 0 {
        edge_or_default(etp::prev_edge(leg, i64::from(begin_index), 1)).end_heading
    } else {
        edge_or_default(etp::curr_edge(leg, i64::from(begin_index))).begin_heading
    }
}

/// How far around the roundabout the maneuver goes, from the headings before and after it.
fn calc_roundabout_turn_degrees(
    prev_maneuver: Option<&Maneuver>,
    maneuver: &Maneuver,
    leg: &TripLeg,
) -> u32 {
    let mut bearing_before = 0u32;
    let mut bearing_after = 0u32;

    if mtype(maneuver) == MType::KRoundaboutEnter {
        bearing_before = bearing_before_maneuver(leg, maneuver.begin_path_index);
        if let Some(e) = etp::curr_edge(leg, i64::from(maneuver.end_path_index)) {
            bearing_after = e.begin_heading;
        }
    }

    if let Some(prev) = prev_maneuver
        && mtype(maneuver) == MType::KRoundaboutExit
    {
        bearing_before = bearing_before_maneuver(leg, prev.begin_path_index);
        bearing_after = maneuver.begin_heading;
    }

    let mut degrees = bearing_before
        .wrapping_sub(bearing_after)
        .wrapping_sub(180)
        .wrapping_add(720)
        % 360;
    if !drive_on_right(edge_or_default(etp::curr_edge(
        leg,
        i64::from(maneuver.begin_path_index),
    ))) {
        degrees = 360 - degrees;
    }
    degrees
}

/// The bannerInstructions of a step: name, destinations, ref and lanes.
#[allow(clippy::too_many_arguments)]
fn banner_instructions(
    name: &str,
    dest: &str,
    reference: &str,
    prev_maneuver: &Maneuver,
    maneuver: &Maneuver,
    arrive_maneuver: bool,
    leg: &TripLeg,
    maneuver_type: &str,
    modifier: &str,
    exit: &str,
    distance: f64,
    drive_side: &str,
) -> Array {
    let mut primary_text = name.to_owned();
    let mut secondary_text = dest.to_owned();
    let mut ref_ = reference.to_owned();

    if primary_text.is_empty() && !secondary_text.is_empty() {
        primary_text = std::mem::take(&mut secondary_text);
    }
    if primary_text.is_empty() && !ref_.is_empty() {
        primary_text = std::mem::take(&mut ref_);
    }
    if arrive_maneuver || primary_text.is_empty() {
        primary_text.clone_from(&maneuver.text_instruction);
    }

    let t = mtype(maneuver);
    let roundabout = t == MType::KRoundaboutEnter || t == MType::KRoundaboutExit;
    let roundabout_turn_degrees = if roundabout {
        calc_roundabout_turn_degrees(Some(prev_maneuver), maneuver, leg)
    } else {
        0
    };

    let primary = || {
        primary_banner_instruction(
            &primary_text,
            &ref_,
            exit,
            arrive_maneuver,
            maneuver_type,
            modifier,
            roundabout,
            roundabout_turn_degrees,
            drive_side,
        )
    };

    let mut main = Map::new();
    main.emplace("distanceAlongGeometry", fixed(distance, 3));
    main.emplace("primary", primary());
    if !secondary_text.is_empty() {
        main.emplace("secondary", secondary_banner_instruction(&secondary_text));
    }

    let mut with_sub: Option<Map> = None;
    if let Some(sub_banner) = sub_banner_instruction(prev_maneuver, leg) {
        if distance > 400.0 {
            let mut m = Map::new();
            m.emplace("sub", sub_banner);
            if !secondary_text.is_empty() {
                m.emplace("secondary", secondary_banner_instruction(&secondary_text));
            }
            m.emplace("primary", primary());
            m.emplace("distanceAlongGeometry", fixed(400.0, 3));
            with_sub = Some(m);
        } else {
            main.emplace("sub", sub_banner);
        }
    }

    let mut array = Array::new();
    array.push(main);
    if let Some(m) = with_sub {
        array.push(m);
    }
    array
}

fn maneuver_geometry(
    step: &mut Map,
    begin_idx: u32,
    end_idx: u32,
    shape: &[PointLL],
    is_arrive_maneuver: bool,
    options: &Options,
) {
    // the end shape index is inclusive
    let mut maneuver_shape: Vec<PointLL> = shape[begin_idx as usize..=end_idx as usize].to_vec();
    // the arrive maneuver is a line with two identical points
    if is_arrive_maneuver {
        maneuver_shape.push(shape[shape.len() - 1]);
    }
    step.emplace("geometry", encode_shape(&maneuver_shape, options));
}

/// Meters before the end of the maneuver at which `target_seconds` of travel remain, using the
/// elapsed times of its edges and capped to the maneuver length.
fn distance_along_geometry(
    prev_maneuver: &Maneuver,
    leg: &TripLeg,
    distance: f64,
    target_seconds: u32,
) -> f32 {
    let elapsed = |i: u32| leg.node[i as usize].cost.get().elapsed_cost.get().seconds;
    let target = f64::from(target_seconds);
    let mut node_index = prev_maneuver.end_path_index;
    let end_node_elapsed_seconds = elapsed(node_index);
    let begin_node_elapsed_seconds = elapsed(prev_maneuver.begin_path_index);

    if end_node_elapsed_seconds - begin_node_elapsed_seconds < target {
        return distance as f32;
    }

    let mut accumulated_distance_km = 0.0f32;
    let mut previous_accumulated_distance_km = 0.0f32;
    let mut accumulated_seconds = 0.0f64;
    let mut previous_accumulated_seconds = 0.0f64;
    while accumulated_seconds < target && node_index >= prev_maneuver.begin_path_index {
        node_index = node_index.wrapping_sub(1);
        previous_accumulated_seconds = accumulated_seconds;
        accumulated_seconds = end_node_elapsed_seconds - elapsed(node_index);
        previous_accumulated_distance_km = accumulated_distance_km;
        accumulated_distance_km +=
            edge_or_default(etp::curr_edge(leg, i64::from(node_index))).length_km;
    }
    // remove the part of the last edge travelled after target_seconds is reached
    let surplus_percentage =
        (accumulated_seconds - target) / (accumulated_seconds - previous_accumulated_seconds);
    accumulated_distance_km = (f64::from(accumulated_distance_km)
        - f64::from(accumulated_distance_km - previous_accumulated_distance_km)
            * surplus_percentage) as f32;
    if f64::from(accumulated_distance_km * 1000.0) > distance {
        distance as f32
    } else {
        accumulated_distance_km * 1000.0
    }
}

fn add_voice_instruction(
    instruction: &str,
    distance_along_geometry: f64,
    voice_instructions: &mut Array,
) {
    let mut voice_instruction = Map::new();
    voice_instruction.emplace("distanceAlongGeometry", fixed(distance_along_geometry, 1));
    voice_instruction.emplace("announcement", instruction);
    voice_instruction.emplace("ssmlAnnouncement", format!("<speak>{instruction}</speak>"));
    voice_instructions.push(voice_instruction);
}

/// The voiceInstructions of a step.
fn voice_instructions(
    prev_maneuver: &Maneuver,
    maneuver: &Maneuver,
    distance: f64,
    maneuver_index: u32,
    leg: &TripLeg,
    options: &Options,
) -> Array {
    let mut voice_instructions = Array::new();

    let mut distance_before_verbal_transition_alert_instruction = distance_along_geometry(
        prev_maneuver,
        leg,
        distance,
        SECONDS_BEFORE_VERBAL_TRANSITION_ALERT_INSTRUCTION as u32,
    );
    let mut distance_before_verbal_pre_transition_instruction = distance_along_geometry(
        prev_maneuver,
        leg,
        distance,
        SECONDS_BEFORE_VERBAL_PRE_TRANSITION_INSTRUCTION as u32,
    );

    // the pre transition instruction comes at least this far before the maneuver
    if f64::from(distance_before_verbal_pre_transition_instruction)
        < MIN_DISTANCE_VERBAL_PRE_TRANSITION_INSTRUCTION
        && distance > MIN_DISTANCE_VERBAL_PRE_TRANSITION_INSTRUCTION
    {
        distance_before_verbal_pre_transition_instruction =
            MIN_DISTANCE_VERBAL_PRE_TRANSITION_INSTRUCTION as f32;
    }
    // -1: the alert is too close to the maneuver to be played
    if f64::from(distance_before_verbal_transition_alert_instruction)
        < MIN_DISTANCE_VERBAL_PRE_TRANSITION_INSTRUCTION
    {
        distance_before_verbal_transition_alert_instruction = -1.0;
    }

    if maneuver_index == 1 && !prev_maneuver.verbal_pre_transition_instruction.is_empty() {
        // the depart instruction always plays at the start
        add_voice_instruction(
            &prev_maneuver.verbal_pre_transition_instruction,
            distance,
            &mut voice_instructions,
        );
    } else if distance_before_verbal_transition_alert_instruction >= 0.0
        && distance
            > f64::from(distance_before_verbal_transition_alert_instruction)
                + APPROXIMATE_VERBAL_POSTRANSITION_LENGTH
        && !prev_maneuver.verbal_post_transition_instruction.is_empty()
    {
        // shortly after the start of the maneuver when there is time to play it
        add_voice_instruction(
            &prev_maneuver.verbal_post_transition_instruction,
            distance - 10.0,
            &mut voice_instructions,
        );
    }

    if !maneuver.verbal_transition_alert_instruction.is_empty()
        && distance_before_verbal_transition_alert_instruction >= 0.0
        && prev_maneuver.time
            > SECONDS_BEFORE_VERBAL_TRANSITION_ALERT_INSTRUCTION
                + APPROXIMATE_VERBAL_PRERANSITION_SECONDS
    {
        // exact comparison, as in C++
        #[allow(clippy::float_cmp)]
        if maneuver_index == 1
            && f64::from(distance_before_verbal_transition_alert_instruction) == distance
        {
            // the depart maneuver plays both even when it is short
            distance_before_verbal_transition_alert_instruction = (distance / 2.0) as f32;
        }
        let distance_km = distance_before_verbal_transition_alert_instruction / 1000.0;
        let instruction = odin::form_verbal_alert_approach_instruction(
            options,
            distance_km,
            &maneuver.verbal_transition_alert_instruction,
        );
        add_voice_instruction(
            &instruction,
            f64::from(distance_before_verbal_transition_alert_instruction),
            &mut voice_instructions,
        );
    }

    if !maneuver.verbal_pre_transition_instruction.is_empty() {
        if maneuver_index == 1
            && f64::from(distance_before_verbal_pre_transition_instruction) >= distance / 2.0
        {
            distance_before_verbal_pre_transition_instruction = (distance / 4.0) as f32;
        }
        add_voice_instruction(
            &maneuver.verbal_pre_transition_instruction,
            f64::from(distance_before_verbal_pre_transition_instruction),
            &mut voice_instructions,
        );
    }

    voice_instructions
}

fn get_mode(maneuver: &Maneuver, arrive_maneuver: bool, leg: &TripLeg) -> &'static str {
    if !arrive_maneuver
        && edge_or_default(etp::curr_edge(leg, i64::from(maneuver.begin_path_index))).r#use
            == Use::KFerryUse as i32
    {
        return "ferry";
    }
    match maneuver.travel_mode {
        0 => "driving",
        1 => "walking",
        2 => "cycling",
        3 => "transit",
        _ => "",
    }
}

/// Roundabout entries use the exit street names, otherwise the begin street names if any.
fn get_maneuver_street_names(maneuver: &Maneuver) -> &[StreetName] {
    if mtype(maneuver) == MType::KRoundaboutEnter {
        &maneuver.roundabout_exit_street_names
    } else if !maneuver.begin_street_name.is_empty() {
        &maneuver.begin_street_name
    } else {
        &maneuver.street_name
    }
}

fn names_and_refs(maneuver: &Maneuver) -> (String, String) {
    let mut names = String::new();
    let mut refs = String::new();
    for name in get_maneuver_street_names(maneuver) {
        let target = if name.is_route_number {
            &mut refs
        } else {
            &mut names
        };
        if !target.is_empty() {
            target.push_str("; ");
        }
        target.push_str(&name.value);
    }
    (names, refs)
}

fn get_pronunciations(maneuver: &Maneuver) -> String {
    let mut pronunciations = String::new();
    for name in get_maneuver_street_names(maneuver) {
        if let Some(p) = &name.pronunciation
            && !name.is_route_number
        {
            if !pronunciations.is_empty() {
                pronunciations.push_str("; ");
            }
            pronunciations.push_str(&p.value);
        }
    }
    pronunciations
}

fn recost_name(options: &Options, i: usize) -> &str {
    options.recostings.get(i).map_or("", costing_name)
}

/// The legs of one route as OSRM legs.
///
/// # Panics
/// When the directions and trip legs differ in number (error 503 in C++).
fn serialize_legs(
    legs: &[DirectionsLeg],
    leg_summaries: &[String],
    path_legs: &[TripLeg],
    imperial: bool,
    options: &Options,
    controller: &AttributesController,
) -> Array {
    assert!(
        legs.len() == path_legs.len(),
        "{}",
        errors::ValhallaError::from_code(503).message
    );

    let mut output_legs = Array::new();
    for (leg_index, (leg, path_leg)) in legs.iter().zip(path_legs).enumerate() {
        let mut output_leg = Map::new();
        let shape = decode_shape(&leg.shape);

        let mut prev_intersection_count = 0u32;
        let mut prev_distance = 0.0f64;
        let mut drive_side = "right";
        let mut name = String::new();
        let mut reference = String::new();
        let mut pronunciation = String::new();
        let mut mode = "";
        let mut prev_mode = "";
        let mut prev_rotary = false;
        let mut steps: Vec<Map> = Vec::new();
        let mut prev_maneuver: Option<&Maneuver> = None;
        for (maneuver_index, maneuver) in leg.maneuver.iter().enumerate() {
            let mut step = Map::new();
            let depart_maneuver = maneuver_index == 0;
            let arrive_maneuver = maneuver_index + 1 == leg.maneuver.len();

            maneuver_geometry(
                &mut step,
                maneuver.begin_shape_index,
                maneuver.end_shape_index,
                &shape,
                arrive_maneuver,
                options,
            );

            let distance = f64::from(units_to_meters(maneuver.length, !imperial));
            let duration = maneuver.time;

            if !arrive_maneuver {
                drive_side = if drive_on_right(edge_or_default(etp::curr_edge(
                    path_leg,
                    i64::from(maneuver.begin_path_index),
                ))) {
                    "right"
                } else {
                    "left"
                };
                (name, reference) = names_and_refs(maneuver);
                pronunciation = get_pronunciations(maneuver);
                mode = get_mode(maneuver, arrive_maneuver, path_leg);
                if prev_mode.is_empty() {
                    prev_mode = mode;
                }
            }

            step.emplace("mode", mode);
            step.emplace("driving_side", drive_side);
            step.emplace("distance", fixed(distance, 3));
            step.emplace("duration", fixed(duration, 3));
            let end_node = &path_leg.node[maneuver.end_path_index as usize];
            let begin_node = &path_leg.node[maneuver.begin_path_index as usize];
            let weight = end_node.cost.get().elapsed_cost.get().cost
                - begin_node.cost.get().elapsed_cost.get().cost;
            step.emplace("weight", fixed(weight, 3));
            for (i, end_recost) in end_node.recosts.iter().enumerate() {
                let rname = recost_name(options, i);
                if let Some(end_elapsed) = &end_recost.elapsed_cost {
                    let begin_elapsed = begin_node.recosts.get(i).map_or_else(
                        || default_instance::<proto::trip_leg::Cost>(),
                        |r| r.elapsed_cost.get(),
                    );
                    step.emplace(
                        format!("duration_{rname}"),
                        fixed(end_elapsed.seconds - begin_elapsed.seconds, 3),
                    );
                    step.emplace(
                        format!("weight_{rname}"),
                        fixed(end_elapsed.cost - begin_elapsed.cost, 3),
                    );
                } else {
                    step.emplace(format!("duration_{rname}"), ());
                    step.emplace(format!("weight_{rname}"), ());
                }
            }

            step.emplace("name", name.as_str());
            if !reference.is_empty() {
                step.emplace("ref", reference.as_str());
            }
            if !pronunciation.is_empty() {
                step.emplace("pronunciation", pronunciation.as_str());
            }

            if !path_leg.shape_attributes.get().speed_limit.is_empty() {
                let country_code = etp::country_code(path_leg, maneuver.begin_path_index as usize);
                let (sign, units) = speed_limit_info(country_code)
                    .unwrap_or((K_SPEED_LIMIT_SIGN_VIENNA, K_SPEED_LIMIT_UNITS_KPH));
                step.emplace("speedLimitSign", sign);
                step.emplace("speedLimitUnit", units);
            }

            let rotary =
                mtype(maneuver) == MType::KRoundaboutEnter && !maneuver.street_name.is_empty();
            if rotary {
                step.emplace("rotary_name", maneuver.street_name[0].value.as_str());
            }

            let idx = maneuver.begin_path_index;
            let in_brg = if idx > 0 {
                edge_or_default(etp::prev_edge(path_leg, i64::from(idx), 1)).end_heading
            } else {
                0
            };
            let out_brg = maneuver.begin_heading;

            let modifier = if depart_maneuver {
                ""
            } else {
                turn_modifier(maneuver, in_brg, out_brg, arrive_maneuver)
            };

            let mnvr_type = maneuver_type(
                maneuver,
                path_leg,
                depart_maneuver,
                arrive_maneuver,
                modifier,
                prev_intersection_count,
                mode,
                prev_mode,
                rotary,
                prev_rotary,
            );

            step.emplace(
                "maneuver",
                osrm_maneuver(
                    maneuver,
                    &mnvr_type,
                    modifier,
                    in_brg,
                    out_brg,
                    &shape[maneuver.begin_shape_index as usize],
                    options.directions_type == proto::DirectionsType::Instructions as i32,
                ),
            );

            let sign = maneuver.sign.get();
            let dest = destinations(sign);
            if !dest.is_empty() {
                step.emplace("destinations", dest.as_str());
                // an exit roundabout's destinations also go on the enter roundabout step
                if mtype(maneuver) == MType::KRoundaboutExit
                    && prev_maneuver.is_some_and(|p| mtype(p) == MType::KRoundaboutEnter)
                    && let Some(prev_step) = steps.last_mut()
                {
                    prev_step.emplace("destinations", dest.as_str());
                }
            }

            let ex = exits(sign);
            if !ex.is_empty() {
                step.emplace("exits", ex.as_str());
            }

            if options.banner_instructions {
                if let (Some(prev_step), Some(prev)) = (steps.last_mut(), prev_maneuver) {
                    prev_step.emplace(
                        "bannerInstructions",
                        banner_instructions(
                            &name,
                            &dest,
                            &reference,
                            prev,
                            maneuver,
                            arrive_maneuver,
                            path_leg,
                            &mnvr_type,
                            modifier,
                            &ex,
                            prev_distance,
                            drive_side,
                        ),
                    );
                }
                if arrive_maneuver {
                    step.emplace("bannerInstructions", Array::new());
                }
            }

            if options.voice_instructions {
                if let (Some(prev_step), Some(prev)) = (steps.last_mut(), prev_maneuver) {
                    prev_step.emplace(
                        "voiceInstructions",
                        voice_instructions(
                            prev,
                            maneuver,
                            prev_distance,
                            maneuver_index as u32,
                            path_leg,
                            options,
                        ),
                    );
                }
                if arrive_maneuver {
                    step.emplace("voiceInstructions", Array::new());
                }
            }

            let junction_name = get_sign_elements(&sign.junction_names);
            if !depart_maneuver && !junction_name.is_empty() {
                step.emplace("junction_name", junction_name);
            }

            if options.guidance_views && !depart_maneuver && !maneuver.guidance_views.is_empty() {
                let mut guidance_views = Array::new();
                for gv in &maneuver.guidance_views {
                    let mut guidance_view = Map::new();
                    guidance_view.emplace("data_id", gv.data_id.as_str());
                    guidance_view.emplace(
                        "type",
                        worker::conversions::guidance_view_type_to_string(gv.r#type),
                    );
                    guidance_view.emplace("base_id", gv.base_id.as_str());
                    let overlay_ids: Array = gv.overlay_ids.iter().map(String::as_str).collect();
                    guidance_view.emplace("overlay_ids", overlay_ids);
                    guidance_views.push(guidance_view);
                }
                step.emplace("guidance_views", guidance_views);
            }

            step.emplace(
                "intersections",
                intersections(
                    maneuver,
                    path_leg,
                    &shape,
                    &mut prev_intersection_count,
                    arrive_maneuver,
                    controller,
                ),
            );

            prev_rotary = rotary;
            prev_mode = mode;
            prev_maneuver = Some(maneuver);
            prev_distance = distance;
            steps.push(step);
        }

        let summary = leg.summary.get();
        let duration = summary.time;
        let distance = f64::from(units_to_meters(summary.length, !imperial));
        let last_node = path_leg.node.last().expect("trip leg nodes");
        output_leg.emplace("summary", leg_summaries[leg_index].as_str());
        output_leg.emplace("distance", fixed(distance, 3));
        output_leg.emplace("duration", fixed(duration, 3));
        output_leg.emplace(
            "weight",
            fixed(last_node.cost.get().elapsed_cost.get().cost, 3),
        );
        for (i, recost) in last_node.recosts.iter().enumerate() {
            let rname = recost_name(options, i);
            if let Some(elapsed) = &recost.elapsed_cost {
                output_leg.emplace(format!("duration_{rname}"), fixed(elapsed.seconds, 3));
                output_leg.emplace(format!("weight_{rname}"), fixed(elapsed.cost, 3));
            } else {
                output_leg.emplace(format!("duration_{rname}"), ());
                output_leg.emplace(format!("weight_{rname}"), ());
            }
        }

        let mut admins = Array::new();
        for admin in &path_leg.admin {
            let mut admin_map = Map::new();
            if !admin.country_code.is_empty() {
                admin_map.emplace("iso_3166_1", admin.country_code.as_str());
                let country_iso3 = baldr::admin::get_iso_3166_1_alpha3(&admin.country_code);
                if !country_iso3.is_empty() {
                    admin_map.emplace("iso_3166_1_alpha3", country_iso3);
                }
            }
            admins.push(admin_map);
        }
        output_leg.emplace("admins", admins);

        output_leg.emplace("steps", steps.into_iter().collect::<Array>());

        if path_leg.shape_attributes.is_some() {
            output_leg.emplace("annotation", serialize_annotations(path_leg));
        }

        output_leg.emplace("via_waypoints", osrm::intermediate_waypoints(path_leg));
        serialize_incidents(&path_leg.incidents, &mut output_leg);
        serialize_closures(path_leg, &mut output_leg);

        output_legs.push(output_leg);
    }
    output_legs
}

/// The simplest summary of every leg of every route that still tells the routes apart.
fn summarize_route_legs(routes: &[DirectionsRoute]) -> Vec<Vec<String>> {
    let mut rscache = RouteSummaryCache::new(routes);
    let mut all_summaries = Vec::with_capacity(routes.len());

    for (route_i, route) in routes.iter().enumerate() {
        let num_legs_i = route.legs.len();
        let mut leg_summaries = Vec::with_capacity(num_legs_i);
        for leg_idx in 0..num_legs_i {
            // at least two named segments when there are that many
            let num_named_segments_i = rscache.num_named_segments_for_route_leg(route_i, leg_idx);
            let mut num_named_segs_needed = MAX_USED_SEGMENTS.min(num_named_segments_i);

            for (route_j, other) in routes.iter().enumerate() {
                if route_i == route_j || leg_idx >= other.legs.len() {
                    continue;
                }
                let num_named_segments_j =
                    rscache.num_named_segments_for_route_leg(route_j, leg_idx);
                let num_comparable = num_named_segments_i.min(num_named_segments_j);

                // grow the summary until it differs from route_j's
                let mut k = num_named_segs_needed.min(num_comparable);
                while k < num_comparable {
                    let summary_i = rscache.get_n_segment_summary(route_i, leg_idx, k);
                    let summary_j = rscache.get_n_segment_summary(route_j, leg_idx, k);
                    if summary_i != summary_j {
                        break;
                    }
                    k += 1;
                }
                num_named_segs_needed = num_named_segs_needed.max(k);
            }

            leg_summaries.push(rscache.get_n_segment_summary(
                route_i,
                leg_idx,
                num_named_segs_needed,
            ));
        }
        all_summaries.push(leg_summaries);
    }
    all_summaries
}

/// `osrm_serializers::serialize`: the OSRM JSON of a route, optimized route or map matching
/// response.
///
/// # Panics
/// For an action other than `route`, `optimized_route` or `trace_route`.
#[must_use]
pub fn serialize(api: &mut Api) -> String {
    let mut json = Map::new();
    json.emplace("code", "Ok");

    let action = api.options.get().action();
    match action {
        Action::TraceRoute => {
            json.emplace(
                "tracepoints",
                osrm::waypoints_json(&api.options.get().shape, true),
            );
        }
        Action::Route => {
            json.emplace("waypoints", osrm::waypoints_trip(api.trip.get()));
        }
        Action::OptimizedRoute => {
            let options = api.options.get_or_insert_with(Default::default);
            json.emplace("waypoints", optimized_waypoints(&mut options.locations));
        }
        _ => panic!("Unknown route serialization action"),
    }

    let api: &Api = api;
    let options = api.options.get();
    let controller = thor::worker::attributes_controller(options);
    // OSRM is always metric for non narrative output
    let imperial = options.units == proto::options::Units::Miles as i32;

    // summaries are made unique between all routes, so they are computed together
    let directions_routes = &api.directions.get().routes;
    let route_leg_summaries = summarize_route_legs(directions_routes);

    let mut routes = Array::new();
    for (i, trip_route) in api.trip.get().routes.iter().enumerate() {
        let mut route = Map::new();
        if action == Action::TraceRoute {
            route.emplace("confidence", fixed(1.0, 1));
        }
        route_references(&mut route, trip_route, options);
        route_geometry(&mut route, &directions_routes[i], options);
        route_summary(&mut route, api, imperial, i);
        route.emplace(
            "legs",
            serialize_legs(
                &directions_routes[i].legs,
                &route_leg_summaries[i],
                &trip_route.legs,
                imperial,
                options,
                &controller,
            ),
        );
        if options.voice_instructions {
            route.emplace("voiceLocale", language(options));
        }
        routes.push(route);
    }

    json.emplace(
        if action == Action::TraceRoute {
            "matchings"
        } else {
            "routes"
        },
        routes,
    );

    if !api.info.get().warnings.is_empty() {
        json.emplace("warnings", serialize_warnings_json(api));
    }

    json.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proto::incidents_tile::Metadata;
    use proto::incidents_tile::metadata::{Congestion, Impact, Type as IncidentType};
    use proto::trip_leg::{Incident, ShapeAttributes};

    /// `json::Jmap` is an `unordered_map` in C++, so its key order is not part of the contract.
    fn assert_json_equality(actual: &str, expected: &str) {
        let a: serde_json::Value = serde_json::from_str(actual).expect("actual json");
        let e: serde_json::Value = serde_json::from_str(expected).expect("expected json");
        test_utils::json_equality(&a, &e);
    }

    #[test]
    fn route_serializer_osrm_testserialize_incidents() {
        let creation_time = 1_597_241_829u64;
        let incidents = vec![Incident {
            begin_shape_index: 42,
            end_shape_index: 42,
            metadata: Some(Metadata {
                // a large id exercises the uint64 serialization
                id: 18_446_744_073_709_551_615,
                creation_time,
                start_time: creation_time + 100,
                end_time: creation_time + 1800,
                r#type: IncidentType::Weather as i32,
                impact: Impact::Major as i32,
                description: "fooing foo".into(),
                long_description: "long fooing foo".into(),
                sub_type: "foo".into(),
                sub_type_description: "foobar".into(),
                road_closed: true,
                num_lanes_blocked: 2,
                length: 1337,
                clear_lanes: "many lanes clear".into(),
                congestion: Some(Congestion { value: 33 }),
                alertc_codes: vec![11],
                iso_3166_1_alpha2: "AU".into(),
                iso_3166_1_alpha3: "AUS".into(),
                ..Default::default()
            }),
        }];
        let mut doc = Map::new();
        serialize_incidents(&incidents, &mut doc);
        assert_json_equality(
            &doc.to_string(),
            r#"{
              "incidents": [
                {
                  "id": "18446744073709551615",
                  "type": "weather",
                  "iso_3166_1_alpha2": "AU",
                  "iso_3166_1_alpha3": "AUS",
                  "creation_time": "2020-08-12T14:17:09Z",
                  "start_time": "2020-08-12T14:18:49Z",
                  "end_time": "2020-08-12T14:47:09Z",
                  "impact": "major",
                  "description": "fooing foo",
                  "long_description": "long fooing foo",
                  "sub_type": "foo",
                  "sub_type_description": "foobar",
                  "alertc_codes": [ 11 ],
                  "lanes_blocked": [],
                  "num_lanes_blocked": 2,
                  "clear_lanes": "many lanes clear",
                  "length": 1337,
                  "closed": true,
                  "congestion": { "value": 33 },
                  "geometry_index_start": 42,
                  "geometry_index_end": 42
                }
              ]
            }"#,
        );
    }

    #[test]
    fn route_serializer_osrm_testserialize_incidents_multiple_incidents_single_edge() {
        let incidents = vec![
            Incident {
                begin_shape_index: 87,
                end_shape_index: 92,
                metadata: Some(Metadata {
                    id: 1337,
                    description: "Fooo".into(),
                    creation_time: 1_597_241_829,
                    r#type: IncidentType::Weather as i32,
                    iso_3166_1_alpha2: "SE".into(),
                    iso_3166_1_alpha3: "SWE".into(),
                    ..Default::default()
                }),
            },
            Incident {
                begin_shape_index: 21,
                end_shape_index: 104,
                metadata: Some(Metadata {
                    id: 2448,
                    creation_time: 1_597_241_800,
                    start_time: 1_597_241_900,
                    end_time: 1_597_243_600,
                    r#type: IncidentType::Accident as i32,
                    iso_3166_1_alpha2: "SE".into(),
                    iso_3166_1_alpha3: "SWE".into(),
                    ..Default::default()
                }),
            },
        ];
        let mut doc = Map::new();
        serialize_incidents(&incidents, &mut doc);
        assert_json_equality(
            &doc.to_string(),
            r#"{
              "incidents": [
                {
                  "id": "1337",
                  "description": "Fooo",
                  "creation_time": "2020-08-12T14:17:09Z",
                  "type": "weather",
                  "iso_3166_1_alpha2": "SE",
                  "iso_3166_1_alpha3": "SWE",
                  "lanes_blocked": [],
                  "geometry_index_start": 87,
                  "geometry_index_end": 92
                },
                {
                  "id": "2448",
                  "creation_time": "2020-08-12T14:16:40Z",
                  "start_time": "2020-08-12T14:18:20Z",
                  "end_time": "2020-08-12T14:46:40Z",
                  "type": "accident",
                  "iso_3166_1_alpha2": "SE",
                  "iso_3166_1_alpha3": "SWE",
                  "lanes_blocked": [],
                  "geometry_index_start": 21,
                  "geometry_index_end": 104
                }
              ]
            }"#,
        );
    }

    #[test]
    fn route_serializer_osrm_testserialize_incidents_nothing_to_add() {
        let mut doc = Map::new();
        serialize_incidents(&TripLeg::default().incidents, &mut doc);
        assert_json_equality(&doc.to_string(), "{}");
    }

    #[test]
    fn route_serializer_osrm_testserialize_annotations_empty() {
        let annotations = serialize_annotations(&TripLeg::default());
        assert_json_equality(&annotations.to_string(), "{}");
    }

    #[test]
    fn route_serializer_osrm_testserialize_annotations() {
        let leg = TripLeg {
            shape_attributes: Some(ShapeAttributes {
                time: vec![1],
                length: vec![2],
                speed: vec![3],
                ..Default::default()
            }),
            ..Default::default()
        };
        let annotations = serialize_annotations(&leg);
        assert_json_equality(
            &annotations.to_string(),
            r#"{"duration": [0.001], "distance": [0.2], "speed": [0.3]}"#,
        );
    }

    #[test]
    fn route_serializer_osrm_testserialize_annotations_speed_limits() {
        let leg = TripLeg {
            shape_attributes: Some(ShapeAttributes {
                speed_limit: vec![30, 255, 0],
                ..Default::default()
            }),
            ..Default::default()
        };
        let annotations = serialize_annotations(&leg);
        assert_json_equality(
            &annotations.to_string(),
            r#"{
              "maxspeed": [
                { "speed": 30, "unit": "km/h" },
                { "none": true },
                { "unknown": true }
              ]
            }"#,
        );
    }

    #[test]
    fn route_serializer_osrm_testlane_indications() {
        let indications_1 = lane_indications(true, K_TURN_LANE_REVERSE | K_TURN_LANE_SHARP_LEFT);
        let indications_2 = lane_indications(
            true,
            K_TURN_LANE_THROUGH | K_TURN_LANE_RIGHT | K_TURN_LANE_SHARP_RIGHT,
        );
        assert_eq!(indications_1.to_string(), r#"["uturn","sharp left"]"#);
        assert_eq!(
            indications_2.to_string(),
            r#"["straight","right","sharp right"]"#
        );
    }

    fn maneuver_with(time: f64, pre: &str, alert: &str, begin: u32, end: u32) -> Maneuver {
        Maneuver {
            time,
            verbal_pre_transition_instruction: pre.into(),
            verbal_transition_alert_instruction: alert.into(),
            verbal_post_transition_instruction: "Continue for 2 kilometers.".into(),
            begin_path_index: begin,
            end_path_index: end,
            ..Default::default()
        }
    }

    /// A 3 edge leg of 1 km edges taking 36 s each.
    fn voice_leg() -> TripLeg {
        let node = |secs: f64| proto::trip_leg::Node {
            edge: Some(Edge {
                length_km: 1.0,
                ..Default::default()
            }),
            cost: Some(proto::trip_leg::PathCost {
                elapsed_cost: Some(proto::trip_leg::Cost {
                    seconds: secs,
                    cost: secs,
                }),
                transition_cost: None,
            }),
            ..Default::default()
        };
        TripLeg {
            node: vec![node(0.0), node(36.0), node(72.0), node(108.0)],
            ..Default::default()
        }
    }

    fn en_us() -> Options {
        Options {
            has_language: Some(HasLanguage::Language("en-US".into())),
            ..Default::default()
        }
    }

    #[test]
    fn voice_instructions_distances_along_the_step() {
        let leg = voice_leg();
        let prev = maneuver_with(108.0, "Drive east.", "", 0, 3);
        let next = maneuver_with(0.0, "Turn left.", "Turn left.", 3, 3);
        // 10 s before the end of a 36 s/km edge is 277.8 m, 35 s is 972.2 m
        assert!((distance_along_geometry(&prev, &leg, 3000.0, 10) - 277.777_8).abs() < 1e-3);
        assert!((distance_along_geometry(&prev, &leg, 3000.0, 35) - 972.222_2).abs() < 1e-3);

        let v = voice_instructions(&prev, &next, 3000.0, 2, &leg, &en_us());
        let s = v.to_string();
        let parsed: serde_json::Value = serde_json::from_str(&s).expect("voice instructions");
        let items = parsed.as_array().expect("array");
        // 2990.0 and 277.8 are checked on the serialized text: the number formatting is part of
        // the contract, the key order of each json::map is not
        assert!(s.contains(r#""distanceAlongGeometry":2990.0"#), "{s}");
        assert!(s.contains(r#""distanceAlongGeometry":277.8"#), "{s}");
        test_utils::json_equality(
            &items[0],
            &serde_json::json!({
                "distanceAlongGeometry": 2990.0,
                "announcement": "Continue for 2 kilometers.",
                "ssmlAnnouncement": "<speak>Continue for 2 kilometers.</speak>",
            }),
        );
        test_utils::json_equality(
            items.last().expect("last"),
            &serde_json::json!({
                "distanceAlongGeometry": 277.8,
                "announcement": "Turn left.",
                "ssmlAnnouncement": "<speak>Turn left.</speak>",
            }),
        );
    }

    #[test]
    fn voice_instructions_alert_approach() {
        let leg = voice_leg();
        let prev = maneuver_with(108.0, "Drive east.", "", 0, 3);
        let next = maneuver_with(0.0, "Turn left.", "Turn left.", 3, 3);
        let v = voice_instructions(&prev, &next, 3000.0, 2, &leg, &en_us());
        assert_eq!(v.len(), 3, "{v}");
        let parsed: serde_json::Value = serde_json::from_str(&v.to_string()).expect("json");
        assert!(
            parsed.as_array().expect("array").iter().any(|i| {
                i["distanceAlongGeometry"] == 972.2
                    && i["announcement"] == "In 1 kilometer, Turn left."
            }),
            "{v}"
        );
    }

    #[test]
    fn summaries_unique_between_routes() {
        use proto::StreetName;
        let leg = |names: &[(&str, f32)]| DirectionsLeg {
            maneuver: names
                .iter()
                .map(|(n, l)| Maneuver {
                    street_name: vec![StreetName {
                        value: (*n).into(),
                        ..Default::default()
                    }],
                    length: *l,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let routes = vec![
            DirectionsRoute {
                legs: vec![leg(&[("A", 5.0), ("B", 4.0), ("C", 3.0)])],
            },
            DirectionsRoute {
                legs: vec![leg(&[("A", 5.0), ("B", 4.0), ("D", 3.5)])],
            },
        ];
        let summaries = summarize_route_legs(&routes);
        assert_eq!(
            summaries,
            vec![vec!["A, B, C".to_string()], vec!["A, B, D".to_string()]]
        );
    }

    #[test]
    fn destinations_from_signs() {
        let el = |t: &str, r: bool| TripSignElement {
            text: t.into(),
            is_route_number: r,
            ..Default::default()
        };
        let sign = TripSign {
            exit_onto_streets: vec![el("I 99", true), el("US 220", true)],
            exit_toward_locations: vec![
                el("US 30", true),
                el("Altoona", false),
                el("Johnstown", false),
            ],
            exit_numbers: vec![el("12A", false), el("12B", false)],
            ..Default::default()
        };
        assert_eq!(
            destinations(&sign),
            "I 99, US 220, US 30: Altoona, Johnstown"
        );
        assert_eq!(exits(&sign), "12A; 12B");
        let guide = TripSign {
            guide_toward_locations: vec![el("Rest Area", false)],
            ..Default::default()
        };
        assert_eq!(destinations(&guide), "Rest Area");
    }
}
