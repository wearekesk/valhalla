//! Port of `valhalla/mjolnir/convert_transit.h` / `src/mjolnir/convert_transit.cc`: turns the
//! transit protobufs written by [`crate::ingest_transit`] into transit level graph tiles.
//!
//! C++ splits the tiles of an `unordered_set` across threads; every tile is built independently
//! (only the protobufs are shared), so the tiles are built in parallel here and the output does
//! not depend on the thread count.

// the `.pbf` suffix tests mirror the C++ string comparisons exactly
#![allow(clippy::case_sensitive_file_extension_comparisons)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use baldr::datetime::{self, get_tz_db};
use baldr::graphconstants::{
    K_ALL_DAYS_OF_WEEK, K_BICYCLE_ACCESS, K_DOW_NONE, K_FRIDAY, K_MONDAY, K_NO_ELEVATION_DATA,
    K_PEDESTRIAN_ACCESS, K_SATURDAY, K_SCHEDULE_END_DAY, K_SUNDAY, K_THURSDAY, K_TUESDAY,
    K_WEDNESDAY, K_WHEELCHAIR_ACCESS, NodeType, RoadClass, TransitType, Use,
};
use baldr::{
    DirectedEdge, GraphId, NodeInfo, TileHierarchy, TransitDeparture, TransitRoute,
    TransitSchedule, TransitStop,
};
use config::Config;
use midgard::PointLL;
use proto::mjolnir::Transit;
use proto::mjolnir::transit::Node as TransitNode;
use rayon::prelude::*;

use crate::admin::{
    Aabb, AdminSource, PolyMap, get_multi_poly_id, get_time_zones, open_admin_source,
};
use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::GraphTileBuilder;
use crate::ingest_transit::{get_tile_path, read_pbf};
use crate::servicedays::{
    SysDays, add_service_day, get_service_days, pivot_days, remove_service_day, shift_service_day,
};

const SECONDS_PER_DAY: u32 = 86400;
const STOP_ACCESS: u32 = (K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS | K_BICYCLE_ACCESS) as u32;

/// `builder_stats`
#[derive(Debug, Clone, Copy, Default)]
struct BuilderStats {
    no_dir_edge_count: u32,
    dep_count: u32,
    midnight_dep_count: u32,
    invalid_service_dates: u32,
}

impl BuilderStats {
    fn add(&mut self, o: &Self) {
        self.no_dir_edge_count += o.no_dir_edge_count;
        self.dep_count += o.dep_count;
        self.midnight_dep_count += o.midnight_dep_count;
        self.invalid_service_dates += o.invalid_service_dates;
    }
}

#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_field_names)]
struct Shape {
    begins: u32,
    ends: u32,
    shape: Vec<PointLL>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Departure {
    orig_pbf_graphid: GraphId,
    dest_pbf_graphid: GraphId,
    trip: u32,
    route: u32,
    blockid: u32,
    shapeid: u32,
    headsign_offset: u32,
    dep_time: u32,
    schedule_index: u32,
    frequency_end_time: u32,
    elapsed_time: u16,
    frequency: u16,
    orig_dist_traveled: f32,
    dest_dist_traveled: f32,
    wheelchair_accessible: bool,
    bicycle_accessible: bool,
}

#[derive(Debug, Clone, Copy)]
struct TransitLine {
    lineid: u32,
    routeid: u32,
    dest_pbf_graphid: GraphId,
    shapeid: u32,
    orig_dist_traveled: f32,
    dest_dist_traveled: f32,
}

#[derive(Debug, Clone, Default)]
struct StopEdges {
    origin_pbf_graphid: GraphId,
    lines: Vec<TransitLine>,
}

/// `std::unordered_multimap<GraphId, Departure>`: libstdc++ inserts an element in front of the
/// elements with an equal key, so `equal_range` yields the newest first.
#[derive(Debug, Default)]
struct Departures {
    by_stop: HashMap<GraphId, Vec<Departure>>,
    len: usize,
}

impl Departures {
    fn emplace(&mut self, key: GraphId, d: Departure) {
        self.by_stop.entry(key).or_default().push(d);
        self.len += 1;
    }
    fn clear(&mut self) {
        self.by_stop.clear();
        self.len = 0;
    }
    fn equal_range(&self, key: GraphId) -> impl Iterator<Item = &Departure> {
        self.by_stop
            .get(&key)
            .into_iter()
            .flat_map(|v| v.iter().rev())
    }
}

fn dow_mask_of(service_days_of_week: &[bool]) -> u32 {
    let bits = [
        K_MONDAY,
        K_TUESDAY,
        K_WEDNESDAY,
        K_THURSDAY,
        K_FRIDAY,
        K_SATURDAY,
        K_SUNDAY,
    ];
    let mut mask = u32::from(K_DOW_NONE);
    for (x, &dow) in service_days_of_week.iter().enumerate() {
        if dow && x < bits.len() {
            mask |= u32::from(bits[x]);
        }
    }
    mask
}

/// The protobuf chunks of a tile: `<tile>.pbf` and `<tile>.pbf.<anything>`, in path order (C++
/// walks the directory in file system order).
fn tile_chunks(pbf_fp: &Path) -> Result<Vec<PathBuf>> {
    let Some(dir) = pbf_fp.parent() else {
        return Ok(Vec::new());
    };
    let mut files = Vec::new();
    walk_files(dir, &mut files)?;
    files.sort();
    let want = pbf_fp.to_string_lossy().replace('\\', "/");
    Ok(files
        .into_iter()
        .filter(|p| {
            let fname = p.to_string_lossy().replace('\\', "/");
            let ext = p
                .extension()
                .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
            let file_name = &fname[..fname.len() - ext.len()];
            (ext == ".pbf" && fname == want)
                || (file_name.len() >= 4 && file_name.ends_with(".pbf") && file_name == want)
        })
        .collect())
}

/// Every regular file below `dir` (recursive).
pub(crate) fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let rd = std::fs::read_dir(dir).map_err(|e| MjolnirError::io(dir.display().to_string(), e))?;
    for entry in rd {
        let entry = entry.map_err(|e| MjolnirError::io(dir.display().to_string(), e))?;
        let p = entry.path();
        if p.is_dir() {
            walk_files(&p, out)?;
        } else if p.is_file() {
            out.push(p);
        }
    }
    Ok(())
}

