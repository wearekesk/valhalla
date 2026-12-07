//! Port of `src/loki/tile_action.cc` and `valhalla/loki/tiles.h`: `/tile` renders the graph of
//! a web mercator tile as a Mapbox vector tile with edges, shortcuts, nodes, access restrictions
//! and incidents layers.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use baldr::attributes_controller::{AttributesController, FilterAction};
use baldr::{AccessType, DirectedEdge, EdgeInfo, GraphId, NodeInfo, TrafficSpeed};
use errors::ValhallaError;
use proto::Api;
use proto::incidents_tile::Metadata;

use crate::mvt::{self, FeatureBuilder, GeomType, LayerBuilder, Point, TileBuilder, Value};
use crate::pbf::OptionsExt;
use crate::worker::{LokiWorker, ZoomConfig};
use graph_reader::{GraphReader, GraphTilePtr};
use midgard::constants::K_PI_D;
use midgard::util::length;
use midgard::{AABB2, Point2d, PointLL, Polyline2};

pub const K_EDGE_LAYER_NAME: &str = "edges";
pub const K_SHORTCUT_LAYER_NAME: &str = "shortcuts";
pub const K_NODE_LAYER_NAME: &str = "nodes";
pub const K_ACCESS_RESTRICTION_LAYER_NAME: &str = "access_restrictions";
pub const K_INCIDENT_LAYER_NAME: &str = "incidents";

/// Douglas-Peucker tolerance per zoom in meters at the equator (tippecanoe, detail 12).
const PEUCKER_EPSILONS: [f64; 17] = [
    9781.0, 4891.0, 2445.0, 1223.0, 611.0, 306.0, 153.0, 76.0, 38.0, 19.0, 10.0, 5.0, 2.0, 1.0,
    0.6, 0.3, 0.15,
];

/// WGS84 semi-major axis, the EPSG:3857 earth radius.
const K_EARTH_RADIUS_METERS: f64 = 6378137.0;

fn lon_to_merc_x(lon: f64) -> f64 {
    K_EARTH_RADIUS_METERS * lon * K_PI_D / 180.0
}

fn lat_to_merc_y(lat: f64) -> f64 {
    K_EARTH_RADIUS_METERS * (K_PI_D / 4.0 + lat * K_PI_D / 360.0).tan().ln()
}

/// The lat/lon bounds of a web mercator tile.
pub fn tile_to_bbox(x: u32, y: u32, z: u32) -> AABB2<PointLL> {
    let n = 2.0f64.powi(z as i32);
    let min_lon = f64::from(x) / n * 360.0 - 180.0;
    let max_lon = f64::from(x + 1) / n * 360.0 - 180.0;
    let min_lat_rad = (K_PI_D * (1.0 - 2.0 * f64::from(y + 1) / n)).sinh().atan();
    let max_lat_rad = (K_PI_D * (1.0 - 2.0 * f64::from(y) / n)).sinh().atan();
    AABB2::new(
        min_lon,
        min_lat_rad * 180.0 / K_PI_D,
        max_lon,
        max_lat_rad * 180.0 / K_PI_D,
    )
}

/// `TileProjection`.
#[derive(Debug, Clone, Copy)]
struct TileProjection {
    minx: f64,
    maxy: f64,
    width: f64,
    height: f64,
    extent: i32,
    buffer: i32,
}

impl TileProjection {
    fn new(bbox: &AABB2<PointLL>) -> Self {
        let minx = lon_to_merc_x(bbox.minx());
        let maxx = lon_to_merc_x(bbox.maxx());
        let miny = lat_to_merc_y(bbox.miny());
        let maxy = lat_to_merc_y(bbox.maxy());
        Self {
            minx,
            maxy,
            width: maxx - minx,
            height: maxy - miny,
            extent: 4096,
            buffer: 128,
        }
    }

    fn project(&self, merc: Point2d) -> Point {
        let norm_x = (merc.x() - self.minx) / self.width;
        let norm_y = (self.maxy - merc.y()) / self.height;
        Point::new(
            (norm_x * f64::from(self.extent)).round() as i32,
            (norm_y * f64::from(self.extent)).round() as i32,
        )
    }

    fn in_buffer(&self, p: Point) -> bool {
        p.x >= -self.buffer
            && p.x <= self.extent + self.buffer
            && p.y >= -self.buffer
            && p.y <= self.extent + self.buffer
    }
}

/// The point `pct_along` of the shape's length.
fn shape_point_along(shape: &[PointLL], pct_along: f64) -> PointLL {
    if shape.len() < 2 {
        return shape.first().copied().unwrap_or_default();
    }
    let total = length(shape);
    let meters_along = total * pct_along;
    let mut acc = 0.0;
    for w in shape.windows(2) {
        let dist = w[0].distance(&w[1]);
        let new_acc = acc + dist;
        if new_acc / total >= pct_along {
            let remaining = meters_along - acc;
            return w[0].point_along_segment(&w[1], remaining / dist);
        }
        acc = new_acc;
    }
    shape[shape.len() - 1]
}

/// `midgard::trim_shape(start, end, shape)`: keeps the fractions `[start, end]` of the shape.
fn trim_shape(start_pct: f32, end_pct: f32, shape: &mut Vec<PointLL>) {
    if shape.len() < 2 || (start_pct == 0.0 && end_pct == 1.0) {
        return;
    }
    let total = length(shape) as f32;
    let start_dist = start_pct * total;
    let end_dist = end_pct * total;
    let mut start_vertex: Option<PointLL> = None;
    let mut end_vertex: Option<PointLL> = None;
    let mut accumulated = 0.0f32;
    for i in 1..shape.len() {
        let seg_len = shape[i - 1].distance(&shape[i]) as f32;
        if start_vertex.is_none() && accumulated + seg_len >= start_dist {
            let pct = if seg_len > 0.0 {
                (start_dist - accumulated) / seg_len
            } else {
                0.0
            };
            start_vertex = Some(shape[i - 1].point_along_segment(&shape[i], f64::from(pct)));
        }
        if accumulated + seg_len >= end_dist {
            let pct = if seg_len > 0.0 {
                (end_dist - accumulated) / seg_len
            } else {
                0.0
            };
            end_vertex = Some(shape[i - 1].point_along_segment(&shape[i], f64::from(pct)));
            break;
        }
        accumulated += seg_len;
    }
    let mut along = 0.0f32;
    if let (Some(v), false) = (start_vertex, shape.is_empty()) {
        let mut current = 0usize;
        while current != shape.len() - 1 && along <= start_dist {
            along = (f64::from(along) + shape[current + 1].distance(&shape[current])) as f32;
            current += 1;
        }
        current = current.saturating_sub(1);
        shape[current] = v;
        shape.drain(0..current);
        along = start_dist;
    }
    if let (Some(v), false) = (end_vertex, shape.is_empty()) {
        let mut current = 0usize;
        while current != shape.len() - 1 && along <= end_dist {
            along = (f64::from(along) + shape[current + 1].distance(&shape[current])) as f32;
            current += 1;
        }
        shape[current] = v;
        shape.truncate(current + 1);
    }
}

