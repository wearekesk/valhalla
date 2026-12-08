//! Port of `valhalla/mjolnir/ingest_transit.h` / `src/mjolnir/ingest_transit.cc`: reads GTFS
//! feeds, sorts their stops/routes/trips/shapes into transit tiles and writes one `Transit`
//! protobuf per tile (split into `<tile>.pbf.<n>` chunks of `mjolnir.transit_pbf_limit` trips),
//! then stitches stop pairs whose stops live in other tiles.
//!
//! Determinism: the C++ keeps the per-tile stations/trips/routes/shapes in `std::unordered_*`
//! containers and hands tiles to a thread pool, so its output order depends on the standard
//! library's hashing and on thread scheduling. This port fixes the order:
//! - tiles are processed by station count (descending, the C++ `priority_queue` order), ties by
//!   tile id; trip and block ids are numbered in that order, as with `mjolnir.concurrency=1`;
//! - stations, trips, routes and shapes are written in first-seen order, which follows
//!   `just_gtfs`'s sorted stop and stop-time vectors;
//! - a station's children are visited newest-first, the libstdc++ `unordered_multimap` order for
//!   equal keys.
//!
//! Tiles are built in parallel (rayon) and ids are assigned afterwards in that fixed order, so
//! the bytes do not depend on the thread count.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use baldr::datetime::pivot_date;
use baldr::{GraphId, GraphTile, NodeType, TileHierarchy, Traversability};
use config::Config;
use gtfs_structures as gtfs;
use jiff_gtfs::civil::Date;
use midgard::encoded::encode7_default;
use midgard::util::Projector;
use midgard::{DistanceApproximator, PointLL};
use prost::Message;
use proto::mjolnir::Transit;
use proto::mjolnir::transit::{Node, Route, Shape, StopPair};
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::servicedays::days_from_civil;

const SECONDS_PER_DAY: i64 = 86_400;

/// Reader-side view of one GTFS feed with the `just_gtfs` lookups (vectors sorted by id).
pub struct Feed {
    stops: Vec<gtfs::Stop>,
    routes: Vec<gtfs::Route>,
    trips: Vec<gtfs::RawTrip>,
    agencies: Vec<gtfs::Agency>,
    stop_times: Vec<gtfs::RawStopTime>,
    /// indices into `stop_times` sorted by (stop_id, trip_id)
    stop_times_by_id: Vec<usize>,
    calendar: Vec<gtfs::Calendar>,
    calendar_dates: Vec<gtfs::CalendarDate>,
    shapes: Vec<gtfs::Shape>,
    frequencies: Vec<gtfs::RawFrequency>,
}

fn required<T>(r: std::result::Result<Vec<T>, gtfs::Error>) -> std::result::Result<Vec<T>, String> {
    r.map_err(|e| e.to_string())
}

fn optional<T>(
    r: Option<std::result::Result<Vec<T>, gtfs::Error>>,
) -> std::result::Result<Vec<T>, String> {
    r.unwrap_or_else(|| Ok(Vec::new()))
        .map_err(|e| e.to_string())
}

fn range_of<T>(v: &[T], key: impl Fn(&T) -> &str, id: &str) -> std::ops::Range<usize> {
    let start = v.partition_point(|x| key(x) < id);
    let end = start + v[start..].partition_point(|x| key(x) <= id);
    start..end
}

fn agency_id(a: &gtfs::Agency) -> &str {
    a.id.as_deref().unwrap_or("")
}

fn shape_id(t: &gtfs::RawTrip) -> &str {
    t.shape_id.as_deref().unwrap_or("")
}

/// `just_gtfs` `Date::get_raw_date()` ordering key (`yyyymmdd`).
fn raw_date(d: Date) -> i64 {
    i64::from(d.year()) * 10_000 + i64::from(d.month()) * 100 + i64::from(d.day())
}

impl Feed {
    /// `gtfs::Feed::read_feed()`: the required files must parse, optional ones may be absent.
    pub fn read(path: &Path) -> std::result::Result<Feed, String> {
        let raw = gtfs::GtfsReader::default()
            .raw()
            .read_from_path(path)
            .map_err(|e| e.to_string())?;
        let mut agencies = required(raw.agencies)?;
        let mut stops = required(raw.stops)?;
        let mut routes = required(raw.routes)?;
        let mut trips = required(raw.trips)?;
        let mut stop_times = required(raw.stop_times)?;
        let mut calendar = optional(raw.calendar)?;
        let mut calendar_dates = optional(raw.calendar_dates)?;
        let mut shapes = optional(raw.shapes)?;
        let mut frequencies = optional(raw.frequencies)?;

        agencies.sort_by(|a, b| agency_id(a).cmp(agency_id(b)));
        stops.sort_by(|a, b| a.id.cmp(&b.id));
        routes.sort_by(|a, b| a.id.cmp(&b.id));
        trips.sort_by(|a, b| a.id.cmp(&b.id));
        stop_times.sort_by(|a, b| {
            a.trip_id
                .cmp(&b.trip_id)
                .then(a.stop_sequence.cmp(&b.stop_sequence))
        });
        let mut stop_times_by_id: Vec<usize> = (0..stop_times.len()).collect();
        stop_times_by_id.sort_by(|&a, &b| {
            let (a, b) = (&stop_times[a], &stop_times[b]);
            a.stop_id.cmp(&b.stop_id).then(a.trip_id.cmp(&b.trip_id))
        });
        calendar.sort_by(|a, b| a.id.cmp(&b.id));
        calendar_dates.sort_by(|a, b| {
            a.service_id
                .cmp(&b.service_id)
                .then(raw_date(a.date).cmp(&raw_date(b.date)))
        });
        shapes.sort_by(|a, b| a.id.cmp(&b.id).then(a.sequence.cmp(&b.sequence)));
        frequencies.sort_by(|a, b| a.trip_id.cmp(&b.trip_id));

        Ok(Feed {
            stops,
            routes,
            trips,
            agencies,
            stop_times,
            stop_times_by_id,
            calendar,
            calendar_dates,
            shapes,
            frequencies,
        })
    }

    /// The stops sorted by `stop_id`.
    pub fn get_stops(&self) -> &[gtfs::Stop] {
        &self.stops
    }

