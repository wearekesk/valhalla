//! Port of the route parts of `valhalla/thor/worker.h` / `src/thor/worker.cc` (`thor_worker_t`)
//! plus the hierarchy limit helpers of `src/worker.cc` the route action needs.
//!
//! The matrix, isochrone, expansion, optimized route and centroid members of `thor_worker_t`
//! belong to their own modules and are added to [`ThorWorker`] there.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use baldr::{AttributesController, TileHierarchy};
use config::Config;
use errors::ValhallaError;
use graph_reader::GraphReader;
use proto::{Api, HierarchyLimits, StatisticType, Location, Options, PathEdge, Statistic, TripLeg};
use sif::hierarchy_limits::{
    K_DEFAULT_EXPANSION_WITHIN_DIST, K_DEFAULT_EXPANSION_WITHIN_DIST_BIDIR,
    K_DEFAULT_MAX_UP_TRANSITIONS, K_MAX_DISTANCE, K_UNLIMITED_TRANSITIONS,
};
use sif::{CostFactory, CostingExt, DynamicCost, ModeCosting, TravelMode};

use crate::bidirectional_astar::BidirectionalAStar;
use crate::multimodal::MultiModalPathAlgorithm;
use crate::multimodal_astar::MultimodalAStar;
use crate::pathalgorithm::{InterruptFn, PathAlgorithm, std_exception};
use crate::timedep_forward::TimeDepForward;
use crate::timedep_reverse::TimeDepReverse;

/// Default maximum distance (meters) of time dependent routes (single direction A*).
pub const K_DEFAULT_MAX_TIME_DEPENDENT_DISTANCE: f32 = 500_000.0;

/// Maximum edge score per costing (`kMaxDistances`).
#[must_use]
pub fn max_distance_score(costing: &str) -> Option<f32> {
    Some(match costing {
        "auto" | "auto_data_fix" | "auto_shorter" | "bus" | "hov" | "truck" | "taxi"
        | "auto_pedestrian" => 43200.0,
        "bicycle" | "multimodal" | "pedestrian" | "bikeshare" => 7200.0,
        "motor_scooter" | "motorcycle" | "transit" => 14400.0,
        _ => return None,
    })
}

/// Scale factor on the candidate score to bias towards closer results.
const K_DISTANCE_SCALE: f32 = 10.0;

/// `hierarchy_limits_config_t`: the allowed maximum and default limits per level.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HierarchyLimitsConfig {
    pub max_limits: Vec<HierarchyLimits>,
    pub default_limits: Vec<HierarchyLimits>,
}

/// `parse_hierarchy_limits_from_config`: falls back to the defaults for missing values.
#[must_use]
pub fn parse_hierarchy_limits_from_config(
    config: &Config,
    algorithm: &str,
    uses_dist: bool,
) -> HierarchyLimitsConfig {
    let levels = TileHierarchy::levels();
    let mut max_hierarchy_limits = Vec::with_capacity(levels.len());
    let mut default_hierarchy_limits = Vec::with_capacity(levels.len());
    let mut found = true;
    let is_bidir = algorithm != "unidirectional_astar";
    for it in levels {
        let level = it.level as usize;
        let default_within = if is_bidir {
            K_DEFAULT_EXPANSION_WITHIN_DIST_BIDIR[level]
        } else {
            K_DEFAULT_EXPANSION_WITHIN_DIST[level]
        };

        // the service limits
        let mut max_hl = HierarchyLimits::default();
        let key = format!(
            "service_limits.hierarchy_limits.{algorithm}.max_allowed_up_transitions.{level}"
        );
        let present = config.contains(&key);
        found = found && (level == 0 || present);
        max_hl.max_up_transitions = if present {
            config.get_or(&key, K_DEFAULT_MAX_UP_TRANSITIONS[level])
        } else {
            K_DEFAULT_MAX_UP_TRANSITIONS[level]
        };
        if uses_dist {
            let key = format!(
                "service_limits.hierarchy_limits.{algorithm}.max_expand_within_distance.{level}"
            );
            let present = config.contains(&key);
            found = found && (algorithm == "costmatrix" || present);
            max_hl.expand_within_dist = if present {
                config.get_or(&key, K_DEFAULT_EXPANSION_WITHIN_DIST[level])
            } else {
                default_within
            };
        }
        max_hierarchy_limits.push(max_hl);

        // the defaults
        let mut default_hl = HierarchyLimits::default();
        let key = format!("thor.{algorithm}.hierarchy_limits.max_up_transitions.{level}");
        let present = config.contains(&key);
        found = found && (level == 0 || present);
        default_hl.max_up_transitions = if present {
            config.get_or(&key, K_DEFAULT_MAX_UP_TRANSITIONS[level])
        } else {
            K_DEFAULT_MAX_UP_TRANSITIONS[level]
        };
        if uses_dist {
            let key = format!("thor.{algorithm}.hierarchy_limits.expand_within_distance.{level}");
            let present = config.contains(&key);
            found = found && (algorithm == "costmatrix" || present);
            default_hl.expand_within_dist = if present {
                config.get_or(&key, K_DEFAULT_EXPANSION_WITHIN_DIST[level])
            } else {
                default_within
            };
        }
        default_hierarchy_limits.push(default_hl);
    }

    if !found {
        tracing::warn!(
            "Incomplete config for hierarchy limits found for {algorithm}. Falling back to defaults"
        );
    }
    HierarchyLimitsConfig {
        max_limits: max_hierarchy_limits,
        default_limits: default_hierarchy_limits,
    }
}