/// Projects, generalizes and converts the shape to tile coordinates, dropping consecutive
/// duplicates. `line_leaves_bbox` is set from the last kept point only, as in the C++.
fn shape_to_mercator(
    shape: &[PointLL],
    clip: (Point, Point),
    line_leaves_bbox: &mut bool,
    generalize: f64,
    z: u32,
    projection: &TileProjection,
) -> Vec<Point> {
    let (min, max) = clip;
    let mut mercator_line: Vec<Point2d> = shape
        .iter()
        .map(|p| Point2d::new(lon_to_merc_x(p.lng()), lat_to_merc_y(p.lat())))
        .collect();
    // scale the epsilon with the generalize query parameter
    let gen_factor = PEUCKER_EPSILONS.get(z as usize).copied().unwrap_or(0.0) * generalize;
    if generalize > 0.0 && gen_factor > 0.5 {
        Polyline2::generalize_points(&mut mercator_line, gen_factor, &HashSet::new(), false);
    }
    let mut out: Vec<Point> = Vec::with_capacity(mercator_line.len());
    let mut last = Point::new(i32::MIN, i32::MIN);
    for p in mercator_line {
        let c = projection.project(p);
        // skip consecutive duplicate points (can happen after rounding)
        if c == last {
            continue;
        }
        *line_leaves_bbox = c.x < min.x || c.x > max.x || c.y < min.y || c.y > max.y;
        out.push(c);
        last = c;
    }
    out
}