    pub fn get_routes(&self) -> &[gtfs::Route] {
        &self.routes
    }

    pub fn get_trips(&self) -> &[gtfs::RawTrip] {
        &self.trips
    }

    pub fn get_shapes(&self) -> &[gtfs::Shape] {
        &self.shapes
    }

    pub fn get_calendar(&self) -> &[gtfs::Calendar] {
        &self.calendar
    }

    pub fn get_all_calendar_dates(&self) -> &[gtfs::CalendarDate] {
        &self.calendar_dates
    }

    pub fn get_all_frequencies(&self) -> &[gtfs::RawFrequency] {
        &self.frequencies
    }

    pub fn get_stop(&self, id: &str) -> Option<&gtfs::Stop> {
        self.stops[range_of(&self.stops, |s| &s.id, id)].first()
    }

    pub fn get_trip(&self, id: &str) -> Option<&gtfs::RawTrip> {
        self.trips[range_of(&self.trips, |t| &t.id, id)].first()
    }

    pub fn get_route(&self, id: &str) -> Option<&gtfs::Route> {
        self.routes[range_of(&self.routes, |r| &r.id, id)].first()
    }

    pub fn get_agency(&self, id: &str) -> Option<&gtfs::Agency> {
        self.agencies[range_of(&self.agencies, agency_id, id)].first()
    }

    pub fn get_calendar_item(&self, service_id: &str) -> Option<&gtfs::Calendar> {
        self.calendar[range_of(&self.calendar, |c| &c.id, service_id)].first()
    }

    pub fn get_calendar_dates(&self, service_id: &str) -> &[gtfs::CalendarDate] {
        &self.calendar_dates[range_of(&self.calendar_dates, |c| &c.service_id, service_id)]
    }

    pub fn get_shape(&self, shape_id: &str) -> &[gtfs::Shape] {
        &self.shapes[range_of(&self.shapes, |s| &s.id, shape_id)]
    }

    pub fn get_frequencies(&self, trip_id: &str) -> &[gtfs::RawFrequency] {
        &self.frequencies[range_of(&self.frequencies, |f| &f.trip_id, trip_id)]
    }

    pub fn get_stop_times_for_trip(&self, trip_id: &str) -> &[gtfs::RawStopTime] {
        &self.stop_times[range_of(&self.stop_times, |s| &s.trip_id, trip_id)]
    }

    pub fn get_stop_times_for_stop(
        &self,
        stop_id: &str,
    ) -> impl Iterator<Item = &gtfs::RawStopTime> {
        let st = &self.stop_times;
        let start = self
            .stop_times_by_id
            .partition_point(|&i| st[i].stop_id.as_str() < stop_id);
        let end = start
            + self.stop_times_by_id[start..]
                .partition_point(|&i| st[i].stop_id.as_str() <= stop_id);
        self.stop_times_by_id[start..end]
            .iter()
            .map(move |&i| &st[i])
    }
}

/// `gtfs::availability(calendar)`: Monday is bit 0 ... Sunday bit 6.
fn availability(c: &gtfs::Calendar) -> u8 {
    u8::from(c.monday)
        | u8::from(c.tuesday) << 1
        | u8::from(c.wednesday) << 2
        | u8::from(c.thursday) << 3
        | u8::from(c.friday) << 4
        | u8::from(c.saturday) << 5
        | u8::from(c.sunday) << 6
}

/// A GTFS id qualified by its feed (`feed_object_t`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FeedObject {
    pub id: String,
    pub feed: String,
}

impl FeedObject {
    fn new(id: &str, feed: &str) -> Self {
        FeedObject {
            id: id.to_string(),
            feed: feed.to_string(),
        }
    }
}

/// An insertion-ordered set; `insert` returns the element's position.
#[derive(Debug, Clone, Default)]
pub struct OrderedSet {
    items: Vec<FeedObject>,
    index: HashMap<FeedObject, usize>,
}

impl OrderedSet {
    fn insert(&mut self, item: FeedObject) -> usize {
        let next = self.items.len();
        *self.index.entry(item.clone()).or_insert_with(|| {
            self.items.push(item);
            next
        })
    }

    fn contains(&self, item: &FeedObject) -> bool {
        self.index.contains_key(item)
    }

    fn get(&self, item: &FeedObject) -> Option<usize> {
        self.index.get(item).copied()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &FeedObject> {
        self.items.iter()
    }
}

/// `tile_transit_info_t`: the GTFS entities that belong to one transit tile.
#[derive(Debug, Clone)]
pub struct TileTransitInfo {
    pub graphid: GraphId,
    /// station (parent) -> platform/egress (child), in insertion order
    pub station_children: Vec<(FeedObject, String)>,
    pub stations: OrderedSet,
    pub trips: OrderedSet,
    /// the position is the route's index in the pbf
    pub routes: OrderedSet,
    /// the position is the pbf shape id
    pub shapes: OrderedSet,
}

impl TileTransitInfo {
    fn new(graphid: GraphId) -> Self {
        TileTransitInfo {
            graphid,
            station_children: Vec::new(),
            stations: OrderedSet::default(),
            trips: OrderedSet::default(),
            routes: OrderedSet::default(),
            shapes: OrderedSet::default(),
        }
    }
}

/// `get_tile_path`: `<transit_dir>/<level>/<ddd>/<ddd>.pbf`.
pub fn get_tile_path(tile_base_dir: &Path, tile_id: GraphId) -> Result<PathBuf> {
    let file_name = GraphTile::file_suffix(tile_id, ".gph", None)
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let file_name = format!("{}pbf", &file_name[..file_name.len() - 3]);
    Ok(tile_base_dir.join(file_name))
}

fn chunk_path(tile_path: &Path, ext: u16) -> PathBuf {
    let mut s = tile_path.as_os_str().to_owned();
    s.push(format!(".{ext}"));
    PathBuf::from(s)
}

/// `to_local_pivot_sec`: seconds of a (local) date since the pivot date, optionally its last second.
fn to_local_pivot_sec(date: Date, end_of_day: bool) -> u32 {
    let days = days_from_civil(
        i32::from(date.year()),
        date.month() as u32,
        date.day() as u32,
    );
    let mut epoch = (days * SECONDS_PER_DAY - pivot_date()) as u32;
    if end_of_day {
        epoch = epoch.wrapping_add((SECONDS_PER_DAY - 1) as u32);
    }
    epoch
}

fn get_onestop_id_base(stop_id: &str, feed_name: &str) -> String {
    format!("{feed_name}_{stop_id}")
}

fn transit_tile_id(lat: f64, lon: f64) -> Result<GraphId> {
    let local_tiles = &TileHierarchy::levels()
        .last()
        .expect("tile hierarchy has levels")
        .tiles;
    let tileid = local_tiles.tile_id_yx(lat, lon);
    GraphId::try_new(
        tileid as u32,
        u32::from(TileHierarchy::get_transit_level().level),
        0,
    )
    .map_err(|e| MjolnirError::Runtime(format!("{e}: stop at {lat},{lon}")))
}

fn stop_lat(s: &gtfs::Stop) -> f64 {
    s.latitude.unwrap_or(0.0)
}

fn stop_lon(s: &gtfs::Stop) -> f64 {
    s.longitude.unwrap_or(0.0)
}

fn feed_dirs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| MjolnirError::io(dir.display().to_string(), e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            out.push(p.clone());
            feed_dirs(&p, out)?;
        }
    }
    Ok(())
}