/// `check_hierarchy_limits`: applies the defaults when the user gave no limits (or may not
/// modify them) and clamps user limits to the service maximums. Returns true if user limits
/// had to be changed.
pub fn check_hierarchy_limits(
    hierarchy_limits: &mut [HierarchyLimits],
    cost: &mut dyn DynamicCost,
    options: &proto::costing::Options,
    config: &HierarchyLimitsConfig,
    allow_modifications: bool,
    use_hierarchy_limits: bool,
) -> bool {
    let mut add_warning = false;

    // track whether the defaults are used (unidirectional A* modifies default limits based on
    // its heuristic)
    let mut default_limits = true;
    for (i, limits) in hierarchy_limits.iter_mut().enumerate() {
        // hierarchy culling disabled (checked in loki)
        if options.disable_hierarchy_pruning {
            limits.max_up_transitions = K_UNLIMITED_TRANSITIONS;
            continue;
        }

        // use defaults if modification is not allowed by the service or if user did not specify
        // any limits
        if !allow_modifications
            || (limits.max_up_transitions == K_UNLIMITED_TRANSITIONS
                && limits.expand_within_dist == K_MAX_DISTANCE)
        {
            add_warning = add_warning
                || (limits.max_up_transitions != K_UNLIMITED_TRANSITIONS
                    || limits.expand_within_dist != K_MAX_DISTANCE);
            if use_hierarchy_limits {
                limits.max_up_transitions = config.default_limits[i].max_up_transitions;
                limits.expand_within_dist = config.default_limits[i].expand_within_dist;
            }
            continue;
        }
        default_limits = false;
        // clamp to max values defined in service_limits
        if limits.max_up_transitions > config.max_limits[i].max_up_transitions {
            limits.max_up_transitions = config.max_limits[i].max_up_transitions;
            add_warning = true;
        }

        if limits.expand_within_dist < 0.0
            || limits.expand_within_dist > config.max_limits[i].expand_within_dist
        {
            limits.expand_within_dist = config.max_limits[i].expand_within_dist;
            add_warning = true;
        }
    }

    cost.base_mut().set_default_hierarchy_limits(default_limits);

    add_warning
}

/// `AttributesController(options)`.
#[must_use]
pub fn attributes_controller(options: &Options) -> AttributesController {
    let action = match proto::FilterAction::try_from(options.filter_action) {
        Ok(proto::FilterAction::Include) => baldr::attributes_controller::FilterAction::Include,
        Ok(proto::FilterAction::Exclude) => baldr::attributes_controller::FilterAction::Exclude,
        _ => baldr::attributes_controller::FilterAction::NoAction,
    };
    AttributesController::from_options(
        action,
        &options.filter_attributes,
        options.elevation_interval,
        false,
    )
}

/// `Costing_Enum_Name`
#[must_use]
pub fn costing_name(costing: i32) -> &'static str {
    loki::worker::costing_name(costing)
}

/// `add_warning(api, code)`.
pub fn add_warning(api: &mut Api, code: u32) {
    loki::worker::add_warning(&mut api.info, code, "");
}

/// The path algorithms of the worker (C++ compares algorithm pointers).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathAlgorithmKind {
    MultiModalTransit,
    TimeDepForward,
    TimeDepReverse,
    BidirectionalAStar,
    MultimodalAStar,
}

