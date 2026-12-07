// Build stages, build_stats counters, and tile manifest
// from valhalla/mjolnir/util.h

use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Build stages — controls which parts of the tile build pipeline run.
/// The full pipeline: kInitialize → kParseWays → kParseRelations →
/// kParseNodes → kConstructEdges → kBuild → kEnhance → kFilter →
/// kTransit → kBss → kHierarchy → kShortcuts → kElevation → kRestrictions → kValidate → kCleanup
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum BuildStage {
    Invalid = 0,
    Initialize,
    ParseWays,
    ParseRelations,
    ParseAreaWays,
    ParseNodes,
    BuildAreas,
    ConstructEdges,
    Build,
    Enhance,
    Filter,
    Transit,
    Bss,
    Hierarchy,
    Shortcuts,
    Restrictions,
    Elevation,
    Validate,
    Cleanup,
}

impl BuildStage {
    /// Parse a build stage from a string name.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "invalid" => Some(Self::Invalid),
            "initialize" => Some(Self::Initialize),
            "parse_ways" => Some(Self::ParseWays),
            "parse_relations" => Some(Self::ParseRelations),
            "parse_area_ways" => Some(Self::ParseAreaWays),
            "parse_nodes" => Some(Self::ParseNodes),
            "build_areas" => Some(Self::BuildAreas),
            "construct_edges" => Some(Self::ConstructEdges),
            "build" => Some(Self::Build),
            "enhance" => Some(Self::Enhance),
            "filter" => Some(Self::Filter),
            "transit" => Some(Self::Transit),
            "bss" => Some(Self::Bss),
            "hierarchy" => Some(Self::Hierarchy),
            "shortcuts" => Some(Self::Shortcuts),
            "restrictions" => Some(Self::Restrictions),
            "elevation" => Some(Self::Elevation),
            "validate" => Some(Self::Validate),
            "cleanup" => Some(Self::Cleanup),
            _ => None,
        }
    }

    /// Convert to a string name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::Initialize => "initialize",
            Self::ParseWays => "parse_ways",
            Self::ParseRelations => "parse_relations",
            Self::ParseAreaWays => "parse_area_ways",
            Self::ParseNodes => "parse_nodes",
            Self::BuildAreas => "build_areas",
            Self::ConstructEdges => "construct_edges",
            Self::Build => "build",
            Self::Enhance => "enhance",
            Self::Filter => "filter",
            Self::Transit => "transit",
            Self::Bss => "bss",
            Self::Hierarchy => "hierarchy",
            Self::Shortcuts => "shortcuts",
            Self::Restrictions => "restrictions",
            Self::Elevation => "elevation",
            Self::Validate => "validate",
            Self::Cleanup => "cleanup",
        }
    }
}

/// Build stage metrics counters — incremented during tile build.
/// Uses the same enum+array pattern as the C++ implementation.
#[derive(Clone, Copy, Debug)]
#[repr(u32)]
pub enum Counter {
    // Warnings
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
    // Counts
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
    Count, // Must be last
}

impl Counter {
    /// Statsd key name for this counter.
    pub fn statsd_key(&self) -> &'static str {
        match self {
            Self::ExceededElevationDiff => "exceeded_elevation_diff",
            Self::ExceededMaxAssignerSpeed => "exceeded_max_assigner_speed",
            Self::ExceededMaxDensity => "exceeded_max_density",
            Self::ExceededMaxLocalEdgeCount => "exceeded_max_local_edge_count",
            Self::ExceededMaxNames => "exceeded_max_names",
            Self::ExceededMaxNodesPerWay => "exceeded_max_nodes_per_way",
            Self::ExceededMaxOSMSpeed => "exceeded_max_osm_speed",
            Self::ExceededMaxOSMSpeedLimit => "exceeded_max_osm_speed_limit",
            Self::ExceededMaxOSMTruckSpeed => "exceeded_max_osm_truck_speed",
            Self::ExceededMaxShapeSize => "exceeded_max_shape_size",
            Self::ExceededMaxShortcutEdges => "exceeded_max_shortcut_edges",
            Self::ExceededMaxVias => "exceeded_max_vias",
            Self::ExceededTurnRestrictionMask => "exceeded_turn_restriction_mask",
            Self::FailedFerryReclassBoth => "failed_ferry_reclass_both",
            Self::FailedFerryReclassInbound => "failed_ferry_reclass_inbound",
            Self::FailedFerryReclassOutbound => "failed_ferry_reclass_outbound",
            Self::FailedLaneConnectivity => "failed_lane_connectivity",
            Self::FailedNodeInitialization => "failed_node_initialization",
            Self::FailedOSMTimeRange => "failed_osm_time_range",
            Self::UnsupportedOSMTimeRange => "unsupported_osm_time_range",
            Self::FailedPedestrianAreas => "failed_pedestrian_areas",
            Self::InvalidHovType => "invalid_hov_type",
            Self::InvalidLevel => "invalid_level",
            Self::InvalidOSMTag => "invalid_osm_tag",
            Self::MissingAccessTags => "missing_access_tags",
            Self::CountComplexTurnRestrictions => "count_complex_turn_restrictions",
            Self::CountEdges => "count_edges",
            Self::CountNodes => "count_nodes",
            Self::CountPedestrianAreas => "count_pedestrian_areas",
            Self::CountPedestrianAreaEdges => "count_pedestrian_area_edges",
            Self::CountShortcutEdgesLevel0 => "count_shortcut_edges_level0",
            Self::CountShortcutEdgesLevel1 => "count_shortcut_edges_level1",
            Self::CountShortcutsLevel0 => "count_shortcuts_level0",
            Self::CountShortcutsLevel1 => "count_shortcuts_level1",
            Self::CountSimpleTurnRestrictions => "count_simple_turn_restrictions",
            Self::CountTiles => "count_tiles",
            Self::Count => unreachable!(),
        }
    }

    /// Human-readable log label.
    pub fn log_label(&self) -> &'static str {
        self.statsd_key()
    }
}

