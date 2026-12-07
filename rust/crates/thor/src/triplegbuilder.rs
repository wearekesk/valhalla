//! Port of `valhalla/thor/triplegbuilder.h` and `src/thor/triplegbuilder.cc`: turns the edges of
//! a path into a `TripLeg` (nodes, edges, shape and their attributes).

use std::collections::HashMap;
use std::sync::Arc;

use baldr::attributes_controller as k;
use baldr::datetime::{self as dt, TzSysInfoCache};
use baldr::sign::SignType;
use baldr::traffic_tile::UNKNOWN_CONGESTION_VAL;
use baldr::{
    AdminInfo, AttributesController, DirectedEdge, EdgeInfo, GraphId, GraphTile, IntersectionType,
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_CONSTRAINED_FLOW_MASK, K_CURRENT_FLOW_MASK,
    K_FREE_FLOW_MASK, K_INVALID_RESTRICTION, K_MAX_LEVEL, K_NO_ELEVATION_DATA, K_NO_FLOW_MASK,
    K_PEDESTRIAN_ACCESS, K_PREDICTED_FLOW_MASK, NodeInfo, RoadClass, SignInfo, TaggedValue,
    TimeInfo, Traversability, TzConditionalEvaluator, Use,
};
use errors::ValhallaError;
use graph_reader::{GraphReader, GraphTilePtr, IncidentResult};
use midgard::constants::{
    K_DECIMETER_PER_METER, K_EPSILON, K_KM_PER_METER, K_METERS_PER_SEC_TO_KPH,
    K_MILLISECOND_PER_SEC, K_SECONDS_PER_DAY,
};
use midgard::elevation_encoding::{decode_elevation, sampling_interval};
use midgard::{AABB2, PointLL};
use proto::{LatLng, Location, Options, StreetName, TripLeg, TripSign, TripSignElement, trip_leg};
use sif::{CostFactory, DynamicCost, ModeCosting, PathEdgeLabel, TravelMode};

use crate::pathalgorithm::{
    InterruptFn, PathInfo, correlated_edges, make_time_info, std_exception,
};
use crate::triplegbuilder_utils as u;
use crate::triplegbuilder_utils::{LinguisticMap, MultimodalBuilder};

/// Arbitrary times of the week to obtain free flow / constrained speeds from `GetSpeed`.
const K_FREE_FLOW_SECONDS_OF_WEEK: u64 = 0;
const K_CONSTRAINED_SECONDS_OF_WEEK: u64 = 28800;

const K_NOT_TAGGED: u8 = 0;
const K_TUNNEL_TAG: u8 = TaggedValue::Tunnel.0;
const K_BRIDGE_TAG: u8 = TaggedValue::Bridge.0;

/// Trimming of an edge at an intermediate location.
#[derive(Debug, Clone, Copy, Default)]
pub struct EdgeTrimmingInfo {
    pub trim: bool,
    pub vertex: PointLL,
    pub distance_along: f64,
}

/// `thor::TripLegBuilder`
#[derive(Debug)]
pub struct TripLegBuilder;

fn tile_err(e: &baldr::Error) -> ValhallaError {
    std_exception(e.to_string())
}

/// `tile_gone_error_t(prefix, edgeid)`
fn tile_gone(prefix: &str, id: GraphId) -> ValhallaError {
    std_exception(format!(
        "{prefix}, tile no longer available {}",
        id.tile_base()
    ))
}

fn latlng(lng: f64, lat: f64) -> LatLng {
    LatLng {
        has_lat: Some(proto::lat_lng::HasLat::Lat(lat)),
        has_lng: Some(proto::lat_lng::HasLng::Lng(lng)),
    }
}

type AdminKey = (String, String, String, String);

fn admin_key(a: &AdminInfo) -> AdminKey {
    (
        a.country_text().to_owned(),
        a.state_text().to_owned(),
        a.country_iso().to_owned(),
        a.state_iso().to_owned(),
    )
}

/// `GetAdminIndex`
fn get_admin_index(
    admin_info: AdminInfo,
    admin_info_map: &mut HashMap<AdminKey, u32>,
    admin_info_list: &mut Vec<AdminInfo>,
) -> u32 {
    let key = admin_key(&admin_info);
    if let Some(&i) = admin_info_map.get(&key) {
        return i;
    }
    let index = admin_info_list.len() as u32;
    admin_info_list.push(admin_info);
    admin_info_map.insert(key, index);
    index
}

/// `AssignAdmins`
fn assign_admins(controller: &AttributesController, trip_path: &mut TripLeg, list: &[AdminInfo]) {
    if !controller.category_attribute_enabled(k::K_ADMIN_CATEGORY) {
        return;
    }
    trip_path.admin.reserve(list.len());
    for admin_info in list {
        let mut a = trip_leg::Admin::default();
        if controller.enabled(k::K_ADMIN_COUNTRY_CODE) {
            admin_info.country_iso().clone_into(&mut a.country_code);
        }
        if controller.enabled(k::K_ADMIN_COUNTRY_TEXT) {
            admin_info.country_text().clone_into(&mut a.country_text);
        }
        if controller.enabled(k::K_ADMIN_STATE_CODE) {
            admin_info.state_iso().clone_into(&mut a.state_code);
        }
        if controller.enabled(k::K_ADMIN_STATE_TEXT) {
            admin_info.state_text().clone_into(&mut a.state_text);
        }
        trip_path.admin.push(a);
    }
}

/// `country_code_from_edge`
fn country_code_from_edge(tile: Option<&GraphTilePtr>, de: &DirectedEdge) -> String {
    let Some(tile) = tile else {
        return String::new();
    };
    tile.node(de.endnode().id() as usize)
        .ok()
        .and_then(|n| u::admininfo(tile, n.admin_index() as usize).ok())
        .map_or_else(String::new, |a| a.country_iso().to_owned())
}

/// `GetIncidentMetadata`
fn get_incident_metadata<'a>(
    tile: &'a proto::IncidentsTile,
    location: &proto::incidents_tile::Location,
) -> Result<&'a proto::incidents_tile::Metadata, ValhallaError> {
    let metadata_index = location.metadata_index as usize;
    tile.metadata.get(metadata_index).ok_or_else(|| {
        std_exception(format!(
            "Invalid incident tile with an incident_index of {} but total incident metadata of {}",
            location.metadata_index,
            tile.metadata.len()
        ))
    })
}

/// `UpdateIncident`
fn update_incident(
    incidents_tile: &proto::IncidentsTile,
    leg: &mut TripLeg,
    location: &proto::incidents_tile::Location,
    index: u32,
    end_node_tile: Option<&GraphTilePtr>,
    de: &DirectedEdge,
) -> Result<(), ValhallaError> {
    let current_id = get_incident_metadata(incidents_tile, location)?.id;
    if let Some(found) = leg
        .incidents
        .iter_mut()
        .find(|c| c.metadata.as_ref().map_or(0, |m| m.id) == current_id)
    {
        found.end_shape_index = index;
        return Ok(());
    }
    let mut meta = get_incident_metadata(incidents_tile, location)?.clone();
    let iso2 = country_code_from_edge(end_node_tile, de);
    if !iso2.is_empty() {
        meta.iso_3166_1_alpha2.clone_from(&iso2);
    }
    let iso3 = baldr::admin::get_iso_3166_1_alpha3(&iso2);
    if !iso3.is_empty() {
        iso3.clone_into(&mut meta.iso_3166_1_alpha3);
    }
    leg.incidents.push(trip_leg::Incident {
        metadata: Some(meta),
        begin_shape_index: index,
        end_shape_index: index,
    });
    Ok(())
}

fn closure_has_begin(c: &trip_leg::Closure) -> bool {
    c.has_begin_shape_index.is_some()
}

fn closure_has_end(c: &trip_leg::Closure) -> bool {
    c.has_end_shape_index.is_some()
}

/// `fetch_or_create_closure_annotation`: the index of the closure to extend.
fn fetch_or_create_closure_annotation(leg: &mut TripLeg) -> usize {
    match leg.closures.last() {
        Some(c) if !closure_has_end(c) => leg.closures.len() - 1,
        _ => {
            leg.closures.push(trip_leg::Closure::default());
            leg.closures.len() - 1
        }
    }
}

/// A spot where the shape of an edge is cut.
struct Cut {
    percent_along: f64,
    /// meters per second
    speed: f64,
    congestion: u8,
    /// indexes into the incident tile's locations
    incidents: Vec<usize>,
    closed: bool,
}

fn shape_attributes(leg: &mut TripLeg) -> &mut trip_leg::ShapeAttributes {
    leg.shape_attributes.get_or_insert_with(Default::default)
}

