//! Parse-stage parts of `valhalla/mjolnir/util.h` / `src/mjolnir/util.cc`: the build stages, the
//! `build_stats` counters, the temporary file names, tag tokenizing and the tile manifest.
//!
//! `build_tile_set`, `compute_tileset_build_id` / `set_tileset_build_id`, `GetOpposingEdgeIndex`,
//! `ProcessEdgeTransitions` and `compute_curvature` belong to the graph build (Wave 3).

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use baldr::GraphId;

use crate::error::{MjolnirError, Result};

/// Stages of the Valhalla tile building pipeline (`enum class BuildStage : int8_t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i8)]
pub enum BuildStage {
    Invalid = -1,
    Initialize = 0,
    ParseWays = 1,
    ParseRelations = 2,
    ParseAreaWays = 3,
    ParseNodes = 4,
    BuildAreas = 5,
    ConstructEdges = 6,
    Build = 7,
    Enhance = 8,
    Filter = 9,
    Transit = 10,
    Bss = 11,
    Hierarchy = 12,
    Shortcuts = 13,
    Restrictions = 14,
    Elevation = 15,
    Validate = 16,
    Cleanup = 17,
}

impl BuildStage {
    /// Every valid stage in pipeline order.
    pub const ALL: [BuildStage; 18] = [
        BuildStage::Initialize,
        BuildStage::ParseWays,
        BuildStage::ParseRelations,
        BuildStage::ParseAreaWays,
        BuildStage::ParseNodes,
        BuildStage::BuildAreas,
        BuildStage::ConstructEdges,
        BuildStage::Build,
        BuildStage::Enhance,
        BuildStage::Filter,
        BuildStage::Transit,
        BuildStage::Bss,
        BuildStage::Hierarchy,
        BuildStage::Shortcuts,
        BuildStage::Restrictions,
        BuildStage::Elevation,
        BuildStage::Validate,
        BuildStage::Cleanup,
    ];

    /// The stage's name, `None` for [`BuildStage::Invalid`].
    pub const fn name(self) -> Option<&'static str> {
        Some(match self {
            BuildStage::Invalid => return None,
            BuildStage::Initialize => "initialize",
            BuildStage::ParseWays => "parseways",
            BuildStage::ParseRelations => "parserelations",
            BuildStage::ParseAreaWays => "parseareaways",
            BuildStage::ParseNodes => "parsenodes",
            BuildStage::BuildAreas => "buildareas",
            BuildStage::ConstructEdges => "constructedges",
            BuildStage::Build => "build",
            BuildStage::Enhance => "enhance",
            BuildStage::Filter => "filter",
            BuildStage::Transit => "transit",
            BuildStage::Bss => "bss",
            BuildStage::Hierarchy => "hierarchy",
            BuildStage::Shortcuts => "shortcuts",
            BuildStage::Restrictions => "restrictions",
            BuildStage::Elevation => "elevation",
            BuildStage::Validate => "validate",
            BuildStage::Cleanup => "cleanup",
        })
    }
}

/// `string_to_buildstage`: unknown names give [`BuildStage::Invalid`].
pub fn string_to_buildstage(s: &str) -> BuildStage {
    BuildStage::ALL
        .into_iter()
        .find(|stage| stage.name() == Some(s))
        .unwrap_or(BuildStage::Invalid)
}

/// `to_string(BuildStage)`: `"null"` for [`BuildStage::Invalid`].
pub fn to_string(stage: BuildStage) -> String {
    stage.name().unwrap_or("null").to_string()
}

impl fmt::Display for BuildStage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name().unwrap_or("null"))
    }
}

/// `kMinor`, `kStopSign`, `kYieldSign` from util.h.
pub const K_MINOR: u8 = 1;
pub const K_STOP_SIGN: u8 = 2;
pub const K_YIELD_SIGN: u8 = 4;

// Temporary files used during tile building (the names `build_tile_set` joins to the tile dir)
pub const WAYS_FILE: &str = "ways.bin";
pub const WAY_NODES_FILE: &str = "way_nodes.bin";
pub const EDGE_SHAPES_FILE: &str = "edge_shapes.bin";
pub const EDGE_NODE_IDS_FILE: &str = "edge_node_ids.bin";
pub const NODES_FILE: &str = "nodes.bin";
pub const EDGES_FILE: &str = "edges.bin";
pub const TILE_MANIFEST_FILE: &str = "tile_manifest.json";
pub const ACCESS_FILE: &str = "access.bin";
pub const BSS_NODES_FILE: &str = "bss_nodes.bin";
pub const LINGUISTIC_NODE_FILE: &str = "linguistics_node.bin";
pub const CR_FROM_FILE: &str = "complex_from_restrictions.bin";
pub const CR_TO_FILE: &str = "complex_to_restrictions.bin";
pub const NEW_TO_OLD_FILE: &str = "new_nodes_to_old_nodes.bin";
pub const OLD_TO_NEW_FILE: &str = "old_nodes_to_new_nodes.bin";