/// `ProcessStopPairs`: the scheduled departures of a tile, including its `.pbf.<n>` chunks.
fn process_stop_pairs(
    tb: &mut GraphTileBuilder,
    tile_date: u32,
    tile_pbf: &Transit,
    stop_no_access: &mut HashMap<GraphId, u16>,
    pbf_fp: &Path,
    stats: &mut BuilderStats,
) -> Result<Departures> {
    let mut departures = Departures::default();
    let mut schedule_index = 0u32;
    let mut schedules: BTreeMap<TransitSchedule, u32> = BTreeMap::new();

    let mut add_schedule = |tb: &mut GraphTileBuilder,
                            dep: &mut Departure,
                            days: u64,
                            dow: u32,
                            end_day: u32|
     -> Result<()> {
        let sched = TransitSchedule::new(days, dow, end_day)?;
        if let Some(&i) = schedules.get(&sched) {
            dep.schedule_index = i;
        } else {
            tb.add_transit_schedule(sched);
            schedules.insert(sched, schedule_index);
            dep.schedule_index = schedule_index;
            schedule_index += 1;
        }
        Ok(())
    };

    let d: SysDays = pivot_days();
    for path in tile_chunks(pbf_fp)? {
        let is_main = path.extension().is_some_and(|e| e == "pbf");
        let loaded;
        let curr: &Transit = if is_main {
            tile_pbf
        } else {
            loaded = read_pbf(&path)?;
            &loaded
        };

        if curr.stop_pairs.is_empty() {
            if !tile_pbf.nodes.is_empty() {
                tracing::error!(
                    "Tile {} has 0 schedule stop pairs but has {} stops",
                    path.display(),
                    tile_pbf.nodes.len()
                );
            }
            departures.clear();
            return Ok(departures);
        }

        for sp in &curr.stop_pairs {
            let mut dep = Departure {
                orig_pbf_graphid: GraphId::from_value(sp.origin_graphid()),
                dest_pbf_graphid: GraphId::from_value(sp.destination_graphid()),
                route: sp.route_index(),
                trip: sp.trip_id(),
                ..Departure::default()
            };
            let mut dow_mask = dow_mask_of(&sp.service_days_of_week);

            let mut start_date = d + i64::from(sp.service_start_date() / SECONDS_PER_DAY);
            let mut end_date = d + i64::from(sp.service_end_date() / SECONDS_PER_DAY);
            let mut days = get_service_days(&mut start_date, &mut end_date, tile_date, dow_mask);

            if sp.service_start_date() == sp.service_end_date() {
                dow_mask = u32::from(K_DOW_NONE);
            }

            let t_d = d + i64::from(tile_date);
            let mut end_day = (end_date - t_d) as i32 as u32;
            if end_day > K_SCHEDULE_END_DAY {
                end_day = K_SCHEDULE_END_DAY;
            }

            for &x in &sp.service_except_dates {
                let rm_date = d + i64::from(x / SECONDS_PER_DAY);
                days = remove_service_day(days, end_date, tile_date, rm_date);
            }
            for &x in &sp.service_added_dates {
                let add_date = d + i64::from(x / SECONDS_PER_DAY);
                days = add_service_day(days, end_date, tile_date, add_date);
            }

            if days == 0 && dow_mask == 0 {
                stats.invalid_service_dates += 1;
                continue;
            }

            if sp.shape_id.is_some()
                && sp.destination_dist_traveled.is_some()
                && sp.origin_dist_traveled.is_some()
            {
                dep.shapeid = sp.shape_id();
                dep.orig_dist_traveled = sp.origin_dist_traveled();
                dep.dest_dist_traveled = sp.destination_dist_traveled();
            } else {
                dep.shapeid = 0;
            }

            dep.blockid = sp.block_id.unwrap_or(0);
            dep.dep_time = sp.origin_departure_time();
            dep.elapsed_time = sp.destination_arrival_time().wrapping_sub(dep.dep_time) as u16;
            dep.headsign_offset = tb.add_name(sp.trip_headsign().as_bytes());
            dep.frequency_end_time = sp.frequency_end_time.unwrap_or(0);
            dep.frequency = sp.frequency_headway_seconds.unwrap_or(0) as u16;

            if !sp.bikes_allowed() {
                *stop_no_access.entry(dep.orig_pbf_graphid).or_insert(0) |= K_BICYCLE_ACCESS;
                *stop_no_access.entry(dep.dest_pbf_graphid).or_insert(0) |= K_BICYCLE_ACCESS;
            }
            if !sp.wheelchair_accessible() {
                *stop_no_access.entry(dep.orig_pbf_graphid).or_insert(0) |= K_WHEELCHAIR_ACCESS;
                *stop_no_access.entry(dep.dest_pbf_graphid).or_insert(0) |= K_WHEELCHAIR_ACCESS;
            }
            dep.bicycle_accessible = sp.bikes_allowed();
            dep.wheelchair_accessible = sp.wheelchair_accessible();

            add_schedule(tb, &mut dep, days, dow_mask, end_day)?;

            let mut origin_seconds = sp.origin_departure_time();
            if origin_seconds >= SECONDS_PER_DAY {
                // keep a departure for the day before midnight and one shifted past it
                stats.midnight_dep_count += 1;
                departures.emplace(dep.orig_pbf_graphid, dep);
                while origin_seconds >= SECONDS_PER_DAY {
                    origin_seconds -= SECONDS_PER_DAY;
                    days = shift_service_day(days);
                    dow_mask = ((dow_mask << 1) & u32::from(K_ALL_DAYS_OF_WEEK))
                        | if dow_mask & u32::from(K_SATURDAY) != 0 {
                            u32::from(K_SUNDAY)
                        } else {
                            u32::from(K_DOW_NONE)
                        };
                    add_schedule(tb, &mut dep, days, dow_mask, end_day)?;
                }
                dep.dep_time = origin_seconds;
                if dep.frequency_end_time != 0 && dep.frequency != 0 {
                    let mut frequency_end_time = sp.frequency_end_time();
                    while frequency_end_time >= SECONDS_PER_DAY {
                        frequency_end_time -= SECONDS_PER_DAY;
                    }
                    dep.frequency_end_time = frequency_end_time;
                    dep.frequency = sp.frequency_headway_seconds() as u16;
                }
            }
            departures.emplace(dep.orig_pbf_graphid, dep);
            stats.dep_count += 1;
        }
    }
    Ok(departures)
}