/// `SetShapeAttributes`: cuts the edge shape where speeds change and where incidents start or
/// end, and sets the per shape point attributes.
#[allow(clippy::too_many_arguments)]
fn set_shape_attributes(
    controller: &AttributesController,
    tile: &GraphTile,
    end_node_tile: Option<&GraphTilePtr>,
    edge: &DirectedEdge,
    edgeinfo: &EdgeInfo<'_>,
    shape: &mut Vec<PointLL>,
    shape_begin: usize,
    leg: &mut TripLeg,
    src_pct: f64,
    tgt_pct: f64,
    edge_seconds: f64,
    cut_for_traffic: bool,
    incidents: &IncidentResult,
) -> Result<(), ValhallaError> {
    let shape_attrs = controller.category_attribute_enabled(k::K_SHAPE_ATTRIBUTES_CATEGORY);
    if !cut_for_traffic && incidents.start_index == incidents.end_index && !shape_attrs {
        return Ok(());
    }
    if leg.shape_attributes.is_none() && shape_attrs {
        leg.shape_attributes = Some(trip_leg::ShapeAttributes::default());
    }

    let mut cuts: Vec<Cut> = Vec::new();
    let speed = (f64::from(edge.length()) * (tgt_pct - src_pct)) / edge_seconds;
    if cut_for_traffic {
        let ts = tile.trafficspeed(edge);
        let closed = |i| ts.closed_subsegment(i).unwrap_or(false);
        if ts.breakpoint1() > 0 {
            cuts.push(Cut {
                percent_along: f64::from(ts.breakpoint1()) / 255.0,
                speed,
                congestion: ts.congestion1() as u8,
                incidents: Vec::new(),
                closed: closed(0),
            });
            if ts.breakpoint2() > 0 {
                cuts.push(Cut {
                    percent_along: f64::from(ts.breakpoint2()) / 255.0,
                    speed,
                    congestion: ts.congestion2() as u8,
                    incidents: Vec::new(),
                    closed: closed(1),
                });
                if ts.breakpoint2() < 255 {
                    cuts.push(Cut {
                        percent_along: 1.0,
                        speed,
                        congestion: ts.congestion3() as u8,
                        incidents: Vec::new(),
                        closed: closed(2),
                    });
                }
            }
        }
    }

    if cuts.last().is_none_or(|c| c.percent_along < tgt_pct) {
        cuts.push(Cut {
            percent_along: tgt_pct,
            speed,
            congestion: UNKNOWN_CONGESTION_VAL,
            incidents: Vec::new(),
            closed: false,
        });
    }

    // sort the starts and ends of the incidents along this edge
    if let Some(itile) = incidents.tile.as_ref() {
        for loc_index in incidents.start_index..incidents.end_index {
            let Some(incident) = itile.locations.get(loc_index) else {
                return Err(std_exception(format!(
                    "invalid incident_location_index: {loc_index} vs {}",
                    itile.locations.len()
                )));
            };
            if f64::from(incident.start_offset) > tgt_pct
                || f64::from(incident.end_offset) < src_pct
            {
                continue;
            }
            for offset in [
                f64::from(incident.start_offset).max(src_pct),
                f64::from(incident.end_offset).min(tgt_pct),
            ] {
                if offset == src_pct {
                    update_incident(
                        itile,
                        leg,
                        incident,
                        shape_begin as u32,
                        end_node_tile,
                        edge,
                    )?;
                    continue;
                }
                let pos = cuts.partition_point(|c| c.percent_along < offset);
                if pos < cuts.len() && cuts[pos].percent_along == offset {
                    cuts[pos].incidents.push(loc_index);
                } else {
                    let (s, c, cl) = if pos == cuts.len() {
                        (speed, UNKNOWN_CONGESTION_VAL, false)
                    } else {
                        (cuts[pos].speed, cuts[pos].congestion, cuts[pos].closed)
                    };
                    cuts.insert(
                        pos,
                        Cut {
                            percent_along: offset,
                            speed: s,
                            congestion: c,
                            incidents: vec![loc_index],
                            closed: cl,
                        },
                    );
                }
            }
        }
    }

    // the first cut to the right of where we start on this edge
    let mut distance_total_pct = src_pct;
    let mut cut_itr = cuts
        .iter()
        .position(|s| distance_total_pct <= s.percent_along)
        .unwrap_or(cuts.len() - 1);

    let reserve = shape.len() + cuts.len();
    if let Some(sa) = leg.shape_attributes.as_mut() {
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_TIME) {
            sa.time.reserve(reserve);
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_LENGTH) {
            sa.length.reserve(reserve);
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_SPEED)
            || controller.enabled(k::K_SHAPE_ATTRIBUTES_CONGESTION)
        {
            sa.speed.reserve(reserve);
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_SPEED_LIMIT) {
            sa.speed_limit.reserve(reserve);
        }
    }

    let length = f64::from(edge.length());
    let mut i = shape_begin + 1;
    while i < shape.len() {
        let mut distance = shape[i].distance(&shape[i - 1]);
        let distance_pct = distance / length;
        let mut next_total = distance_total_pct + distance_pct;
        let mut shift = 0usize;
        if next_total > cuts[cut_itr].percent_along && cut_itr + 1 != cuts.len() {
            let coef = (cuts[cut_itr].percent_along - distance_total_pct)
                / (next_total - distance_total_pct);
            let point = shape[i - 1].point_along_segment(&shape[i], coef);
            shape.insert(i, point);
            next_total = cuts[cut_itr].percent_along;
            distance *= coef;
            shift = 1;
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_CLOSURE) {
            if cuts[cut_itr].closed {
                let c = fetch_or_create_closure_annotation(leg);
                if !closure_has_begin(&leg.closures[c]) {
                    leg.closures[c].has_begin_shape_index = Some(
                        trip_leg::closure::HasBeginShapeIndex::BeginShapeIndex((i - 1) as u32),
                    );
                }
            } else if let Some(c) = leg.closures.last_mut()
                && !closure_has_end(c)
            {
                c.has_end_shape_index = Some(trip_leg::closure::HasEndShapeIndex::EndShapeIndex(
                    (i - 1) as u32,
                ));
            }
        }
        distance_total_pct = next_total;
        let mut time = distance / cuts[cut_itr].speed;
        if time.is_nan() {
            time = 0.0;
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_TIME) {
            shape_attributes(leg)
                .time
                .push(((time * K_MILLISECOND_PER_SEC) + 0.5) as u32);
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_LENGTH) {
            shape_attributes(leg)
                .length
                .push(((distance * K_DECIMETER_PER_METER) + 0.5) as u32);
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_CONGESTION) {
            shape_attributes(leg)
                .congestion
                .push(u32::from(cuts[cut_itr].congestion));
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_SPEED) {
            let mut decimeters_sec = (distance * K_DECIMETER_PER_METER / time) + 0.5;
            if decimeters_sec.is_nan() || time == 0.0 {
                decimeters_sec = 0.0;
            }
            shape_attributes(leg).speed.push(decimeters_sec as u32);
        }
        if controller.enabled(k::K_SHAPE_ATTRIBUTES_SPEED_LIMIT) {
            shape_attributes(leg)
                .speed_limit
                .push(edgeinfo.speed_limit());
        }
        if (shift != 0 || i == shape.len() - 1)
            && !cuts[cut_itr].incidents.is_empty()
            && let Some(itile) = incidents.tile.as_ref()
        {
            for &loc in &cuts[cut_itr].incidents {
                update_incident(
                    itile,
                    leg,
                    &itile.locations[loc],
                    i as u32,
                    end_node_tile,
                    edge,
                )?;
            }
        }
        cut_itr += shift;
        i += 1;
    }
    Ok(())
}

/// `SetBoundingBox`
fn set_bounding_box(trip_path: &mut TripLeg, shape: &[PointLL]) {
    let bbox = AABB2::from_pts(shape);
    trip_path.bbox = Some(proto::BoundingBox {
        min_ll: Some(latlng(bbox.minx(), bbox.miny())),
        max_ll: Some(latlng(bbox.maxx(), bbox.maxy())),
    });
}

/// `RemovePathEdges`: keeps only the candidate edge `edge_id`.
fn remove_path_edges(location: &mut Location, edge_id: GraphId) -> Result<(), ValhallaError> {
    let edges = &mut location
        .correlation
        .get_or_insert_with(Default::default)
        .edges;
    let pos = edges
        .iter()
        .position(|e| e.graph_id == edge_id.value)
        .ok_or_else(|| std_exception("Could not find matching edge candidate"))?;
    if edges.len() > 1 {
        edges.swap(0, pos);
        edges.truncate(1);
    }
    Ok(())
}

/// `CopyLocations`: copies the locations into the leg with only the path's candidate edges.
fn copy_locations(
    trip_path: &mut TripLeg,
    origin: &Location,
    intermediates: &[Location],
    dest: &Location,
    path: &[PathInfo],
) -> Result<(), ValhallaError> {
    let mut o = origin.clone();
    remove_path_edges(&mut o, path[0].edgeid)?;
    trip_path.location.push(o);
    let mut last_shape_index: Option<u32> = None;
    for intermediate in intermediates {
        let mut l = intermediate.clone();
        let lsi = l.correlation.as_ref().map_or(0, |c| c.leg_shape_index);
        if last_shape_index.is_some_and(|last| lsi <= last) {
            return Err(std_exception(
                "leg_shape_index not set for intermediate location",
            ));
        }
        last_shape_index = Some(lsi);
        let edge = path
            .get(lsi as usize)
            .ok_or_else(|| std_exception("leg_shape_index not set for intermediate location"))?
            .edgeid;
        remove_path_edges(&mut l, edge)?;
        trip_path.location.push(l);
    }
    let mut d = dest.clone();
    remove_path_edges(&mut d, path[path.len() - 1].edgeid)?;
    trip_path.location.push(d);
    Ok(())
}

/// `SetHeadings`
fn set_headings(
    trip_edge: &mut trip_leg::Edge,
    controller: &AttributesController,
    edge: &DirectedEdge,
    shape: &[PointLL],
    begin_index: u32,
) {
    let begin = controller.enabled(k::K_EDGE_BEGIN_HEADING);
    let end = controller.enabled(k::K_EDGE_END_HEADING);
    if begin || end {
        let offset = f64::from(baldr::get_offset_for_heading(
            edge.classification(),
            edge.use_type(),
        ));
        let last = (shape.len() as u32).wrapping_sub(1);
        if begin {
            trip_edge.begin_heading =
                PointLL::heading_along_polyline_range(shape, offset, begin_index, last).round()
                    as u32;
        }
        if end {
            trip_edge.end_heading =
                PointLL::heading_at_end_of_polyline_range(shape, offset, begin_index, last).round()
                    as u32;
        }
    }
}