/// `build_stats::counter`. Add a counter here and in [`BuildStats::META`] (same order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Counter {
    ExceededElevationDiff,
    ExceededMaxAssignerSpeed,
    ExceededMaxDensity,
    ExceededMaxLocalEdgeCount,
    ExceededMaxNames,
    ExceededMaxNodesPerWay,
    ExceededMaxOSMSpeed,
    ExceededMaxOSMSpeedLimit,
    ExceededMaxOSMTruckSpeed,
    ExceededMaxShapeSize,
    ExceededMaxShortcutEdges,
    ExceededMaxVias,
    ExceededTurnRestrictionMask,
    FailedFerryReclassBoth,
    FailedFerryReclassInbound,
    FailedFerryReclassOutbound,
    FailedLaneConnectivity,
    FailedNodeInitialization,
    FailedOSMTimeRange,
    UnsupportedOSMTimeRange,
    FailedPedestrianAreas,
    InvalidHovType,
    InvalidLevel,
    InvalidOSMTag,
    MissingAccessTags,
    // Graph summary counters (not warnings — totals for the built graph)
    CountComplexTurnRestrictions,
    CountEdges,
    CountNodes,
    CountPedestrianAreas,
    CountPedestrianAreaEdges,
    CountShortcutEdgesLevel0,
    CountShortcutEdgesLevel1,
    CountShortcutsLevel0,
    CountShortcutsLevel1,
    CountSimpleTurnRestrictions,
    CountTiles,
}

/// `build_stats::kCount`.
pub const K_COUNT: usize = Counter::CountTiles as usize + 1;

/// `build_stats::meta_entry`.
#[derive(Debug, Clone, Copy)]
pub struct MetaEntry {
    pub statsd_key: &'static str,
    pub log_label: &'static str,
    /// The stage that owns this counter (for statsd emission).
    pub stage: BuildStage,
    /// true = warn, false = info.
    pub is_warning: bool,
}

const fn meta(
    statsd_key: &'static str,
    log_label: &'static str,
    stage: BuildStage,
    is_warning: bool,
) -> MetaEntry {
    MetaEntry {
        statsd_key,
        log_label,
        stage,
        is_warning,
    }
}

/// Counters for warnings that fire per-item in hot loops during tile building (`build_stats`).
/// Counts are accumulated and summarized per stage instead of logged per item.
pub struct BuildStats {
    counters: [AtomicU32; K_COUNT],
    pending_timings: Mutex<Vec<(String, u64)>>,
}

