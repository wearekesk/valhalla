//! Port of `src/mjolnir/add_predicted_speeds.cc` (`valhalla_add_predicted_traffic`).
//!
//! Each traffic tile is a set of CSV files `<level>/<ddd>/<ddd>/<ddd>[.*].csv` with rows
//! `edge_graphid,free_flow,constrained_flow,base64_dct_coefficients`. Tiles are processed in
//! parallel; each tile's files are read in sorted path order so duplicate rows resolve the same
//! way on every run.

// the CSV parser mirrors the C++ switch over columns
#![allow(clippy::single_match_else, clippy::map_entry, clippy::implicit_hasher)]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use baldr::graphconstants::{K_AUTO_ACCESS, K_MAX_ASSUMED_SPEED, K_MIN_SPEED_KPH};
use baldr::predicted_speeds::{
    K_BUCKETS_PER_WEEK, K_COEFFICIENT_COUNT, decode_compressed_speeds, decompress_speed_bucket,
};
use baldr::{DirectedEdge, GraphId};
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::{GraphTileBuilder, tile_path};

/// Counters accumulated over all tiles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrafficStats {
    pub constrained_count: u32,
    pub free_flow_count: u32,
    pub compressed_count: u32,
    pub updated_count: u32,
    pub dup_count: u32,
    pub lower_bound_count: u32,
    pub upper_bound_count: u32,
}

impl std::ops::AddAssign for TrafficStats {
    fn add_assign(&mut self, o: Self) {
        self.constrained_count += o.constrained_count;
        self.free_flow_count += o.free_flow_count;
        self.compressed_count += o.compressed_count;
        self.updated_count += o.updated_count;
        self.dup_count += o.dup_count;
        self.lower_bound_count += o.lower_bound_count;
        self.upper_bound_count += o.upper_bound_count;
    }
}

/// Speeds parsed for one edge.
#[derive(Debug, Clone, Copy, Default)]
pub struct TrafficSpeeds {
    pub constrained_flow_speed: u8,
    pub free_flow_speed: u8,
    pub coefficients: Option<[i16; K_COEFFICIENT_COUNT as usize]>,
}

fn is_possible_outlier(speed: f32) -> bool {
    speed < K_MIN_SPEED_KPH as f32 || speed > f32::from(K_MAX_ASSUMED_SPEED)
}

/// `ParseTrafficFile`: edge index → speeds for the rows of `filenames`.
pub fn parse_traffic_file(
    filenames: &[PathBuf],
    stat: &mut TrafficStats,
) -> HashMap<u32, TrafficSpeeds> {
    let mut ts: HashMap<u32, TrafficSpeeds> = HashMap::new();
    for full in filenames {
        let name = full.display().to_string();
        let Ok(data) = std::fs::read(full) else {
            tracing::error!("Could not open file: {name}");
            continue;
        };
        let text = String::from_utf8_lossy(&data);
        let mut line_num = 0u32;
        // std::getline: a trailing newline does not produce an extra empty line
        let mut lines: Vec<&str> = text.split('\n').collect();
        if text.ends_with('\n') {
            lines.pop();
        }
        for line in lines {
            line_num += 1;
            let mut traffic: Option<u32> = None;
            let mut has_error = false;
            // boost::char_separator drops empty tokens
            for (field_num, t) in line.split(',').filter(|t| !t.is_empty()).enumerate() {
                if has_error {
                    break;
                }
                match field_num {
                    0 => match GraphId::from_string(t) {
                        Ok(id) => {
                            let key = id.id();
                            if ts.contains_key(&key) {
                                stat.dup_count += 1;
                                has_error = true;
                                traffic = None;
                            } else {
                                ts.insert(key, TrafficSpeeds::default());
                                traffic = Some(key);
                            }
                        }
                        Err(_) => {
                            tracing::warn!(
                                "Invalid GraphId in file: {name} line number {line_num}"
                            );
                            has_error = true;
                        }
                    },
                    1 => match midgard::util::to_int::<i32>(t) {
                        Ok(v) => {
                            if let Some(k) = traffic {
                                ts.get_mut(&k).expect("inserted").free_flow_speed = v as u8;
                            }
                            stat.free_flow_count += 1;
                        }
                        Err(_) => {
                            tracing::warn!(
                                "Invalid free flow speed in file: {name} line number {line_num}"
                            );
                            has_error = true;
                        }
                    },
                    2 => match midgard::util::to_int::<i32>(t) {
                        Ok(v) => {
                            if let Some(k) = traffic {
                                ts.get_mut(&k).expect("inserted").constrained_flow_speed = v as u8;
                            }
                            stat.constrained_count += 1;
                        }
                        Err(_) => {
                            tracing::warn!(
                                "Invalid constrained flow speed in file: {name} line number {line_num}"
                            );
                            has_error = true;
                        }
                    },
                    3 => match decode_compressed_speeds(t) {
                        Ok(c) => {
                            if let Some(k) = traffic {
                                ts.get_mut(&k).expect("inserted").coefficients = Some(c);
                            }
                            for i in 0..K_BUCKETS_PER_WEEK {
                                let speed = decompress_speed_bucket(&c, i);
                                if is_possible_outlier(speed) {
                                    stat.lower_bound_count +=
                                        u32::from(speed < K_MIN_SPEED_KPH as f32);
                                    stat.upper_bound_count +=
                                        u32::from(speed > f32::from(K_MAX_ASSUMED_SPEED));
                                }
                            }
                            stat.compressed_count += 1;
                        }
                        Err(e) => {
                            tracing::warn!(
                                "Invalid compressed speeds in file: {name} line number {line_num}; error='{e}'"
                            );
                            has_error = true;
                        }
                    },
                    _ => {}
                }
            }
            if has_error && let Some(k) = traffic {
                ts.remove(&k);
            }
        }
    }
    ts
}

