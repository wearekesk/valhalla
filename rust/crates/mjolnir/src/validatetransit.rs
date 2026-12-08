//! Port of `valhalla/mjolnir/validatetransit.h` / `src/mjolnir/validatetransit.cc`: walks the
//! transit lines of the transit level tiles to check one-stop tests.
//!
//! C++ splits the tiles over `hardware_concurrency()` threads that each keep their own
//! passed/failed maps, so its failure count depends on the machine. The tiles are walked here in
//! graph id order with one set of maps, which equals the C++ result with a single thread.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use baldr::datetime::{
    day_of_week_mask, days_from_pivot_date, get_formatted_date, seconds_from_midnight,
};
use baldr::graphconstants::{NodeType, Use};
use baldr::transit::{K_FIXED_SCHEDULE, K_FREQUENCY_SCHEDULE};
use baldr::{GraphId, GraphTile, TileHierarchy, TransitDeparture};
use config::Config;

use crate::convert_transit::walk_files;
use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::read_tile;
use crate::servicedays::get_testing_date_time;
use crate::util::remove_double_quotes;

/// `OneStopTest`: ordered by origin only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OneStopTest {
    pub origin: String,
    pub destination: String,
    pub route_id: String,
    pub date_time: String,
}

/// `std::sort(onestoptests)` with `OneStopTest::operator<` (libstdc++ order for equal origins).
pub fn sort_tests(tests: &mut [OneStopTest]) {
    crate::cxx::sort_by_less(tests, |a, b| a.origin < b.origin);
}

/// `boost::char_separator` tokens: empty tokens are dropped.
fn tokens(line: &str, sep: char) -> impl Iterator<Item = &str> {
    line.split(sep).filter(|t| !t.is_empty())
}

/// `ParseTestFile`: `origin,destination,route_id[,date_time]` per line.
pub fn parse_test_file(filename: &Path) -> Vec<OneStopTest> {
    let default_date_time = get_testing_date_time();
    let Ok(content) = std::fs::read(filename) else {
        println!("One stop test file: {} not found", filename.display());
        return Vec::new();
    };
    let content = String::from_utf8_lossy(&content);
    let mut tests = Vec::new();
    for line in content.split_terminator('\n') {
        let mut t = OneStopTest::default();
        for (field_num, tok) in tokens(line, ',').enumerate() {
            match field_num {
                0 => t.origin = remove_double_quotes(tok),
                1 => t.destination = remove_double_quotes(tok),
                2 => t.route_id = remove_double_quotes(tok),
                3 => t.date_time = remove_double_quotes(tok),
                _ => {}
            }
        }
        if t.date_time.is_empty() {
            t.date_time.clone_from(&default_date_time);
        }
        tests.push(t);
    }
    tests
}