impl BuildStats {
    pub const META: [MetaEntry; K_COUNT] = [
        // Warning counters (alphabetical)
        meta(
            "exceeded_elevation_diff",
            "edges with elevation exceeding max difference",
            BuildStage::Elevation,
            true,
        ),
        meta(
            "exceeded_max_assigner_speed",
            "SpeedAssigner edges clamped to max",
            BuildStage::Enhance,
            true,
        ),
        meta(
            "exceeded_max_density",
            "nodes exceeding max density",
            BuildStage::Enhance,
            true,
        ),
        meta(
            "exceeded_max_local_edge_count",
            "nodes exceeding max local edge count",
            BuildStage::Enhance,
            true,
        ),
        meta(
            "exceeded_max_names",
            "edges exceeding max names",
            BuildStage::Build,
            true,
        ),
        meta(
            "exceeded_max_nodes_per_way",
            "ways exceeding max nodes per way",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "exceeded_max_osm_speed",
            "ways with speed clamped to max",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "exceeded_max_osm_speed_limit",
            "ways with speed limit clamped to max",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "exceeded_max_osm_truck_speed",
            "ways with truck speed clamped to max",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "exceeded_max_shape_size",
            "edges exceeding max encoded shape size",
            BuildStage::Build,
            true,
        ),
        meta(
            "exceeded_max_shortcut_edges",
            "nodes exceeding max shortcut edges",
            BuildStage::Shortcuts,
            true,
        ),
        meta(
            "exceeded_max_vias",
            "restrictions exceeding max vias",
            BuildStage::Restrictions,
            true,
        ),
        meta(
            "exceeded_turn_restriction_mask",
            "simple turn restriction masks exceeding limit",
            BuildStage::Build,
            true,
        ),
        meta(
            "failed_ferry_reclass_both",
            "ferry connections completely failing to reclassify edges to the next level 0 edge",
            BuildStage::Build,
            true,
        ),
        meta(
            "failed_ferry_reclass_inbound",
            "inbound ferry connections failing to reclassify edges to the next level 0 edge",
            BuildStage::Build,
            true,
        ),
        meta(
            "failed_ferry_reclass_outbound",
            "outbound ferry connections failing to reclassify edges to the next level 0 edge",
            BuildStage::Build,
            true,
        ),
        meta(
            "failed_lane_connectivity",
            "lane connectivity import failures",
            BuildStage::Build,
            true,
        ),
        meta(
            "failed_node_initialization",
            "nodes with uninitialized coordinates",
            BuildStage::ConstructEdges,
            true,
        ),
        meta(
            "failed_osm_time_range",
            "OSM time range conditions that could not be parsed",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "failed_osm_time_range_unknown",
            "OSM time range conditions with unsupported features (years, sun events, ...)",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "failed_pedestrian_areas",
            "pedestrian areas that failed polygon assembly",
            BuildStage::BuildAreas,
            true,
        ),
        meta(
            "invalid_hov_type",
            "ways with invalid HOV type",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "invalid_level",
            "ways with invalid level tags",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "invalid_osm_tag",
            "invalid OSM tag parse errors",
            BuildStage::ParseWays,
            true,
        ),
        meta(
            "missing_access_tags",
            "edges with missing access tags",
            BuildStage::Enhance,
            true,
        ),
        // Graph summary counters (alphabetical)
        meta(
            "count_complex_turn_restrictions",
            "complex turn restrictions",
            BuildStage::Restrictions,
            false,
        ),
        meta(
            "count_edges",
            "amount of edges at Validate",
            BuildStage::Validate,
            false,
        ),
        meta(
            "count_nodes",
            "amount of nodes at Validate",
            BuildStage::Validate,
            false,
        ),
        meta(
            "count_pedestrian_areas",
            "final amount of healthy pedestrian areas",
            BuildStage::BuildAreas,
            false,
        ),
        meta(
            "count_pedestrian_area_edges",
            "total count of virtual edges for all pedestrian areas",
            BuildStage::BuildAreas,
            false,
        ),
        meta(
            "count_shortcut_edges_level_0",
            "level 0 edges in shortcuts",
            BuildStage::Shortcuts,
            false,
        ),
        meta(
            "count_shortcut_edges_level_1",
            "level 1 edges in shortcuts",
            BuildStage::Shortcuts,
            false,
        ),
        meta(
            "count_shortcuts_level_0",
            "level 0 shortcuts",
            BuildStage::Shortcuts,
            false,
        ),
        meta(
            "count_shortcuts_level_1",
            "level 1 shortcuts",
            BuildStage::Shortcuts,
            false,
        ),
        meta(
            "count_simple_turn_restrictions",
            "simple turn restrictions",
            BuildStage::Build,
            false,
        ),
        meta(
            "count_tiles",
            "amount of tiles with edges/nodes in them",
            BuildStage::Validate,
            false,
        ),
    ];