/// `AddLandmarks`
fn add_landmarks(
    edgeinfo: &EdgeInfo<'_>,
    trip_edge: &mut trip_leg::Edge,
    controller: &AttributesController,
    edge: &DirectedEdge,
    shape: &[PointLL],
    begin_index: u32,
) -> Result<(), ValhallaError> {
    if !controller.enabled(k::K_EDGE_LANDMARKS) {
        return Ok(());
    }
    let tags = edgeinfo.get_tags().map_err(|e| tile_err(&e))?;
    for (_, value) in tags.iter().filter(|(t, _)| *t == TaggedValue::Landmark) {
        let lan = baldr::Landmark::from_bytes(value).map_err(|e| std_exception(e.to_string()))?;
        let landmark_point = PointLL::new(lan.lng, lan.lat);
        let closest =
            landmark_point.closest_point_with(shape, begin_index as i32, f64::INFINITY, 0.0);
        let closest_idx = closest.2;
        let mut distance_along_edge = 0.0f64;
        let mut idx = begin_index as i32 + 1;
        while idx <= closest_idx {
            distance_along_edge += shape[idx as usize].distance(&shape[idx as usize - 1]);
            idx += 1;
        }
        distance_along_edge += shape[closest_idx as usize].distance(&closest.0);
        distance_along_edge = distance_along_edge.min(f64::from(edge.length()));
        let ci = closest_idx as usize;
        let is_right = if closest_idx == shape.len() as i32 - 1 {
            landmark_point.is_left(&shape[ci - 1], &shape[ci]) < 0.0
        } else {
            landmark_point.is_left(&shape[ci], &shape[ci + 1]) < 0.0
        };
        trip_edge.landmarks.push(proto::RouteLandmark {
            name: lan.name.clone(),
            r#type: lan.type_ as i32,
            lat_lng: Some(latlng(lan.lng, lan.lat)),
            distance: distance_along_edge,
            right: is_right,
        });
    }
    Ok(())
}

/// Language tag and pronunciation of a name or sign from the linguistic map.
fn linguistic_attributes(
    linguistics: &LinguisticMap,
    index: u8,
) -> (Option<i32>, Option<proto::Pronunciation>) {
    let Some((lang, alphabet, pronunciation)) = linguistics.get(&index) else {
        return (None, None);
    };
    let tag = (*lang != baldr::Language::None.0).then(|| u::language_tag(*lang));
    let pron = (*alphabet != baldr::PronunciationAlphabet::None.0).then(|| proto::Pronunciation {
        alphabet: u::pronunciation_alphabet(*alphabet),
        value: String::from_utf8_lossy(pronunciation).into_owned(),
    });
    (tag, pron)
}

/// `PopulateSignElement`
fn populate_sign_element(
    sign_index: u32,
    sign: &SignInfo,
    linguistics: &LinguisticMap,
) -> TripSignElement {
    let mut e = TripSignElement {
        text: sign.text().to_owned(),
        is_route_number: sign.is_route_num(),
        ..Default::default()
    };
    if let Ok(index) = u8::try_from(sign_index) {
        let (tag, pron) = linguistic_attributes(linguistics, index);
        if let Some(tag) = tag {
            e.language_tag = tag;
        }
        e.pronunciation = pron;
    }
    e
}

/// `AddSignInfo`
fn add_sign_info(
    controller: &AttributesController,
    edge_signs: &[SignInfo],
    linguistics: &LinguisticMap,
    trip_sign: &mut TripSign,
) {
    for (sign_index, sign) in edge_signs.iter().enumerate() {
        let (key, list) = match sign.type_() {
            SignType::ExitNumber => (k::K_EDGE_SIGN_EXIT_NUMBER, &mut trip_sign.exit_numbers),
            SignType::ExitBranch => (k::K_EDGE_SIGN_EXIT_BRANCH, &mut trip_sign.exit_onto_streets),
            SignType::ExitToward => (
                k::K_EDGE_SIGN_EXIT_TOWARD,
                &mut trip_sign.exit_toward_locations,
            ),
            SignType::ExitName => (k::K_EDGE_SIGN_EXIT_NAME, &mut trip_sign.exit_names),
            SignType::GuideBranch => (
                k::K_EDGE_SIGN_GUIDE_BRANCH,
                &mut trip_sign.guide_onto_streets,
            ),
            SignType::GuideToward => (
                k::K_EDGE_SIGN_GUIDE_TOWARD,
                &mut trip_sign.guide_toward_locations,
            ),
            SignType::GuidanceViewJunction => (
                k::K_EDGE_SIGN_GUIDANCE_VIEW_JUNCTION,
                &mut trip_sign.guidance_view_junctions,
            ),
            SignType::GuidanceViewSignboard => (
                k::K_EDGE_SIGN_GUIDANCE_VIEW_SIGNBOARD,
                &mut trip_sign.guidance_view_signboards,
            ),
            _ => continue,
        };
        if controller.enabled(key) {
            list.push(populate_sign_element(sign_index as u32, sign, linguistics));
        }
    }
}

/// `FilterUnneededStreetNumbers`: drops route numbers while more than one name is left.
fn filter_unneeded_street_numbers(names_and_types: &mut Vec<(String, bool, u8)>) {
    if names_and_types.len() < 2 {
        return;
    }
    let mut i = 0;
    while i < names_and_types.len() {
        if names_and_types[i].1 && names_and_types.len() > 1 {
            names_and_types.remove(i);
        } else {
            i += 1;
        }
    }
}

/// `SetElevation`
fn set_elevation(
    trip_edge: &mut trip_leg::Edge,
    start_pct: f64,
    end_pct: f64,
    start_node: &NodeInfo,
    edge: &DirectedEdge,
    tile: &GraphTile,
    reader: &GraphReader,
) -> Result<(), ValhallaError> {
    let h1 = start_node.elevation();
    let edgeinfo = tile.edgeinfo(edge).map_err(|e| tile_err(&e))?;
    let (encoded, interval) = edgeinfo.encoded_elevation(edge.length());
    let mut h2 = h1;
    if let Some(end_tile) = reader.get_graph_tile(edge.endnode())
        && let Ok(n) = end_tile.node(edge.endnode().id() as usize)
    {
        h2 = n.elevation();
    }
    let elevation = decode_elevation(&encoded, h1, h2, edge.forward());
    let find_elevation = |d: f64| -> f32 {
        let index = (d / interval) as u32 as usize;
        if index >= elevation.len().wrapping_sub(1) {
            return elevation.last().copied().unwrap_or(0.0);
        }
        let pct = (d / interval) - index as f64;
        ((f64::from(elevation[index]) * (1.0 - pct)) + (f64::from(elevation[index + 1]) * pct))
            as f32
    };

    if ((0.0 < start_pct && start_pct < 1.0) || (0.0 < end_pct && end_pct < 1.0))
        && start_pct != end_pct
    {
        let length = f64::from(edge.length());
        let partial_length = length * (end_pct - start_pct);
        let new_interval = sampling_interval(partial_length);
        trip_edge.elevation_sampling_interval = new_interval as f32;
        let mut d = length * start_pct;
        let end_distance = length * end_pct;
        while d < end_distance + f64::from(K_EPSILON) {
            trip_edge.elevation.push(find_elevation(d));
            d += new_interval;
        }
        if trip_edge.elevation.len() as i32 - 1 != (partial_length / new_interval) as i32 {
            tracing::error!("TRIMMED elevation is wrong size");
        }
    } else {
        trip_edge.elevation_sampling_interval = interval as f32;
        trip_edge.elevation.extend_from_slice(&elevation);
    }
    Ok(())
}

/// `ProcessNonTaggedValue` / `ProcessTunnelBridgeTaggedValue`
fn street_name(
    linguistics: &LinguisticMap,
    name_and_type: &(String, bool, u8),
    index: u8,
) -> StreetName {
    let (tag, pron) = linguistic_attributes(linguistics, index);
    StreetName {
        value: name_and_type.0.clone(),
        is_route_number: name_and_type.1,
        pronunciation: pron,
        language_tag: tag.unwrap_or(0),
    }
}

/// Traversability of an edge for an access mask.
fn access_traversability(edge: &DirectedEdge, access: u16) -> Traversability {
    let fwd = edge.forwardaccess() & u32::from(access) != 0;
    let rev = edge.reverseaccess() & u32::from(access) != 0;
    match (fwd, rev) {
        (true, true) => Traversability::Both,
        (true, false) => Traversability::Forward,
        (false, true) => Traversability::Backward,
        (false, false) => Traversability::None,
    }
}

/// `AddTripIntersectingEdge`
#[allow(clippy::too_many_arguments)]
fn add_trip_intersecting_edge(
    controller: &AttributesController,
    tile: &GraphTile,
    directededge: &DirectedEdge,
    prev_de: Option<&DirectedEdge>,
    local_edge_index: u32,
    nodeinfo: &NodeInfo,
    trip_node: &mut trip_leg::Node,
    intersecting_de: &DirectedEdge,
    intersecting_idx: u32,
    blind_instructions: bool,
) -> Result<(), ValhallaError> {
    let mut ie = trip_leg::IntersectingEdge::default();
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_BEGIN_HEADING) {
        ie.begin_heading = nodeinfo.heading(local_edge_index);
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_WALKABILITY) {
        ie.walkability =
            u::traversability(access_traversability(intersecting_de, K_PEDESTRIAN_ACCESS));
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_CYCLABILITY) {
        ie.cyclability =
            u::traversability(access_traversability(intersecting_de, K_BICYCLE_ACCESS));
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_DRIVEABILITY) {
        ie.driveability = u::traversability(nodeinfo.local_driveability(local_edge_index));
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_FROM_EDGE_NAME_CONSISTENCY) {
        ie.prev_name_consistency = prev_de.is_some_and(|p| p.name_consistency_at(local_edge_index));
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_TO_EDGE_NAME_CONSISTENCY) {
        ie.curr_name_consistency = directededge.name_consistency_at(local_edge_index);
    }
    if controller.enabled(k::K_EDGE_NAMES) {
        let edgeinfo = tile.edgeinfo(intersecting_de).map_err(|e| tile_err(&e))?;
        let mut names_and_types = edgeinfo
            .get_names_and_types(true)
            .map_err(|e| tile_err(&e))?;
        if blind_instructions {
            filter_unneeded_street_numbers(&mut names_and_types);
        }
        ie.name.reserve(names_and_types.len());
        let linguistics = edgeinfo.get_linguistic_map().map_err(|e| tile_err(&e))?;
        for (name_index, nt) in names_and_types.iter().enumerate() {
            if nt.2 == K_NOT_TAGGED {
                ie.name
                    .push(street_name(&linguistics, nt, name_index as u8));
            } else {
                tracing::trace!("skipped tagged value= {}", nt.2);
            }
        }
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_USE) {
        ie.r#use = u::trip_leg_use(intersecting_de.use_type());
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_ROAD_CLASS) {
        ie.road_class = u::road_class(intersecting_de.classification());
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_LANE_COUNT) {
        ie.lane_count = intersecting_de.lanecount();
    }
    if controller.enabled(k::K_NODE_INTERSECTING_EDGE_SIGN_INFO) && intersecting_de.sign() {
        let mut linguistics = LinguisticMap::new();
        let edge_signs = u::get_signs(tile, intersecting_idx, &mut linguistics, false)?;
        if !edge_signs.is_empty() {
            let sign = ie.sign.get_or_insert_with(Default::default);
            add_sign_info(controller, &edge_signs, &linguistics, sign);
        }
    }
    trip_node.intersecting_edge.push(ie);
    Ok(())
}