/// `select_transit_tiles`: reads every feed below `gtfs_path` and sorts its entities into transit
/// tiles. The result is in processing order (most stations first, then by tile id).
pub fn select_transit_tiles(gtfs_path: &Path) -> Result<Vec<TileTransitInfo>> {
    let mut tile_map: HashMap<GraphId, TileTransitInfo> = HashMap::new();

    let mut dirs = Vec::new();
    feed_dirs(gtfs_path, &mut dirs)?;
    for feed_path in dirs {
        let is_empty = std::fs::read_dir(&feed_path).is_ok_and(|mut d| d.next().is_none());
        if is_empty {
            tracing::error!("Feed directory {} is empty", feed_path.display());
            continue;
        }
        let feed_name = feed_path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());

        tracing::info!("Loading {feed_name}");
        let feed = match Feed::read(&feed_path) {
            Ok(f) => f,
            Err(message) => {
                tracing::error!("Couldn't find a required file for feed {feed_name}: {message}");
                continue;
            }
        };
        tracing::info!("Done loading, now parsing {feed_name}");

        let stops = feed.get_stops();
        // 1st pass to add all the stations, so we can add stops to its children in a 2nd pass
        for stop in stops {
            if stop.location_type == gtfs::LocationType::StopArea {
                let graphid = transit_tile_id(stop_lat(stop), stop_lon(stop))?;
                let tile_info = tile_map
                    .entry(graphid)
                    .or_insert_with(|| TileTransitInfo::new(graphid));
                tile_info
                    .stations
                    .insert(FeedObject::new(&stop.id, &feed_name));
            }
        }

        // 2nd pass to add the platforms/stops
        for stop in stops {
            if stop.location_type != gtfs::LocationType::StopPoint
                && stop.location_type != gtfs::LocationType::StationEntrance
            {
                continue;
            }
            let graphid = transit_tile_id(stop_lat(stop), stop_lon(stop))?;
            let tile_info = tile_map
                .entry(graphid)
                .or_insert_with(|| TileTransitInfo::new(graphid));

            let parent_station = stop.parent_station.as_deref().unwrap_or("");
            let parent_key = FeedObject::new(parent_station, &feed_name);
            if tile_info.stations.contains(&parent_key) {
                tile_info
                    .station_children
                    .push((parent_key, stop.id.clone()));
            } else {
                // we don't have the parent station, if
                // 1) this stop has none or 2) its parent station is in another tile
                if let Some(parent) = feed.get_stop(parent_station)
                    && tile_info.graphid != transit_tile_id(stop_lat(parent), stop_lon(parent))?
                {
                    tracing::warn!(
                        "Station ID {parent_station} is not in stop {}'s tile: {}",
                        stop.id,
                        tile_info.graphid.value
                    );
                }
                let own = FeedObject::new(&stop.id, &feed_name);
                tile_info.stations.insert(own.clone());
                tile_info.station_children.push((own, stop.id.clone()));
            }

            for stop_time in feed.get_stop_times_for_stop(&stop.id) {
                // add trip, route, agency and service_id from stop_time
                let trip = feed.get_trip(&stop_time.trip_id);
                let route = trip.and_then(|t| feed.get_route(&t.route_id));
                let (Some(trip), Some(route)) = (trip, route) else {
                    tracing::error!("Missing trip or route or service_id for trip");
                    continue;
                };
                if trip.service_id.is_empty() {
                    tracing::error!("Missing trip or route or service_id for trip");
                    continue;
                }

                tile_info
                    .trips
                    .insert(FeedObject::new(&trip.id, &feed_name));
                tile_info
                    .routes
                    .insert(FeedObject::new(&route.id, &feed_name));

                // shapes are optional, don't keep non-existing shapes around
                if !shape_id(trip).is_empty() {
                    tile_info
                        .shapes
                        .insert(FeedObject::new(shape_id(trip), &feed_name));
                }
            }
        }

        tracing::info!(
            "Done parsing {} transit tiles for GTFS feed {feed_name}",
            tile_map.len()
        );
    }

    let mut tiles: Vec<TileTransitInfo> = tile_map.into_values().collect();
    tiles.sort_by(|a, b| {
        b.stations
            .len()
            .cmp(&a.stations.len())
            .then(a.graphid.value.cmp(&b.graphid.value))
    });
    Ok(tiles)
}

/// The feeds one tile needs, read lazily (`feed_cache_t`).
struct FeedCache {
    cache: HashMap<String, Feed>,
    gtfs_dir: PathBuf,
}

impl FeedCache {
    fn new(gtfs_dir: &Path) -> Self {
        FeedCache {
            cache: HashMap::new(),
            gtfs_dir: gtfs_dir.to_path_buf(),
        }
    }