    /// The process-wide instance (`build_stats::get()`).
    pub fn get() -> &'static BuildStats {
        static INSTANCE: OnceLock<BuildStats> = OnceLock::new();
        INSTANCE.get_or_init(|| BuildStats {
            counters: std::array::from_fn(|_| AtomicU32::new(0)),
            pending_timings: Mutex::new(Vec::new()),
        })
    }

    pub fn increment(&self, c: Counter) {
        self.increment_by(c, 1);
    }

    pub fn increment_by(&self, c: Counter, by: u32) {
        self.counters[c as usize].fetch_add(by, Ordering::Relaxed);
    }

    pub fn count(&self, c: Counter) -> u32 {
        self.counters[c as usize].load(Ordering::Relaxed)
    }

    /// Increment the shortcut count and edge count for the given hierarchy level.
    pub fn increment_shortcuts(&self, level: u8, shortcuts: u32, edges: u32) {
        let (scl, ecl) = if level == 0 {
            (
                Counter::CountShortcutsLevel0,
                Counter::CountShortcutEdgesLevel0,
            )
        } else {
            (
                Counter::CountShortcutsLevel1,
                Counter::CountShortcutEdgesLevel1,
            )
        };
        self.increment_by(scl, shortcuts);
        self.increment_by(ecl, edges);
    }

    /// Record a timing to be emitted with the next [`BuildStats::log_stage`] call.
    pub fn record_timing(&self, key: &str, seconds: u64) {
        self.pending_timings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((key.to_string(), seconds));
    }

    /// Log the counters owned by `stage` and return the gauges C++ sends to statsd
    /// (`mjolnir.<key>` for each counter of the stage, then the pending timings, then
    /// `mjolnir.stage`). The pending timings are cleared only when statsd is configured, as in
    /// C++. Sending the gauges is left to the caller (no statsd client in this crate).
    pub fn log_stage(&self, stage: BuildStage, config: &config::Config) -> Vec<(String, u64)> {
        let stage_name = to_string(stage);
        let mut statsd_entries = Vec::new();
        for (i, m) in Self::META.iter().enumerate() {
            if stage == m.stage {
                let current = self.counters[i].load(Ordering::Relaxed);
                statsd_entries.push((format!("mjolnir.{}", m.statsd_key), u64::from(current)));
                if current > 0 && m.is_warning {
                    tracing::warn!("[{}] {} {}", stage_name, current, m.log_label);
                }
            }
        }

        let host: String = config.get_or("statsd.host", String::new());
        if host.is_empty() {
            return Vec::new();
        }
        let mut pending = self
            .pending_timings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        statsd_entries.append(&mut pending);
        statsd_entries.push(("mjolnir.stage".to_string(), stage as i8 as u64));
        statsd_entries
    }

    /// Zero every counter and drop pending timings (tests and repeated builds in one process).
    pub fn reset(&self) {
        for c in &self.counters {
            c.store(0, Ordering::Relaxed);
        }
        self.pending_timings
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

/// `GetTagTokens(tag_value, char delim)`: boost split with `token_compress_off`, so every
/// delimiter yields a token (an empty input gives one empty token).
pub fn get_tag_tokens(tag_value: &str, delim: char) -> Vec<String> {
    tag_value.split(delim).map(str::to_string).collect()
}

/// `GetTagTokens(tag_value, delim_str)`: an empty token after the last delimiter is not emitted.
pub fn get_tag_tokens_str(tag_value: &str, delim_str: &str) -> Vec<String> {
    if delim_str.is_empty() {
        return vec![tag_value.to_string()];
    }
    let mut tokens = Vec::new();
    let mut start = 0;
    while let Some(pos) = tag_value[start..].find(delim_str) {
        tokens.push(tag_value[start..start + pos].to_string());
        start += pos + delim_str.len();
    }
    if start < tag_value.len() {
        tokens.push(tag_value[start..].to_string());
    }
    tokens
}

/// `remove_double_quotes`.
pub fn remove_double_quotes(s: &str) -> String {
    s.chars().filter(|&c| c != '"').collect()
}

/// JSON-serializable index of tiles to be processed in the `build` stage (`TileManifest`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TileManifest {
    pub tileset: BTreeMap<GraphId, usize>,
}

impl TileManifest {
    /// `TileManifest::ToString`.
    pub fn to_json_string(&self) -> String {
        let mut writer = json::writer::WriterWrapper::new(4096);
        writer.start_object();
        writer.start_array_named("tiles");
        for (id, node_index) in &self.tileset {
            writer.start_object();
            writer.start_object_named("graphid");
            id.json(&mut writer);
            writer.end_object();
            writer.kv("node_index", &(*node_index as u64));
            writer.end_object();
        }
        writer.end_array();
        writer.end_object();
        writer.get_buffer().to_string()
    }

    /// `TileManifest::LogToFile`.
    pub fn log_to_file(&self, filename: impl AsRef<Path>) -> Result<()> {
        let filename = filename.as_ref();
        std::fs::write(filename, self.to_json_string())
            .map_err(|e| MjolnirError::io(filename.display().to_string(), e))?;
        tracing::info!("Writing tile manifest to {}", filename.display());
        Ok(())
    }

    /// `TileManifest::ReadFromFile`.
    pub fn read_from_file(filename: impl AsRef<Path>) -> Result<TileManifest> {
        let filename = filename.as_ref();
        let text = std::fs::read_to_string(filename)
            .map_err(|e| MjolnirError::io(filename.display().to_string(), e))?;
        let manifest = config::Config::from_value(
            serde_json::from_str(&text)
                .map_err(|e| MjolnirError::Runtime(format!("{}: {e}", filename.display())))?,
        )?;
        tracing::info!("Reading tile manifest from {}", filename.display());
        let mut tileset = BTreeMap::new();
        for (_, tile_info) in manifest.get_child("tiles")?.children() {
            let graph_id = tile_info.get_child("graphid")?;
            let id = GraphId::from_value(graph_id.get::<u64>("value")?);
            let node_index = tile_info.get::<u64>("node_index")? as usize;
            tileset.entry(id).or_insert(node_index);
        }
        tracing::info!(
            "Reading {} tiles from tile manifest file {}",
            tileset.len(),
            filename.display()
        );
        Ok(TileManifest { tileset })
    }
}