/// `AddRoutes`: adds the routes, returns the vehicle type of each.
fn add_routes(pbf: &Transit, tb: &mut GraphTileBuilder) -> Result<Vec<u32>> {
    let mut route_types = Vec::with_capacity(pbf.routes.len());
    for r in &pbf.routes {
        let vt = r.vehicle_type() as u32;
        let route_type = if vt <= u32::from(TransitType::Funicular.0) {
            TransitType(vt as u8)
        } else {
            tracing::error!("Unsupported vehicle type!");
            TransitType::Bus
        };
        // GCC evaluates constructor arguments right to left, which fixes the text list order
        let desc = tb.add_name(r.route_desc().as_bytes());
        let long_name = tb.add_name(r.route_long_name().as_bytes());
        let name = tb.add_name(r.name().as_bytes());
        let website = tb.add_name(r.operated_by_website().as_bytes());
        let op_name = tb.add_name(r.operated_by_name().as_bytes());
        let op_onestop = tb.add_name(r.operated_by_onestop_id().as_bytes());
        let onestop = tb.add_name(r.onestop_id().as_bytes());
        let route = TransitRoute::new(
            route_type,
            onestop,
            op_onestop,
            op_name,
            website,
            r.route_color(),
            r.route_text_color(),
            name,
            long_name,
            desc,
        )?;
        tb.add_transit_route(route);
        route_types.push(vt);
    }
    Ok(route_types)
}

/// `GetTransitUse`
fn get_transit_use(rt: u32) -> Use {
    if rt == u32::from(TransitType::Bus.0) {
        Use::Bus
    } else {
        Use::Rail
    }
}

fn lower_bound(v: &[f32], x: f32) -> usize {
    v.partition_point(|&d| d < x)
}

fn upper_bound(v: &[f32], x: f32) -> usize {
    v.partition_point(|&d| d <= x)
}

fn interpolate(p0: PointLL, p1: PointLL, t: f32) -> PointLL {
    let t = f64::from(t);
    PointLL::new(
        p0.lng() + (p1.lng() - p0.lng()) * t,
        p0.lat() + (p1.lat() - p0.lat()) * t,
    )
}