    fn load(&mut self, feed: &str) -> Result<()> {
        if !self.cache.contains_key(feed) {
            let f = Feed::read(&self.gtfs_dir.join(feed))
                .map_err(|e| MjolnirError::Runtime(format!("Couldn't read feed {feed}: {e}")))?;
            self.cache.insert(feed.to_string(), f);
        }
        Ok(())
    }

    fn get(&self, feed: &str) -> &Feed {
        &self.cache[feed]
    }
}

fn graphid_minus_one(id: GraphId) -> u64 {
    id.value.wrapping_sub(1)
}

#[allow(clippy::too_many_arguments)]
fn setup_stops(
    tile: &mut Transit,
    tile_stop: &gtfs::Stop,
    node_id: &mut GraphId,
    platform_node_ids: &mut HashMap<FeedObject, GraphId>,
    feed_name: &str,
    node_type: NodeType,
    is_generated: bool,
    prev_id: GraphId,
) {
    let mut node = Node {
        lon: Some(stop_lon(tile_stop)),
        lat: Some(stop_lat(tile_stop)),
        r#type: Some(u32::from(node_type.0)),
        graphid: Some(node_id.value),
        ..Default::default()
    };
    if node_type == NodeType::TransitEgress {
        // in/egresses need accessibility set so that transit connect edges inherit that access
        node.traversability = Some(u32::from(Traversability::Both.0));
    } else {
        node.prev_type_graphid = Some(if prev_id.is_valid() {
            prev_id.value
        } else {
            graphid_minus_one(*node_id)
        });
    }
    node.name = Some(tile_stop.name.clone().unwrap_or_default());
    node.timezone = Some(tile_stop.timezone.clone().unwrap_or_default());
    node.wheelchair_boarding = Some(tile_stop.wheelchair_boarding == gtfs::Availability::Available);
    node.generated = Some(is_generated);
    let onestop_base = get_onestop_id_base(&tile_stop.id, feed_name);
    node.onestop_id = Some(if is_generated {
        format!("{onestop_base}_{}", node_type.as_str())
    } else {
        onestop_base
    });
    if node_type == NodeType::MultiUseTransitPlatform {
        platform_node_ids.insert(FeedObject::new(&tile_stop.id, feed_name), *node_id);
    }
    tile.nodes.push(node);
    node_id.increment();
}

/// `write_stops`: egress, station and platform nodes per station. Returns the graph id of every
/// platform in the tile keyed by its GTFS id.
fn write_stops(
    tile: &mut Transit,
    tile_info: &TileTransitInfo,
    feeds: &FeedCache,
) -> Result<HashMap<FeedObject, GraphId>> {
    let mut node_id = tile_info.graphid;
    let mut platform_node_ids = HashMap::new();
    // libstdc++'s unordered_multimap puts a new element in front of its equal keys
    let children: Vec<&(FeedObject, String)> = tile_info.station_children.iter().rev().collect();
    let missing = |id: &str| MjolnirError::Runtime(format!("Stop {id} not found in its feed"));

    for station in tile_info.stations.iter() {
        let feed = feeds.get(&station.feed);
        let station_as_stop = feed
            .get_stop(&station.id)
            .ok_or_else(|| missing(&station.id))?;
        let station_children = || {
            children
                .iter()
                .filter(|(parent, _)| parent == station)
                .filter_map(|(_, child)| feed.get_stop(child))
        };

        // Add the Egress
        let node_count = tile.nodes.len();
        for child_stop in station_children() {
            if child_stop.location_type == gtfs::LocationType::StationEntrance {
                setup_stops(
                    tile,
                    child_stop,
                    &mut node_id,
                    &mut platform_node_ids,
                    &station.feed,
                    NodeType::TransitEgress,
                    false,
                    GraphId::INVALID,
                );
            }
        }
        // We require an in/egress so if we didnt add one we need to fake one
        if tile.nodes.len() == node_count {
            setup_stops(
                tile,
                station_as_stop,
                &mut node_id,
                &mut platform_node_ids,
                &station.feed,
                NodeType::TransitEgress,
                true,
                GraphId::INVALID,
            );
        }

        // Add the Station
        let prev_id = GraphId {
            value: tile.nodes[node_count].graphid.unwrap_or_default(),
        };
        let generated = station_as_stop.location_type != gtfs::LocationType::StopArea;
        setup_stops(
            tile,
            station_as_stop,
            &mut node_id,
            &mut platform_node_ids,
            &station.feed,
            NodeType::TransitStation,
            generated,
            prev_id,
        );

        // Add the Platform
        let node_count = tile.nodes.len();
        let prev_id = GraphId {
            value: tile
                .nodes
                .last()
                .and_then(|n| n.graphid)
                .unwrap_or_default(),
        };
        for child_stop in station_children() {
            if child_stop.location_type == gtfs::LocationType::StopPoint {
                setup_stops(
                    tile,
                    child_stop,
                    &mut node_id,
                    &mut platform_node_ids,
                    &station.feed,
                    NodeType::MultiUseTransitPlatform,
                    false,
                    prev_id,
                );
            }
        }
        if tile.nodes.len() == node_count {
            tracing::error!("Generated platform for station {}", station_as_stop.id);
            setup_stops(
                tile,
                station_as_stop,
                &mut node_id,
                &mut platform_node_ids,
                &station.feed,
                NodeType::MultiUseTransitPlatform,
                true,
                prev_id,
            );
        }
    }
    Ok(platform_node_ids)
}