/// `AddIntersectingEdges`: the edges at the node that are not on the path.
#[allow(clippy::too_many_arguments)]
fn add_intersecting_edges(
    controller: &AttributesController,
    start_tile: &GraphTilePtr,
    node: &NodeInfo,
    directededge: &DirectedEdge,
    prev_de: Option<&DirectedEdge>,
    prior_opp_local_index: u32,
    reader: &GraphReader,
    trip_node: &mut trip_leg::Node,
    blind_instructions: bool,
) -> Result<(), ValhallaError> {
    trip_node
        .intersecting_edge
        .reserve(node.local_edge_count() as usize);
    let first = node.edge_index();
    for idx1 in 0..node.edge_count() {
        let ie = &start_tile.directed_edges()[(first + idx1) as usize];
        if ie.is_shortcut()
            || ie.localedgeidx() == prior_opp_local_index
            || ie.localedgeidx() == directededge.localedgeidx()
            || (directededge.is_shortcut() && (directededge.shortcut() & ie.superseded()) != 0)
            || ie.use_type() == Use::Construction
        {
            continue;
        }
        add_trip_intersecting_edge(
            controller,
            start_tile,
            directededge,
            prev_de,
            ie.localedgeidx(),
            node,
            trip_node,
            ie,
            first + idx1,
            blind_instructions,
        )?;
    }

    if node.transition_count() > 0 {
        let transitions = start_tile
            .node_transitions(node)
            .map_err(|e| tile_err(&e))?;
        for trans in transitions {
            let endnode = trans.endnode();
            let Some(endtile) = reader.get_graph_tile(endnode) else {
                continue;
            };
            let ni2 = *endtile
                .node(endnode.id() as usize)
                .map_err(|e| tile_err(&e))?;
            let first2 = ni2.edge_index();
            for idx2 in 0..ni2.edge_count() {
                let ie2 = &endtile.directed_edges()[(first2 + idx2) as usize];
                if ie2.is_shortcut()
                    || ie2.localedgeidx() == prior_opp_local_index
                    || ie2.localedgeidx() == directededge.localedgeidx()
                    || ie2.use_type() == Use::Construction
                {
                    continue;
                }
                add_trip_intersecting_edge(
                    controller,
                    &endtile,
                    directededge,
                    prev_de,
                    ie2.localedgeidx(),
                    &ni2,
                    trip_node,
                    ie2,
                    first2 + idx2,
                    blind_instructions,
                )?;
            }
        }
    }
    Ok(())
}