/// `GetShape`: the part of a trip shape between two stops, or the straight line between them.
fn get_shape(
    stop_ll: PointLL,
    endstop_ll: PointLL,
    shapeid: u32,
    orig_dist_traveled: f32,
    dest_dist_traveled: f32,
    trip_shape: &[PointLL],
    distances: &[f32],
) -> Vec<PointLL> {
    let mut shape: Vec<PointLL> = Vec::new();
    if shapeid != 0
        && !trip_shape.is_empty()
        && !distances.is_empty()
        && stop_ll != endstop_ll
        && orig_dist_traveled < dest_dist_traveled
    {
        let at = |i: usize| distances.get(i).copied().unwrap_or(0.0);
        let mut lb = lower_bound(distances, orig_dist_traveled);
        let mut ub = upper_bound(distances, dest_dist_traveled);
        let mut prev_distance = at(lb);
        if distances[distances.len() - 1] < dest_dist_traveled {
            ub = distances.len() - 1;
        }
        if orig_dist_traveled != at(lb) {
            lb = lb.saturating_sub(1);
            prev_distance = at(lb);
        }
        let mut itr = lb;
        while itr < ub {
            let p0 = trip_shape.get(itr).copied().unwrap_or(stop_ll);
            let p1 = trip_shape.get(itr + 1).copied().unwrap_or(p0);
            let distance = at(itr + 1);
            if itr == lb {
                if orig_dist_traveled == at(itr) {
                    shape.push(p0);
                } else {
                    let d = (orig_dist_traveled - prev_distance) / (distance - prev_distance);
                    shape.push(interpolate(p0, p1, d));
                }
            }
            if itr + 1 == ub {
                if dest_dist_traveled == at(itr) {
                    if shape.last() != Some(&p0) {
                        shape.push(p0);
                    }
                } else {
                    let d = (dest_dist_traveled - prev_distance) / (distance - prev_distance);
                    let x = interpolate(p0, p1, d);
                    if shape.last() != Some(&x) {
                        shape.push(x);
                    }
                }
                break;
            }
            shape.push(p1);
            prev_distance = distance;
            itr += 1;
        }
    } else {
        shape.push(stop_ll);
        shape.push(endstop_ll);
    }
    if shape.is_empty() {
        tracing::error!("Invalid shape between {stop_ll:?} and {endstop_ll:?}");
        shape.push(stop_ll);
        shape.push(endstop_ll);
    }
    shape
}

/// The timezone of a stop: its own TZID, else the timezone polygon containing it.
fn stop_timezone(node: &TransitNode, ll: PointLL, tz_polys: &PolyMap, what: &str) -> Result<u32> {
    let tz = node.timezone();
    let mut timezone = 0u32;
    if !tz.is_empty() {
        timezone = get_tz_db()
            .to_index(tz)
            .map_err(|e| MjolnirError::Runtime(e.to_string()))? as u32;
    }
    if timezone == 0 {
        timezone = if tz_polys.len() == 1 {
            tz_polys.iter().next().map_or(0, |(k, _)| *k)
        } else {
            get_multi_poly_id(tz_polys, ll.lng(), ll.lat())
        };
        if timezone == 0 {
            tracing::warn!("Timezone not found for {what} {}", node.name());
        }
    }
    Ok(timezone)
}

fn node_access(stop_no_access: &HashMap<GraphId, u16>, id: GraphId) -> u32 {
    let mut n_access = STOP_ACCESS;
    if let Some(&a) = stop_no_access.get(&id) {
        n_access &= !u32::from(a);
    }
    n_access
}

fn node_ll(n: &TransitNode) -> PointLL {
    PointLL::new(n.lon(), n.lat())
}

fn node_at(pbf: &Transit, idx: u32) -> Result<&TransitNode> {
    pbf.nodes
        .get(idx as usize)
        .ok_or_else(|| MjolnirError::Runtime(format!("transit node index {idx} out of range")))
}

/// A connection edge between egress, station and platform nodes.
#[allow(clippy::too_many_arguments)]
fn add_connection_edge(
    tb: &mut GraphTileBuilder,
    endnode: GraphId,
    from_ll: PointLL,
    to_ll: PointLL,
    use_: Use,
    edge_index: u32,
    a: GraphId,
    b: GraphId,
    forward: bool,
) -> Result<()> {
    let mut de = DirectedEdge::default();
    de.set_endnode(endnode);
    de.set_length(from_ll.distance(&to_ll))?;
    de.set_use(use_);
    de.set_speed(5);
    de.set_classification(RoadClass::ServiceOther);
    de.set_localedgeidx(tb.directededges().len() as u32 - edge_index);
    de.set_forwardaccess(STOP_ACCESS);
    de.set_reverseaccess(STOP_ACCESS);
    de.set_named(false);
    let (offset, _) = tb.add_edge_info(
        0,
        a,
        b,
        0,
        K_NO_ELEVATION_DATA,
        0,
        0,
        &[from_ll, to_ll],
        &[],
        &[],
        &[],
        0,
        false,
    );
    de.set_edgeinfo_offset(offset)?;
    de.set_forward(forward);
    tb.directededges().push(de);
    Ok(())
}