/// `boost::geometry::intersection(box, linestring, multi_linestring)`: the parts of the line
/// inside the (closed) box, intersections rounded to the integer grid.
fn clip_line(line: &[Point], min: Point, max: Point) -> Vec<Vec<Point>> {
    let mut parts: Vec<Vec<Point>> = Vec::new();
    let mut current: Vec<Point> = Vec::new();
    let (xmin, ymin, xmax, ymax) = (
        f64::from(min.x),
        f64::from(min.y),
        f64::from(max.x),
        f64::from(max.y),
    );
    for w in line.windows(2) {
        let (x0, y0) = (f64::from(w[0].x), f64::from(w[0].y));
        let (dx, dy) = (f64::from(w[1].x) - x0, f64::from(w[1].y) - y0);
        // Liang-Barsky
        let mut t0 = 0.0f64;
        let mut t1 = 1.0f64;
        let mut inside = true;
        for (p, q) in [
            (-dx, x0 - xmin),
            (dx, xmax - x0),
            (-dy, y0 - ymin),
            (dy, ymax - y0),
        ] {
            if p == 0.0 {
                if q < 0.0 {
                    inside = false;
                    break;
                }
            } else {
                let r = q / p;
                if p < 0.0 {
                    if r > t1 {
                        inside = false;
                        break;
                    }
                    t0 = t0.max(r);
                } else {
                    if r < t0 {
                        inside = false;
                        break;
                    }
                    t1 = t1.min(r);
                }
            }
        }
        if !inside {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
            continue;
        }
        let at = |t: f64| {
            if t == 0.0 {
                w[0]
            } else if t == 1.0 {
                w[1]
            } else {
                Point::new((x0 + dx * t).round() as i32, (y0 + dy * t).round() as i32)
            }
        };
        let a = at(t0);
        let b = at(t1);
        if current.last() != Some(&a) {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
            current.push(a);
        }
        current.push(b);
        if t1 < 1.0 {
            parts.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    // remove degenerate lines
    parts.retain(|ls| !(ls.len() < 2 || (ls.len() == 2 && ls[0] == ls[1])));
    parts
}

type EdgeProp = fn(&DirectedEdge, &EdgeInfo<'_>) -> Value;

/// `EdgeAttributeTile`: key, controller flag and value; `None` for the live speed keys that are
/// written by their group's first entry.
struct EdgeAttr {
    key: &'static str,
    flag: &'static str,
    prop: Option<EdgeProp>,
}

macro_rules! edge_attrs {
    ($($key:literal, $flag:literal, $prop:expr;)*) => {
        &[$(EdgeAttr { key: $key, flag: $flag, prop: $prop }),*]
    };
}

fn u(v: u32) -> Value {
    Value::Uint(u64::from(v))
}

const FORWARD_EDGE_ATTRIBUTES: &[EdgeAttr] = edge_attrs![
    "speed:fwd", "edge.speed_forward", Some(|e, _| u(e.speed()));
    "deadend:fwd", "edge.deadend_forward", Some(|e, _| Value::Bool(e.deadend()));
    "lanecount:fwd", "edge.lanecount_forward", Some(|e, _| u(e.lanecount()));
    "truck_speed:fwd", "edge.truck_speed_forward", Some(|e, _| u(e.truck_speed()));
    "traffic_signal:fwd", "edge.traffic_signal_forward", Some(|e, _| Value::Bool(e.traffic_signal()));
    "stop_sign:fwd", "edge.stop_sign_forward", Some(|e, _| Value::Bool(e.stop_sign()));
    "yield_sign:fwd", "edge.yield_sign_forward", Some(|e, _| Value::Bool(e.yield_sign()));
    "access:fwd", "edge.access_forward", Some(|e, _| u(e.forwardaccess()));
    "freeflow_speed:fwd", "edge.freeflow_speed_forward", Some(|e, _| u(e.free_flow_speed()));
    "constrained_speed:fwd", "edge.freeflow_speed_forward", Some(|e, _| u(e.constrained_flow_speed()));
];

const REVERSE_EDGE_ATTRIBUTES: &[EdgeAttr] = edge_attrs![
    "speed:bwd", "edge.speed_backward", Some(|e, _| u(e.speed()));
    "deadend:bwd", "edge.deadend_backward", Some(|e, _| Value::Bool(e.deadend()));
    "lanecount:bwd", "edge.lanecount_backward", Some(|e, _| u(e.lanecount()));
    "truck_speed:bwd", "edge.truck_speed_backward", Some(|e, _| u(e.truck_speed()));
    "traffic_signal:bwd", "edge.traffic_signal_backward", Some(|e, _| Value::Bool(e.traffic_signal()));
    "stop_sign:bwd", "edge.stop_sign_backward", Some(|e, _| Value::Bool(e.stop_sign()));
    "yield_sign:bwd", "edge.yield_sign_backward", Some(|e, _| Value::Bool(e.yield_sign()));
    "access:bwd", "edge.access_backward", Some(|e, _| u(e.forwardaccess()));
    "freeflow_speed:bwd", "edge.freeflow_speed_backward", Some(|e, _| u(e.free_flow_speed()));
    "constrained_speed:bwd", "edge.freeflow_speed_backward", Some(|e, _| u(e.constrained_flow_speed()));
];

const FORWARD_LIVE_KEYS: [&str; 9] = [
    "live_speed:fwd",
    "live_speed:fwd:speed1",
    "live_speed:fwd:speed2",
    "live_speed:fwd:speed3",
    "live_speed:fwd:bp1",
    "live_speed:fwd:bp2",
    "live_speed:fwd:congestion1",
    "live_speed:fwd:congestion2",
    "live_speed:fwd:congestion3",
];
const REVERSE_LIVE_KEYS: [&str; 9] = [
    "live_speed:bwd",
    "live_speed:bwd:speed1",
    "live_speed:bwd:speed2",
    "live_speed:bwd:speed3",
    "live_speed:bwd:bp1",
    "live_speed:bwd:bp2",
    "live_speed:bwd:congestion1",
    "live_speed:bwd:congestion2",
    "live_speed:bwd:congestion3",
];
const FORWARD_LIVE_FLAG: &str = "edge.live_speed_forward";
const REVERSE_LIVE_FLAG: &str = "edge.live_speed_backward";

const SHARED_EDGE_ATTRIBUTES: &[EdgeAttr] = edge_attrs![
    "use", "edge.use", Some(|e, _| u(u32::from(e.use_type().0)));
    "tunnel", "edge.tunnel", Some(|e, _| Value::Bool(e.tunnel()));
    "bridge", "edge.bridge", Some(|e, _| Value::Bool(e.bridge()));
    "roundabout", "edge.roundabout", Some(|e, _| Value::Bool(e.roundabout()));
    "shortcut", "edge.is_shortcut", Some(|e, _| Value::Bool(e.is_shortcut()));
    "leaves_tile", "edge.leaves_tile", Some(|e, _| Value::Bool(e.leaves_tile()));
    "length", "edge.length", Some(|e, _| u(e.length()));
    "weighted_grade", "edge.weighted_grade", Some(|e, _| u(e.weighted_grade()));
    "max_up_slope", "edge.max_upward_grade", Some(|e, _| Value::Int(i64::from(e.max_up_slope())));
    "max_down_slope", "edge.max_downward_grade", Some(|e, _| Value::Int(i64::from(e.max_down_slope())));
    "curvature", "edge.curvature", Some(|e, _| u(e.curvature()));
    "toll", "edge.toll", Some(|e, _| Value::Bool(e.toll()));
    "destonly", "edge.destination_only", Some(|e, _| Value::Bool(e.destonly()));
    "destonly_hgv", "edge.destination_only_hgv", Some(|e, _| Value::Bool(e.destonly_hgv()));
    "indoor", "edge.indoor", Some(|e, _| Value::Bool(e.indoor()));
    "hov_type", "edge.hov_type", Some(|e, _| u(u32::from(e.hov_type().0)));
    "cyclelane", "edge.cycle_lane", Some(|e, _| u(u32::from(e.cyclelane().0)));
    "bike_network", "edge.bicycle_network", Some(|_, ei| u(ei.bike_network()));
    "truck_route", "edge.truck_route", Some(|e, _| Value::Bool(e.truck_route()));
    "speed_type", "edge.speed_type", Some(|e, _| u(u32::from(e.speed_type().0)));
    "country_crossing", "edge.country_crossing", Some(|e, _| Value::Bool(e.ctry_crossing()));
    "sac_scale", "edge.sac_scale", Some(|e, _| u(u32::from(e.sac_scale().0)));
    "unpaved", "edge.unpaved", Some(|e, _| Value::Bool(e.unpaved()));
    "surface", "edge.surface", Some(|e, _| u(u32::from(e.surface().0)));
    "ramp", "edge.ramp", Some(|e, _| Value::Bool(e.link()));
    "internal", "edge.internal_intersection", Some(|e, _| Value::Bool(e.internal()));
    "shoulder", "edge.shoulder", Some(|e, _| Value::Bool(e.shoulder()));
    "dismount", "edge.dismount", Some(|e, _| Value::Bool(e.dismount()));
    "use_sidepath", "edge.use_sidepath", Some(|e, _| Value::Bool(e.use_sidepath()));
    "density", "edge.density", Some(|e, _| u(e.density()));
    "sidewalk_left", "edge.sidewalk_left", Some(|e, _| Value::Bool(e.sidewalk_left()));
    "sidewalk_right", "edge.sidewalk_right", Some(|e, _| Value::Bool(e.sidewalk_right()));
    "bss_connection", "edge.bss_connection", Some(|e, _| Value::Bool(e.bss_connection()));
    "lit", "edge.lit", Some(|e, _| Value::Bool(e.lit()));
    "not_thru", "edge.not_thru", Some(|e, _| Value::Bool(e.not_thru()));
    "part_of_complex_restriction", "edge.part_of_complex_restriction", Some(|e, _| Value::Bool(e.part_of_complex_restriction()));
    "osm_id", "edge.way_id", Some(|_, ei| Value::Uint(ei.wayid()));
    "speed_limit", "edge.speed_limit", Some(|_, ei| u(ei.speed_limit()));
    "layer", "edge.layer", Some(|_, ei| Value::Int(i64::from(ei.layer().unwrap_or(0))));
];

type NodeProp = fn(&NodeInfo) -> Value;

/// `kNodeAttributes`.
const NODE_ATTRIBUTES: &[(&str, &str, NodeProp)] = &[
    ("drive_on_right", "node.drive_on_right", |n| {
        Value::Bool(n.drive_on_right())
    }),
    ("elevation", "node.elevation", |n| {
        Value::Float(n.elevation())
    }),
    ("tagged_access", "node.tagged_access", |n| {
        Value::Bool(n.tagged_access())
    }),
    ("private_access", "node.private_access", |n| {
        Value::Bool(n.private_access())
    }),
    ("cash_only_toll", "node.cash_only_toll", |n| {
        Value::Bool(n.cash_only_toll())
    }),
    ("mode_change_allowed", "node.mode_change_allowed", |n| {
        Value::Bool(n.mode_change())
    }),
    ("named_intersection", "node.named_intersection", |n| {
        Value::Bool(n.named_intersection())
    }),
    ("timezone", "node.time_zone", |n| {
        let tz = n.timezone();
        Value::String(if tz != 0 {
            baldr::datetime::get_tz_db()
                .from_index(tz as usize)
                .map_or_default(|z| z.name().to_string())
        } else {
            String::new()
        })
    }),
    ("access", "node.access", |n| {
        Value::Uint(u64::from(n.access()))
    }),
];

/// `incidentTypeToString`.
fn incident_type_to_string(t: i32) -> &'static str {
    use proto::incidents_tile::metadata::Type as T;
    match T::try_from(t) {
        Ok(T::Accident) => "accident",
        Ok(T::Congestion) => "congestion",
        Ok(T::Construction) => "construction",
        Ok(T::DisabledVehicle) => "disabled_vehicle",
        Ok(T::LaneRestriction) => "lane_restriction",
        Ok(T::MassTransit) => "mass_transit",
        Ok(T::Miscellaneous) => "miscellaneous",
        Ok(T::OtherNews) => "other_news",
        Ok(T::PlannedEvent) => "planned_event",
        Ok(T::RoadClosure) => "road_closure",
        Ok(T::RoadHazard) => "road_hazard",
        Ok(T::Weather) => "weather",
        Err(_) => "",
    }
}

/// `incidentImpactToString`.
fn incident_impact_to_string(i: i32) -> &'static str {
    use proto::incidents_tile::metadata::Impact as I;
    match I::try_from(i) {
        Ok(I::Unknown) => "unknown",
        Ok(I::Critical) => "critical",
        Ok(I::Major) => "major",
        Ok(I::Minor) => "minor",
        Ok(I::Low) => "low",
        Err(_) => "UNHANDLED_CASE",
    }
}

type IncidentProp = fn(&Metadata) -> Value;

/// `kIncidentAttributes`.
const INCIDENT_ATTRIBUTES: &[(&str, &str, IncidentProp)] = &[
    ("description", "incident.description", |m| {
        Value::String(m.description.clone())
    }),
    ("type", "incident.type", |m| {
        Value::from(incident_type_to_string(m.r#type))
    }),
    ("impact", "incident.impact", |m| {
        Value::from(incident_impact_to_string(m.impact))
    }),
    ("sub_type", "incident.sub_type", |m| {
        Value::String(m.sub_type.clone())
    }),
    (
        "sub_type_description",
        "incident.sub_type_description",
        |m| Value::String(m.sub_type_description.clone()),
    ),
    ("start_time", "incident.start_time", |m| {
        Value::Uint(m.start_time)
    }),
    ("end_time", "incident.end_time", |m| Value::Uint(m.end_time)),
    ("road_closed", "incident.road_closed", |m| {
        Value::Bool(m.road_closed)
    }),
    ("congestion_value", "incident.congestion_value", |m| {
        u(m.congestion.as_ref().map_or(0, |c| c.value))
    }),
    ("creation_time", "incident.creation_time", |m| {
        Value::Uint(m.creation_time)
    }),
    ("long_description", "incident.long_description", |m| {
        Value::String(m.long_description.clone())
    }),
    ("clear_lanes", "incident.clear_lanes", |m| {
        Value::String(m.clear_lanes.clone())
    }),
    ("num_lanes_blocked", "incident.num_lanes_blocked", |m| {
        Value::Uint(m.num_lanes_blocked)
    }),
    ("length", "incident.length", |m| u(m.length)),
    ("id", "incident.id", |m| Value::Uint(m.id)),
    ("iso_3166_1_alpha2", "incident.iso_3166_1_alpha2", |m| {
        Value::String(m.iso_3166_1_alpha2.clone())
    }),
    ("iso_3166_1_alpha3", "incident.iso_3166_1_alpha3", |m| {
        Value::String(m.iso_3166_1_alpha3.clone())
    }),
];

/// `controller(flag)`.
fn enabled(c: &AttributesController, flag: &str) -> bool {
    c.get(flag).unwrap_or(false)
}

/// The controller flag of a property name of a layer (`kEdgePropToAttributeFlag` and friends).
fn prop_flag(layer: &str, key: &str) -> Option<&'static str> {
    if layer == K_NODE_LAYER_NAME {
        if let Some(a) = NODE_ATTRIBUTES.iter().find(|a| a.0 == key) {
            return Some(a.1);
        }
        return match key {
            "iso_3166_1" => Some("admin.country_code"),
            "iso_3166_2" => Some("admin.state_code"),
            _ => None,
        };
    }
    if layer == K_INCIDENT_LAYER_NAME {
        return INCIDENT_ATTRIBUTES.iter().find(|a| a.0 == key).map(|a| a.1);
    }
    for list in [
        FORWARD_EDGE_ATTRIBUTES,
        REVERSE_EDGE_ATTRIBUTES,
        SHARED_EDGE_ATTRIBUTES,
    ] {
        if let Some(a) = list.iter().find(|a| a.key == key) {
            return Some(a.flag);
        }
    }
    if FORWARD_LIVE_KEYS.contains(&key) {
        return Some(FORWARD_LIVE_FLAG);
    }
    if REVERSE_LIVE_KEYS.contains(&key) {
        return Some(REVERSE_LIVE_FLAG);
    }
    match key {
        "edge_id:fwd" | "edge_id:bwd" => Some("edge.id"),
        _ => None,
    }
}

/// The `loki::detail` attribute tables as `(key_name, attribute_flag)` pairs, and the
/// `kEdgePropToAttributeFlag` / `kNodePropToAttributeFlag` maps.
pub mod detail {
    use std::collections::HashMap;

    use super::{
        EdgeAttr, FORWARD_EDGE_ATTRIBUTES, FORWARD_LIVE_FLAG, FORWARD_LIVE_KEYS, K_EDGE_LAYER_NAME,
        K_NODE_LAYER_NAME, NODE_ATTRIBUTES, REVERSE_EDGE_ATTRIBUTES, REVERSE_LIVE_FLAG,
        REVERSE_LIVE_KEYS, SHARED_EDGE_ATTRIBUTES, prop_flag,
    };

    pub type Attr = (&'static str, &'static str);

    fn pairs(attrs: &[EdgeAttr]) -> Vec<Attr> {
        attrs.iter().map(|a| (a.key, a.flag)).collect()
    }

    pub fn forward_edge_attributes() -> Vec<Attr> {
        pairs(FORWARD_EDGE_ATTRIBUTES)
    }

    pub fn reverse_edge_attributes() -> Vec<Attr> {
        pairs(REVERSE_EDGE_ATTRIBUTES)
    }

    pub fn shared_edge_attributes() -> Vec<Attr> {
        pairs(SHARED_EDGE_ATTRIBUTES)
    }

    pub fn forward_live_speed_attributes() -> Vec<Attr> {
        FORWARD_LIVE_KEYS
            .iter()
            .map(|k| (*k, FORWARD_LIVE_FLAG))
            .collect()
    }

    pub fn reverse_live_speed_attributes() -> Vec<Attr> {
        REVERSE_LIVE_KEYS
            .iter()
            .map(|k| (*k, REVERSE_LIVE_FLAG))
            .collect()
    }

    pub fn node_attributes() -> Vec<Attr> {
        NODE_ATTRIBUTES.iter().map(|a| (a.0, a.1)).collect()
    }

    pub fn edge_prop_to_attribute_flag() -> HashMap<&'static str, &'static str> {
        let mut keys: Vec<&'static str> = [
            forward_edge_attributes(),
            forward_live_speed_attributes(),
            reverse_edge_attributes(),
            reverse_live_speed_attributes(),
            shared_edge_attributes(),
        ]
        .concat()
        .into_iter()
        .map(|a| a.0)
        .collect();
        keys.extend(["edge_id:fwd", "edge_id:bwd"]);
        keys.into_iter()
            .filter_map(|k| prop_flag(K_EDGE_LAYER_NAME, k).map(|f| (k, f)))
            .collect()
    }

    pub fn node_prop_to_attribute_flag() -> HashMap<&'static str, &'static str> {
        let mut keys: Vec<&'static str> = node_attributes().into_iter().map(|a| a.0).collect();
        keys.extend(["iso_3166_1", "iso_3166_2"]);
        keys.into_iter()
            .filter_map(|k| prop_flag(K_NODE_LAYER_NAME, k).map(|f| (k, f)))
            .collect()
    }
}

/// `EdgesLayerBuilder` (also used for the shortcuts layer).
struct EdgesLayer {
    layer: usize,
    keys: HashMap<&'static str, u32>,
}

impl EdgesLayer {
    fn new(tile: &mut TileBuilder, name: &str, controller: &AttributesController) -> Self {
        let layer = tile.add_layer(name);
        let lb = &mut tile.layers[layer];
        let mut keys = HashMap::new();
        keys.insert("tile_level", lb.add_key_without_dup_check("tile_level"));
        keys.insert("road_class", lb.add_key_without_dup_check("road_class"));
        let init =
            |attrs: &[EdgeAttr], lb: &mut LayerBuilder, keys: &mut HashMap<&'static str, u32>| {
                for a in attrs {
                    if enabled(controller, a.flag) {
                        keys.insert(a.key, lb.add_key_without_dup_check(a.key));
                    }
                }
            };
        init(SHARED_EDGE_ATTRIBUTES, lb, &mut keys);
        init(FORWARD_EDGE_ATTRIBUTES, lb, &mut keys);
        for k in FORWARD_LIVE_KEYS {
            if enabled(controller, FORWARD_LIVE_FLAG) {
                keys.insert(k, lb.add_key_without_dup_check(k));
            }
        }
        init(REVERSE_EDGE_ATTRIBUTES, lb, &mut keys);
        for k in REVERSE_LIVE_KEYS {
            if enabled(controller, REVERSE_LIVE_FLAG) {
                keys.insert(k, lb.add_key_without_dup_check(k));
            }
        }
        // edge ids don't need all those attributes
        if enabled(controller, "edge.id") {
            keys.insert("edge_id:fwd", lb.add_key_without_dup_check("edge_id:fwd"));
            keys.insert("edge_id:bwd", lb.add_key_without_dup_check("edge_id:bwd"));
        }
        Self { layer, keys }
    }

    fn set_values(
        &self,
        lb: &mut LayerBuilder,
        f: &mut FeatureBuilder,
        attrs: &[EdgeAttr],
        controller: &AttributesController,
        edge: &DirectedEdge,
        ei: &EdgeInfo<'_>,
    ) {
        for a in attrs {
            if let (true, Some(prop)) = (enabled(controller, a.flag), a.prop) {
                f.add_property(lb, self.keys[a.key], &prop(edge, ei));
            }
        }
    }

    fn set_live(
        &self,
        lb: &mut LayerBuilder,
        f: &mut FeatureBuilder,
        keys: &[&str; 9],
        flag: &str,
        controller: &AttributesController,
        s: TrafficSpeed,
    ) {
        if !enabled(controller, flag) {
            return;
        }
        // uint8_t and 8 or 6 bit bitfields promote to int
        let values = [
            i64::from(s.get_overall_speed()),
            i64::from(s.get_speed(0).unwrap_or(0)),
            i64::from(s.get_speed(1).unwrap_or(0)),
            i64::from(s.get_speed(2).unwrap_or(0)),
            i64::from(s.breakpoint1()),
            i64::from(s.breakpoint2()),
            i64::from(s.congestion1()),
            i64::from(s.congestion2()),
            i64::from(s.congestion3()),
        ];
        for (k, v) in keys.iter().zip(values) {
            f.add_property(lb, self.keys[k], &Value::Int(v));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_feature(
        &self,
        tile: &mut TileBuilder,
        geometry: &[Point],
        forward: Option<(GraphId, &DirectedEdge, &TrafficSpeed)>,
        reverse: Option<(GraphId, &DirectedEdge, &TrafficSpeed)>,
        edge_info: &EdgeInfo<'_>,
        controller: &AttributesController,
    ) {
        let Some((edge_id, edge)) = forward.map(|f| (f.0, f.1)).or(reverse.map(|r| (r.0, r.1)))
        else {
            return;
        };
        let lb = &mut tile.layers[self.layer];
        let mut f = FeatureBuilder::typed(GeomType::Linestring);
        f.set_id(edge_id.value);
        f.add_linestring(geometry);
        f.add_property(lb, self.keys["tile_level"], &u(edge_id.level()));
        f.add_property(
            lb,
            self.keys["road_class"],
            &u(u32::from(edge.classification().0)),
        );
        self.set_values(
            lb,
            &mut f,
            SHARED_EDGE_ATTRIBUTES,
            controller,
            edge,
            edge_info,
        );
        if let Some((id, e, traffic)) = forward {
            if enabled(controller, "edge.id") {
                f.add_property(lb, self.keys["edge_id:fwd"], &u(id.id()));
            }
            self.set_values(
                lb,
                &mut f,
                FORWARD_EDGE_ATTRIBUTES,
                controller,
                e,
                edge_info,
            );
            self.set_live(
                lb,
                &mut f,
                &FORWARD_LIVE_KEYS,
                FORWARD_LIVE_FLAG,
                controller,
                *traffic,
            );
        }
        if let Some((id, e, traffic)) = reverse
            && id.is_valid()
        {
            if enabled(controller, "edge.id") {
                f.add_property(lb, self.keys["edge_id:bwd"], &u(id.id()));
            }
            self.set_values(
                lb,
                &mut f,
                REVERSE_EDGE_ATTRIBUTES,
                controller,
                e,
                edge_info,
            );
            self.set_live(
                lb,
                &mut f,
                &REVERSE_LIVE_KEYS,
                REVERSE_LIVE_FLAG,
                controller,
                *traffic,
            );
        }
        f.commit(lb);
    }
}

/// `NodesLayerBuilder`.
struct NodesLayer {
    layer: usize,
    keys: HashMap<&'static str, u32>,
}

impl NodesLayer {
    fn new(tile: &mut TileBuilder, controller: &AttributesController) -> Self {
        let layer = tile.add_layer(K_NODE_LAYER_NAME);
        let lb = &mut tile.layers[layer];
        let mut keys = HashMap::new();
        for k in ["tile_level", "node_id", "type", "traffic_signal"] {
            keys.insert(k, lb.add_key_without_dup_check(k));
        }
        for a in NODE_ATTRIBUTES {
            if enabled(controller, a.1) {
                keys.insert(a.0, lb.add_key_without_dup_check(a.0));
            }
        }
        if enabled(controller, "admin.country_code") {
            keys.insert("iso_3166_1", lb.add_key_without_dup_check("iso_3166_1"));
        }
        if enabled(controller, "admin.state_code") {
            keys.insert("iso_3166_2", lb.add_key_without_dup_check("iso_3166_2"));
        }
        Self { layer, keys }
    }

    fn add_feature(
        &self,
        tile: &mut TileBuilder,
        position: Point,
        node_id: GraphId,
        node: &NodeInfo,
        admin: (String, String),
        controller: &AttributesController,
    ) {
        let lb = &mut tile.layers[self.layer];
        let mut f = FeatureBuilder::typed(GeomType::Point);
        f.set_id(node_id.value);
        f.add_point(position);
        f.add_property(lb, self.keys["tile_level"], &u(node_id.level()));
        f.add_property(lb, self.keys["node_id"], &u(node_id.id()));
        f.add_property(lb, self.keys["type"], &u(u32::from(node.node_type().0)));
        f.add_property(
            lb,
            self.keys["traffic_signal"],
            &Value::Bool(node.traffic_signal()),
        );
        for a in NODE_ATTRIBUTES {
            if enabled(controller, a.1) {
                f.add_property(lb, self.keys[a.0], &(a.2)(node));
            }
        }
        if enabled(controller, "admin.country_code") {
            f.add_property(lb, self.keys["iso_3166_1"], &Value::String(admin.0));
        }
        if enabled(controller, "admin.state_code") {
            f.add_property(lb, self.keys["iso_3166_2"], &Value::String(admin.1));
        }
        f.commit(lb);
    }
}

/// `AccessRestrictionLayerBuilder`.
struct AccessRestrictionLayer {
    layer: usize,
    keys: [u32; 5],
}

impl AccessRestrictionLayer {
    fn new(tile: &mut TileBuilder) -> Self {
        let layer = tile.add_layer(K_ACCESS_RESTRICTION_LAYER_NAME);
        let lb = &mut tile.layers[layer];
        let keys = ["edge_id", "type", "modes", "except_destination", "value"]
            .map(|k| lb.add_key_without_dup_check(k));
        Self { layer, keys }
    }

    fn add_feature(
        &self,
        tile: &mut TileBuilder,
        geometry: &[Point],
        restrictions: [(GraphId, Vec<baldr::AccessRestriction>, usize); 2],
    ) {
        let lb = &mut tile.layers[self.layer];
        for (edge_id, list, first) in restrictions {
            let mut restriction_id = edge_id;
            restriction_id.set_id(first as u32);
            for r in list {
                let mut f = FeatureBuilder::typed(GeomType::Linestring);
                f.set_id(restriction_id.value);
                restriction_id.increment();
                f.add_linestring(geometry);
                f.add_property(lb, self.keys[0], &Value::Uint(edge_id.value));
                f.add_property(lb, self.keys[1], &u(u32::from(r.access_type().0)));
                f.add_property(lb, self.keys[2], &u(r.modes()));
                f.add_property(lb, self.keys[3], &Value::Bool(r.except_destination()));
                let t = r.access_type();
                let value = if t == AccessType::DestinationAllowed || t == AccessType::Hazmat {
                    Value::Bool(r.value() != 0)
                } else if t == AccessType::MaxHeight
                    || t == AccessType::MaxWidth
                    || t == AccessType::MaxLength
                    || t == AccessType::MaxWeight
                    || t == AccessType::MaxAxleLoad
                {
                    Value::Float(r.value() as f32 * 0.01f32)
                } else {
                    Value::Uint(r.value())
                };
                f.add_property(lb, self.keys[4], &value);
                f.commit(lb);
            }
        }
    }
}

/// `IncidentLayersBuilder`.
struct IncidentsLayer {
    layer: usize,
    keys: HashMap<&'static str, u32>,
}

impl IncidentsLayer {
    fn new(tile: &mut TileBuilder, controller: &AttributesController) -> Self {
        let layer = tile.add_layer(K_INCIDENT_LAYER_NAME);
        let lb = &mut tile.layers[layer];
        let mut keys = HashMap::new();
        for a in INCIDENT_ATTRIBUTES {
            if enabled(controller, a.1) {
                keys.insert(a.0, lb.add_key_without_dup_check(a.0));
            }
        }
        Self { layer, keys }
    }

    fn add_properties(
        &self,
        lb: &mut LayerBuilder,
        f: &mut FeatureBuilder,
        meta: &Metadata,
        controller: &AttributesController,
    ) {
        for a in INCIDENT_ATTRIBUTES {
            if enabled(controller, a.1) {
                f.add_property(lb, self.keys[a.0], &(a.2)(meta));
            }
        }
    }

    fn add_point_feature(
        &self,
        tile: &mut TileBuilder,
        meta: &Metadata,
        p: Point,
        controller: &AttributesController,
    ) {
        let lb = &mut tile.layers[self.layer];
        let mut f = FeatureBuilder::typed(GeomType::Point);
        f.add_point(p);
        self.add_properties(lb, &mut f, meta, controller);
        f.commit(lb);
    }

    fn add_line_feature(
        &self,
        tile: &mut TileBuilder,
        meta: &Metadata,
        geometry: &[Point],
        controller: &AttributesController,
    ) {
        let lb = &mut tile.layers[self.layer];
        let mut f = FeatureBuilder::typed(GeomType::Linestring);
        f.set_id(meta.id);
        f.add_linestring(geometry);
        self.add_properties(lb, &mut f, meta, controller);
        f.commit(lb);
    }
}

fn traffic_of(tile: &baldr::GraphTile, edge_id: GraphId) -> TrafficSpeed {
    tile.traffic()
        .trafficspeed(edge_id.id())
        .unwrap_or_default()
}

/// Everything `build_layers` writes into.
struct Layers {
    edges: EdgesLayer,
    shortcuts: EdgesLayer,
    nodes: NodesLayer,
    access_restrictions: AccessRestrictionLayer,
    incidents: IncidentsLayer,
}

#[allow(clippy::too_many_arguments)]
fn build_incidents_layer(
    tile: &mut TileBuilder,
    layers: &Layers,
    reader: &GraphReader,
    edge_id: GraphId,
    graph_tile: &mut Option<GraphTilePtr>,
    shape: &[PointLL],
    clip: (Point, Point),
    generalize: f64,
    z: u32,
    projection: &TileProjection,
    controller: &AttributesController,
) {
    let result = reader.get_incidents(edge_id, graph_tile);
    let Some(incidents) = result.tile.as_deref() else {
        return;
    };
    for i in result.start_index..result.end_index {
        let Some(loc) = incidents.locations.get(i) else {
            continue;
        };
        let Some(meta) = incidents.metadata.get(loc.metadata_index as usize) else {
            continue;
        };
        // maybe the incident is actually a point
        if loc.start_offset == loc.end_offset || meta.display_ll.is_some() {
            let pt = match &meta.display_ll {
                Some(d) => {
                    use proto::incidents_tile::metadata::lat_lng::{HasLat, HasLng};
                    let lng = match d.has_lng {
                        Some(HasLng::Lng(v)) => v,
                        None => 0.0,
                    };
                    let lat = match d.has_lat {
                        Some(HasLat::Lat(v)) => v,
                        None => 0.0,
                    };
                    PointLL::new(lng, lat)
                }
                None => shape_point_along(shape, f64::from(loc.start_offset)),
            };
            let c = projection.project(Point2d::new(
                lon_to_merc_x(pt.lng()),
                lat_to_merc_y(pt.lat()),
            ));
            // only render nodes that are within the tile (including buffer)
            if projection.in_buffer(c) {
                layers
                    .incidents
                    .add_point_feature(tile, meta, c, controller);
            }
            // if there really is no line, bail
            if loc.start_offset == loc.end_offset {
                return;
            }
        }
        // it's a line
        let mut trimmed = shape.to_vec();
        trim_shape(loc.start_offset, loc.end_offset, &mut trimmed);
        let mut leaves = false;
        let line = shape_to_mercator(&trimmed, clip, &mut leaves, generalize, z, projection);
        if !leaves {
            layers
                .incidents
                .add_line_feature(tile, meta, &line, controller);
            return;
        }
        for part in clip_line(&line, clip.0, clip.1) {
            layers
                .incidents
                .add_line_feature(tile, meta, &part, controller);
        }
    }
}

fn build_nodes_layer(
    tile: &mut TileBuilder,
    layers: &Layers,
    graph_tile: &GraphTilePtr,
    node_id: GraphId,
    projection: &TileProjection,
    controller: &AttributesController,
) {
    let Ok(node) = graph_tile.node(node_id.id() as usize) else {
        return;
    };
    let node_ll = node.latlng(graph_tile.header().base_ll());
    let admin = graph_tile
        .admin(node.admin_index() as usize)
        .map_or_default(|a| (a.country_iso(), a.state_iso()));
    let c = projection.project(Point2d::new(
        lon_to_merc_x(node_ll.lng()),
        lat_to_merc_y(node_ll.lat()),
    ));
    // only render nodes that are within the tile (including buffer)
    if !projection.in_buffer(c) {
        return;
    }
    layers
        .nodes
        .add_feature(tile, c, node_id, node, admin, controller);
}

#[allow(clippy::too_many_arguments)]
fn build_layers(
    reader: &GraphReader,
    tile: &mut TileBuilder,
    bounds: &AABB2<PointLL>,
    edge_ids: &[GraphId],
    min_zoom_road_class: &ZoomConfig,
    z: u32,
    generalize: f64,
    controller: &AttributesController,
) {
    let projection = TileProjection::new(bounds);
    // a clip box with a buffer for edges crossing the tile boundaries, in MVT units
    let clip = (
        Point::new(-projection.buffer, -projection.buffer),
        Point::new(
            projection.extent + projection.buffer,
            projection.extent + projection.buffer,
        ),
    );
    let layers = Layers {
        edges: EdgesLayer::new(tile, K_EDGE_LAYER_NAME, controller),
        shortcuts: EdgesLayer::new(tile, K_SHORTCUT_LAYER_NAME, controller),
        nodes: NodesLayer::new(tile, controller),
        access_restrictions: AccessRestrictionLayer::new(tile),
        incidents: IncidentsLayer::new(tile, controller),
    };

    let mut unique_nodes: HashSet<GraphId> = HashSet::with_capacity(edge_ids.len());
    let mut edge_tile: Option<GraphTilePtr> = None;
    for &edge_id in edge_ids {
        let Some(edge) = reader.directededge(edge_id, &mut edge_tile) else {
            continue;
        };
        let Some(et) = edge_tile.clone() else {
            continue;
        };
        // filter road classes by zoom
        if z < min_zoom_road_class[edge.classification().0 as usize % 8] {
            continue;
        }
        let Ok(edge_info) = et.edgeinfo(&edge) else {
            continue;
        };
        let mut shape = edge_info.shape().unwrap_or_default();
        if !edge.forward() {
            shape.reverse();
        }
        let mut line_leaves_bbox = false;
        let unclipped = shape_to_mercator(
            &shape,
            clip,
            &mut line_leaves_bbox,
            generalize,
            z,
            &projection,
        );
        // Must have at least 2 unique points to create a valid linestring
        if unclipped.len() < 2 {
            continue;
        }
        let mut opp_tile = edge_tile.clone();
        let (opp_edge_id, opp_edge) = reader.get_opposing_edge_with(edge_id, &mut opp_tile);
        let forward_traffic = traffic_of(&et, edge_id);
        let reverse_traffic = match (&opp_edge, &opp_tile) {
            (Some(_), Some(t)) => traffic_of(t, opp_edge_id),
            _ => TrafficSpeed::default(),
        };

        if forward_traffic.has_incidents() {
            build_incidents_layer(
                tile,
                &layers,
                reader,
                edge_id,
                &mut edge_tile,
                &shape,
                clip,
                generalize,
                z,
                &projection,
                controller,
            );
        }
        if opp_edge.is_some() && reverse_traffic.has_incidents() {
            build_incidents_layer(
                tile,
                &layers,
                reader,
                opp_edge_id,
                &mut opp_tile,
                &shape,
                clip,
                generalize,
                z,
                &projection,
                controller,
            );
        }

        let mut process_single_line = |tile: &mut TileBuilder, line: &[Point]| {
            let reverse = opp_edge
                .as_ref()
                .map(|oe| (opp_edge_id, &**oe, &reverse_traffic));
            if edge.is_shortcut() {
                layers.shortcuts.add_feature(
                    tile,
                    line,
                    Some((edge_id, &edge, &forward_traffic)),
                    reverse,
                    &edge_info,
                    controller,
                );
            } else {
                layers.edges.add_feature(
                    tile,
                    line,
                    Some((edge_id, &edge, &forward_traffic)),
                    reverse,
                    &edge_info,
                    controller,
                );
                let fwd = if edge.access_restriction() != 0 {
                    let (r, first) = et.get_access_restrictions_all(edge_id.id());
                    (edge_id, r.to_vec(), first)
                } else {
                    (edge_id, Vec::new(), 0)
                };
                let bwd = match (&opp_edge, &opp_tile) {
                    (Some(oe), Some(ot)) if oe.access_restriction() != 0 => {
                        let (r, first) = ot.get_access_restrictions_all(opp_edge_id.id());
                        (opp_edge_id, r.to_vec(), first)
                    }
                    _ => (opp_edge_id, Vec::new(), 0),
                };
                if !(fwd.1.is_empty() && bwd.1.is_empty()) {
                    layers
                        .access_restrictions
                        .add_feature(tile, line, [fwd, bwd]);
                }
            }
            // adding nodes only works if we have the opposing tile, skip for shortcuts
            if let (false, Some(ot), Some(oe)) = (edge.is_shortcut(), &opp_tile, &opp_edge) {
                if unique_nodes.insert(edge.endnode()) {
                    build_nodes_layer(tile, &layers, ot, edge.endnode(), &projection, controller);
                }
                if unique_nodes.insert(oe.endnode()) {
                    build_nodes_layer(tile, &layers, &et, oe.endnode(), &projection, controller);
                }
            }
        };

        if !line_leaves_bbox {
            process_single_line(tile, &unclipped);
            continue;
        }
        // intersect the line with the extended tile bbox and remove degenerate lines
        for part in clip_line(&unclipped, clip.0, clip.1) {
            process_single_line(tile, &part);
        }
    }
}

/// `filter_tile`: copies a full tile without the excluded layers and the disabled properties.
fn filter_tile(
    tile_bytes: &[u8],
    controller: &AttributesController,
    exclude_layers: &HashSet<String>,
) -> Vec<u8> {
    let Ok(full) = mvt::decode(tile_bytes) else {
        return Vec::new();
    };
    let mut filtered = TileBuilder::new();
    for layer in &full.layers {
        let name = layer.name.as_str();
        if exclude_layers.contains(name)
            && [
                K_NODE_LAYER_NAME,
                K_EDGE_LAYER_NAME,
                K_SHORTCUT_LAYER_NAME,
                K_ACCESS_RESTRICTION_LAYER_NAME,
                K_INCIDENT_LAYER_NAME,
            ]
            .contains(&name)
        {
            continue;
        }
        let li = filtered.add_layer_with(name, layer.version, layer.extent.unwrap_or(4096));
        let lb = &mut filtered.layers[li];
        // pre-compute enabled attributes, mandatory fields are not part of the controller
        let allowed: Vec<bool> = layer
            .keys
            .iter()
            .map(|k| {
                prop_flag(name, k)
                    .and_then(|flag| controller.get(flag))
                    .unwrap_or(true)
            })
            .collect();
        // property_mapper: keys and values are added on first use
        let mut key_map: HashMap<u32, u32> = HashMap::new();
        let mut value_map: HashMap<u32, u32> = HashMap::new();
        for feature in &layer.features {
            let mut f = FeatureBuilder::untyped();
            if let Some(id) = feature.id {
                f.set_id(id);
            }
            f.set_geometry(feature.r#type.unwrap_or(0), &feature.geometry);
            for pair in feature.tags.chunks(2) {
                let (Some(&k), Some(&v)) = (pair.first(), pair.get(1)) else {
                    continue;
                };
                if !allowed.get(k as usize).copied().unwrap_or(false) {
                    continue;
                }
                let nk = *key_map
                    .entry(k)
                    .or_insert_with(|| lb.add_key_without_dup_check(&layer.keys[k as usize]));
                let nv = *value_map.entry(v).or_insert_with(|| {
                    lb.add_value_without_dup_check(
                        layer
                            .values
                            .get(v as usize)
                            .map_or_default(mvt::encode_pb_value),
                    )
                });
                f.add_property_indexes(nk, nv);
            }
            f.commit(lb);
        }
    }
    filtered.serialize()
}

/// `detail::mvt_local_path`: `root/z/` then the zero padded `y * 2^z + x` in groups of three.
pub fn mvt_local_path(z: u32, x: u32, y: u32, root: &str) -> PathBuf {
    let dim: u64 = 1u64 << z;
    let max_index = dim * dim - 1;
    let mut path_width = if max_index == 0 {
        0
    } else {
        (max_index as f64).log10() as usize
    } + 1;
    let remainder = path_width % 3;
    if remainder != 0 {
        path_width += 3 - remainder;
    }
    let tile_index = u64::from(y) * dim + u64::from(x);
    let digits = format!("{tile_index:0path_width$}");
    let groups: Vec<&str> = (0..digits.len())
        .step_by(3)
        .map(|i| &digits[i..(i + 3).min(digits.len())])
        .collect();
    let mut p = PathBuf::from(root);
    p.push(z.to_string());
    for g in &groups[..groups.len() - 1] {
        p.push(g);
    }
    p.push(format!("{}.mvt", groups[groups.len() - 1]));
    p
}

/// `detail::make_temp_name`: replaces the trailing `XXXXXX` with random alphanumerics.
pub fn make_temp_name(template_name: &str) -> String {
    use std::hash::{BuildHasher, Hasher};
    const TABLE: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let Some(pos) = template_name.rfind("XXXXXX") else {
        return template_name.to_string();
    };
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    let mut seed = h.finish();
    let mut out = template_name.as_bytes().to_vec();
    for b in &mut out[pos..pos + 6] {
        // splitmix64
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        *b = TABLE[(z % TABLE.len() as u64) as usize];
    }
    String::from_utf8(out).unwrap_or_else(|_| template_name.to_string())
}

fn filter_action(action: i32) -> FilterAction {
    match proto::FilterAction::try_from(action) {
        Ok(proto::FilterAction::Include) => FilterAction::Include,
        Ok(proto::FilterAction::Exclude) => FilterAction::Exclude,
        _ => FilterAction::NoAction,
    }
}

impl LokiWorker {
    /// `render_tile`: the MVT bytes of the requested tile.
    pub fn render_tile(&mut self, api: &mut Api) -> Result<Vec<u8>, ValhallaError> {
        let options = api.options.clone().unwrap_or_default();
        let xyz = options.tile_xyz.unwrap_or_default();
        let get = |v: Option<u32>| v.unwrap_or(0);
        let z = get(xyz.has_z.map(|proto::tile::HasZ::Z(v)| v));
        let x = get(xyz.has_x.map(|proto::tile::HasX::X(v)| v));
        let y = get(xyz.has_y.map(|proto::tile::HasY::Y(v)| v));
        if z < self.min_zoom_road_class[0] {
            return Ok(TileBuilder::new().serialize());
        } else if z > self.min_zoom_road_class[7] {
            // throwing allows clients (maplibre at least) to overzoom
            return Err(ValhallaError::new(
                175,
                &self.min_zoom_road_class[7].to_string(),
            ));
        }
        let start = std::time::Instant::now();
        let result = self.render_tile_impl(&options, x, y, z);
        let result = Ok(result);
        api.info
            .get_or_insert_with(Default::default)
            .statistics
            .push(proto::Statistic {
                key: "tile.info.loki.latency_ms".to_string(),
                value: start.elapsed().as_secs_f64() * 1000.0,
                frequency: 0.0,
                r#type: proto::StatisticType::Timing as i32,
            });
        result
    }

    fn render_tile_impl(&mut self, options: &proto::Options, x: u32, y: u32, z: u32) -> Vec<u8> {
        let return_verbose = options.verbose() && self.allow_tile_verbose;
        // disables all attributes by default, but respects filters & verbose
        let get_controller = || {
            let mut controller = AttributesController::from_options(
                filter_action(options.filter_action),
                &options.filter_attributes,
                options.elevation_interval,
                true,
            );
            let only_base_props =
                options.filter_action == proto::FilterAction::NoAction as i32 && !return_verbose;
            if only_base_props {
                controller.set_all(false);
            } else if return_verbose {
                controller.set_all(true);
            }
            controller
        };
        let mut controller = get_controller();
        let exclude_layers: HashSet<String> = options
            .tile_options
            .as_ref()
            .map_or_default(|t| t.exclude_layers.iter().cloned().collect());

        // do we have it cached?
        let tile_path = mvt_local_path(z, x, y, &self.mvt_cache_dir);
        let cache_allowed = z >= self.mvt_cache_min_zoom && !self.mvt_cache_dir.is_empty();
        let mut is_cached = false;
        if cache_allowed {
            is_cached = tile_path.exists();
            if is_cached {
                let buffer = std::fs::read(&tile_path).unwrap_or_default();
                // we only have cached tiles with all attributes
                if return_verbose && exclude_layers.is_empty() {
                    return buffer;
                }
                return filter_tile(&buffer, &controller, &exclude_layers);
            }
            // if we're caching, we need the full attributes
            controller.set_all(true);
        }

        // query edges in bbox, omits opposing edges, sorted for cache friendliness
        let bounds = tile_to_bbox(x, y, z);
        self.bbox_intersection.clear();
        self.search
            .edges_in_bounds(&bounds, &mut self.bbox_intersection);
        let mut sorted_ids: Vec<GraphId> = self.bbox_intersection.iter().copied().collect();
        sorted_ids.sort_by(GraphId::cache_cmp);

        // generalize scales our default generalization
        let generalize = if options.has_generalize_case() {
            f64::from(options.generalize())
        } else {
            4.0
        };
        let mut tile = TileBuilder::new();
        build_layers(
            self.reader.as_ref(),
            &mut tile,
            &bounds,
            &sorted_ids,
            &self.min_zoom_road_class,
            z,
            generalize,
            &controller,
        );
        let tile_bytes = tile.serialize();

        if cache_allowed && !is_cached {
            // atomically create the file
            let mut tmp = tile_path.clone().into_os_string();
            tmp.push(make_temp_name("_XXXXXX.tmp"));
            let tmp = PathBuf::from(tmp);
            if let Some(parent) = tmp.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&tmp, &tile_bytes).is_err() {
                tracing::warn!("Couldnt cache tile {}", tile_path.display());
            }
            let _ = std::fs::rename(&tmp, &tile_path);
        }

        if return_verbose && exclude_layers.is_empty() {
            tile_bytes
        } else if cache_allowed || !exclude_layers.is_empty() {
            // a full tile (due to caching) for a request that wants a filtered one
            filter_tile(&tile_bytes, &get_controller(), &exclude_layers)
        } else {
            tile_bytes
        }
    }
}