/// `AddTripEdge`
#[allow(clippy::too_many_arguments)]
fn add_trip_edge(
    controller: &AttributesController,
    edge: GraphId,
    path_info: &PathInfo,
    block_id: u32,
    mode: TravelMode,
    travel_type: u8,
    costing: &dyn DynamicCost,
    directededge: &DirectedEdge,
    drive_on_right: bool,
    graphtile: &GraphTile,
    time_info: &TimeInfo,
    start_node_idx: u32,
    has_junction_name: bool,
    start_tile: Option<&GraphTile>,
    blind_instructions: bool,
    edgeinfo: &EdgeInfo<'_>,
    levels: &(Vec<(f32, f32)>, u32),
) -> Result<trip_leg::Edge, ValhallaError> {
    let idx = edge.id();
    let mut te = trip_leg::Edge::default();

    if controller.enabled(k::K_EDGE_NAMES) {
        let mut names_and_types = edgeinfo
            .get_names_and_types(true)
            .map_err(|e| tile_err(&e))?;
        if blind_instructions {
            filter_unneeded_street_numbers(&mut names_and_types);
        }
        te.name.reserve(names_and_types.len());
        let linguistics = edgeinfo.get_linguistic_map().map_err(|e| tile_err(&e))?;
        for (name_index, nt) in names_and_types.iter().enumerate() {
            match nt.2 {
                K_NOT_TAGGED => te
                    .name
                    .push(street_name(&linguistics, nt, name_index as u8)),
                K_TUNNEL_TAG | K_BRIDGE_TAG => {
                    te.tunnel_name
                        .push(street_name(&linguistics, nt, name_index as u8));
                }
                other => tracing::trace!("skipped tagged value= {other}"),
            }
        }
    }

    if controller.enabled(k::K_EDGE_TAGGED_VALUES) {
        let tags = edgeinfo.get_tags().map_err(|e| tile_err(&e))?;
        te.tagged_value.reserve(tags.len());
        for (t, v) in tags {
            te.tagged_value.push(proto::TaggedValue {
                value: v,
                r#type: i32::from(t.0),
            });
        }
    }

    if directededge.sign() {
        let mut linguistics = LinguisticMap::new();
        let edge_signs = u::get_signs(graphtile, idx, &mut linguistics, false)?;
        if !edge_signs.is_empty() {
            let sign = te.sign.get_or_insert_with(Default::default);
            add_sign_info(controller, &edge_signs, &linguistics, sign);
        }
    }

    if has_junction_name && let Some(start_tile) = start_tile {
        let mut linguistics = LinguisticMap::new();
        let node_signs = u::get_signs(start_tile, start_node_idx, &mut linguistics, true)?;
        if !node_signs.is_empty() {
            let trip_sign = te.sign.get_or_insert_with(Default::default);
            for (sign_index, sign) in node_signs.iter().enumerate() {
                if sign.type_() == SignType::JunctionName
                    && controller.enabled(k::K_EDGE_SIGN_JUNCTION_NAME)
                {
                    trip_sign.junction_names.push(populate_sign_element(
                        sign_index as u32,
                        sign,
                        &linguistics,
                    ));
                }
            }
        }
    }

    if directededge.turnlanes() {
        let lanes = u::turnlanes(graphtile, idx);
        te.turn_lanes.reserve(lanes.len());
        for tl in lanes {
            te.turn_lanes.push(proto::TurnLane {
                directions_mask: u32::from(tl),
                ..Default::default()
            });
        }
    }

    if controller.enabled(k::K_EDGE_ROAD_CLASS) {
        te.road_class = u::road_class(directededge.classification());
    }

    if controller.enabled(k::K_EDGE_SPEED) {
        let length = directededge.length() as f32;
        let speed = if mode == TravelMode::PublicTransit {
            f64::from(length / path_info.elapsed_cost.secs) * K_METERS_PER_SEC_TO_KPH
        } else {
            let mut flow_sources = 0u8;
            let secs = costing
                .edge_cost_at(directededge, edge, graphtile, time_info, &mut flow_sources)
                .secs;
            f64::from(length / secs) * K_METERS_PER_SEC_TO_KPH
        };
        te.speed = speed as f32;
    }

    if controller.enabled(k::K_EDGE_SPEED_TYPE) {
        te.speed_type = u::speed_type(directededge.speed_type());
    }

    let faded_on = controller.enabled(k::K_EDGE_SPEEDS_FADED);
    let non_faded_on = controller.enabled(k::K_EDGE_SPEEDS_NON_FADED);
    if faded_on || non_faded_on {
        let get_speed = |flow_mask: u8, faded: bool, second_of_week: u64| -> Option<u32> {
            let mut flow_mask = flow_mask;
            let mut second_of_week = second_of_week;
            let mut flow_sources = 0u8;
            let mut seconds_from_now = 0u64;
            let initial_flow_mask = flow_mask;
            if faded {
                seconds_from_now = time_info.seconds_from_now;
                if initial_flow_mask == K_CURRENT_FLOW_MASK {
                    flow_mask = costing.base().flow_mask();
                }
                flow_mask |= K_CURRENT_FLOW_MASK;
            } else if initial_flow_mask == K_CURRENT_FLOW_MASK {
                second_of_week = 0;
            }
            if initial_flow_mask == K_CONSTRAINED_FLOW_MASK {
                second_of_week = K_CONSTRAINED_SECONDS_OF_WEEK;
            } else if initial_flow_mask == K_FREE_FLOW_MASK {
                second_of_week = K_FREE_FLOW_SECONDS_OF_WEEK;
            }
            let speed = graphtile.get_speed(
                directededge,
                flow_mask,
                second_of_week,
                false,
                Some(&mut flow_sources),
                seconds_from_now,
            );
            ((flow_sources & initial_flow_mask) != 0
                || initial_flow_mask == 0
                || (faded && seconds_from_now == 0))
                .then_some(speed)
        };
        let make_speeds = |faded: bool| -> trip_leg::Speeds {
            let mut s = trip_leg::Speeds::default();
            let sow = time_info.second_of_week;
            if let Some(v) = get_speed(K_CURRENT_FLOW_MASK, faded, sow) {
                s.current_flow = v as f32;
            }
            if let Some(v) = get_speed(K_PREDICTED_FLOW_MASK, faded, sow)
                && directededge.has_predicted_speed()
            {
                s.predicted_flow = v as f32;
            }
            if let Some(v) = get_speed(K_CONSTRAINED_FLOW_MASK, faded, sow)
                && directededge.constrained_flow_speed() > 0
            {
                s.constrained_flow = v as f32;
            }
            if let Some(v) = get_speed(K_FREE_FLOW_MASK, faded, sow)
                && directededge.free_flow_speed() > 0
            {
                s.free_flow = v as f32;
            }
            if let Some(v) = get_speed(K_NO_FLOW_MASK, faded, sow) {
                s.no_flow = v as f32;
            }
            s
        };
        if time_info.valid && faded_on && graphtile.trafficspeed(directededge).speed_valid() {
            te.has_speeds_faded = Some(trip_leg::edge::HasSpeedsFaded::SpeedsFaded(make_speeds(
                true,
            )));
        }
        if non_faded_on {
            te.has_speeds_non_faded = Some(trip_leg::edge::HasSpeedsNonFaded::SpeedsNonFaded(
                make_speeds(false),
            ));
        }
    }

    if controller.enabled(k::K_EDGE_COUNTRY_CROSSING) {
        te.country_crossing = directededge.ctry_crossing();
    }
    if controller.enabled(k::K_EDGE_FORWARD) {
        te.forward = directededge.forward();
    }
    if controller.enabled(k::K_EDGE_TRAFFIC_SIGNAL) {
        te.traffic_signal = directededge.traffic_signal();
    }
    if controller.enabled(k::K_EDGE_HOV_TYPE) {
        te.hov_type = u::hov_type(directededge.hov_type());
    }
    if controller.enabled(k::K_EDGE_LEVELS) {
        te.level_precision = levels.1.max(1);
        for level in &levels.0 {
            te.levels.push(trip_leg::edge::Level {
                start: level.0,
                end: level.1,
            });
        }
    }

    let access: u16 = if mode == TravelMode::Bicycle {
        K_BICYCLE_ACCESS
    } else if mode == TravelMode::Drive {
        K_AUTO_ACCESS
    } else if mode == TravelMode::Pedestrian || mode == TravelMode::PublicTransit {
        K_PEDESTRIAN_ACCESS
    } else {
        0
    };
    if controller.enabled(k::K_EDGE_TRAVERSABILITY) {
        let t = access_traversability(directededge, access);
        let t = if directededge.forward() {
            t
        } else {
            match t {
                Traversability::Forward => Traversability::Backward,
                Traversability::Backward => Traversability::Forward,
                other => other,
            }
        };
        te.traversability = u::traversability(t);
    }

    if directededge.access_restriction() != 0
        && path_info.restriction_index != K_INVALID_RESTRICTION
        && let Some(r) = graphtile.get_access_restriction_at_index(
            edge.id(),
            costing.access_mode(),
            path_info.restriction_index as usize,
        )
    {
        te.restriction = Some(trip_leg::Restriction {
            r#type: u32::from(r.access_type().0),
        });
    }
    te.has_time_restrictions = path_info.restriction_index != K_INVALID_RESTRICTION;

    if controller.enabled(k::K_EDGE_USE) {
        te.r#use = u::trip_leg_use(directededge.use_type());
    }
    if directededge.toll() && controller.enabled(k::K_EDGE_TOLL) {
        te.toll = true;
    }
    if directededge.unpaved() && controller.enabled(k::K_EDGE_UNPAVED) {
        te.unpaved = true;
    }
    if directededge.tunnel() && controller.enabled(k::K_EDGE_TUNNEL) {
        te.tunnel = true;
    }
    if directededge.bridge() && controller.enabled(k::K_EDGE_BRIDGE) {
        te.bridge = true;
    }
    if directededge.roundabout() && controller.enabled(k::K_EDGE_ROUNDABOUT) {
        te.roundabout = true;
    }
    if directededge.internal() && controller.enabled(k::K_EDGE_INTERNAL_INTERSECTION) {
        te.internal_intersection = true;
    }
    if controller.enabled(k::K_EDGE_DRIVE_ON_RIGHT) {
        te.drive_on_left = !drive_on_right;
    }
    if controller.enabled(k::K_EDGE_SURFACE) {
        te.surface = u::surface(directededge.surface());
    }
    if controller.enabled(k::K_EDGE_CURVATURE) {
        te.curvature = directededge.curvature();
    }
    if directededge.destonly() && controller.enabled(k::K_EDGE_DESTINATION_ONLY) {
        te.destination_only = true;
    }
    if directededge.indoor() && controller.enabled(k::K_EDGE_INDOOR) {
        te.indoor = true;
    }

    if mode == TravelMode::Bicycle {
        if directededge.dismount() || directededge.use_type() == Use::Steps {
            if controller.enabled(k::K_EDGE_TRAVEL_MODE) {
                te.travel_mode = proto::TravelMode::KPedestrian as i32;
            }
            if controller.enabled(k::K_EDGE_PEDESTRIAN_TYPE) {
                te.pedestrian_type = proto::PedestrianType::KFoot as i32;
            }
        } else {
            if controller.enabled(k::K_EDGE_TRAVEL_MODE) {
                te.travel_mode = proto::TravelMode::KBicycle as i32;
            }
            if controller.enabled(k::K_EDGE_BICYCLE_TYPE) {
                te.bicycle_type = u::bicycle_type(travel_type);
            }
        }
    } else if mode == TravelMode::Drive {
        if controller.enabled(k::K_EDGE_TRAVEL_MODE) {
            te.travel_mode = proto::TravelMode::KDrive as i32;
        }
        if controller.enabled(k::K_EDGE_VEHICLE_TYPE) {
            te.vehicle_type = u::vehicle_type(travel_type);
        }
    } else if mode == TravelMode::Pedestrian {
        if controller.enabled(k::K_EDGE_TRAVEL_MODE) {
            te.travel_mode = proto::TravelMode::KPedestrian as i32;
        }
        if controller.enabled(k::K_EDGE_PEDESTRIAN_TYPE) {
            te.pedestrian_type = u::pedestrian_type(travel_type);
        }
    } else if mode == TravelMode::PublicTransit && controller.enabled(k::K_EDGE_TRAVEL_MODE) {
        te.travel_mode = proto::TravelMode::KTransit as i32;
    }

    if controller.enabled(k::K_EDGE_ID) {
        te.id = edge.value;
    }
    if controller.enabled(k::K_EDGE_WAY_ID) {
        te.way_id = edgeinfo.wayid();
    }

    let begin_osm = controller.enabled(k::K_EDGE_BEGIN_OSM_NODE_ID);
    let end_osm = controller.enabled(k::K_EDGE_END_OSM_NODE_ID);
    if begin_osm || end_osm {
        let osm_ids = edgeinfo.osm_node_ids().map_err(|e| tile_err(&e))?;
        if let (Some(&front), Some(&back)) = (osm_ids.first(), osm_ids.last()) {
            let forward = directededge.forward();
            if begin_osm {
                te.has_begin_osm_node_id = Some(trip_leg::edge::HasBeginOsmNodeId::BeginOsmNodeId(
                    if forward { front } else { back },
                ));
            }
            if end_osm {
                te.has_end_osm_node_id =
                    Some(trip_leg::edge::HasEndOsmNodeId::EndOsmNodeId(if forward {
                        back
                    } else {
                        front
                    }));
            }
        }
    }

    if controller.enabled(k::K_EDGE_WEIGHTED_GRADE) {
        te.weighted_grade = (directededge.weighted_grade() as f32 - 6.0) / 0.6;
    }
    let has_elevation = graphtile.header().has_elevation();
    if controller.enabled(k::K_EDGE_MAX_UPWARD_GRADE) {
        te.max_upward_grade = if has_elevation {
            directededge.max_up_slope()
        } else {
            K_NO_ELEVATION_DATA as i32
        };
    }
    if controller.enabled(k::K_EDGE_MAX_DOWNWARD_GRADE) {
        te.max_downward_grade = if has_elevation {
            directededge.max_down_slope()
        } else {
            K_NO_ELEVATION_DATA as i32
        };
    }
    if controller.enabled(k::K_EDGE_MEAN_ELEVATION) {
        te.mean_elevation = edgeinfo.mean_elevation() as i32;
    }
    if controller.enabled(k::K_EDGE_LANE_COUNT) {
        te.lane_count = directededge.lanecount();
    }
    if directededge.laneconnectivity() && controller.enabled(k::K_EDGE_LANE_CONNECTIVITY) {
        let lcs = u::get_lane_connectivity(graphtile, idx);
        te.lane_connectivity.reserve(lcs.len());
        for l in lcs {
            te.lane_connectivity.push(trip_leg::LaneConnectivity {
                from_way_id: l.from(),
                to_lanes: l.to_lanes(),
                from_lanes: l.from_lanes(),
            });
        }
    }
    if directededge.cyclelane() != baldr::CycleLane::None
        && controller.enabled(k::K_EDGE_CYCLE_LANE)
    {
        te.cycle_lane = u::cycle_lane(directededge.cyclelane());
    }
    if controller.enabled(k::K_EDGE_BICYCLE_NETWORK) {
        te.bicycle_network = directededge.bike_network();
    }
    if controller.enabled(k::K_EDGE_SAC_SCALE) {
        te.sac_scale = u::sac_scale(directededge.sac_scale());
    }
    if controller.enabled(k::K_EDGE_SHOULDER) {
        te.shoulder = directededge.shoulder();
    }
    if controller.enabled(k::K_EDGE_SIDEWALK) {
        if directededge.sidewalk_left() && directededge.sidewalk_right() {
            te.sidewalk = trip_leg::Sidewalk::KBothSides as i32;
        } else if directededge.sidewalk_left() {
            te.sidewalk = trip_leg::Sidewalk::KLeft as i32;
        } else if directededge.sidewalk_right() {
            te.sidewalk = trip_leg::Sidewalk::KRight as i32;
        }
    }
    if controller.enabled(k::K_EDGE_DENSITY) {
        te.density = directededge.density();
    }
    if controller.enabled(k::K_EDGE_IS_URBAN) {
        te.is_urban = directededge.density() > 8;
    }
    if controller.enabled(k::K_EDGE_SPEED_LIMIT) {
        te.speed_limit = edgeinfo.speed_limit();
    }
    if controller.enabled(k::K_EDGE_CONDITIONAL_SPEED_LIMITS) {
        let limits = edgeinfo
            .conditional_speed_limits()
            .map_err(|e| tile_err(&e))?;
        te.conditional_speed_limits.reserve(limits.len());
        for limit in limits {
            let td = baldr::TimeDomain::from_value(limit.time_domain_value());
            let day_dow_type = if td.type_() == 0 {
                trip_leg::time_domain::DayDowType::KDayOfMonth
            } else {
                trip_leg::time_domain::DayDowType::KNthDayOfWeek
            };
            te.conditional_speed_limits
                .push(trip_leg::ConditionalSpeedLimit {
                    speed_limit: limit.speed(),
                    condition: Some(trip_leg::TimeDomain {
                        day_dow_type: day_dow_type as i32,
                        dow_mask: u32::from(td.dow()),
                        begin_hrs: u32::from(td.begin_hrs()),
                        begin_mins: u32::from(td.begin_mins()),
                        begin_month: u32::from(td.begin_month()),
                        begin_day_dow: u32::from(td.begin_day_dow()),
                        begin_week: u32::from(td.begin_week()),
                        end_hrs: u32::from(td.end_hrs()),
                        end_mins: u32::from(td.end_mins()),
                        end_month: u32::from(td.end_month()),
                        end_day_dow: u32::from(td.end_day_dow()),
                        end_week: u32::from(td.end_week()),
                    }),
                });
        }
    }
    if controller.enabled(k::K_EDGE_DEFAULT_SPEED) {
        te.default_speed = directededge.speed() as f32;
    }
    if controller.enabled(k::K_EDGE_TRUCK_SPEED) {
        te.truck_speed = directededge.truck_speed() as f32;
    }
    if directededge.truck_route() && controller.enabled(k::K_EDGE_TRUCK_ROUTE) {
        te.truck_route = true;
    }

    // transit information
    if path_info.trip_id != 0
        && (directededge.use_type() == Use::Rail || directededge.use_type() == Use::Bus)
    {
        let info = te.transit_route_info.get_or_insert_with(Default::default);
        if controller.enabled(k::K_EDGE_TRANSIT_ROUTE_INFO_BLOCK_ID) {
            info.block_id = block_id;
        }
        if controller.enabled(k::K_EDGE_TRANSIT_ROUTE_INFO_TRIP_ID) {
            info.trip_id = path_info.trip_id;
        }
        let departure = u::get_transit_departure(
            graphtile,
            directededge.lineid(),
            path_info.trip_id,
            (time_info.second_of_week % u64::from(K_SECONDS_PER_DAY)) as u32,
        );
        if let Some(d) = departure {
            if controller.enabled(k::K_EDGE_TRANSIT_ROUTE_INFO_HEADSIGN)
                && d.dep.headsign_offset() != 0
            {
                info.headsign = u::get_name(graphtile, d.dep.headsign_offset())?;
            }
            if let Some(route) = u::get_transit_route(graphtile, d.dep.routeindex())? {
                if controller.enabled(k::K_EDGE_TRANSIT_TYPE) {
                    te.transit_type = u::transit_type(route.route_type());
                }
                let name = |enabled: &str, offset: u32| -> Result<Option<String>, ValhallaError> {
                    if controller.enabled(enabled) && offset != 0 {
                        u::get_name(graphtile, offset).map(Some)
                    } else {
                        Ok(None)
                    }
                };
                if let Some(s) = name(
                    k::K_EDGE_TRANSIT_ROUTE_INFO_ONESTOP_ID,
                    route.one_stop_offset(),
                )? {
                    info.onestop_id = s;
                }
                if let Some(s) = name(
                    k::K_EDGE_TRANSIT_ROUTE_INFO_SHORT_NAME,
                    route.short_name_offset(),
                )? {
                    info.short_name = s;
                }
                if let Some(s) = name(
                    k::K_EDGE_TRANSIT_ROUTE_INFO_LONG_NAME,
                    route.long_name_offset(),
                )? {
                    info.long_name = s;
                }
                if controller.enabled(k::K_EDGE_TRANSIT_ROUTE_INFO_COLOR) {
                    info.color = route.route_color();
                }
                if controller.enabled(k::K_EDGE_TRANSIT_ROUTE_INFO_TEXT_COLOR) {
                    info.text_color = route.route_text_color();
                }
                if let Some(s) = name(
                    k::K_EDGE_TRANSIT_ROUTE_INFO_DESCRIPTION,
                    route.desc_offset(),
                )? {
                    info.description = s;
                }
                if let Some(s) = name(
                    k::K_EDGE_TRANSIT_ROUTE_INFO_OPERATOR_ONESTOP_ID,
                    route.op_by_onestop_id_offset(),
                )? {
                    info.operator_onestop_id = s;
                }
                if let Some(s) = name(
                    k::K_EDGE_TRANSIT_ROUTE_INFO_OPERATOR_NAME,
                    route.op_by_name_offset(),
                )? {
                    info.operator_name = s;
                }
                if let Some(s) = name(
                    k::K_EDGE_TRANSIT_ROUTE_INFO_OPERATOR_URL,
                    route.op_by_website_offset(),
                )? {
                    info.operator_url = s;
                }
            }
        }
    }

    Ok(te)
}