/// `AddToGraph`: egress, station and platform nodes with their connection and transit edges.
#[allow(clippy::too_many_arguments)]
fn add_to_graph(
    tb: &mut GraphTileBuilder,
    tileid: GraphId,
    tile_pbf: &Transit,
    transit_dir: &Path,
    stop_edge_map: &BTreeMap<GraphId, StopEdges>,
    stop_no_access: &HashMap<GraphId, u16>,
    shape_data: &HashMap<u32, Shape>,
    distances: &[f32],
    route_types: &[u32],
    tz_polys: &PolyMap,
    no_dir_edge_count: &mut u32,
) -> Result<()> {
    let mut added_stations: BTreeSet<u64> = BTreeSet::new();
    let mut transitedges = 0u32;
    for stop_edges in stop_edge_map.values() {
        let platform_graphid = stop_edges.origin_pbf_graphid;
        let platform = node_at(tile_pbf, platform_graphid.id())?;
        if GraphId::from_value(platform.graphid()) != platform_graphid {
            tracing::error!("Platform key not equal!");
        }
        let platform_ll = node_ll(platform);
        let parent = GraphId::from_value(platform.prev_type_graphid());
        let station = node_at(tile_pbf, parent.id())?;
        let station_graphid = GraphId::from_value(station.graphid());
        let station_ll = node_ll(station);

        if !added_stations.contains(&platform.prev_type_graphid()) {
            let base_ll = tb.header_builder().base_ll();
            let mut station_node = NodeInfo::new(
                base_ll,
                station_ll,
                node_access(stop_no_access, station_graphid),
                NodeType::TransitStation,
                false,
                true,
                false,
                false,
            );
            station_node.set_stop_index(station_graphid.id());
            let timezone = stop_timezone(station, station_ll, tz_polys, "station")?;
            station_node.set_timezone(timezone)?;

            // egresses come right before their station in the pbf
            let eg = GraphId::from_value(station.prev_type_graphid());
            let mut index = eg.id();
            loop {
                let egress = node_at(tile_pbf, index)?;
                if NodeType(egress.r#type() as u8) != NodeType::TransitEgress {
                    break;
                }
                let egress_graphid = GraphId::from_value(egress.graphid());
                let egress_ll = node_ll(egress);
                let n_access = node_access(stop_no_access, egress_graphid);
                let timezone = stop_timezone(egress, egress_ll, tz_polys, "egress")?;
                let base_ll = tb.header_builder().base_ll();
                let mut egress_node = NodeInfo::new(
                    base_ll,
                    egress_ll,
                    n_access,
                    NodeType::TransitEgress,
                    false,
                    true,
                    false,
                    false,
                );
                egress_node.set_stop_index(index);
                egress_node.set_timezone(timezone)?;
                let edge_index = tb.directededges().len() as u32;
                egress_node.set_edge_index(edge_index)?;
                if egress.osm_connecting_lat.is_some() && egress.osm_connecting_lon.is_some() {
                    egress_node.set_connecting_point(PointLL::new(
                        egress.osm_connecting_lon(),
                        egress.osm_connecting_lat(),
                    ))?;
                } else if egress.osm_connecting_way_id.is_some() {
                    egress_node.set_connecting_wayid(egress.osm_connecting_way_id())?;
                }
                add_connection_edge(
                    tb,
                    station_graphid,
                    egress_ll,
                    station_ll,
                    Use::EgressConnection,
                    edge_index,
                    egress_graphid,
                    station_graphid,
                    true,
                )?;
                egress_node.set_edge_count(1);
                tb.nodes().push(egress_node);
                index += 1;
            }

            let station_edge_index = tb.directededges().len() as u32;
            station_node.set_edge_index(station_edge_index)?;
            for j in eg.id()..index {
                let egress = node_at(tile_pbf, j)?;
                let egress_ll = node_ll(egress);
                let egress_graphid = GraphId::from_value(egress.graphid());
                add_connection_edge(
                    tb,
                    egress_graphid,
                    station_ll,
                    egress_ll,
                    Use::EgressConnection,
                    station_edge_index,
                    station_graphid,
                    egress_graphid,
                    false,
                )?;
            }

            // skip the station and visit its platforms
            index += 1;
            while (index as usize) < tile_pbf.nodes.len() {
                let p = node_at(tile_pbf, index)?;
                if NodeType(p.r#type() as u8) != NodeType::MultiUseTransitPlatform {
                    break;
                }
                let pid = GraphId::from_value(p.graphid());
                let pll = node_ll(p);
                add_connection_edge(
                    tb,
                    pid,
                    station_ll,
                    pll,
                    Use::PlatformConnection,
                    station_edge_index,
                    station_graphid,
                    pid,
                    true,
                )?;
                index += 1;
            }

            let mut edge_count = tb.directededges().len() as u32 - station_node.edge_index();
            if edge_count == 0 {
                station_node.set_edge_index(0)?;
                *no_dir_edge_count += 1;
                edge_count = 0;
            }
            station_node.set_edge_count(edge_count);
            tb.nodes().push(station_node);
            added_stations.insert(platform.prev_type_graphid());
        }

        let n_access = node_access(stop_no_access, platform_graphid);
        let timezone = stop_timezone(platform, platform_ll, tz_polys, "platform")?;
        let base_ll = tb.header_builder().base_ll();
        let mut platform_node = NodeInfo::new(
            base_ll,
            platform_ll,
            n_access,
            NodeType::MultiUseTransitPlatform,
            false,
            true,
            false,
            false,
        );
        platform_node.set_mode_change(true);
        platform_node.set_stop_index(platform_graphid.id());
        platform_node.set_timezone(timezone)?;
        let platform_edge_index = tb.directededges().len() as u32;
        platform_node.set_edge_index(platform_edge_index)?;

        add_connection_edge(
            tb,
            station_graphid,
            platform_ll,
            station_ll,
            Use::PlatformConnection,
            platform_edge_index,
            platform_graphid,
            station_graphid,
            false,
        )?;

        for line in &stop_edges.lines {
            let end_platform_graphid = line.dest_pbf_graphid;
            if !end_platform_graphid.is_valid() {
                tracing::error!(
                    "Unstitched stop pair detected with origin near {:.6},{:.6}",
                    platform_ll.lat(),
                    platform_ll.lng()
                );
                continue;
            }
            let endll = if end_platform_graphid.tile_base() == tileid {
                node_ll(node_at(tile_pbf, end_platform_graphid.id())?)
            } else {
                let file_path = get_tile_path(
                    transit_dir,
                    GraphId::new(
                        end_platform_graphid.tileid(),
                        end_platform_graphid.level(),
                        0,
                    ),
                )?;
                let endtransit = read_pbf(&file_path)?;
                node_ll(node_at(&endtransit, end_platform_graphid.id())?)
            };

            let mut de = DirectedEdge::default();
            de.set_endnode(end_platform_graphid);
            de.set_length(platform_ll.distance(&endll))?;
            let rt = route_types.get(line.routeid as usize).copied().unwrap_or(0);
            de.set_use(get_transit_use(rt));
            de.set_speed(5);
            de.set_classification(RoadClass::ServiceOther);
            de.set_localedgeidx(tb.directededges().len() as u32 - platform_edge_index);
            de.set_forwardaccess(STOP_ACCESS);
            de.set_reverseaccess(STOP_ACCESS);
            de.set_lineid(line.lineid);

            let mut points: Vec<PointLL> = Vec::new();
            let mut distance: Vec<f32> = Vec::new();
            match shape_data.get(&line.shapeid) {
                Some(s) if line.shapeid != 0 => {
                    points.clone_from(&s.shape);
                    distance.extend_from_slice(&distances[s.begins as usize..s.ends as usize]);
                }
                _ if line.shapeid != 0 => tracing::warn!("Shape Id not found: {}", line.shapeid),
                _ => {}
            }
            let shape = get_shape(
                platform_ll,
                endll,
                line.shapeid,
                line.orig_dist_traveled,
                line.dest_dist_traveled,
                &points,
                &distance,
            );
            let (offset, added) = tb.add_edge_info(
                line.routeid,
                platform_graphid,
                end_platform_graphid,
                0,
                K_NO_ELEVATION_DATA,
                0,
                0,
                &shape,
                &[],
                &[],
                &[],
                0,
                false,
            );
            de.set_edgeinfo_offset(offset)?;
            de.set_forward(added);
            tb.directededges().push(de);
            transitedges += 1;
        }

        let mut edge_count = tb.directededges().len() as u32 - platform_node.edge_index();
        if edge_count == 0 {
            platform_node.set_edge_index(0)?;
            *no_dir_edge_count += 1;
            edge_count = 0;
        }
        platform_node.set_edge_count(edge_count);
        tb.nodes().push(platform_node);
    }
    tracing::info!(
        "Tile {}: added {transitedges} transit edges, and {} nodes.",
        tileid.tileid(),
        tb.nodes().len()
    );
    Ok(())
}