/// `get_stop_pair_dist`: the distance along the shape where the stop projects.
fn get_stop_pair_dist(
    stop_connect: &gtfs::Stop,
    trip_shape: &[gtfs::Shape],
    point_stop_time: &gtfs::RawStopTime,
) -> f32 {
    let shape_dist_traveled = point_stop_time.shape_dist_traveled.unwrap_or(0.0);
    if shape_dist_traveled > 0.0 {
        return shape_dist_traveled;
    } else if trip_shape.is_empty() {
        return 0.0;
    }

    let mut dist_traveled: f32 = 0.0;
    let mut final_dist_traveled: f32 = 0.0;
    let mut min_sq_distance = f32::INFINITY;

    let stop_point = PointLL::new(stop_lon(stop_connect), stop_lat(stop_connect));
    let project = Projector::new(&stop_point);
    for pair in trip_shape.windows(2) {
        let origin_point = PointLL::new(pair[0].longitude, pair[0].latitude);
        let dest_point = PointLL::new(pair[1].longitude, pair[1].latitude);

        let proj_point = project.project(&origin_point, &dest_point);
        let sq_distance = project.approx.distance_squared(&proj_point) as f32;

        let segment_length = origin_point.distance(&dest_point) as f32;
        dist_traveled += segment_length;

        let proj_approx = DistanceApproximator::new(&proj_point);
        if sq_distance < min_sq_distance {
            min_sq_distance = sq_distance;
            final_dist_traveled = if proj_approx.distance_squared(&origin_point)
                > proj_approx.distance_squared(&dest_point)
            {
                dist_traveled
            } else {
                dist_traveled - segment_length
            };
        }
    }
    final_dist_traveled
}

/// The ids `write_stop_pair` draws from the shared `unique_transit_t` counters, recorded per stop
/// pair and resolved once every tile is built.
#[derive(Debug, Clone)]
struct PendingIds {
    trip_id: String,
    block_id: Option<String>,
}

/// A pbf chunk plus the pending trip/block ids of its stop pairs (same order).
struct Chunk {
    path: PathBuf,
    tile: Transit,
    pending: Vec<PendingIds>,
}

#[allow(clippy::too_many_arguments)]
fn write_stop_pair(
    tile: &mut Transit,
    pending: &mut Vec<PendingIds>,
    tile_info: &TileTransitInfo,
    feed_trip: &FeedObject,
    feed: &Feed,
    platform_node_ids: &HashMap<FeedObject, GraphId>,
    tile_nodes: &[Node],
    routes_ids: &HashMap<FeedObject, usize>,
) -> Result<bool> {
    let mut dangles = false;
    let curr_feed_path = &feed_trip.feed;

    let (Some(curr_trip), Some(trip_calendar)) = (
        feed.get_trip(&feed_trip.id),
        feed.get_trip(&feed_trip.id)
            .and_then(|t| feed.get_calendar_item(&t.service_id)),
    ) else {
        tracing::error!(
            "Feed {}, trip ID{} can't be found or has no calendar.txt entry, skipping...",
            feed_trip.feed,
            feed_trip.id
        );
        return Ok(false);
    };
    let trip_cal_dates = feed.get_calendar_dates(&curr_trip.service_id);

    let dow_mask = availability(trip_calendar);
    let curr_frequencies = feed.get_frequencies(&curr_trip.id);
    let curr_shape = feed.get_shape(shape_id(curr_trip));
    let pbf_shape = tile_info
        .shapes
        .get(&FeedObject::new(shape_id(curr_trip), &feed_trip.feed));

    let node_at = |id: GraphId| &tile_nodes[id.id() as usize];
    let stop_times = feed.get_stop_times_for_trip(&feed_trip.id);
    for pair in stop_times.windows(2) {
        let (origin_stop_time, dest_stop_time) = (&pair[0], &pair[1]);
        let origin_stop_id = &origin_stop_time.stop_id;
        let dest_stop_id = &dest_stop_time.stop_id;
        let missing = |id: &str| MjolnirError::Runtime(format!("Stop {id} not found in its feed"));
        let origin_stop = feed
            .get_stop(origin_stop_id)
            .ok_or_else(|| missing(origin_stop_id))?;
        let dest_stop = feed
            .get_stop(dest_stop_id)
            .ok_or_else(|| missing(dest_stop_id))?;
        let origin_graphid = platform_node_ids
            .get(&FeedObject::new(origin_stop_id, curr_feed_path))
            .copied();
        let dest_graphid = platform_node_ids
            .get(&FeedObject::new(dest_stop_id, curr_feed_path))
            .copied();

        // if it's not in the tile, we can't do anything else than take it's gtfs stop_id
        let origin_onestop_id = origin_graphid.map_or_else(
            || get_onestop_id_base(origin_stop_id, &feed_trip.feed),
            |id| node_at(id).onestop_id.clone().unwrap_or_default(),
        );
        let dest_onestop_id = dest_graphid.map_or_else(
            || get_onestop_id_base(dest_stop_id, &feed_trip.feed),
            |id| node_at(id).onestop_id.clone().unwrap_or_default(),
        );
        let origin_is_generated =
            origin_graphid.is_some_and(|id| node_at(id).generated.unwrap_or(false));
        let dest_is_generated =
            dest_graphid.is_some_and(|id| node_at(id).generated.unwrap_or(false));

        // check if this stop_pair (the origin of the pair) is inside the current tile
        if !((origin_graphid.is_some() || dest_graphid.is_some())
            && origin_stop_time.trip_id == dest_stop_time.trip_id)
        {
            continue;
        }

        let mut stop_pair = StopPair {
            service_days_of_week: [1u8, 2, 4, 8, 16, 32, 64]
                .iter()
                .map(|day| day & dow_mask != 0)
                .collect(),
            ..Default::default()
        };

        let mut had_added_date = false;
        for cal in trip_cal_dates {
            let d = to_local_pivot_sec(cal.date, false);
            if cal.exception_type == gtfs::Exception::Added {
                stop_pair.service_added_dates.push(d);
                had_added_date = true;
            } else {
                stop_pair.service_except_dates.push(d);
            }
        }

        if dow_mask == 0 && !had_added_date {
            tracing::warn!(
                "Service ID {} has no valid calendar or calendar_dates entry, skipping...",
                curr_trip.service_id
            );
            continue;
        }

        if !curr_shape.is_empty() {
            stop_pair.shape_id = pbf_shape.map(|s| s as u32);
        }

        stop_pair.service_start_date = Some(to_local_pivot_sec(trip_calendar.start_date, false));
        stop_pair.service_end_date = Some(to_local_pivot_sec(trip_calendar.end_date, true));

        dangles = dangles || origin_graphid.is_none() || dest_graphid.is_none();
        stop_pair.bikes_allowed =
            Some(curr_trip.bikes_allowed == gtfs::BikesAllowedType::AtLeastOneBike);

        let block_id = curr_trip.block_id.as_deref().unwrap_or("");
        let block_id = (!block_id.is_empty()).then(|| block_id.to_string());
        if block_id.is_some() {
            // resolved in order once all tiles are built
            stop_pair.block_id = Some(0);
        }

        stop_pair.destination_arrival_time = Some(dest_stop_time.arrival_time.unwrap_or(0));
        stop_pair.origin_departure_time = Some(origin_stop_time.departure_time.unwrap_or(0));

        let dist = get_stop_pair_dist(origin_stop, curr_shape, origin_stop_time);
        if dist != 0.0 {
            stop_pair.origin_dist_traveled = Some(dist);
        }
        let dist = get_stop_pair_dist(dest_stop, curr_shape, dest_stop_time);
        if dist != 0.0 {
            stop_pair.destination_dist_traveled = Some(dist);
        }

        if let Some(id) = origin_graphid {
            // a generated platform is the node after the station the lookup returned
            stop_pair.origin_graphid = Some(id.offset(u64::from(origin_is_generated)).value);
        }
        if let Some(id) = dest_graphid {
            stop_pair.destination_graphid = Some(id.offset(u64::from(dest_is_generated)).value);
        }

        let route_key = FeedObject::new(&curr_trip.route_id, curr_feed_path);
        let route_index = routes_ids.get(&route_key).ok_or_else(|| {
            MjolnirError::Runtime(format!("Route {} not in tile", curr_trip.route_id))
        })?;
        stop_pair.route_index = Some(*route_index as u32);
        stop_pair.trip_headsign = Some(curr_trip.trip_headsign.clone().unwrap_or_default());
        // trips should never have ID=0, resolved in order once all tiles are built
        stop_pair.trip_id = Some(0);
        stop_pair.wheelchair_accessible =
            Some(curr_trip.wheelchair_accessible == gtfs::Availability::Available);

        if let Some(freq) = curr_frequencies.first() {
            if curr_frequencies.len() > 1 {
                tracing::warn!(
                    "More than one frequencies based schedule for {}",
                    curr_trip.id
                );
            }
            // the C++ formats the GTFS time and parses it back with seconds_from_midnight
            stop_pair.frequency_end_time = Some(freq.end_time);
            stop_pair.frequency_headway_seconds = Some(freq.headway_secs);
        }

        stop_pair.origin_onestop_id = Some(origin_onestop_id);
        stop_pair.destination_onestop_id = Some(dest_onestop_id);
        tile.stop_pairs.push(stop_pair);
        pending.push(PendingIds {
            trip_id: curr_trip.id.clone(),
            block_id,
        });
    }

    Ok(dangles)
}

