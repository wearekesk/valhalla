//! The logic of `src/mjolnir/valhalla_query_transit.cc`: logs the departures of a transit stop,
//! the routes of its tile, or the schedule of a trip between two stops. The lines the C++ logs
//! with `LOG_INFO` / `LOG_ERROR` are returned (and also emitted through `tracing`).

// the `.pbf` suffix tests mirror the C++ string comparisons exactly
#![allow(clippy::case_sensitive_file_extension_comparisons)]

use std::path::{Path, PathBuf};

use baldr::{GraphId, TileHierarchy};
use midgard::PointLL;
use proto::mjolnir::Transit;

use crate::convert_transit::walk_files;
use crate::error::Result;
use crate::ingest_transit::{get_tile_path, read_pbf};
use crate::servicedays::{pivot_days, to_iso_extended_string};

/// Options of `valhalla_query_transit`.
#[derive(Debug, Clone, Default)]
pub struct QueryTransitOptions {
    pub o_lat: f64,
    pub o_lng: f64,
    pub d_lat: f64,
    pub d_lng: f64,
    pub o_onestop_id: String,
    pub d_onestop_id: String,
    pub tripid: i32,
    pub time: String,
}

struct Log(Vec<String>);

impl Log {
    fn info(&mut self, s: String) {
        tracing::info!("{s}");
        self.0.push(s);
    }
    fn error(&mut self, s: String) {
        tracing::error!("{s}");
        self.0.push(s);
    }
}

fn hms(total_seconds: u32) -> String {
    let t = total_seconds as i32;
    format!("{:02}:{:02}:{:02}", t / 3600, (t / 60) % 60, t % 60)
}

/// `<transit_dir>/<suffix with .pbf>` of a tile.
fn tile_file(id: GraphId, transit_dir: &Path) -> Result<PathBuf> {
    get_tile_path(transit_dir, id)
}

/// The `.pbf` chunks matching `file` in its directory, as the C++ directory walk (sorted).
fn matching_files(file: &Path) -> Result<Vec<PathBuf>> {
    let s = file.to_string_lossy().to_string();
    let directory = s
        .rfind(['/', '\\'])
        .map_or(s.as_str(), |p| &s[..p])
        .to_string();
    let mut files = Vec::new();
    walk_files(Path::new(&directory), &mut files)?;
    files.sort();
    Ok(files
        .into_iter()
        .filter(|p| {
            let fname = p.to_string_lossy().to_string();
            let ext = p
                .extension()
                .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
            let file_name = &fname[..fname.len() - ext.len()];
            (ext == ".pbf" && fname == s) || (file_name.ends_with(".pbf") && file_name == s)
        })
        .collect())
}

fn dow_names(days: &[bool]) -> String {
    const NAMES: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let mut dow = String::new();
    for (i, &d) in days.iter().enumerate() {
        if d && i < NAMES.len() {
            if !dow.is_empty() {
                dow.push_str(", ");
            }
            dow.push_str(NAMES[i]);
        }
    }
    dow
}