/// `thor_worker_t` (route parts).
pub struct ThorWorker {
    pub mode: TravelMode,
    pub factory: CostFactory,
    pub mode_costing: ModeCosting,

    pub bidir_astar: BidirectionalAStar,
    pub multimodal_astar: MultimodalAStar,
    pub multi_modal_transit: MultiModalPathAlgorithm,
    pub timedep_forward: TimeDepForward,
    pub timedep_reverse: TimeDepReverse,

    pub max_timedep_distance: f32,
    pub max_matrix_distance: HashMap<String, f32>,
    pub costmatrix_allow_second_pass: bool,
    pub source_to_target_algorithm: String,
    pub reader: Arc<GraphReader>,
    pub controller: AttributesController,

    pub allow_hierarchy_limits_modifications: bool,
    pub hierarchy_limits_config_astar: HierarchyLimitsConfig,
    pub hierarchy_limits_config_bidirectional_astar: HierarchyLimitsConfig,
    pub hierarchy_limits_config_costmatrix: HierarchyLimitsConfig,

    pub interrupt: Option<InterruptFn>,

    /// `matcher_factory`: meili's map matcher over a request's shape
    pub matcher_factory: Option<crate::trace_route_action::TraceMatcherFactory>,
    /// `matcher`: the map matcher of the current request
    pub matcher: Option<Box<dyn crate::trace_route_action::TraceMatcher>>,
}

impl std::fmt::Debug for ThorWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ThorWorker")
            .field("mode", &self.mode)
            .field("max_timedep_distance", &self.max_timedep_distance)
            .finish_non_exhaustive()
    }
}

impl ThorWorker {
    /// `thor_worker_t(config, graph_reader)`: the reader is created from `mjolnir` when not
    /// given.
    ///
    /// # Errors
    /// The C++ ptree lookups of missing keys (`service_limits.<costing>.max_matrix_distance`)
    /// and reader construction failures.
    pub fn new(config: &Config, graph_reader: Option<Arc<GraphReader>>) -> Result<Self, String> {
        let thor = config.get_child("thor").unwrap_or_default();
        let reader = match graph_reader {
            Some(r) => r,
            None => {
                let mjolnir = config.get_child("mjolnir").map_err(|e| e.to_string())?;
                Arc::new(GraphReader::new(&mjolnir).map_err(|e| e.to_string())?)
            }
        };

        let mut max_matrix_distance = HashMap::new();
        if let Ok(limits) = config.get_child("service_limits") {
            for (key, _) in limits.children() {
                if matches!(
                    key.as_str(),
                    "max_exclude_locations"
                        | "max_reachability"
                        | "max_radius"
                        | "max_street_radius"
                        | "max_timedep_distance"
                        | "max_timedep_distance_matrix"
                        | "max_alternates"
                        | "max_exclude_polygons_length"
                        | "max_exclude_polygons_vertices"
                        | "skadi"
                        | "trace"
                        | "isochrone"
                        | "centroid"
                        | "status"
                        | "tile"
                        | "max_distance_disable_hierarchy_culling"
                        | "allow_hard_exclusions"
                        | "hierarchy_limits"
                        | "min_linear_cost_factor"
                        | "max_linear_cost_edges"
                ) {
                    continue;
                }
                let v: f32 = config
                    .get(&format!("service_limits.{key}.max_matrix_distance"))
                    .map_err(|e| e.to_string())?;
                max_matrix_distance.insert(key, v);
            }
        }

        Ok(Self {
            mode: TravelMode::Pedestrian,
            factory: CostFactory::new(Arc::new(baldr::TzConditionalEvaluator)),
            mode_costing: ModeCosting::default(),
            bidir_astar: BidirectionalAStar::new(&thor),
            multimodal_astar: MultimodalAStar::new(&thor),
            multi_modal_transit: MultiModalPathAlgorithm::new(&thor),
            timedep_forward: TimeDepForward::new(&thor),
            timedep_reverse: TimeDepReverse::new(&thor),
            max_timedep_distance: config.get_or(
                "service_limits.max_timedep_distance",
                K_DEFAULT_MAX_TIME_DEPENDENT_DISTANCE,
            ),
            max_matrix_distance,
            costmatrix_allow_second_pass: config.get_or("thor.costmatrix.allow_second_pass", false),
            source_to_target_algorithm: config
                .get_or("thor.source_to_target_algorithm", "select_optimal".to_string()),
            reader,
            controller: AttributesController::default(),
            allow_hierarchy_limits_modifications: config
                .get_or("service_limits.hierarchy_limits.allow_modification", false),
            hierarchy_limits_config_astar: parse_hierarchy_limits_from_config(
                config,
                "unidirectional_astar",
                true,
            ),
            hierarchy_limits_config_bidirectional_astar: parse_hierarchy_limits_from_config(
                config,
                "bidirectional_astar",
                true,
            ),
            hierarchy_limits_config_costmatrix: parse_hierarchy_limits_from_config(
                config,
                "costmatrix",
                true,
            ),
            interrupt: None,
            matcher_factory: None,
            matcher: None,
        })
    }