/// Singleton build stats — tracks warnings and counts during tile build.
/// Mirrors the C++ build_stats singleton pattern.
pub struct BuildStats {
    counters: [u32; Counter::Count as usize],
}

impl BuildStats {
    pub fn new() -> Self {
        Self {
            counters: [0; Counter::Count as usize],
        }
    }

    pub fn get() -> &'static mut Self {
        // In the full implementation, this would be thread-safe via std::sync::OnceLock
        // For now, a simple static mutable — sufficient for single-threaded tile builds
        static mut STATS: Option<BuildStats> = None;
        unsafe { STATS.get_or_insert_with(BuildStats::new) }
    }

    /// Increment a counter by 1.
    pub fn increment(&mut self, counter: Counter) {
        self.counters[counter as usize] += 1;
    }

    /// Get the current count for a counter.
    pub fn count(&self, counter: Counter) -> u32 {
        self.counters[counter as usize]
    }

    /// Log summary of all counters.
    pub fn log_stage(&self) {
        for i in 0..Counter::Count as usize {
            if self.counters[i] > 0 {
                tracing::debug!(
                    counter = Counter::from_u32(i as u32)
                        .map(|c| c.statsd_key())
                        .unwrap_or("unknown"),
                    count = self.counters[i],
                    "build_stats"
                );
            }
        }
    }
}

impl Counter {
    /// Convert u32 back to Counter (for deserialization).
    fn from_u32(v: u32) -> Option<Counter> {
        match v {
            0 => Some(Counter::ExceededElevationDiff),
            1 => Some(Counter::ExceededMaxAssignerSpeed),
            2 => Some(Counter::ExceededMaxDensity),
            3 => Some(Counter::ExceededMaxLocalEdgeCount),
            4 => Some(Counter::ExceededMaxNames),
            5 => Some(Counter::ExceededMaxNodesPerWay),
            6 => Some(Counter::ExceededMaxOSMSpeed),
            7 => Some(Counter::ExceededMaxOSMSpeedLimit),
            8 => Some(Counter::ExceededMaxOSMTruckSpeed),
            9 => Some(Counter::ExceededMaxShapeSize),
            10 => Some(Counter::ExceededMaxShortcutEdges),
            11 => Some(Counter::ExceededMaxVias),
            12 => Some(Counter::ExceededTurnRestrictionMask),
            13 => Some(Counter::FailedFerryReclassBoth),
            14 => Some(Counter::FailedFerryReclassInbound),
            15 => Some(Counter::FailedFerryReclassOutbound),
            16 => Some(Counter::FailedLaneConnectivity),
            17 => Some(Counter::FailedNodeInitialization),
            18 => Some(Counter::FailedOSMTimeRange),
            19 => Some(Counter::UnsupportedOSMTimeRange),
            20 => Some(Counter::FailedPedestrianAreas),
            21 => Some(Counter::InvalidHovType),
            22 => Some(Counter::InvalidLevel),
            23 => Some(Counter::InvalidOSMTag),
            24 => Some(Counter::MissingAccessTags),
            25 => Some(Counter::CountComplexTurnRestrictions),
            26 => Some(Counter::CountEdges),
            27 => Some(Counter::CountNodes),
            28 => Some(Counter::CountPedestrianAreas),
            29 => Some(Counter::CountPedestrianAreaEdges),
            30 => Some(Counter::CountShortcutEdgesLevel0),
            31 => Some(Counter::CountShortcutEdgesLevel1),
            32 => Some(Counter::CountShortcutsLevel0),
            33 => Some(Counter::CountShortcutsLevel1),
            34 => Some(Counter::CountSimpleTurnRestrictions),
            35 => Some(Counter::CountTiles),
            _ => None,
        }
    }
}

impl Default for BuildStats {
    fn default() -> Self {
        Self::new()
    }
}

/// Tile manifest — maps GraphId → byte offset for each tile.
/// Written during kConstructEdges for parallel/distributed tile building.
pub struct TileManifest {
    pub tiles: HashMap<baldr::GraphId, usize>,
}

impl TileManifest {
    pub fn new() -> Self {
        Self {
            tiles: HashMap::new(),
        }
    }

    pub fn add(&mut self, graph_id: baldr::GraphId, offset: usize) {
        self.tiles.insert(graph_id, offset);
    }

    /// Serialize to JSON file.
    pub fn log_to_file<P: AsRef<Path>>(&self, path: P) {
        // Placeholder — full implementation serializes tiles map to JSON
        let _ = path;
    }

    /// Read manifest from JSON file.
    pub fn read_from_file<P: AsRef<Path>>(_path: P) -> Self {
        // Placeholder — full implementation reads JSON and deserializes
        Self::new()
    }
}

/// Compute opposing edge index for a tile.
pub fn get_opposing_edge_index(_edges: &[u8], _node_idx: u32) -> u32 {
    // Placeholder — full implementation walks edge list to find reverse edge
    0
}

/// Process edge transitions — update edge attributes when edges connect.
pub fn process_edge_transitions(_edge: &mut baldr::directed_edge::DirectedEdge, _transition: u32) {
    // Placeholder — full implementation sets transition flags on DirectedEdge
    let _ = _edge;
}

/// Compute curvature score for a way segment (used in link classification).
pub fn compute_curvature(_points: &[(f64, f64)]) -> u32 {
    // Placeholder — full implementation computes angle change between consecutive segments
    0
}