/// `write_routes`: the tile's routes in index order.
fn write_routes(
    tile: &mut Transit,
    tile_info: &TileTransitInfo,
    feeds: &FeedCache,
) -> Result<HashMap<FeedObject, usize>> {
    let mut routes_ids = HashMap::new();
    for (idx, feed_route) in tile_info.routes.iter().enumerate() {
        let feed = feeds.get(&feed_route.feed);
        let curr_route = feed.get_route(&feed_route.id).ok_or_else(|| {
            MjolnirError::Runtime(format!("Route {} not found in its feed", feed_route.id))
        })?;
        let agency_id = curr_route.agency_id.as_deref().unwrap_or("");
        let agency = feed.get_agency(agency_id);
        let color = |c: Option<rgb::RGB8>| {
            c.map_or(0, |c| {
                u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
            })
        };
        tile.routes.push(Route {
            name: Some(curr_route.short_name.clone().unwrap_or_default()),
            onestop_id: Some(get_onestop_id_base(&curr_route.id, &feed_route.feed)),
            operated_by_name: Some(agency.map_or_else(String::new, |a| a.name.clone())),
            operated_by_onestop_id: Some(get_onestop_id_base(agency_id, &feed_route.feed)),
            operated_by_website: Some(agency.map_or_else(String::new, |a| a.url.clone())),
            route_color: Some(color(curr_route.color)),
            route_desc: Some(curr_route.desc.clone().unwrap_or_default()),
            route_long_name: Some(curr_route.long_name.clone().unwrap_or_default()),
            route_text_color: Some(color(curr_route.text_color)),
            vehicle_type: Some(route_type_value(curr_route.route_type)),
        });
        routes_ids.insert(feed_route.clone(), idx);
    }
    Ok(routes_ids)
}

/// The GTFS `route_type` integer.
fn route_type_value(t: gtfs::RouteType) -> i32 {
    i32::from(match t {
        gtfs::RouteType::Tramway => 0,
        gtfs::RouteType::Subway => 1,
        gtfs::RouteType::Rail => 2,
        gtfs::RouteType::Bus => 3,
        gtfs::RouteType::Ferry => 4,
        gtfs::RouteType::CableCar => 5,
        gtfs::RouteType::Gondola => 6,
        gtfs::RouteType::Funicular => 7,
        gtfs::RouteType::Extended(e) => e as i16,
        gtfs::RouteType::Other(i) => i,
    })
}

/// `write_shapes`: the tile's shapes, 7-bit encoded.
fn write_shapes(tile: &mut Transit, tile_info: &TileTransitInfo, feeds: &FeedCache) {
    for (idx, feed_shape) in tile_info.shapes.iter().enumerate() {
        let feed = feeds.get(&feed_shape.feed);
        let trip_shape: Vec<PointLL> = feed
            .get_shape(&feed_shape.id)
            .iter()
            .map(|p| PointLL::new(p.longitude, p.latitude))
            .collect();
        tile.shapes.push(Shape {
            shape_id: Some(idx as u32),
            encoded_shape: Some(encode7_default(&trip_shape)),
        });
    }
}