/// `ParseLogFile`: the test lines generated from a route log (C++ prints them to stdout).
pub fn parse_log_file(filename: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(content) = std::fs::read(filename) else {
        out.push(format!(
            "One stop test file: {} not found",
            filename.display()
        ));
        return out;
    };
    let content = String::from_utf8_lossy(&content);
    let (mut type_, mut origin, mut dest, mut route_s) =
        (String::new(), String::new(), String::new(), String::new());
    let mut route = false;
    for line in content.split_terminator('\n') {
        for (field_num, tok) in tokens(line, ' ').enumerate() {
            match field_num {
                2 => type_ = remove_double_quotes(tok),
                3 => {
                    if type_ == "[ANALYTICS]" {
                        let o_s = remove_double_quotes(tok);
                        let (mut transit, mut value) = (String::new(), String::new());
                        // find_last_of("::") finds the last ':'
                        if let Some(found) = o_s.rfind(':') {
                            // substr(0, found - 1): npos (the whole string) when found is 0
                            transit = if found == 0 {
                                o_s.clone()
                            } else {
                                o_s[..found - 1].to_string()
                            };
                            value = o_s[found + 1..].to_string();
                        }
                        if transit == "transit_route_stopid" {
                            if route {
                                out.push(format!("{origin},{dest},{route_s}"));
                                origin.clear();
                                dest.clear();
                                route_s.clear();
                            }
                            route_s = value;
                            route = true;
                        } else if transit == "transit_stopid" {
                            if route && origin.is_empty() {
                                origin = value;
                            } else {
                                dest = value;
                            }
                        }
                    } else if type_ == "[INFO]" {
                        origin.clear();
                        dest.clear();
                        route_s.clear();
                        type_.clear();
                        route = false;
                    } else if route {
                        out.push(format!("{origin},{dest},{route_s}"));
                        origin.clear();
                        dest.clear();
                        route_s.clear();
                        type_.clear();
                        route = false;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// `GraphTile::GetNextDeparture`: the next valid departure of a line at or after `current_time`.
#[allow(clippy::too_many_arguments)]
pub fn get_next_departure(
    tile: &GraphTile,
    lineid: u32,
    current_time: u32,
    day: u32,
    dow: u32,
    date_before_tile: bool,
    wheelchair: bool,
    bicycle: bool,
) -> Option<TransitDeparture> {
    let deps = tile.transit_departures();
    let count = deps.len();
    if count == 0 {
        return None;
    }
    let (mut low, mut high) = (0i64, count as i64 - 1);
    let mut found = count;
    while low <= high {
        let mid = (low + high) / 2;
        let dep = &deps[mid as usize];
        if lineid == dep.lineid()
            && ((current_time <= dep.departure_time() && dep.departure_type() == K_FIXED_SCHEDULE)
                || (current_time <= dep.end_time() && dep.departure_type() == K_FREQUENCY_SCHEDULE))
        {
            found = mid as usize;
            high = mid - 1;
        } else if lineid < dep.lineid() {
            high = mid - 1;
        } else {
            low = mid + 1;
        }
    }
    let schedules = tile.transit_schedules();
    while found < count && deps[found].lineid() == lineid {
        let d = &deps[found];
        found += 1;
        let valid = schedules
            .get(d.schedule_index() as usize)
            .is_some_and(|s| s.is_valid(day, dow, date_before_tile));
        if (wheelchair && !d.wheelchair_accessible())
            || (bicycle && !d.bicycle_accessible())
            || !valid
        {
            continue;
        }
        if d.departure_type() == K_FIXED_SCHEDULE {
            return Some(*d);
        }
        let mut departure_time = d.departure_time();
        let end_time = d.end_time();
        let frequency = d.frequency();
        while departure_time < current_time && departure_time < end_time {
            departure_time += frequency;
        }
        if departure_time >= end_time {
            continue;
        }
        return TransitDeparture::new_frequency(
            d.lineid(),
            d.tripid(),
            d.routeindex(),
            d.blockid(),
            d.headsign_offset(),
            departure_time,
            d.end_time(),
            d.frequency(),
            d.elapsed_time(),
            d.schedule_index(),
            d.wheelchair_accessible(),
            d.bicycle_accessible(),
        )
        .ok();
    }
    None
}

/// Tiles read from the transit tile dir.
struct TileCache {
    dir: PathBuf,
    tiles: HashMap<GraphId, GraphTile>,
}

impl TileCache {
    fn get(&mut self, id: GraphId) -> Result<GraphTile> {
        let base = id.tile_base();
        if let Some(t) = self.tiles.get(&base) {
            return Ok(t.clone());
        }
        let t = read_tile(&self.dir, base)?
            .ok_or_else(|| MjolnirError::Runtime(format!("Missing tile {base}")))?;
        self.tiles.insert(base, t.clone());
        Ok(t)
    }
}

fn station_name_of(tile: &GraphTile, node_idx: usize) -> Result<String> {
    let n = tile.node(node_idx)?;
    for z in 0..n.edge_count() as usize {
        let de = tile.directededge(n.edge_index() as usize + z)?;
        if de.use_type() == Use::PlatformConnection {
            let end = tile.node(de.endnode().id() as usize)?;
            let stop = tile
                .transit_stops()
                .get(end.stop_index() as usize)
                .ok_or_else(|| {
                    MjolnirError::Runtime("GraphTile Transit Stop index out of bounds".into())
                })?;
            return Ok(tile.get_name(stop.one_stop_offset())?);
        }
    }
    Ok(String::new())
}

/// `WalkTransitLines`
fn walk_transit_lines(
    n_graph_id: GraphId,
    cache: &mut TileCache,
    visited_map: &mut HashMap<GraphId, Vec<u32>>,
    date_time: &str,
    end_name: &str,
    route_name: &str,
) -> Result<bool> {
    let mut tile = cache.get(n_graph_id)?;
    let mut n_info = *tile.node(n_graph_id.id() as usize)?;
    let mut current_node = n_graph_id;
    let mut tripid = 0u32;
    let mut j = 0u32;
    let mut localtime = seconds_from_midnight(date_time).unwrap_or(0);
    let date = days_from_pivot_date(get_formatted_date(date_time));
    let dow = day_of_week_mask(date_time);
    let date_created = tile.header().date_created();
    let mut time_added = 0u32;
    let day = date.saturating_sub(date_created);

    while j < n_info.edge_count() && time_added <= 14400 {
        let de = *tile.directededge((n_info.edge_index() + j) as usize)?;
        let edgeid = GraphId::new(
            current_node.tileid(),
            current_node.level(),
            n_info.edge_index() + j,
        );
        if de.is_transit_line() {
            let departure =
                get_next_departure(&tile, de.lineid(), localtime, day, dow, false, false, false);
            let visited = departure.is_some_and(|d| {
                visited_map
                    .get(&edgeid)
                    .is_some_and(|v| v.contains(&d.departure_time()))
            });
            if let Some(departure) = departure
                && !visited
                && (tripid == 0 || departure.tripid() == tripid)
            {
                let route = tile
                    .transit_routes()
                    .get(departure.routeindex() as usize)
                    .ok_or_else(|| {
                        MjolnirError::Runtime(
                            "GraphTile GetTransitRoute index out of bounds".into(),
                        )
                    })?;
                if tile.get_name(route.one_stop_offset())? == route_name {
                    visited_map
                        .entry(edgeid)
                        .or_default()
                        .push(departure.departure_time());
                    current_node = de.endnode();
                    if tripid == 0 {
                        tripid = departure.tripid();
                    }
                    if tile.id() != current_node.tile_base() {
                        tile = cache.get(current_node)?;
                    }
                    n_info = *tile.node(current_node.id() as usize)?;
                    let station_name = station_name_of(&tile, current_node.id() as usize)?;
                    if station_name == end_name {
                        return Ok(true);
                    }
                    localtime = departure.departure_time() + departure.elapsed_time();
                    time_added = 0;
                    j = 0;
                    continue;
                }
            }
        }
        if j + 1 == n_info.edge_count() {
            time_added += 30;
            localtime += 30;
            j = 0;
            tripid = 0;
            continue;
        }
        j += 1;
    }
    Ok(false)
}

/// `ValidateTransit::Validate`: true when every test passed. `tiles` are level 2 ids of the
/// transit tiles; when empty they are discovered in `mjolnir.transit_dir`.
pub fn validate(
    pt: &Config,
    tiles: &BTreeSet<GraphId>,
    onestoptests: &[OneStopTest],
) -> Result<bool> {
    tracing::info!("Validating transit network.");
    let mut tile_dir = PathBuf::from(pt.get_or("mjolnir.tile_dir", String::new()));
    let all_tiles: BTreeSet<GraphId> = if tiles.is_empty() {
        let transit_config: Option<String> = pt.get_optional("mjolnir.transit_dir");
        let Some(transit_config) = transit_config.filter(|t| Path::new(t).is_dir()) else {
            tracing::info!("Transit directory not found. Transit will not be added.");
            return Ok(false);
        };
        let mut found = BTreeSet::new();
        let transit_dir =
            Path::new(&transit_config).join(TileHierarchy::get_transit_level().level.to_string());
        if transit_dir.is_dir() {
            let mut files = Vec::new();
            walk_files(&transit_dir, &mut files)?;
            for p in files {
                if p.extension().is_some_and(|e| e == "gph") {
                    let g = GraphId::from_tile_path(&p.to_string_lossy().replace('\\', "/"))?;
                    found.insert(GraphId::new(g.tileid(), g.level() - 1, g.id()));
                }
            }
        }
        tile_dir = PathBuf::from(transit_config);
        found
    } else {
        tiles.clone()
    };
    if all_tiles.is_empty() {
        tracing::info!("No transit tiles found. Transit will not be validated.");
        return Ok(false);
    }
    if onestoptests.is_empty() {
        tracing::info!("No transit tests found. Transit will not be validated.");
        return Ok(false);
    }
    tracing::info!("Validating {} transit tiles...", all_tiles.len());

    let mut cache = TileCache {
        dir: tile_dir,
        tiles: HashMap::new(),
    };
    let mut passed_tests: HashMap<String, Vec<String>> = HashMap::new();
    let mut failed_tests: Vec<(String, String)> = Vec::new();
    for tile_id in &all_tiles {
        let tile_id = tile_id.tile_base();
        let transit_tile_id = GraphId::new(tile_id.tileid(), tile_id.level() + 1, tile_id.id());
        let transit_tile = cache.get(transit_tile_id)?;
        for i in 0..transit_tile.header().nodecount() as usize {
            let nodeinfo = *transit_tile.node(i)?;
            if nodeinfo.node_type() != NodeType::MultiUseTransitPlatform {
                continue;
            }
            let station_name = station_name_of(&transit_tile, i)?;
            let lo = onestoptests.partition_point(|t| t.origin < station_name);
            let hi = onestoptests.partition_point(|t| t.origin <= station_name);
            for t in &onestoptests[lo..hi] {
                let key = format!("{} @ {} {}", t.destination, t.date_time, t.route_id);
                if passed_tests
                    .get(&t.origin)
                    .is_some_and(|v| v.contains(&key))
                {
                    continue;
                }
                let current = GraphId::new(
                    transit_tile.id().tileid(),
                    transit_tile.id().level(),
                    i as u32,
                );
                let mut visited_map = HashMap::new();
                if !walk_transit_lines(
                    current,
                    &mut cache,
                    &mut visited_map,
                    &t.date_time,
                    &t.destination,
                    &t.route_id,
                )? && !walk_transit_lines(
                    current,
                    &mut cache,
                    &mut visited_map,
                    &t.date_time,
                    &t.destination,
                    &t.route_id,
                )? {
                    failed_tests.push((t.origin.clone(), key));
                    continue;
                }
                passed_tests.entry(t.origin.clone()).or_default().push(key);
            }
        }
    }

    let mut failures: HashSet<String> = HashSet::new();
    let mut failure_count = 0u32;
    for (origin, test) in &failed_tests {
        if passed_tests.get(origin).is_some_and(|v| v.contains(test)) {
            continue;
        }
        if failures.insert(format!("{origin}{test}")) {
            failure_count += 1;
            tracing::error!("Test from {origin} to {test} failed.");
        }
    }
    tracing::info!("Finished validating transit network");
    if failure_count != 0 {
        tracing::error!("There were {failure_count} failures!");
        return Ok(false);
    }
    tracing::info!("Success!  Validation tests passed.");
    Ok(true)
}