/// The tile creation date: today in America/New_York, in days from the pivot date.
fn tile_creation_date() -> Result<u32> {
    let db = get_tz_db();
    let idx = db
        .to_index("America/New_York")
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let tz = db.from_index(idx);
    Ok(datetime::days_from_pivot_date(
        datetime::get_formatted_date(&datetime::iso_date_time(tz)),
    ))
}

/// `build_tiles` for one transit tile.
fn build_tile(
    mjolnir: &Config,
    tz_db: Option<&(dyn AdminSource + Send + Sync)>,
    tile_id: GraphId,
) -> Result<BuilderStats> {
    let mut stats = BuilderStats::default();
    let tile_id = tile_id.tile_base();
    let transit_dir = PathBuf::from(mjolnir.get::<String>("transit_dir")?);
    let pbf_fp = get_tile_path(
        &transit_dir,
        GraphId::new(tile_id.tileid(), tile_id.level(), 0),
    )?;
    if !pbf_fp.exists() {
        tracing::error!("File not found.  {}", pbf_fp.display());
        return Ok(stats);
    }
    let tile_pbf = read_pbf(&pbf_fp)?;
    let mut tb = GraphTileBuilder::new(&transit_dir, tile_id, false, true)?;
    let tile_date = tile_creation_date()?;
    tb.add_tile_creation_date(tile_date);
    let base_ll = TileHierarchy::get_transit_level()
        .tiles
        .base(tile_id.tileid() as i32);
    tb.header_builder_mut().set_base_ll(base_ll);

    let mut stop_no_access: HashMap<GraphId, u16> = HashMap::new();
    for n in &tile_pbf.nodes {
        if !n.wheelchair_boarding() {
            *stop_no_access
                .entry(GraphId::from_value(n.graphid()))
                .or_insert(0) |= K_WHEELCHAIR_ACCESS;
        }
        let onestop = tb.add_name(n.onestop_id().as_bytes());
        let name = tb.add_name(n.name().as_bytes());
        tb.add_transit_stop(TransitStop::new(
            onestop,
            name,
            n.generated(),
            n.traversability(),
        )?);
    }

    let mut shapes: HashMap<u32, Shape> = HashMap::new();
    let mut distances: Vec<f32> = Vec::new();
    for s in &tile_pbf.shapes {
        let trip_shape: Vec<PointLL> =
            midgard::encoded::decode7(s.encoded_shape(), midgard::encoded::DECODE_PRECISION)?;
        let mut distance = 0.0f32;
        distances.push(distance);
        let begins = (distances.len() - 1) as u32;
        for w in trip_shape.windows(2) {
            distance = (f64::from(distance) + w[0].distance(&w[1])) as f32;
            distances.push(distance);
        }
        shapes.insert(
            s.shape_id(),
            Shape {
                begins,
                ends: distances.len() as u32,
                shape: trip_shape,
            },
        );
    }

    let mut stop_edge_map: BTreeMap<GraphId, StopEdges> = BTreeMap::new();
    let mut unique_lineid = 1u32;
    let departures = process_stop_pairs(
        &mut tb,
        tile_date,
        &tile_pbf,
        &mut stop_no_access,
        &pbf_fp,
        &mut stats,
    )?;

    for platform in &tile_pbf.nodes {
        if NodeType(platform.r#type() as u8) != NodeType::MultiUseTransitPlatform {
            continue;
        }
        let platform_pbf_graphid = GraphId::from_value(platform.graphid());
        let mut stopedges = StopEdges {
            origin_pbf_graphid: platform_pbf_graphid,
            lines: Vec::new(),
        };
        let mut unique_transit_edges: BTreeMap<(u32, GraphId), u32> = BTreeMap::new();
        for dep in departures.equal_range(platform_pbf_graphid) {
            let lineid =
                if let Some(&l) = unique_transit_edges.get(&(dep.route, dep.dest_pbf_graphid)) {
                    l
                } else {
                    let l = unique_lineid;
                    unique_transit_edges.insert((dep.route, dep.dest_pbf_graphid), l);
                    unique_lineid += 1;
                    stopedges.lines.push(TransitLine {
                        lineid: l,
                        routeid: dep.route,
                        dest_pbf_graphid: dep.dest_pbf_graphid,
                        shapeid: dep.shapeid,
                        orig_dist_traveled: dep.orig_dist_traveled,
                        dest_dist_traveled: dep.dest_dist_traveled,
                    });
                    l
                };
            let td = if dep.frequency == 0 {
                TransitDeparture::new_fixed(
                    lineid,
                    dep.trip,
                    dep.route,
                    dep.blockid,
                    dep.headsign_offset,
                    dep.dep_time,
                    u32::from(dep.elapsed_time),
                    dep.schedule_index,
                    dep.wheelchair_accessible,
                    dep.bicycle_accessible,
                )
            } else {
                TransitDeparture::new_frequency(
                    lineid,
                    dep.trip,
                    dep.route,
                    dep.blockid,
                    dep.headsign_offset,
                    dep.dep_time,
                    dep.frequency_end_time,
                    u32::from(dep.frequency),
                    u32::from(dep.elapsed_time),
                    dep.schedule_index,
                    dep.wheelchair_accessible,
                    dep.bicycle_accessible,
                )
            };
            match td {
                Ok(td) => tb.add_transit_departure(td),
                Err(e) => tracing::error!("{e}"),
            }
        }
        stop_edge_map
            .entry(platform_pbf_graphid)
            .or_insert(stopedges);
    }

    let route_types = add_routes(&tile_pbf, &mut tb)?;
    let tz_polys = match tz_db {
        Some(db) => {
            let tiles = &TileHierarchy::levels().last().expect("tile levels").tiles;
            let b = tiles.tile_bounds_id(tile_id.tileid() as i32);
            let aabb = Aabb::new(b.minx(), b.miny(), b.maxx(), b.maxy());
            get_time_zones(db, &aabb, &|s| {
                get_tz_db().to_index(s).map_or(0, |i| i as u32)
            })?
        }
        None => PolyMap::new(),
    };

    add_to_graph(
        &mut tb,
        tile_id,
        &tile_pbf,
        &transit_dir,
        &stop_edge_map,
        &stop_no_access,
        &shapes,
        &distances,
        &route_types,
        &tz_polys,
        &mut stats.no_dir_edge_count,
    )?;
    tracing::info!(
        "Tile {}: added {} stops, {} shapes, {} routes, and {} departures",
        tile_id.tileid(),
        tile_pbf.nodes.len(),
        tile_pbf.shapes.len(),
        route_types.len(),
        departures.len
    );
    tb.store_tile_data()?;
    Ok(stats)
}