/// `ingest_tiles` for one tile: the pbf chunks to write and whether a stop pair dangles.
fn ingest_tile(
    gtfs_dir: &Path,
    transit_dir: &Path,
    pbf_trip_limit: u32,
    current: &TileTransitInfo,
) -> Result<(Vec<Chunk>, bool)> {
    let mut chunks = Vec::new();
    let mut tile = Transit::default();
    let mut pending = Vec::new();
    let mut dangles = false;
    let mut ext: u16 = 0;

    let tile_path = get_tile_path(transit_dir, current.graphid)?;
    let mut current_path = tile_path.clone();

    // collect all the feeds in this tile
    let mut feeds = FeedCache::new(gtfs_dir);
    for route in current.routes.iter() {
        feeds.load(&route.feed)?;
    }
    for item in current.stations.iter().chain(current.trips.iter()) {
        feeds.load(&item.feed)?;
    }

    let routes_ids = write_routes(&mut tile, current, &feeds)?;
    write_shapes(&mut tile, current, &feeds);
    let platform_node_ids = write_stops(&mut tile, current, &feeds)?;

    // keep the tile's nodes, they'll be cleared if we exceed the config's trip_limit
    let tile_nodes = tile.nodes.clone();
    let mut trip_count: u32 = 0;
    for trip in current.trips.iter() {
        trip_count += 1;
        dangles = write_stop_pair(
            &mut tile,
            &mut pending,
            current,
            trip,
            feeds.get(&trip.feed),
            &platform_node_ids,
            &tile_nodes,
            &routes_ids,
        )? || dangles;

        if trip_count >= pbf_trip_limit {
            chunks.push(Chunk {
                path: current_path,
                tile: std::mem::take(&mut tile),
                pending: std::mem::take(&mut pending),
            });
            trip_count = 0;
            current_path = chunk_path(&tile_path, ext);
            ext += 1;
        }
    }

    // write the last tile
    if !tile.stop_pairs.is_empty() {
        chunks.push(Chunk {
            path: current_path,
            tile,
            pending,
        });
    }
    Ok((chunks, dangles))
}

fn thread_pool(config: &Config) -> Result<rayon::ThreadPool> {
    let hw = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    let threads = config
        .get_or::<u32>("mjolnir.concurrency", hw.max(1))
        .max(1);
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads as usize)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))
}

/// `ingest_transit`: writes the transit pbf tiles from the GTFS feeds in
/// `mjolnir.transit_feeds_dir` to `mjolnir.transit_dir`. Returns the tiles with stop pairs that
/// reach into other tiles.
pub fn ingest_transit(config: &Config) -> Result<Vec<GraphId>> {
    // remove transit directory if it exists
    let transit_dir = PathBuf::from(config.get::<String>("mjolnir.transit_dir")?);
    if transit_dir.exists() && std::fs::read_dir(&transit_dir).is_ok_and(|mut d| d.next().is_some())
    {
        tracing::warn!(
            "Non-empty {} will be purged of tiles",
            transit_dir.display()
        );
        std::fs::remove_dir_all(&transit_dir)
            .map_err(|e| MjolnirError::io(transit_dir.display().to_string(), e))?;
    }

    let gtfs_dir = PathBuf::from(config.get::<String>("mjolnir.transit_feeds_dir")?);
    let pool = thread_pool(config)?;

    tracing::info!("Tiling GTFS Feeds");
    let tiles = select_transit_tiles(&gtfs_dir)?;
    if tiles.is_empty() {
        return Err(MjolnirError::Runtime(
            "Couldn't find any usable GTFS feeds.".to_string(),
        ));
    }
    tracing::info!(
        "Writing {} transit pbf tiles with {} threads...",
        tiles.len(),
        pool.current_num_threads()
    );

    let pbf_trip_limit = config.get::<u32>("mjolnir.transit_pbf_limit")?;
    let built: Vec<Result<(Vec<Chunk>, bool)>> = pool.install(|| {
        tiles
            .par_iter()
            .map(|t| ingest_tile(&gtfs_dir, &transit_dir, pbf_trip_limit, t))
            .collect()
    });

    // number trips and blocks in tile order, as a single C++ worker would
    let mut trips: HashMap<String, u32> = HashMap::new();
    let mut block_ids: HashMap<String, u32> = HashMap::new();
    let mut dangling = Vec::new();
    for (info, result) in tiles.iter().zip(built) {
        let (chunks, dangles) = result?;
        for mut chunk in chunks {
            for (stop_pair, ids) in chunk.tile.stop_pairs.iter_mut().zip(&chunk.pending) {
                if let Some(block) = &ids.block_id {
                    let next = block_ids.len() as u32 + 1;
                    stop_pair.block_id = Some(*block_ids.entry(block.clone()).or_insert(next));
                }
                let next = trips.len() as u32 + 1;
                stop_pair.trip_id = Some(*trips.entry(ids.trip_id.clone()).or_insert(next));
            }
            tracing::info!("Writing {}", chunk.path.display());
            write_pbf(&chunk.tile, &chunk.path)?;
        }
        if dangles {
            dangling.push(info.graphid);
        }
    }

    tracing::info!("Finished");
    Ok(dangling)
}

/// `dist_sort_t`: tiles by distance of their centers from `center`'s, then by tile id.
fn sort_by_distance(center: GraphId, tiles: &mut [GraphId]) {
    let grid = &TileHierarchy::get_transit_level().tiles;
    let center_ll = grid.tile_bounds_id(center.tileid() as i32).center();
    let dist = |id: &GraphId| center_ll.distance(&grid.tile_bounds_id(id.tileid() as i32).center());
    tiles.sort_by(|a, b| {
        let (da, db) = (dist(a), dist(b));
        if da == db {
            a.tileid().cmp(&b.tileid())
        } else {
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        }
    });
}