    /// The algorithm of a kind.
    pub fn algorithm_mut(&mut self, kind: PathAlgorithmKind) -> &mut dyn PathAlgorithm {
        match kind {
            PathAlgorithmKind::MultiModalTransit => &mut self.multi_modal_transit,
            PathAlgorithmKind::TimeDepForward => &mut self.timedep_forward,
            PathAlgorithmKind::TimeDepReverse => &mut self.timedep_reverse,
            PathAlgorithmKind::BidirectionalAStar => &mut self.bidir_astar,
            PathAlgorithmKind::MultimodalAStar => &mut self.multimodal_astar,
        }
    }

    /// The costing of the current travel mode, mutably (`mode_costing[mode]->...` setters).
    ///
    /// # Errors
    /// When the costing is missing or shared outside the worker.
    pub fn costing_mut(&mut self) -> Result<&mut (dyn DynamicCost + 'static), ValhallaError> {
        costing_mut(&mut self.mode_costing, self.mode)
    }

    /// `parse_costing`: creates the costings of the request; returns the costing name.
    ///
    /// # Errors
    /// The cost factory's errors.
    pub fn parse_costing(&mut self, request: &Api) -> Result<String, ValhallaError> {
        let options = request.options.as_ref().cloned().unwrap_or_default();
        let costing_str = costing_name(options.costing_type).to_string();
        let (mode_costing, mode) = self
            .factory
            .create_mode_costing(&options)
            .map_err(|e| std_exception(e.to_string()))?;
        self.mode_costing = mode_costing;
        self.mode = mode;
        Ok(costing_str)
    }

    /// `adjust_locations`: moves filtered candidates to the regular ones when there are no
    /// others, penalizes filtered candidates, normalizes and caps candidate scores.
    pub fn adjust_locations(request: &mut Api) {
        let Some(options) = request.options.as_mut() else {
            return;
        };
        let max_score = max_distance_score(costing_name(options.costing_type));
        let mut add_215 = 0usize;
        for locations in [
            &mut options.locations,
            &mut options.sources,
            &mut options.targets,
        ] {
            for location in locations.iter_mut() {
                let skip_ranking = location.skip_ranking_candidates;
                let correlation = location.correlation.get_or_insert_with(Default::default);

                // if we have nothing because of filtering (heading/side) we'll just ignore it
                if correlation.edges.is_empty() && !correlation.filtered_edges.is_empty() {
                    correlation.edges.append(&mut correlation.filtered_edges);
                    add_215 += 1;
                }

                // keep filtered edges for retry; penalize them by the max score of the regular
                // edges so they are always worse
                if !correlation.edges.is_empty() && !correlation.filtered_edges.is_empty() {
                    // std::max_element: the first of the maximal elements
                    let mut max_dist = correlation.edges[0].distance;
                    for e in &correlation.edges[1..] {
                        if max_dist < e.distance {
                            max_dist = e.distance;
                        }
                    }
                    for filtered_edge in &mut correlation.filtered_edges {
                        filtered_edge.distance =
                            filtered_edge.distance + f64::from(3600.0f32) + max_dist;
                    }
                }

                // get the minimum score for all the candidates
                let mut min_score = f32::MAX;
                for candidates in [&mut correlation.edges, &mut correlation.filtered_edges] {
                    for candidate in candidates.iter_mut() {
                        if skip_ranking {
                            candidate.distance = 0.0;
                        } else {
                            candidate.distance =
                                candidate.distance * candidate.distance * f64::from(K_DISTANCE_SCALE);
                        }
                        if f64::from(min_score) > candidate.distance {
                            min_score = candidate.distance as f32;
                        }
                    }
                }

                // subtract off the min score and cap at max so that path algorithm doesnt go
                // too far
                for candidates in [&mut correlation.edges, &mut correlation.filtered_edges] {
                    for candidate in candidates.iter_mut() {
                        candidate.distance -= f64::from(min_score);
                        if let Some(max_score) = max_score
                            && candidate.distance > f64::from(max_score)
                        {
                            candidate.distance = f64::from(max_score);
                        }
                    }
                }
            }
        }
        for _ in 0..add_215 {
            request
                .info
                .get_or_insert_with(Default::default)
                .warnings
                .push(proto::CodedDescription {
                    code: 215,
                    ..Default::default()
                });
        }
    }