fn log_departures(log: &mut Log, transit: &Transit, stopid: GraphId, file: &Path) -> Result<()> {
    log.info("Departures:".into());
    for path in matching_files(file)? {
        let is_main = path.extension().is_some_and(|e| e == "pbf");
        let loaded;
        let spp: &Transit = if is_main {
            transit
        } else {
            loaded = read_pbf(&path)?;
            &loaded
        };
        if spp.stop_pairs.is_empty() && !transit.nodes.is_empty() {
            log.error(format!(
                "Tile {} has 0 schedule stop pairs but has {} stops",
                path.display(),
                transit.nodes.len()
            ));
        }
        let d = pivot_days();
        for sp in &spp.stop_pairs {
            let orig = GraphId::from_value(sp.origin_graphid());
            if !orig.is_valid() || !GraphId::from_value(sp.destination_graphid()).is_valid() {
                continue;
            }
            if orig != stopid {
                continue;
            }
            let added: Vec<String> = sp
                .service_added_dates
                .iter()
                .map(|&day| to_iso_extended_string(d + i64::from(day)))
                .collect();
            log.info(format!(
                " Route: {} Trip: {} Dep Time: {} DOW: {} Added dates: {} Start Date: {} End Date: {}",
                sp.route_index(),
                sp.trip_id(),
                hms(sp.origin_departure_time()),
                dow_names(&sp.service_days_of_week),
                added.join(", "),
                to_iso_extended_string(d + i64::from(sp.service_start_date())),
                to_iso_extended_string(d + i64::from(sp.service_end_date()))
            ));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn log_schedule(
    log: &mut Log,
    transit_dir: &Path,
    originid: &mut GraphId,
    destid: GraphId,
    tripid: u32,
    time: &str,
    transit: &Transit,
    file: &Path,
    local_level: u8,
) -> Result<()> {
    for path in matching_files(file)? {
        let is_main = path.extension().is_some_and(|e| e == "pbf");
        let loaded;
        let spp: &Transit = if is_main {
            transit
        } else {
            loaded = read_pbf(&path)?;
            &loaded
        };
        if spp.stop_pairs.is_empty() && !transit.nodes.is_empty() {
            log.error(format!(
                "Tile {} has 0 schedule stop pairs but has {} stops",
                path.display(),
                transit.nodes.len()
            ));
        }
        if spp.stop_pairs.is_empty() {
            log.error("No stop pairs in the PBF tile".into());
            return Ok(());
        }
        let mut origin_time = String::new();
        for sp in &spp.stop_pairs {
            let orig = GraphId::from_value(sp.origin_graphid());
            if !orig.is_valid() || !GraphId::from_value(sp.destination_graphid()).is_valid() {
                continue;
            }
            if orig != *originid || sp.trip_id() != tripid {
                continue;
            }
            if time != hms(sp.origin_departure_time()) {
                continue;
            }
            origin_time = hms(sp.destination_arrival_time());
            *originid = GraphId::from_value(sp.destination_graphid());
            log.info(format!(
                "Tile : {}\tTrip:\t{}\tDep Time:\t{time}\tArr Time:\t{origin_time}\tOrigin ----> Dest\t{} ----> {}",
                orig.tileid(),
                sp.trip_headsign(),
                sp.origin_onestop_id(),
                sp.destination_onestop_id()
            ));
            if destid == *originid {
                *originid = GraphId::default();
                origin_time.clear();
            }
            break;
        }
        while originid.is_valid() {
            let tile = GraphId::new(originid.tileid(), u32::from(local_level), 0);
            let file_name = tile_file(tile, transit_dir)?;
            let next = read_pbf(&file_name)?;
            let t = origin_time.clone();
            log_schedule(
                log,
                transit_dir,
                originid,
                destid,
                tripid,
                &t,
                &next,
                &file_name,
                local_level,
            )?;
        }
    }
    Ok(())
}

fn get_graph_id(log: &mut Log, transit: &Transit, onestop_id: &str) -> GraphId {
    for node in &transit.nodes {
        if node.onestop_id() == onestop_id {
            log.info(format!("Node: {}", node.name()));
            return GraphId::from_value(node.graphid());
        }
    }
    GraphId::default()
}

/// Runs the query; `None` when `mjolnir.transit_dir` is missing (the tool logs and exits 0).
pub fn query_transit(transit_dir: Option<&str>, o: &QueryTransitOptions) -> Result<Vec<String>> {
    let mut log = Log(Vec::new());
    log.info("Read config".into());
    let Some(transit_dir) = transit_dir.filter(|d| Path::new(d).is_dir()) else {
        log.info("Transit directory not found.".into());
        return Ok(log.0);
    };
    let transit_dir = Path::new(transit_dir);
    let level = TileHierarchy::levels().last().expect("tile levels");
    let local_level = level.level;
    let tileid = level.tiles.tile_id(&PointLL::new(o.o_lng, o.o_lat)) as u32;
    log.info(format!("Origin Tile {tileid}"));
    let file_name = tile_file(GraphId::new(tileid, u32::from(local_level), 0), transit_dir)?;
    let transit = read_pbf(&file_name)?;
    let mut originid = get_graph_id(&mut log, &transit, &o.o_onestop_id);

    if o.tripid == 0 || o.time.is_empty() {
        log_departures(&mut log, &transit, originid, &file_name)?;
        log.info("Routes:".into());
        for (i, r) in transit.routes.iter().enumerate() {
            log.info(format!(
                "Route idx = {i}: {},{}",
                r.name(),
                r.route_long_name()
            ));
        }
    } else {
        let mut destid = GraphId::default();
        if !o.o_onestop_id.is_empty() {
            let dtile = level.tiles.tile_id(&PointLL::new(o.d_lng, o.d_lat)) as u32;
            let dfile = tile_file(GraphId::new(dtile, u32::from(local_level), 0), transit_dir)?;
            let dtransit = read_pbf(&dfile)?;
            log.info(format!("Dest Tile {dtile}"));
            destid = get_graph_id(&mut log, &dtransit, &o.d_onestop_id);
        }
        log.info("Schedule:".into());
        log_schedule(
            &mut log,
            transit_dir,
            &mut originid,
            destid,
            o.tripid as u32,
            &o.time,
            &transit,
            &file_name,
            local_level,
        )?;
    }
    Ok(log.0)
}