/// `SCOPED_TIMER()`: logs `<file>::<func> took Ns` and records the
/// `mjolnir.timing.<file stem>.<func>` timing when dropped.
pub struct ScopedTimer {
    start: std::time::Instant,
    file: &'static str,
    func: &'static str,
}

impl ScopedTimer {
    /// `file` is the source path relative to the repository (e.g. `src/mjolnir/util.cc`).
    pub fn new(file: &'static str, func: &'static str) -> Self {
        Self {
            start: std::time::Instant::now(),
            file,
            func,
        }
    }
}

impl Drop for ScopedTimer {
    fn drop(&mut self) {
        let secs = self.start.elapsed().as_secs();
        tracing::info!("[TIMING] {}::{} took {secs}s", self.file, self.func);
        let name = self.file.rsplit('/').next().unwrap_or(self.file);
        let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
        BuildStats::get().record_timing(&format!("mjolnir.timing.{stem}.{}", self.func), secs);
    }
}

/// Calls `f` for every `.gph` file below `tile_dir` (`for_each_tile`), in sorted path order.
pub fn for_each_tile(tile_dir: &Path, f: &mut dyn FnMut(&Path) -> Result<()>) -> Result<()> {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) -> Result<()> {
        let rd =
            std::fs::read_dir(dir).map_err(|e| MjolnirError::io(dir.display().to_string(), e))?;
        for entry in rd {
            let entry = entry.map_err(|e| MjolnirError::io(dir.display().to_string(), e))?;
            let ft = entry
                .file_type()
                .map_err(|e| MjolnirError::io(dir.display().to_string(), e))?;
            let p = entry.path();
            if ft.is_dir() {
                walk(&p, out)?;
            } else if ft.is_file() && p.extension().is_some_and(|e| e == "gph") {
                out.push(p);
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(tile_dir, &mut files)?;
    files.sort();
    for p in files {
        f(&p)?;
    }
    Ok(())
}

/// `update_tile_header`: reads a tile's header, lets `mutate` change it and writes it back.
pub fn update_tile_header(
    p: &Path,
    mutate: impl FnOnce(&mut baldr::GraphTileHeader),
) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(p)
        .map_err(|e| MjolnirError::Runtime(format!("Failed to open file {}: {e}", p.display())))?;
    let mut buf = [0u8; 272];
    file.read_exact(&mut buf)
        .map_err(|e| MjolnirError::io(p.display().to_string(), e))?;
    let mut header: baldr::GraphTileHeader = bytemuck::pod_read_unaligned(&buf);
    mutate(&mut header);
    file.seek(SeekFrom::Start(0))
        .map_err(|e| MjolnirError::io(p.display().to_string(), e))?;
    file.write_all(bytemuck::bytes_of(&header)).map_err(|e| {
        MjolnirError::Runtime(format!("Failed to write to file {}: {e}", p.display()))
    })?;
    Ok(())
}

/// `compute_tileset_build_id`: the per-tile data hashes summed and folded to 16 bits.
pub fn compute_tileset_build_id(tile_dir: &Path) -> Result<u16> {
    let mut acc = 0u64;
    for_each_tile(tile_dir, &mut |p| {
        use std::io::Read;
        let mut buf = [0u8; 272];
        std::fs::File::open(p)
            .and_then(|mut f| f.read_exact(&mut buf))
            .map_err(|e| MjolnirError::io(p.display().to_string(), e))?;
        let header: baldr::GraphTileHeader = bytemuck::pod_read_unaligned(&buf);
        acc = acc.wrapping_add(header.tile_checksum());
        Ok(())
    })?;
    Ok((acc ^ (acc >> 16) ^ (acc >> 32) ^ (acc >> 48)) as u16)
}

/// `set_tileset_build_id`: stamps the tileset build id into every tile header.
pub fn set_tileset_build_id(tile_dir: &Path) -> Result<()> {
    let bits =
        u64::from(compute_tileset_build_id(tile_dir)?) << baldr::graphconstants::K_TILE_HASH_BITS;
    for_each_tile(tile_dir, &mut |p| {
        update_tile_header(p, |h| h.set_raw_checksum(h.tile_checksum() | bits))
    })
}

/// Recomputes one tile's data hash, keeping its build id.
pub fn set_tile_checksum(p: &Path) -> Result<()> {
    let data = std::fs::read(p).map_err(|e| MjolnirError::io(p.display().to_string(), e))?;
    if data.len() < 272 {
        return Err(MjolnirError::Runtime(format!(
            "{} is not a tile",
            p.display()
        )));
    }
    let hash = crate::graphtilebuilder::tile_data_hash(&data[272..]);
    update_tile_header(p, |h| {
        h.set_raw_checksum(
            (u64::from(h.build_id()) << baldr::graphconstants::K_TILE_HASH_BITS) | hash,
        );
    })
}

// ---- graph helpers from util.cc shared by the enhancer, filter and shortcut builder ----

/// `enhancer_stats`.
#[derive(Debug, Clone, Copy, Default)]
pub struct EnhancerStats {
    pub max_density: f32,
    pub not_thru: u32,
    pub no_country_found: u32,
    pub internalcount: u32,
    pub turnchannelcount: u32,
    pub rampcount: u32,
    pub pencilucount: u32,
    pub density_counts: [u32; 16],
}

impl EnhancerStats {
    /// `operator()`: accumulate another worker's stats.
    pub fn accumulate(&mut self, other: &EnhancerStats) {
        if self.max_density < other.max_density {
            self.max_density = other.max_density;
        }
        self.not_thru += other.not_thru;
        self.no_country_found += other.no_country_found;
        self.internalcount += other.internalcount;
        self.turnchannelcount += other.turnchannelcount;
        self.rampcount += other.rampcount;
        self.pencilucount += other.pencilucount;
        for i in 0..16 {
            self.density_counts[i] += other.density_counts[i];
        }
    }
}

/// `compute_curvature`: 0 (straight) to 15 (curvy).
pub fn compute_curvature(shape: &[midgard::PointLL]) -> u32 {
    if shape.len() == 2 {
        return 0;
    }
    let mut n = 0u32;
    let mut total_score = 0.0f32;
    for w in shape.windows(3) {
        let radius = w[0].curvature(&w[1], &w[2]) as f32;
        if !radius.is_nan() {
            let score = if radius > 1000.0 {
                0.0
            } else {
                1500.0 / radius
            };
            total_score += if score > 25.0 { 25.0 } else { score };
            n += 1;
        }
    }
    let average_score = if n == 0 { 0.0 } else { total_score / n as f32 };
    if average_score > 15.0 {
        15
    } else {
        average_score as u32
    }
}

/// `shapes_match`: equal shapes in either direction.
pub fn shapes_match(shape1: &[midgard::PointLL], shape2: &[midgard::PointLL]) -> bool {
    if shape1.len() != shape2.len() {
        return false;
    }
    if shape1.first() == shape2.first() {
        shape1.iter().zip(shape2.iter()).all(|(a, b)| a == b)
    } else if shape1.first() == shape2.last() {
        shape1.iter().zip(shape2.iter().rev()).all(|(a, b)| a == b)
    } else {
        tracing::warn!("Neither end of the shape matches");
        false
    }
}

/// `GetOpposingEdgeIndex`: local index of the opposing edge at the end node, or
/// `kMaxEdgesPerNode` when not found. `endnodetile` and `tile` are the same tile when their ids
/// match (the C++ compares the cached tile pointers).
pub fn get_opposing_edge_index(
    endnodetile: &baldr::GraphTile,
    startnode: GraphId,
    tile: &baldr::GraphTile,
    edge: &baldr::DirectedEdge,
) -> Result<u32> {
    let nodeinfo = endnodetile.node(edge.endnode().id() as usize)?;
    let same_tile = endnodetile.id() == tile.id();
    for i in 0..nodeinfo.edge_count() {
        let de = endnodetile.directededge((nodeinfo.edge_index() + i) as usize)?;
        if de.endnode() == startnode && de.length() == edge.length() {
            if same_tile && de.edgeinfo_offset() == edge.edgeinfo_offset() {
                return Ok(i);
            }
            if shapes_match(
                &tile.edgeinfo(edge)?.shape()?,
                &endnodetile.edgeinfo(de)?.shape()?,
            ) {
                return Ok(i);
            }
        }
    }
    tracing::error!("Could not find opposing edge index");
    Ok(baldr::node_info::K_MAX_EDGES_PER_NODE)
}

fn is_pencil_point_uturn(
    from_index: usize,
    to_index: usize,
    directededge: &baldr::DirectedEdge,
    edges: &[baldr::DirectedEdge],
    node_info: &baldr::NodeInfo,
    turn_degree: u32,
) -> bool {
    use baldr::graphconstants::K_AUTO_ACCESS;
    let auto = u32::from(K_AUTO_ACCESS);
    let from = &edges[from_index];
    let fi = from_index as u32;
    let short = from.length() < 50 || directededge.length() < 50;
    let oneways = (from.forwardaccess() & auto) == 0
        && (from.reverseaccess() & auto) != 0
        && (directededge.forwardaccess() & auto) != 0
        && (directededge.reverseaccess() & auto) == 0;
    if node_info.drive_on_right() {
        ((turn_degree > 179 && turn_degree < 211)
            || (short && turn_degree > 179 && turn_degree < 226))
            && oneways
            && directededge.edge_to_right(fi)
            && !directededge.edge_to_left(fi)
            && edges[to_index].name_consistency_at(fi)
    } else {
        ((turn_degree > 149 && turn_degree < 181)
            || (short && turn_degree > 134 && turn_degree < 181))
            && oneways
            && !directededge.edge_to_right(fi)
            && directededge.edge_to_left(fi)
            && edges[to_index].name_consistency_at(fi)
    }
}

fn is_cycleway_uturn(
    from_index: usize,
    to_index: usize,
    directededge: &baldr::DirectedEdge,
    edges: &[baldr::DirectedEdge],
    node_info: &baldr::NodeInfo,
    turn_degree: u32,
) -> bool {
    use baldr::graphconstants::Use;
    if edges[from_index].use_type() != Use::Cycleway || edges[to_index].use_type() != Use::Cycleway
    {
        return false;
    }
    let fi = from_index as u32;
    let short = edges[from_index].length() < 50 || directededge.length() < 50;
    let sides = directededge.edge_to_right(fi) && directededge.edge_to_left(fi);
    if node_info.drive_on_right() {
        ((turn_degree > 179 && turn_degree < 211)
            || (short && turn_degree > 179 && turn_degree < 226))
            && sides
    } else {
        ((turn_degree > 149 && turn_degree < 181)
            || (short && turn_degree > 134 && turn_degree < 181))
            && sides
    }
}

#[allow(clippy::too_many_arguments, clippy::if_same_then_else)]
fn get_stop_impact(
    from: usize,
    to: usize,
    directededge: &baldr::DirectedEdge,
    edges: &[baldr::DirectedEdge],
    count: usize,
    nodeinfo: &baldr::NodeInfo,
    turn_degree: u32,
    stats: &mut EnhancerStats,
) -> u32 {
    use baldr::graphconstants::{K_AUTO_ACCESS, K_MAX_STOP_IMPACT, RoadClass, Use};
    use baldr::turn::TurnType;
    let auto = u32::from(K_AUTO_ACCESS);
    if edges[from].roundabout() && edges[to].roundabout() {
        return 0;
    }
    if is_pencil_point_uturn(from, to, directededge, edges, nodeinfo, turn_degree) {
        stats.pencilucount += 1;
        return 7;
    }
    if is_cycleway_uturn(from, to, directededge, edges, nodeinfo, turn_degree) {
        return 7;
    }
    let mut all_ramps = true;
    let mut found_other_edge = false;
    let mut bestrc = RoadClass::Unclassified;
    for (i, edge) in edges.iter().enumerate().take(count) {
        if i != to && i != from && (edge.reverseaccess() & auto) != 0 {
            if edge.roundabout() {
                let c = u32::from(edge.classification().0) + 2;
                if c < u32::from(bestrc.0) {
                    bestrc = RoadClass(c as u8);
                }
            } else if edge.classification() < bestrc {
                bestrc = edge.classification();
            }
        }
        if i != to && i != from && ((edge.reverseaccess() | edge.forwardaccess()) & auto) != 0 {
            found_other_edge = true;
        }
        if !edge.link() {
            all_ramps = false;
        }
    }
    if !found_other_edge && from != to {
        return 0;
    }
    let mut from_rc = edges[from].classification();
    if from_rc > RoadClass::Unclassified {
        from_rc = RoadClass::Unclassified;
    }
    let (ef, et) = (&edges[from], &edges[to]);
    if ef.use_type() == Use::TurnChannel
        && et.use_type() == Use::TurnChannel
        && bestrc < RoadClass::Unclassified
    {
        return 7;
    }
    let impact = i32::from(from_rc.0) - i32::from(bestrc.0);
    let mut stop_impact: u32 = if impact < -3 { 0 } else { (impact + 3) as u32 };
    let turn_type = TurnType::from_degree(turn_degree);
    let is_sharp = turn_type == TurnType::SharpLeft
        || turn_type == TurnType::SharpRight
        || turn_type == TurnType::Reverse;
    let is_slight = turn_type == TurnType::Straight
        || turn_type == TurnType::SlightRight
        || turn_type == TurnType::SlightLeft;
    let stopped = nodeinfo.traffic_signal() || ef.traffic_signal() || ef.stop_sign();
    let rc_gap = (i32::from(from_rc.0) - i32::from(et.classification().0)).abs() > 1;
    if all_ramps {
        if is_sharp {
            stop_impact += 2;
        } else if is_slight {
            stop_impact /= 2;
        } else {
            stop_impact = stop_impact.saturating_sub(1);
        }
    } else if ef.use_type() == Use::Ramp
        && et.use_type() == Use::Ramp
        && bestrc < RoadClass::Unclassified
    {
        if stopped {
            stop_impact = 4;
        } else if count > 3 {
            stop_impact += 2;
        }
    } else if ef.use_type() == Use::Ramp
        && et.use_type() != Use::Ramp
        && !ef.internal()
        && !et.internal()
    {
        if is_sharp {
            stop_impact += 3;
        } else if is_slight {
            stop_impact += 1;
        } else {
            stop_impact += 2;
        }
    } else if ef.use_type() == Use::TurnChannel {
        if is_sharp {
            stop_impact += 2;
        } else if et.use_type() == Use::Ramp {
            stop_impact += 1;
        } else if is_slight {
            stop_impact /= 2;
        } else {
            stop_impact = stop_impact.saturating_sub(1);
        }
    } else if ef.use_type() == Use::ParkingAisle && et.use_type() == Use::ParkingAisle {
        stop_impact = stop_impact.saturating_sub(1);
    } else if nodeinfo.drive_on_right()
        && (turn_type == TurnType::SharpLeft || turn_type == TurnType::Left)
        && from_rc != et.classification()
        && et.use_type() != Use::Ramp
        && et.use_type() != Use::TurnChannel
    {
        if stopped {
            stop_impact += 2;
        } else if rc_gap {
            stop_impact += 1;
        }
    } else if !nodeinfo.drive_on_right()
        && (turn_type == TurnType::SharpRight || turn_type == TurnType::Right)
        && from_rc != et.classification()
        && et.use_type() != Use::Ramp
        && et.use_type() != Use::TurnChannel
    {
        if stopped {
            stop_impact += 2;
        } else if rc_gap {
            stop_impact += 1;
        }
    }
    stop_impact.min(K_MAX_STOP_IMPACT)
}

/// `ProcessEdgeTransitions`: turn types, edge to left/right and stop impacts from every
/// incoming edge onto the outbound edge `idx`. `edges` starts at the node's first edge.
pub fn process_edge_transitions(
    idx: u32,
    directededge: &mut baldr::DirectedEdge,
    edges: &[baldr::DirectedEdge],
    ntrans: u32,
    nodeinfo: &baldr::NodeInfo,
    stats: &mut EnhancerStats,
) {
    use baldr::graphconstants::Use;
    use baldr::turn::TurnType;
    use midgard::util::get_turn_degree;
    for i in 0..ntrans {
        let from_heading = (nodeinfo.heading(i) + 180) % 360;
        let turn_degree = get_turn_degree(from_heading, nodeinfo.heading(idx));
        directededge.set_turntype(i, TurnType::from_degree(turn_degree));
        let mut right_count = 0u32;
        let mut left_count = 0u32;
        if ntrans > 2 {
            for j in 0..ntrans {
                if j == i || j == idx || edges[j as usize].use_type() == Use::Construction {
                    continue;
                }
                let degree = get_turn_degree(from_heading, nodeinfo.heading(j));
                if turn_degree > 180 {
                    if degree > turn_degree || degree < 180 {
                        right_count += 1;
                    } else if degree < turn_degree && degree > 180 {
                        left_count += 1;
                    }
                } else if degree > turn_degree && degree < 180 {
                    right_count += 1;
                } else if degree < turn_degree || degree > 180 {
                    left_count += 1;
                }
            }
        }
        directededge.set_edge_to_left(i, left_count > 0);
        directededge.set_edge_to_right(i, right_count > 0);
        let stopimpact = get_stop_impact(
            i as usize,
            idx as usize,
            directededge,
            edges,
            ntrans as usize,
            nodeinfo,
            turn_degree,
            stats,
        );
        directededge.set_stopimpact(i, stopimpact);
    }
}

/// `mjolnir.concurrency` (default: the hardware concurrency), at least 1.
pub fn concurrency(config: &config::Config) -> usize {
    let hw = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    config.get_or::<usize>("mjolnir.concurrency", hw).max(1)
}