fn cost(seconds: f64, cost: f64) -> trip_leg::Cost {
    trip_leg::Cost { seconds, cost }
}

/// `AccumulateRecostingInfoForward`: costs of the leg under each of the request's recostings.
fn accumulate_recosting_info_forward(
    options: &Options,
    src_pct: f32,
    tgt_pct: f32,
    time_info: &TimeInfo,
    invariant: bool,
    reader: &GraphReader,
    leg: &mut TripLeg,
) -> Result<(), ValhallaError> {
    if leg.node.is_empty() {
        return Ok(());
    }
    let edge_ids: Vec<GraphId> = leg
        .node
        .iter()
        .map(|n| {
            n.edge
                .as_ref()
                .map_or(GraphId::default(), |e| GraphId::from_value(e.id))
        })
        .collect();
    let factory = CostFactory::new(Arc::new(TzConditionalEvaluator));
    for recosting in &options.recostings {
        let costing = factory
            .create(recosting)
            .map_err(|e| std_exception(e.to_string()))?;
        let nodes = &mut leg.node;
        nodes[0].recosts.push(trip_leg::PathCost {
            elapsed_cost: Some(cost(0.0, 0.0)),
            transition_cost: None,
        });
        let mut in_idx = 0usize;
        let mut out_idx = 0usize;
        let result = {
            let mut edge_cb = || {
                let id = edge_ids.get(in_idx).copied().unwrap_or_default();
                in_idx += 1;
                id
            };
            let mut label_cb = |label: &PathEdgeLabel| {
                if let Some(rc) = nodes[out_idx].recosts.last_mut() {
                    rc.transition_cost = Some(cost(
                        f64::from(label.transition_cost().secs),
                        f64::from(label.transition_cost().cost),
                    ));
                }
                out_idx += 1;
                if let Some(n) = nodes.get_mut(out_idx) {
                    n.recosts.push(trip_leg::PathCost {
                        elapsed_cost: Some(cost(
                            f64::from(label.cost().secs),
                            f64::from(label.cost().cost),
                        )),
                        transition_cost: None,
                    });
                }
            };
            let forward = |ti: &TimeInfo, offset: f32, tz: i32| ti.forward(offset, tz, None);
            sif::recost::recost_forward(
                reader,
                costing.as_ref(),
                &mut edge_cb,
                &mut label_cb,
                src_pct,
                tgt_pct,
                time_info,
                &forward,
                invariant,
                false,
            )
        };
        if result.is_ok() {
            if let Some(rc) = nodes.get_mut(out_idx).and_then(|n| n.recosts.last_mut()) {
                rc.transition_cost = Some(cost(0.0, 0.0));
            }
        } else {
            {
                // couldnt be recosted (difference in access for example): fill it with nulls
                let should_have = nodes[0].recosts.len();
                for node in nodes.iter_mut() {
                    if node.recosts.len() == should_have {
                        node.recosts.pop();
                    }
                    node.recosts.push(trip_leg::PathCost::default());
                }
            }
        }
    }
    Ok(())
}

/// `is_multi_level`
fn is_multi_level(levels: &[(f32, f32)]) -> bool {
    if levels.len() == 1 {
        levels[0].0 != levels[0].1
    } else {
        !levels.is_empty()
    }
}

/// The level of a location's search filter, if it has one.
fn search_filter_level(location: &Location) -> Option<f32> {
    location.search_filter.as_ref().and_then(|f| {
        f.has_level
            .map(|proto::search_filter::HasLevel::Level(l)| l)
    })
}

fn path_cost(
    elapsed: Option<trip_leg::Cost>,
    transition: Option<trip_leg::Cost>,
) -> trip_leg::PathCost {
    trip_leg::PathCost {
        elapsed_cost: elapsed,
        transition_cost: transition,
    }
}