/// `UpdateTile`: writes the speeds into the tile's edges and appends the predicted profiles.
pub fn update_tile(
    tile_dir: &Path,
    tile_id: GraphId,
    speeds: &HashMap<u32, TrafficSpeeds>,
    stat: &mut TrafficStats,
) -> Result<()> {
    let path = tile_path(tile_dir, tile_id)?;
    if !path.exists() {
        tracing::error!("No tile at {}", path.display());
        return Ok(());
    }
    let mut tb = GraphTileBuilder::new(tile_dir, tile_id, false, true)?;
    let count = tb
        .header()
        .map_or(0, baldr::GraphTileHeader::directededgecount);
    let pred_count = (0..count)
        .filter(|j| speeds.get(j).is_some_and(|s| s.coefficients.is_some()))
        .count();
    let mut directededges: Vec<DirectedEdge> = Vec::with_capacity(count as usize);
    for j in 0..count {
        let mut de = *tb.base_directededge(j as usize)?;
        if let Some(speed) = speeds.get(&j) {
            if speed.constrained_flow_speed != 0 {
                de.set_constrained_flow_speed(u32::from(speed.constrained_flow_speed));
            }
            if speed.free_flow_speed != 0 {
                de.set_free_flow_speed(u32::from(speed.free_flow_speed));
            }
            if let Some(c) = &speed.coefficients {
                tb.add_predicted_speed(j, c, pred_count)?;
                de.set_has_predicted_speed(true);
            }
            stat.updated_count += 1;
        }
        *tb.directededge(j as usize)? = de;
        directededges.push(de);
    }
    tb.update_predicted_speeds(&directededges)
}

/// `PrepareTrafficTiles`: traffic files grouped by the tile id parsed from their path. Tiles and
/// files are sorted (C++ shuffles the tiles; the order has no effect on the output).
pub fn prepare_traffic_tiles(traffic_tile_dir: &Path) -> Vec<(GraphId, Vec<PathBuf>)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let p = e.path();
            match e.file_type() {
                Ok(ft) if ft.is_dir() => walk(&p, out),
                Ok(ft) if ft.is_file() => out.push(p),
                _ => {}
            }
        }
    }
    let mut files = Vec::new();
    walk(traffic_tile_dir, &mut files);
    files.sort();
    let mut per_tile: BTreeMap<GraphId, Vec<PathBuf>> = BTreeMap::new();
    for f in files {
        let s = f.display().to_string();
        let pos = s.rfind(std::path::MAIN_SEPARATOR).unwrap_or(0);
        let stem = match s[pos..].find('.') {
            Some(dot) => &s[..pos + dot],
            None => &s[..],
        };
        if let Ok(id) = GraphId::from_tile_path(stem) {
            per_tile.entry(id).or_default().push(f);
        }
    }
    per_tile.into_iter().collect()
}