/// Fills in the graph ids of one dangling tile's stop pairs from its neighbors; returns the
/// stitched chunks to write.
fn stitch_tile(
    transit_dir: &Path,
    all_tiles: &[GraphId],
    current: GraphId,
) -> Result<Vec<(PathBuf, Transit)>> {
    // generated nodes have their node type appended to the onestop id
    let stop_id_from_onestop_id = |n_oid: &str, node_type: NodeType, is_generated: bool| {
        if is_generated {
            let cut = n_oid.len().saturating_sub(node_type.as_str().len());
            n_oid.get(..cut).unwrap_or(n_oid).to_string()
        } else {
            n_oid.to_string()
        }
    };

    let tile_path = get_tile_path(transit_dir, current)?;
    let mut current_path = tile_path.clone();
    let mut ext: u16 = 0;
    let mut out = Vec::new();

    loop {
        let mut tile = read_pbf(&current_path)?;
        let mut needed: HashMap<String, GraphId> = HashMap::new();
        for stop_pair in &tile.stop_pairs {
            if stop_pair.origin_graphid.is_none() {
                needed
                    .entry(stop_pair.origin_onestop_id().to_string())
                    .or_insert(GraphId::INVALID);
            }
            if stop_pair.destination_graphid.is_none() {
                needed
                    .entry(stop_pair.destination_onestop_id().to_string())
                    .or_insert(GraphId::INVALID);
            }
        }

        let mut unchecked: Vec<GraphId> = all_tiles.to_vec();
        sort_by_distance(current, &mut unchecked);
        // the first one will have to be the same tile as current, so skip it
        let mut found = 0usize;
        for neighbor_id in unchecked.into_iter().skip(1) {
            if found >= needed.len() {
                break;
            }
            let neighbor = read_pbf(&get_tile_path(transit_dir, neighbor_id)?)?;
            for node in &neighbor.nodes {
                let node_type = NodeType(node.r#type() as u8);
                if node_type != NodeType::MultiUseTransitPlatform {
                    continue;
                }
                let key = stop_id_from_onestop_id(node.onestop_id(), node_type, node.generated());
                if let Some(id) = needed.get_mut(&key) {
                    id.value = node.graphid();
                    found += 1;
                }
            }
        }

        let mut not_found: HashSet<String> = HashSet::new();
        for stop_pair in &mut tile.stop_pairs {
            for origin in [true, false] {
                let (graphid, onestop) = if origin {
                    (&mut stop_pair.origin_graphid, &stop_pair.origin_onestop_id)
                } else {
                    (
                        &mut stop_pair.destination_graphid,
                        &stop_pair.destination_onestop_id,
                    )
                };
                let onestop = onestop.as_deref().unwrap_or("");
                if graphid.is_some() {
                    continue;
                }
                let found_stop = needed[onestop];
                if found_stop.is_valid() {
                    *graphid = Some(found_stop.value);
                } else if not_found.insert(onestop.to_string()) {
                    tracing::error!("Stop not found: {onestop}");
                }
            }
        }
        tracing::info!(
            "{} stitched {found} of {} stops",
            current_path.display(),
            needed.len()
        );
        out.push((current_path, tile));
        current_path = chunk_path(&tile_path, ext);
        ext += 1;
        if !current_path.exists() {
            break;
        }
    }
    Ok(out)
}

fn collect_pbf_tiles(dir: &Path, out: &mut Vec<GraphId>) -> Result<()> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| MjolnirError::io(dir.display().to_string(), e))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_pbf_tiles(&path, out)?;
        } else if path.is_file() && path.extension().is_some_and(|e| e == "pbf") {
            let id = GraphId::from_tile_path(&path.to_string_lossy())
                .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
            out.push(id);
        }
    }
    Ok(())
}

/// `stitch_transit`: connects the stop pairs of `dangling_tiles` to the platforms of the
/// tiles they reach into.
pub fn stitch_transit(config: &Config, dangling_tiles: &[GraphId]) -> Result<()> {
    let pool = thread_pool(config)?;
    let transit_dir = PathBuf::from(config.get::<String>("mjolnir.transit_dir")?);

    let mut all_tiles = Vec::new();
    collect_pbf_tiles(&transit_dir, &mut all_tiles)?;
    all_tiles.sort_by_key(|id| id.value);
    all_tiles.dedup();

    tracing::info!(
        "Stitching {} transit tiles with {} threads...",
        dangling_tiles.len(),
        pool.current_num_threads()
    );

    // neighbors only contribute their (unchanged) nodes, so stitch everything then write
    let stitched: Vec<Result<Vec<(PathBuf, Transit)>>> = pool.install(|| {
        dangling_tiles
            .par_iter()
            .map(|&t| stitch_tile(&transit_dir, &all_tiles, t))
            .collect()
    });
    for result in stitched {
        for (path, tile) in result? {
            write_pbf(&tile, &path)?;
        }
    }

    tracing::info!("Finished");
    Ok(())
}

/// `read_pbf`: a transit tile from its protobuf file.
pub fn read_pbf(file_name: &Path) -> Result<Transit> {
    let buffer = std::fs::read(file_name)
        .map_err(|_| MjolnirError::Runtime(format!("Couldn't load {}", file_name.display())))?;
    proto::lenient::decode::<Transit>(&buffer)
        .map_err(|_| MjolnirError::Runtime(format!("Couldn't load {}", file_name.display())))
}

/// `write_pbf`: writes the tile unless it has no stop pairs, routes or shapes.
pub fn write_pbf(tile: &Transit, transit_tile: &Path) -> Result<()> {
    if tile.stop_pairs.is_empty() && tile.routes.is_empty() && tile.shapes.is_empty() {
        tracing::warn!(
            "{} had no data and will not be stored",
            transit_tile.display()
        );
        return Ok(());
    }

    if let Some(parent) = transit_tile.parent()
        && !parent.exists()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| MjolnirError::io(parent.display().to_string(), e))?;
    }
    std::fs::write(transit_tile, tile.encode_to_vec())
        .map_err(|e| MjolnirError::io(transit_tile.display().to_string(), e))?;

    if !tile.routes.is_empty()
        && !tile.nodes.is_empty()
        && !tile.stop_pairs.is_empty()
        && !tile.shapes.is_empty()
    {
        tracing::info!(
            "{} had {} nodes {} routes {} shapes {} stop pairs",
            transit_tile.display(),
            tile.nodes.len(),
            tile.routes.len(),
            tile.shapes.len(),
            tile.stop_pairs.len()
        );
    } else {
        tracing::info!(
            "{} had {} stop pairs",
            transit_tile.display(),
            tile.stop_pairs.len()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use baldr::datetime::seconds_from_midnight;

    #[test]
    fn seconds_from_midnight_matches_gtfs_times() {
        // the C++ round-trips frequency end times through seconds_from_midnight
        assert_eq!(seconds_from_midnight("22:00:00").unwrap(), 22 * 3600);
        assert_eq!(seconds_from_midnight("25:30:00").unwrap(), 25 * 3600 + 1800);
    }
}