    /// `set_interrupt`.
    pub fn set_interrupt(&mut self, interrupt: Option<InterruptFn>) {
        self.interrupt = interrupt;
    }

    /// `cleanup`: clears the route algorithms and trims the reader cache.
    pub fn cleanup(&mut self) {
        self.bidir_astar.clear();
        self.timedep_forward.clear();
        self.timedep_reverse.clear();
        self.multi_modal_transit.clear();
        self.multimodal_astar.clear();
        self.matcher = None;
        if self.reader.over_committed() {
            self.reader.trim();
        }
        self.reader.clear_retryable_failures();
    }

    /// `log_admin`: collects the state and country codes of a leg (unused upstream beyond that).
    pub fn log_admin(trip_path: &TripLeg) -> (Vec<String>, Vec<String>) {
        let mut state_iso: Vec<String> = Vec::new();
        let mut country_iso: Vec<String> = Vec::new();
        for admin in &trip_path.admin {
            if !admin.state_code.is_empty() && !state_iso.contains(&admin.state_code) {
                state_iso.push(admin.state_code.clone());
            }
            if !admin.country_code.is_empty() && !country_iso.contains(&admin.country_code) {
                country_iso.push(admin.country_code.clone());
            }
        }
        (state_iso, country_iso)
    }

    /// `measure_scope_time`: records the latency of a thor action in the request statistics.
    pub fn record_latency(api: &mut Api, start: Instant) {
        let action = loki::worker::action_name(api.options.as_ref().map_or(0, |o| o.action));
        api.info
            .get_or_insert_with(Default::default)
            .statistics
            .push(Statistic {
                key: format!("{action}.info.thor.latency_ms"),
                value: start.elapsed().as_secs_f64() * 1000.0,
                frequency: 0.0,
                r#type: StatisticType::Timing as i32,
            });
    }
}

/// The costing of `mode` in `mode_costing`, mutably.
///
/// # Errors
/// When the costing is missing or shared outside the worker.
pub fn costing_mut(
    mode_costing: &mut ModeCosting,
    mode: TravelMode,
) -> Result<&mut (dyn DynamicCost + 'static), ValhallaError> {
    let slot = mode_costing
        .get_mut(mode.0 as usize)
        .and_then(Option::as_mut)
        .ok_or_else(|| std_exception("No costing for the travel mode"))?;
    Arc::get_mut(slot).ok_or_else(|| std_exception("Costing is shared and cannot be modified"))
}

/// The options of the request's costing (`options.costings().find(costing_type)->options()`).
#[must_use]
pub fn request_costing_options(options: &Options) -> proto::costing::Options {
    options
        .costings
        .get(&options.costing_type)
        .map(|c| c.options().clone())
        .unwrap_or_default()
}

/// `PathEdge` helper for callers matching candidates by id.
#[must_use]
pub fn path_edge_id(edge: &PathEdge) -> baldr::GraphId {
    baldr::GraphId::from_value(edge.graph_id)
}

/// `Location` reachability thresholds (`minimum_inbound/outbound_reachability()`).
#[must_use]
pub fn minimum_reachability(loc: &Location) -> (u32, u32) {
    use proto::location::{HasMinimumInboundReachability, HasMinimumOutboundReachability};
    let inbound = match loc.has_minimum_inbound_reachability {
        Some(HasMinimumInboundReachability::MinimumInboundReachability(v)) => v,
        None => 0,
    };
    let outbound = match loc.has_minimum_outbound_reachability {
        Some(HasMinimumOutboundReachability::MinimumOutboundReachability(v)) => v,
        None => 0,
    };
    (inbound, outbound)
}