/// Summary of traffic coverage per road class (`GenerateSummary`), logged at info level.
pub fn generate_summary(config: &config::Config) -> Result<()> {
    let mut v = config.get_child("mjolnir")?.into_value();
    if let Some(o) = v.as_object_mut() {
        o.remove("tile_extract");
    }
    let mjolnir = config::Config::from_value(v)?;
    let reader = graph_reader::GraphReader::new(&mjolnir)
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let mut shortcuts_with_speed = 0u32;
    let mut non_dr_with_speed = 0u32;
    let mut dr_links = [0u32; 8];
    let mut dr = [0u32; 8];
    let mut pred = [0u32; 8];
    let mut ff = [0u32; 8];
    for level in 0..3u8 {
        for tile_id in reader.get_tile_set_level(level) {
            if reader.over_committed() {
                reader.trim();
            }
            let Some(tile) = reader.get_graph_tile(tile_id) else {
                continue;
            };
            for de in tile.directed_edges() {
                let rc = de.classification().0 as usize;
                if de.is_shortcut() && de.free_flow_speed() > 0 {
                    shortcuts_with_speed += 1;
                }
                if de.is_shortcut() {
                    continue;
                }
                if de.forwardaccess() & u32::from(K_AUTO_ACCESS) != 0 {
                    dr[rc] += 1;
                    if de.link() {
                        dr_links[rc] += 1;
                    }
                } else {
                    if de.free_flow_speed() != 0 {
                        non_dr_with_speed += 1;
                    }
                    continue;
                }
                if de.has_predicted_speed() {
                    pred[rc] += 1;
                }
                if de.free_flow_speed() > 0 || de.constrained_flow_speed() > 0 {
                    ff[rc] += 1;
                }
                if de.has_predicted_speed()
                    && de.free_flow_speed() == 0
                    && de.constrained_flow_speed() == 0
                {
                    tracing::warn!("Edge has predicted speed but no ff or constrained speed");
                }
            }
        }
    }
    tracing::info!("Stats - excluding shortcut edges");
    tracing::info!("non drivable with speed = {non_dr_with_speed}");
    tracing::info!("Shortcuts with speed = {shortcuts_with_speed}");
    let (mut totaldrivable, mut totalpt, mut totalff, mut totallink) = (0u32, 0u32, 0u32, 0u32);
    for i in 0..8 {
        let pct1 = 100.0f32 * pred[i] as f32 / dr[i] as f32;
        let pct2 = 100.0f32 * ff[i] as f32 / dr[i] as f32;
        tracing::info!(
            "RC {i}: drivable edges {} predtraffic {} pct {pct1:.1} ff {} pct {pct2:.1}",
            dr[i],
            pred[i],
            ff[i]
        );
        totaldrivable += dr[i];
        totallink += dr_links[i];
        totalpt += pred[i];
        totalff += ff[i];
    }
    tracing::info!("total drivable = {totaldrivable} total drivable ramps/links = {totallink}");
    tracing::info!(
        "total drivable non ramps/links = {}",
        totaldrivable - totallink
    );
    tracing::info!("total pred {totalpt}");
    tracing::info!("total ff {totalff}");
    Ok(())
}

/// `ProcessTrafficTiles`: adds the traffic CSVs under `traffic_tile_dir` to the tiles in
/// `tile_dir` using `mjolnir.concurrency` threads, then refreshes the tileset build id.
pub fn process_traffic_tiles(
    tile_dir: &Path,
    traffic_tile_dir: &Path,
    summary: bool,
    config: &config::Config,
) -> Result<TrafficStats> {
    let threads = config.get_or::<u32>("mjolnir.concurrency", 1).max(1) as usize;
    let traffic_tiles = prepare_traffic_tiles(traffic_tile_dir);
    tracing::info!("Parsing speeds from {} tiles.", traffic_tiles.len());
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let results: Vec<Result<TrafficStats>> = pool.install(|| {
        traffic_tiles
            .par_iter()
            .map(|(id, files)| {
                let mut stat = TrafficStats::default();
                tracing::info!("parsing traffic data for {id}");
                let traffic = parse_traffic_file(files, &mut stat);
                tracing::info!("add traffic data to {id}");
                update_tile(tile_dir, *id, &traffic, &mut stat)?;
                Ok(stat)
            })
            .collect()
    });
    let mut final_stats = TrafficStats::default();
    for r in results {
        final_stats += r?;
    }
    crate::util::set_tileset_build_id(tile_dir)?;
    tracing::info!(
        "Parsed {} constrained traffic speeds.",
        final_stats.constrained_count
    );
    tracing::info!(
        "Parsed {} free flow traffic speeds.",
        final_stats.free_flow_count
    );
    tracing::info!(
        "Parsed {} compressed records.",
        final_stats.compressed_count
    );
    tracing::info!("Updated {} directed edges.", final_stats.updated_count);
    tracing::info!("Duplicate count {}.", final_stats.dup_count);
    tracing::info!(
        "Speeds below lower bound count {}.",
        final_stats.lower_bound_count
    );
    tracing::info!(
        "Speeds above upper bound count {}.",
        final_stats.upper_bound_count
    );
    tracing::info!("Finished");
    if summary {
        generate_summary(config)?;
    }
    Ok(final_stats)
}