/// `convert_transit`: builds a transit level graph tile from every ingested transit tile and
/// returns the ids of all of them.
pub fn convert_transit(pt: &Config) -> Result<BTreeSet<GraphId>> {
    let mut transit_dir = PathBuf::from(pt.get::<String>("mjolnir.transit_dir")?);
    transit_dir.push(TileHierarchy::get_transit_level().level.to_string());
    let mut all_tiles: BTreeSet<GraphId> = BTreeSet::new();
    let mut files = Vec::new();
    if transit_dir.is_dir() {
        walk_files(&transit_dir, &mut files)?;
    } else {
        return Err(MjolnirError::Runtime(format!(
            "{}: directory not found",
            transit_dir.display()
        )));
    }
    for p in files {
        let s = p.to_string_lossy().replace('\\', "/");
        if p.extension().is_some_and(|e| e == "pbf") || s.ends_with(|c: char| c.is_ascii_digit()) {
            all_tiles.insert(GraphId::from_tile_path(&s)?);
        }
    }

    tracing::info!("Building transit network.");
    if all_tiles.is_empty() {
        tracing::info!("No transit tiles found. Transit will not be added.");
        return Ok(all_tiles);
    }
    tracing::info!("Creating {} transit graph tiles...", all_tiles.len());

    let mjolnir = pt.get_child("mjolnir")?;
    let database: String = mjolnir.get_or("timezone", String::new());
    let tz_db = if database.is_empty() {
        None
    } else {
        open_admin_source(Path::new(&database))
    };
    if tz_db.is_none() {
        tracing::warn!(
            "Time zone db {database} not found. Not saving time zone information from db."
        );
    }

    let tiles: Vec<GraphId> = all_tiles.iter().copied().collect();
    let results: Vec<Result<BuilderStats>> = tiles
        .par_iter()
        .map(|&id| build_tile(&mjolnir, tz_db.as_deref(), id))
        .collect();
    let mut stats = BuilderStats::default();
    for r in results {
        stats.add(&r?);
    }

    if stats.invalid_service_dates != 0 {
        tracing::error!(
            "There were {} stop pairs with invalid service dates",
            stats.invalid_service_dates
        );
    }
    if stats.no_dir_edge_count != 0 {
        tracing::error!(
            "There were {} nodes with no directed edges",
            stats.no_dir_edge_count
        );
    }
    if stats.dep_count != 0 {
        let percent = stats.midnight_dep_count as f32 / stats.dep_count as f32 * 100.0;
        tracing::info!(
            "There were {} departures and {} midnight departures were added: {percent:.6}% increase.",
            stats.dep_count,
            stats.midnight_dep_count
        );
    }
    tracing::info!("Finished building transit network");
    Ok(all_tiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_shape_interpolates_between_stops() {
        let pts = [
            PointLL::new(0.0, 0.0),
            PointLL::new(1.0, 0.0),
            PointLL::new(2.0, 0.0),
        ];
        let d = [0.0f32, 10.0, 20.0];
        let s = get_shape(pts[0], pts[2], 1, 5.0, 15.0, &pts, &d);
        assert_eq!(
            s,
            vec![
                PointLL::new(0.5, 0.0),
                PointLL::new(1.0, 0.0),
                PointLL::new(1.5, 0.0)
            ]
        );
        let s = get_shape(pts[0], pts[2], 0, 5.0, 15.0, &pts, &d);
        assert_eq!(s, vec![pts[0], pts[2]]);
    }

    #[test]
    fn equal_range_is_newest_first() {
        let mut d = Departures::default();
        let k = GraphId::new(1, 3, 0);
        d.emplace(
            k,
            Departure {
                trip: 1,
                ..Departure::default()
            },
        );
        d.emplace(
            k,
            Departure {
                trip: 2,
                ..Departure::default()
            },
        );
        let trips: Vec<u32> = d.equal_range(k).map(|x| x.trip).collect();
        assert_eq!(trips, vec![2, 1]);
    }
}