impl TripLegBuilder {
    /// `TripLegBuilder::Build`: forms the trip leg of `path` between `origin` and `dest`.
    /// `intermediates` are the through/via locations of the leg (their `leg_shape_index` holds
    /// the index of their edge in `path`); `edge_trimming` trims edges at those locations.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        options: &Options,
        controller: &AttributesController,
        reader: &GraphReader,
        mode_costing: &ModeCosting,
        path: &[PathInfo],
        origin: &mut Location,
        dest: &mut Location,
        trip_path: &mut TripLeg,
        algorithms: &[String],
        interrupt: Option<&InterruptFn>,
        edge_trimming: &HashMap<usize, (EdgeTrimmingInfo, EdgeTrimmingInfo)>,
        intermediates: &[Location],
    ) -> Result<(), ValhallaError> {
        if let Some(interrupt) = interrupt {
            interrupt()?;
        }
        if path.is_empty() {
            return Err(std_exception(
                "TripLegBuilder::Build called with an empty path",
            ));
        }

        trip_path.algorithms = algorithms.to_vec();

        copy_locations(trip_path, origin, intermediates, dest, path)?;
        let dest_loc_index = trip_path.location.len() - 1;

        let mut tz_cache = TzSysInfoCache::default();
        let forward_time_info = make_time_info(origin, reader);

        let invariant = options.date_time_type == proto::options::DateTimeType::Invariant as i32;
        let arrive_by = options.date_time_type == proto::options::DateTimeType::ArriveBy as i32;

        let mut travel_types = [0u8; 4];
        for (i, tt) in travel_types.iter_mut().enumerate() {
            *tt = mode_costing[i].as_ref().map_or(0, |c| c.travel_type());
        }

        // start node is the end node of the opposing edge of the first path edge
        let mut begin_tile: Option<GraphTilePtr> = None;
        let opp_edge = reader
            .get_opposing_edge(path[0].edgeid, &mut begin_tile)
            .ok_or_else(|| tile_gone("TripLegBuilder::Build failed", path[0].edgeid))?;
        let mut startnode = opp_edge.endnode();

        // partial edge at the start and side of street
        let mut start_pct = 0.0f32;
        let mut start_sos = 0i32;
        let mut start_vrt = PointLL::default();
        for e in correlated_edges(origin) {
            if e.graph_id == path[0].edgeid.value {
                start_pct = e.percent_along as f32;
                start_sos = e.side_of_street;
                start_vrt = crate::pathalgorithm::path_edge_ll(e);
                break;
            }
        }
        {
            let tp_orig = &mut trip_path.location[0];
            tp_orig
                .correlation
                .get_or_insert_with(Default::default)
                .projected_ll = Some(latlng(start_vrt.lng(), start_vrt.lat()));
            if start_sos != proto::location::SideOfStreet::KNone as i32 {
                tp_orig.side_of_street = u::side_of_street(start_sos);
            }
        }

        // partial edge at the end
        let last_edge = path[path.len() - 1].edgeid;
        let mut end_pct = 1.0f32;
        let mut end_sos = 0i32;
        let mut end_vrt = PointLL::default();
        for e in correlated_edges(dest) {
            if e.graph_id == last_edge.value {
                end_pct = e.percent_along as f32;
                end_sos = e.side_of_street;
                end_vrt = crate::pathalgorithm::path_edge_ll(e);
                break;
            }
        }
        {
            let tp_dest = &mut trip_path.location[dest_loc_index];
            tp_dest
                .correlation
                .get_or_insert_with(Default::default)
                .projected_ll = Some(latlng(end_vrt.lng(), end_vrt.lat()));
            if end_sos != proto::location::SideOfStreet::KNone as i32 {
                tp_dest.side_of_street = u::side_of_street(end_sos);
            }
        }

        let mut admin_info_map: HashMap<AdminKey, u32> = HashMap::new();
        let mut admin_info_list: Vec<AdminInfo> = Vec::new();

        let mut prior_opp_local_index: u32 = u32::MAX;
        let mut trip_shape: Vec<PointLL> = Vec::new();
        let mut osmchangeset: u64 = 0;
        let mut prev_de: Option<DirectedEdge> = None;
        let mut graphtile: Option<GraphTilePtr> = None;
        let mut multimodal_builder = MultimodalBuilder::default();

        trip_path.node.reserve(path.len() + 1);

        let mut prev_level = K_MAX_LEVEL;
        // index of the next intermediate location in trip_path.location
        let mut intermediate_itr = 1usize;
        let mut total_distance = 0.0f64;
        let mut has_toll = false;
        let mut has_ferry = false;
        let mut has_highway = false;
        let origin_level = search_filter_level(origin);
        let dest_level = search_filter_level(dest);

        for (edge_index, edge_itr) in path.iter().enumerate() {
            let edge = edge_itr.edgeid;
            if !reader.get_graph_tile_reuse(edge, &mut graphtile) {
                return Err(tile_gone("TripLegBuilder::Build failed", edge));
            }
            let gt: GraphTilePtr = graphtile.clone().expect("tile held");
            let directededge: &DirectedEdge = gt
                .directededge(edge.id() as usize)
                .map_err(|e| tile_err(&e))?;
            let mode = edge_itr.mode;
            let travel_type = travel_types[mode.0 as usize];
            let costing = mode_costing[mode.0 as usize].as_ref().ok_or_else(|| {
                std_exception("TripLegBuilder::Build: no costing for travel mode")
            })?;

            let is_first_edge = edge_index == 0;
            let is_last_edge = edge_index == path.len() - 1;

            if edge_itr.is_disconnected {
                let mut opp_tile = graphtile.clone();
                if let Some(opp) = reader.get_opposing_edge_of(directededge, &mut opp_tile) {
                    startnode = opp.endnode();
                }
            }

            if directededge.toll() {
                has_toll = true;
            }
            if directededge.use_type() == Use::Ferry {
                has_ferry = true;
            }
            if directededge.classification() == RoadClass::Motorway {
                has_highway = true;
            }

            let mut start_tile_opt = graphtile.clone();
            if !reader.get_graph_tile_reuse(startnode, &mut start_tile_opt) {
                return Err(tile_gone("TripLegBuilder::Build failed", startnode));
            }
            let start_tile = start_tile_opt.expect("tile held");
            let node: NodeInfo = *start_tile
                .node(startnode.id() as usize)
                .map_err(|e| tile_err(&e))?;

            if osmchangeset == 0 && controller.enabled(k::K_OSM_CHANGESET) {
                osmchangeset = start_tile.header().dataset_id();
            }

            let seconds_offset = if is_first_edge || invariant {
                0.0f32
            } else {
                path[edge_index - 1].elapsed_cost.secs
            };
            let time_info = forward_time_info.forward(
                seconds_offset,
                node.timezone() as i32,
                Some(&mut tz_cache),
            );

            let mut trip_node = trip_leg::Node::default();

            if controller.enabled(k::K_NODE_TYPE) {
                trip_node.r#type = u::node_type(node.node_type())?;
            }
            if controller.enabled(k::K_NODE_TRAFFIC_SIGNAL) && node.traffic_signal() {
                trip_node.traffic_signal = true;
            }
            if node.intersection() == IntersectionType::Fork && controller.enabled(k::K_NODE_FORK) {
                trip_node.fork = true;
            }
            if controller.enabled(k::K_NODE_ELAPSED_TIME) {
                let elapsed = if is_first_edge {
                    cost(0.0, 0.0)
                } else {
                    let prev = &path[edge_index - 1].elapsed_cost;
                    cost(f64::from(prev.secs), f64::from(prev.cost))
                };
                trip_node
                    .cost
                    .get_or_insert_with(Default::default)
                    .elapsed_cost = Some(elapsed);
            }
            if controller.enabled(k::K_NODE_ADMIN_INDEX) {
                trip_node.admin_index = get_admin_index(
                    u::admininfo(&start_tile, node.admin_index() as usize)?,
                    &mut admin_info_map,
                    &mut admin_info_list,
                );
            }
            if controller.enabled(k::K_NODE_TIME_ZONE)
                && let Some(tz) = dt::get_tz_db().from_index(node.timezone() as usize)
            {
                tz.name().clone_into(&mut trip_node.time_zone);
            }
            if controller.enabled(k::K_NODE_TRANSITION_TIME) {
                trip_node
                    .cost
                    .get_or_insert_with(Default::default)
                    .transition_cost = Some(cost(
                    f64::from(edge_itr.transition_cost.secs),
                    f64::from(edge_itr.transition_cost.cost),
                ));
            }
            // transit lines store the line id in place of the stop impact
            if controller.enabled(k::K_NODE_STOP_IMPACT)
                && !is_first_edge
                && !edge_itr.is_disconnected
                && !directededge.is_transit_line()
            {
                trip_node.has_stop_impact = Some(trip_leg::node::HasStopImpact::StopImpact(
                    directededge.stopimpact(prior_opp_local_index),
                ));
            }

            multimodal_builder.build(
                origin,
                &time_info,
                &mut trip_node,
                edge_itr.trip_id,
                &node,
                startnode,
                directededge,
                edge,
                &start_tile,
                &gt,
                mode_costing,
                controller,
                reader,
            )?;

            let include_first_point = is_first_edge || edge_itr.is_disconnected;
            let begin_index: u32 = if include_first_point {
                trip_shape.len() as u32
            } else {
                (trip_shape.len() as u32).wrapping_sub(1)
            };
            let edgeinfo = gt.edgeinfo(directededge).map_err(|e| tile_err(&e))?;
            let levels = edgeinfo.levels().map_err(|e| tile_err(&e))?;
            let blind =
                travel_type == sif::PedestrianType::Blind.0 && mode == TravelMode::Pedestrian;
            let mut trip_edge = add_trip_edge(
                controller,
                edge,
                edge_itr,
                multimodal_builder.block_id,
                mode,
                travel_type,
                costing.as_ref(),
                directededge,
                node.drive_on_right(),
                &gt,
                &time_info,
                startnode.id(),
                node.named_intersection(),
                Some(&start_tile),
                blind,
                &edgeinfo,
                &levels,
            )?;

            let mut trim_start_pct = if is_first_edge { start_pct } else { 0.0 };
            let mut trim_end_pct = if is_last_edge { end_pct } else { 1.0 };

            let edge_shape = || -> Result<Vec<PointLL>, ValhallaError> {
                let mut s = edgeinfo.shape().map_err(|e| std_exception(e.to_string()))?;
                if !directededge.forward() {
                    s.reverse();
                }
                Ok(s)
            };
            let skip = usize::from(!include_first_point);
            let trimming = if edge_trimming.is_empty() {
                None
            } else {
                edge_trimming.get(&edge_index)
            };
            if let Some((edge_begin_info, edge_end_info)) = trimming {
                let mut shape = edge_shape()?;
                let mut begin_trim_dist = 0.0f64;
                let mut end_trim_dist = 1.0f64;
                let mut begin_trim_vrt = shape.first().copied().unwrap_or_default();
                let mut end_trim_vrt = shape.last().copied().unwrap_or_default();
                if edge_begin_info.trim {
                    begin_trim_dist = edge_begin_info.distance_along;
                    begin_trim_vrt = edge_begin_info.vertex;
                } else if is_first_edge {
                    begin_trim_dist = f64::from(start_pct);
                    begin_trim_vrt = start_vrt;
                }
                if edge_end_info.trim {
                    end_trim_dist = edge_end_info.distance_along;
                    end_trim_vrt = edge_end_info.vertex;
                } else if is_last_edge {
                    end_trim_dist = f64::from(end_pct);
                    end_trim_vrt = end_vrt;
                }
                trim_start_pct = begin_trim_dist as f32;
                trim_end_pct = end_trim_dist as f32;
                let edge_length = directededge.length() as f32;
                midgard::util::trim_shape(
                    (begin_trim_dist * f64::from(edge_length)) as f32,
                    begin_trim_vrt,
                    (end_trim_dist * f64::from(edge_length)) as f32,
                    end_trim_vrt,
                    &mut shape,
                );
                trip_shape.extend(shape.into_iter().skip(skip));
            } else if is_first_edge || is_last_edge {
                let mut shape = edge_shape()?;
                let total = directededge.length() as f32;
                if is_first_edge && is_last_edge {
                    midgard::util::trim_shape(
                        start_pct * total,
                        start_vrt,
                        end_pct * total,
                        end_vrt,
                        &mut shape,
                    );
                } else if is_first_edge {
                    let back = shape.last().copied().unwrap_or_default();
                    midgard::util::trim_shape(
                        start_pct * total,
                        start_vrt,
                        total,
                        back,
                        &mut shape,
                    );
                } else {
                    let front = shape.first().copied().unwrap_or_default();
                    midgard::util::trim_shape(0.0, front, end_pct * total, end_vrt, &mut shape);
                }
                trip_shape.extend(shape.into_iter().skip(skip));
            } else {
                trip_shape.extend(edge_shape()?.into_iter().skip(skip));
            }

            // level changes: single level edges, or multi level first/last edges
            let multilevel = is_multi_level(&levels.0);
            if ((is_first_edge || is_last_edge) && multilevel)
                || (levels.0.len() == 1 && levels.0[0].0 == levels.0[0].1)
            {
                let mut lvl = K_MAX_LEVEL;
                if !multilevel {
                    lvl = levels.0[0].0;
                } else if (is_first_edge && origin_level.is_some())
                    || (is_last_edge && dest_level.is_some())
                {
                    // protobuf reads an unset level as 0
                    lvl = if is_first_edge {
                        origin_level.unwrap_or(0.0)
                    } else {
                        dest_level.unwrap_or(0.0)
                    };
                }
                if lvl != K_MAX_LEVEL
                    && !(is_last_edge && multilevel && !is_first_edge)
                    && (lvl - prev_level).abs() >= f32::EPSILON
                {
                    trip_path.level_changes.push(proto::LevelChange {
                        level: lvl,
                        shape_index: begin_index,
                        precision: levels.1.max(1),
                    });
                    prev_level = lvl;
                }
                if is_last_edge
                    && multilevel
                    && let Some(dl) = dest_level
                {
                    trip_path.level_changes.push(proto::LevelChange {
                        level: dl,
                        shape_index: (trip_shape.len() as u32).wrapping_sub(1),
                        precision: levels.1.max(1),
                    });
                }
            }

            trip_edge.source_along_edge = trim_start_pct;
            trip_edge.target_along_edge = trim_end_pct;

            let previous_total_distance = total_distance;
            total_distance +=
                f64::from(directededge.length() as f32 * (trim_end_pct - trim_start_pct));

            if intermediate_itr < trip_path.location.len()
                && trip_path.location[intermediate_itr]
                    .correlation
                    .as_ref()
                    .map_or(0, |c| c.leg_shape_index) as usize
                    == edge_index
            {
                let corr = trip_path.location[intermediate_itr]
                    .correlation
                    .get_or_insert_with(Default::default);
                corr.leg_shape_index = (trip_shape.len() as u32).wrapping_sub(1);
                corr.distance_from_leg_origin = total_distance;
                // for arrive_by, intermediate locations at nodes belong to the end of the
                // previous edge
                if trimming.is_none() && arrive_by {
                    corr.leg_shape_index = begin_index;
                    corr.distance_from_leg_origin = previous_total_distance;
                }
                intermediate_itr += 1;
            }

            if controller.enabled(k::K_EDGE_LENGTH) {
                let km = (directededge.length() as f32
                    * K_KM_PER_METER
                    * (trim_end_pct - trim_start_pct))
                    .max(0.0);
                trip_edge.length_km = km;
            }

            let mut edge_seconds = edge_itr.elapsed_cost.secs - edge_itr.transition_cost.secs;
            if !is_first_edge {
                edge_seconds -= path[edge_index - 1].elapsed_cost.secs;
            }

            let incidents = if controller.enabled(k::K_INCIDENTS) {
                reader.get_incidents(edge, &mut graphtile)
            } else {
                IncidentResult::default()
            };

            let mut end_node_tile = graphtile.clone();
            reader.get_graph_tile_reuse(directededge.endnode(), &mut end_node_tile);
            set_shape_attributes(
                controller,
                &gt,
                end_node_tile.as_ref(),
                directededge,
                &edgeinfo,
                &mut trip_shape,
                begin_index as usize,
                trip_path,
                f64::from(trim_start_pct),
                f64::from(trim_end_pct),
                f64::from(edge_seconds),
                (costing.base().flow_mask() & K_CURRENT_FLOW_MASK) != 0,
                &incidents,
            )?;

            if controller.enabled(k::K_EDGE_BEGIN_SHAPE_INDEX) {
                trip_edge.begin_shape_index = begin_index;
            }
            if controller.enabled(k::K_EDGE_END_SHAPE_INDEX) {
                trip_edge.end_shape_index = (trip_shape.len() as u32).wrapping_sub(1);
            }

            set_headings(
                &mut trip_edge,
                controller,
                directededge,
                &trip_shape,
                begin_index,
            );

            if controller.enabled(k::K_EDGE_ELEVATION) {
                set_elevation(
                    &mut trip_edge,
                    f64::from(trim_start_pct),
                    f64::from(trim_end_pct),
                    &node,
                    directededge,
                    &gt,
                    reader,
                )?;
            }

            add_landmarks(
                &edgeinfo,
                &mut trip_edge,
                controller,
                directededge,
                &trip_shape,
                begin_index,
            )?;

            trip_node.edge = Some(trip_edge);

            if startnode.is_valid() && !edge_itr.start_node_is_recovered {
                add_intersecting_edges(
                    controller,
                    &start_tile,
                    &node,
                    directededge,
                    prev_de.as_ref(),
                    prior_opp_local_index,
                    reader,
                    &mut trip_node,
                    blind,
                )?;
            }

            trip_path.node.push(trip_node);

            // the end node of this edge starts the next one, unless the next edge repeats it
            // because of a mid-edge intermediate location
            if path
                .get(edge_index + 1)
                .is_none_or(|next| next.edgeid != edge)
            {
                startnode = directededge.endnode();
            }

            if !directededge.is_transit_line() {
                let t2 = if directededge.leaves_tile() {
                    reader.get_graph_tile(directededge.endnode())
                } else {
                    Some(gt.clone())
                };
                let Some(t2) = t2 else {
                    continue;
                };
                let oppedge = t2
                    .opposing_edge_id(directededge)
                    .map_err(|e| tile_err(&e))?;
                prev_de = Some(
                    *t2.directededge(oppedge.id() as usize)
                        .map_err(|e| tile_err(&e))?,
                );
            }

            prior_opp_local_index = directededge.opp_local_idx();
        }

        // the last node
        let mut last = trip_leg::Node::default();
        if controller.enabled(k::K_NODE_ADMIN_INDEX) {
            let last_tile = reader
                .get_graph_tile(startnode)
                .ok_or_else(|| tile_gone("TripLegBuilder::Build failed", startnode))?;
            let n = last_tile
                .node(startnode.id() as usize)
                .map_err(|e| tile_err(&e))?;
            last.admin_index = get_admin_index(
                u::admininfo(&last_tile, n.admin_index() as usize)?,
                &mut admin_info_map,
                &mut admin_info_list,
            );
        }
        if controller.enabled(k::K_NODE_ELAPSED_TIME) {
            let e = &path[path.len() - 1].elapsed_cost;
            let pc = last.cost.get_or_insert_with(|| path_cost(None, None));
            pc.elapsed_cost = Some(cost(f64::from(e.secs), f64::from(e.cost)));
        }
        if controller.enabled(k::K_NODE_TRANSITION_TIME) {
            let pc = last.cost.get_or_insert_with(|| path_cost(None, None));
            pc.transition_cost = Some(cost(0.0, 0.0));
        }
        trip_path.node.push(last);

        if controller.enabled(k::K_SHAPE_ATTRIBUTES_CLOSURE)
            && let Some(c) = trip_path.closures.last_mut()
            && !closure_has_end(c)
        {
            c.has_end_shape_index = Some(trip_leg::closure::HasEndShapeIndex::EndShapeIndex(
                (trip_shape.len() as u32).wrapping_sub(1),
            ));
        }

        assign_admins(controller, trip_path, &admin_info_list);
        set_bounding_box(trip_path, &trip_shape);

        if controller.enabled(k::K_SHAPE) {
            trip_path.shape = midgard::encoded::encode(&trip_shape, 1_000_000);
        }
        if osmchangeset != 0 && controller.enabled(k::K_OSM_CHANGESET) {
            trip_path.osm_changeset = osmchangeset;
        }

        let summary = trip_path.summary.get_or_insert_with(Default::default);
        summary.has_toll = has_toll;
        summary.has_ferry = has_ferry;
        summary.has_highway = has_highway;

        accumulate_recosting_info_forward(
            options,
            start_pct,
            end_pct,
            &forward_time_info,
            invariant,
            reader,
            trip_path,
        )
    }
}
