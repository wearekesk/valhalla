//! Port of `valhalla/loki/worker.h`, `src/loki/worker.cc` and the request handling of the
//! `src/loki/*_action.cc` files: configuration, service limits, location/costing parsing and the
//! per-action validation and correlation.
//!
//! Serialization (`tyr::serialize*`), the HTTP layer (`work`, `run_service`) and the pieces owned
//! by other crates are injected through [`LokiDeps`].

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use baldr::graph_tile_header::VALHALLA_VERSION;
use baldr::{
    GraphId, K_DEFAULT_INDOOR_SEARCH_CUTOFF, K_MAX_INDOOR_SEARCH_CUTOFF, K_MAX_LEVEL,
    TileHierarchy, TileLevel,
};
use config::Config;
use errors::ValhallaError;
use proto::costing::{self, Type as CostingType};
use proto::options::Action;
use proto::{
    Api, CodedDescription, Info, Location, Options, RoadClass as PbfRoadClass, SearchFilter,
    ShapeFormat, ShapeMatch,
};
use proto::{Statistic, StatisticType, status};
use sif::{CostPtr, ModeCosting, TravelMode};

use crate::linear_cost_factors::{RouteMatcher, add_cost_factor_edges};
use crate::pbf::{LocationExt, OptionsExt, SearchFilterExt, latlng, point_ll, to_ll};
use crate::polygon_search::edges_in_rings;
use crate::search::Search;
use graph_reader::{ConnectivityMap, GraphReader, GraphTilePtr};
use midgard::constants::K_METERS_PER_DEGREE_LAT;
use midgard::encoded::encode;
use midgard::util::resample_spherical_polyline;
use midgard::{AABB2, DistanceApproximator, PointLL};
use skadi::Sample;

/// `sif::CostFactory` (B1): creates costings from request options.
pub trait CostingFactory: Send + Sync {
    /// `CreateModeCosting(options, mode)`; `Err` mirrors the `std::runtime_error` it throws.
    fn create_mode_costing(&self, options: &Options) -> Result<(ModeCosting, TravelMode), String>;
    /// `Create(Costing::Type)` with default options.
    fn create(&self, costing: CostingType) -> Result<CostPtr, String>;
}

impl CostingFactory for sif::CostFactory {
    fn create_mode_costing(&self, options: &Options) -> Result<(ModeCosting, TravelMode), String> {
        sif::CostFactory::create_mode_costing(self, options).map_err(|e| e.to_string())
    }
    fn create(&self, costing: CostingType) -> Result<CostPtr, String> {
        self.create_type(costing).map_err(|e| e.to_string())
    }
}

/// What `loki_worker_t` builds from other modules.
#[derive(Clone)]
pub struct LokiDeps {
    pub factory: Arc<dyn CostingFactory>,
    /// `None` when `loki.use_connectivity` is false.
    pub connectivity: Option<Arc<ConnectivityMap>>,
    /// `None` answers every height with the no data value.
    pub sample: Option<Arc<Sample>>,
    /// `thor::RouteMatcher` for `cost_factor_lines`.
    pub route_matcher: Option<Arc<dyn RouteMatcher>>,
}

impl LokiDeps {
    /// What the `loki_worker_t` constructor builds: the sif factory, the connectivity map over
    /// `reader` unless `loki.use_connectivity` is false, and the sampler of
    /// `additional_data.elevation`. `route_matcher` comes from thor.
    pub fn from_config(
        config: &Config,
        reader: &GraphReader,
        route_matcher: Option<Arc<dyn RouteMatcher>>,
    ) -> Self {
        Self {
            factory: Arc::new(sif::CostFactory::default()),
            connectivity: config
                .get_or("loki.use_connectivity", true)
                .then(|| Arc::new(ConnectivityMap::new(reader))),
            sample: Some(Arc::new(Sample::from_config(config.as_value()))),
            route_matcher,
        }
    }
}

/// The hierarchy level object of a level id, the transit level included.
fn tile_level(level: u8) -> &'static TileLevel {
    let transit = TileHierarchy::get_transit_level();
    if level == transit.level {
        transit
    } else {
        TileHierarchy::levels()
            .get(usize::from(level))
            .unwrap_or(transit)
    }
}

/// `add_warning(api, code, extra)`.
pub fn add_warning(info: &mut Option<Info>, code: u32, extra: &str) {
    if let Some(w) = errors::warning(code, extra) {
        info.get_or_insert_with(Default::default)
            .warnings
            .push(CodedDescription {
                description: w.description,
                code: u64::from(w.code),
            });
    }
}

/// `Options_Action_Enum_Parse`.
pub fn action_from_name(name: &str) -> Option<Action> {
    Some(match name {
        "route" => Action::Route,
        "locate" => Action::Locate,
        "sources_to_targets" => Action::SourcesToTargets,
        "optimized_route" => Action::OptimizedRoute,
        "isochrone" => Action::Isochrone,
        "trace_route" => Action::TraceRoute,
        "trace_attributes" => Action::TraceAttributes,
        "height" => Action::Height,
        "transit_available" => Action::TransitAvailable,
        "expansion" => Action::Expansion,
        "centroid" => Action::Centroid,
        "status" => Action::Status,
        "tile" => Action::Tile,
        _ => return None,
    })
}

/// `Options_Action_Enum_Name`.
pub fn action_name(action: i32) -> &'static str {
    match Action::try_from(action) {
        Ok(Action::Route) => "route",
        Ok(Action::Locate) => "locate",
        Ok(Action::SourcesToTargets) => "sources_to_targets",
        Ok(Action::OptimizedRoute) => "optimized_route",
        Ok(Action::Isochrone) => "isochrone",
        Ok(Action::TraceRoute) => "trace_route",
        Ok(Action::TraceAttributes) => "trace_attributes",
        Ok(Action::Height) => "height",
        Ok(Action::TransitAvailable) => "transit_available",
        Ok(Action::Expansion) => "expansion",
        Ok(Action::Centroid) => "centroid",
        Ok(Action::Status) => "status",
        Ok(Action::Tile) => "tile",
        _ => "",
    }
}

/// `Costing_Enum_Name`.
pub fn costing_name(costing: i32) -> &'static str {
    match CostingType::try_from(costing) {
        Ok(CostingType::Auto) => "auto",
        Ok(CostingType::Bicycle) => "bicycle",
        Ok(CostingType::Bus) => "bus",
        Ok(CostingType::Taxi) => "taxi",
        Ok(CostingType::MotorScooter) => "motor_scooter",
        Ok(CostingType::Multimodal) => "multimodal",
        Ok(CostingType::Pedestrian) => "pedestrian",
        Ok(CostingType::Transit) => "transit",
        Ok(CostingType::Truck) => "truck",
        Ok(CostingType::Motorcycle) => "motorcycle",
        Ok(CostingType::None) => "none",
        Ok(CostingType::Bikeshare) => "bikeshare",
        Ok(CostingType::AutoPedestrian) => "auto_pedestrian",
        _ => "",
    }
}

/// `apply_trace_location_defaults` of `src/worker.cc`.
pub fn apply_trace_location_defaults(loc: &mut Location) {
    loc.set_node_snap_tolerance(0);
    loc.set_radius(10);
    // edge walking and map matching don't need reachability
    loc.set_minimum_reachability(0);
}

/// The options of a costing (`costings[type].options()`), created when missing.
pub fn costing_options_mut(options: &mut Options, ty: i32) -> &mut costing::Options {
    let c = options.costings.entry(ty).or_default();
    if !matches!(c.has_options, Some(costing::HasOptions::Options(_))) {
        c.has_options = Some(costing::HasOptions::Options(costing::Options::default()));
    }
    match c.has_options.as_mut() {
        Some(costing::HasOptions::Options(o)) => o,
        _ => unreachable!("set above"),
    }
}

fn costing_options(options: &Options, ty: i32) -> costing::Options {
    match options
        .costings
        .get(&ty)
        .and_then(|c| c.has_options.clone())
    {
        Some(costing::HasOptions::Options(o)) => o,
        None => costing::Options::default(),
    }
}

/// `ZoomConfig`: the minimum zoom of each road class in `/tile`.
pub type ZoomConfig = [u32; 8];

/// `loki_worker_t`.
pub struct LokiWorker {
    pub(crate) reader: Arc<GraphReader>,
    pub(crate) search: Search,
    deps: LokiDeps,
    pub(crate) mode_costing: ModeCosting,
    pub(crate) mode: TravelMode,
    actions: [bool; 14],
    action_str: String,
    max_locations: HashMap<String, usize>,
    max_distance: HashMap<String, f32>,
    max_matrix_distance: HashMap<String, f32>,
    pub(crate) mvt_headers: Vec<(String, String)>,
    max_timedep_dist_matrix: usize,
    max_matrix_locations: HashMap<String, f32>,
    max_exclude_locations: usize,
    max_exclude_polygons_length: f32,
    max_exclude_polygons_vertices: usize,
    max_reachability: u32,
    default_reachability: u32,
    max_radius: u32,
    default_radius: u32,
    default_heading_tolerance: u32,
    default_node_snap_tolerance: u32,
    default_search_cutoff: u32,
    default_street_side_tolerance: u32,
    default_street_side_max_distance: u32,
    default_breakage_distance: f32,
    default_street_hint_radius: u32,
    max_street_hint_radius: u32,
    default_street_hint_threshold: f32,
    min_multimodal_walking_dist: usize,
    max_multimodal_walking_dist: usize,
    max_contours: usize,
    max_contour_min: usize,
    max_contour_km: usize,
    max_trace_shape: usize,
    max_gps_accuracy: f32,
    max_search_radius: f32,
    max_trace_alternates: u32,
    max_trace_alternates_shape: usize,
    max_elevation_shape: usize,
    min_resample: f32,
    max_alternates: u32,
    allow_status_verbose: bool,
    pub(crate) allow_tile_verbose: bool,
    allow_hard_exclusions: bool,
    max_distance_disable_hierarchy_culling: f32,
    min_linear_cost_factor: f64,
    max_linear_cost_edges: u64,
    pub(crate) bbox_intersection: HashSet<GraphId>,
    pub(crate) min_zoom_road_class: ZoomConfig,
    pub(crate) mvt_cache_dir: String,
    pub(crate) mvt_cache_min_zoom: u32,
    status_tile: OnceLock<Option<GraphTilePtr>>,
    status_has_transit_tiles: OnceLock<bool>,
}

impl std::fmt::Debug for LokiWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LokiWorker")
            .field("action_str", &self.action_str)
            .finish_non_exhaustive()
    }
}

fn cfg<T: config::FromPtree>(config: &Config, path: &str) -> Result<T, String> {
    config.get::<T>(path).map_err(|e| e.to_string())
}

impl LokiWorker {
    /// `loki_worker_t(config, graph_reader)`. Errors mirror the C++ `std::runtime_error`s and
    /// ptree lookups of missing keys.
    pub fn new(config: &Config, reader: Arc<GraphReader>, deps: LokiDeps) -> Result<Self, String> {
        let mut actions = [false; 14];
        let mut action_str = String::new();
        let action_list = config
            .get_child("loki.actions")
            .map_err(|e| e.to_string())?;
        for (_, kv) in action_list.children() {
            let path: String = kv.value().map_err(|e| e.to_string())?;
            let Some(action) = action_from_name(&path) else {
                return Err(format!("Action not supported {path}"));
            };
            actions[action as usize] = true;
            action_str.push_str("'/");
            action_str.push_str(&path);
            action_str.push_str("' ");
        }
        if action_str.is_empty() {
            return Err("The config actions for Loki are incorrectly loaded".to_string());
        }

        // get /tile parameters
        let mut min_zoom_road_class: ZoomConfig = [0; 8];
        let max_road_classes = min_zoom_road_class.len();
        let mut i = 0usize;
        let zooms = config
            .get_child("loki.service_defaults.mvt_min_zoom_road_class")
            .map_err(|e| e.to_string())?;
        for (_, zoom) in zooms.children() {
            if i >= max_road_classes {
                break;
            }
            min_zoom_road_class[i] = zoom.value::<u32>().map_err(|e| e.to_string())?;
            if i > 0 && min_zoom_road_class[i] < min_zoom_road_class[i - 1] {
                return Err(
                    "mvt_min_zoom_road_class doesn't accept descending zoom levels".to_string(),
                );
            }
            i += 1;
        }
        if i != max_road_classes {
            return Err(format!(
                "mvt_min_zoom_road_class out of bounds, expected {max_road_classes} elements but got {i}"
            ));
        }
        let mvt_headers = vec![(
            "Cache-Control".to_string(),
            format!(
                "public, max-age={}",
                config.get_or::<String>("loki.service_defaults.mvt_max_age", "1800".to_string())
            ),
        )];

        // Build max_locations and max_distance maps
        let mut max_locations = HashMap::new();
        let mut max_distance = HashMap::new();
        let mut max_matrix_distance = HashMap::new();
        let mut max_matrix_locations = HashMap::new();
        let limits = config
            .get_child("service_limits")
            .map_err(|e| e.to_string())?;
        for (key, _) in limits.children() {
            const SKIP: [&str; 17] = [
                "max_exclude_locations",
                "max_reachability",
                "max_radius",
                "max_street_radius",
                "max_timedep_distance",
                "max_timedep_distance_matrix",
                "max_alternates",
                "max_exclude_polygons_length",
                "max_exclude_polygons_vertices",
                "max_distance_disable_hierarchy_culling",
                "skadi",
                "status",
                "tile",
                "allow_hard_exclusions",
                "hierarchy_limits",
                "min_linear_cost_factor",
                "max_linear_cost_edges",
            ];
            if SKIP.contains(&key.as_str()) {
                continue;
            }
            if key != "trace" && key != "auto_pedestrian" {
                let v: usize = cfg(config, &format!("service_limits.{key}.max_locations"))?;
                max_locations.insert(key.clone(), v);
                if key == "centroid" && v > 127 {
                    return Err("Max locations for centroid action must be < 128".to_string());
                }
            }
            max_distance.insert(
                key.clone(),
                cfg::<f32>(config, &format!("service_limits.{key}.max_distance"))?,
            );
            if key != "centroid" && key != "trace" && key != "isochrone" {
                max_matrix_distance.insert(
                    key.clone(),
                    cfg::<f32>(config, &format!("service_limits.{key}.max_matrix_distance"))?,
                );
                max_matrix_locations.insert(
                    key.clone(),
                    cfg::<f32>(
                        config,
                        &format!("service_limits.{key}.max_matrix_location_pairs"),
                    )?,
                );
            }
        }
        // multi-location routes don't make sense for auto_pedestrian (emplace keeps a config value)
        max_locations
            .entry("auto_pedestrian".to_string())
            .or_insert(2);
        if max_locations.is_empty() {
            return Err("Missing max_locations configuration".to_string());
        }
        if max_distance.is_empty() {
            return Err("Missing max_distance configuration".to_string());
        }
        if max_matrix_distance.is_empty() {
            return Err("Missing max_matrix_distance configuration".to_string());
        }
        if max_matrix_locations.is_empty() {
            return Err("Missing max_matrix_location_pairs configuration".to_string());
        }

        // renamed parameters fall back to their old names
        let min_multimodal_walking_dist = config
            .get_optional::<usize>("service_limits.pedestrian.min_multimodal_walking_distance")
            .or_else(|| {
                config
                    .get_optional::<usize>("service_limits.pedestrian.min_transit_walking_distance")
            })
            .ok_or("No such node (service_limits.pedestrian.min_transit_walking_distance)")?;
        let max_multimodal_walking_dist = config
            .get_optional::<usize>("service_limits.pedestrian.max_multimodal_walking_distance")
            .or_else(|| {
                config
                    .get_optional::<usize>("service_limits.pedestrian.max_transit_walking_distance")
            })
            .ok_or("No such node (service_limits.pedestrian.max_transit_walking_distance)")?;

        let mvt_cache_dir =
            config.get_or::<String>("loki.service_defaults.mvt_cache_dir", String::new());
        if !mvt_cache_dir.is_empty() && !std::path::Path::new(&mvt_cache_dir).exists() {
            std::fs::create_dir(&mvt_cache_dir).map_err(|e| e.to_string())?;
        }

        let search = Search::new(reader.clone());
        Ok(Self {
            reader,
            search,
            deps,
            mode_costing: Default::default(),
            mode: TravelMode::Drive,
            actions,
            action_str,
            max_locations,
            max_distance,
            max_matrix_distance,
            mvt_headers,
            max_timedep_dist_matrix: config
                .get_or::<usize>("service_limits.max_timedep_distance_matrix", 0),
            max_matrix_locations,
            max_exclude_locations: cfg(config, "service_limits.max_exclude_locations")?,
            max_exclude_polygons_length: cfg(config, "service_limits.max_exclude_polygons_length")?,
            max_exclude_polygons_vertices: config
                .get_or::<usize>("service_limits.max_exclude_polygons_vertices", 100),
            max_reachability: cfg(config, "service_limits.max_reachability")?,
            default_reachability: cfg(config, "loki.service_defaults.minimum_reachability")?,
            max_radius: cfg(config, "service_limits.max_radius")?,
            default_radius: cfg(config, "loki.service_defaults.radius")?,
            default_heading_tolerance: cfg(config, "loki.service_defaults.heading_tolerance")?,
            default_node_snap_tolerance: cfg(config, "loki.service_defaults.node_snap_tolerance")?,
            default_search_cutoff: cfg(config, "loki.service_defaults.search_cutoff")?,
            default_street_side_tolerance: cfg(
                config,
                "loki.service_defaults.street_side_tolerance",
            )?,
            default_street_side_max_distance: cfg(
                config,
                "loki.service_defaults.street_side_max_distance",
            )?,
            default_breakage_distance: cfg(config, "meili.default.breakage_distance")?,
            default_street_hint_radius: config
                .get_or::<u32>("loki.service_defaults.street_radius", 200),
            max_street_hint_radius: config.get_or::<u32>("service_limits.max_street_radius", 5000),
            default_street_hint_threshold: config
                .get_or::<f32>("loki.service_defaults.street_threshold", 0.6),
            min_multimodal_walking_dist,
            max_multimodal_walking_dist,
            max_contours: cfg(config, "service_limits.isochrone.max_contours")?,
            max_contour_min: cfg(config, "service_limits.isochrone.max_time_contour")?,
            max_contour_km: cfg(config, "service_limits.isochrone.max_distance_contour")?,
            max_trace_shape: cfg(config, "service_limits.trace.max_shape")?,
            max_gps_accuracy: cfg(config, "service_limits.trace.max_gps_accuracy")?,
            max_search_radius: cfg(config, "service_limits.trace.max_search_radius")?,
            max_trace_alternates: cfg(config, "service_limits.trace.max_alternates")?,
            max_trace_alternates_shape: cfg(config, "service_limits.trace.max_alternates_shape")?,
            max_elevation_shape: cfg(config, "service_limits.skadi.max_shape")?,
            min_resample: cfg(config, "service_limits.skadi.min_resample")?,
            max_alternates: cfg(config, "service_limits.max_alternates")?,
            allow_status_verbose: config
                .get_or::<bool>("service_limits.status.allow_verbose", false),
            allow_tile_verbose: config.get_or::<bool>("service_limits.tile.allow_verbose", false),
            allow_hard_exclusions: config
                .get_or::<bool>("service_limits.allow_hard_exclusions", false),
            max_distance_disable_hierarchy_culling: config
                .get_or::<f32>("service_limits.max_distance_disable_hierarchy_culling", 0.0),
            min_linear_cost_factor: config
                .get_or::<f64>("service_limits.min_linear_cost_factor", 1.0),
            max_linear_cost_edges: config
                .get_or::<u64>("service_limits.max_linear_cost_edges", 50000),
            bbox_intersection: HashSet::with_capacity(100_000),
            min_zoom_road_class,
            mvt_cache_dir,
            mvt_cache_min_zoom: cfg(config, "loki.service_defaults.mvt_cache_min_zoom")?,
            status_tile: OnceLock::new(),
            status_has_transit_tiles: OnceLock::new(),
        })
    }

    /// Whether the action is in the configured `loki.actions`.
    pub fn action_allowed(&self, action: i32) -> bool {
        usize::try_from(action)
            .ok()
            .and_then(|a| self.actions.get(a))
            .copied()
            .unwrap_or(false)
    }

    /// The `'/action' ...` list of error 106.
    pub fn action_str(&self) -> &str {
        &self.action_str
    }

    /// The headers `/tile` responses carry.
    pub fn mvt_headers(&self) -> &[(String, String)] {
        &self.mvt_headers
    }

    /// The search, e.g. to install the exact reach expansion of thor.
    pub fn search_mut(&mut self) -> &mut Search {
        &mut self.search
    }

    /// `cleanup()`.
    pub fn cleanup(&mut self) {
        if self.reader.over_committed() {
            self.reader.trim();
        }
        self.reader.clear_retryable_failures();
        self.bbox_intersection.clear();
        self.search.clear();
    }

    /// `parse_location`: applies the defaults and limits; returns whether the search cutoff was
    /// set to the indoor default (warning 302) or clamped to the indoor maximum (warning 303).
    pub fn parse_location(&self, location: &mut Location) -> (bool, bool) {
        let mut modified_search_cutoff = (false, false);
        let has_reachability = location.has_minimum_reachability_case()
            || location.has_minimum_inbound_reachability_case()
            || location.has_minimum_outbound_reachability_case();
        let agnostic = location.has_minimum_reachability_case();

        let inbound = if has_reachability {
            (if agnostic {
                location.minimum_reachability()
            } else {
                location.minimum_inbound_reachability()
            })
            .min(self.max_reachability)
        } else {
            self.default_reachability
        };
        location.set_minimum_inbound_reachability(inbound);
        let outbound = if has_reachability {
            (if agnostic {
                location.minimum_reachability()
            } else {
                location.minimum_outbound_reachability()
            })
            .min(self.max_reachability)
        } else {
            self.default_reachability
        };
        location.set_minimum_outbound_reachability(outbound);

        if !location.has_radius_case() {
            location.set_radius(self.default_radius);
        } else if location.radius() > self.max_radius {
            location.set_radius(self.max_radius);
        }
        if !location.has_heading_tolerance_case() {
            location.set_heading_tolerance(self.default_heading_tolerance);
        }
        if !location.has_node_snap_tolerance_case() {
            location.set_node_snap_tolerance(self.default_node_snap_tolerance);
        }

        let has_level = location
            .search_filter
            .as_ref()
            .is_some_and(|f| f.level() != K_MAX_LEVEL);
        if !location.has_search_cutoff_case() && !has_level {
            // no level and no cutoff, provide regular default
            location.set_search_cutoff(self.default_search_cutoff);
        } else if location.has_search_cutoff_case() && has_level {
            // clamp the cutoff to limit candidate search in case of bogus level input
            if location.search_cutoff() > K_MAX_INDOOR_SEARCH_CUTOFF {
                modified_search_cutoff.1 = true;
                location.set_search_cutoff(K_MAX_INDOOR_SEARCH_CUTOFF);
            }
        } else if !location.has_search_cutoff_case() && has_level {
            // level and no cutoff, set special default
            location.set_search_cutoff(K_DEFAULT_INDOOR_SEARCH_CUTOFF);
            modified_search_cutoff.0 = true;
        }
        if !location.has_street_side_tolerance_case() {
            location.set_street_side_tolerance(self.default_street_side_tolerance);
        }
        if !location.has_street_side_cutoff_case() {
            location.set_street_side_cutoff(PbfRoadClass::KServiceOther as i32);
        }
        if !location.has_street_side_max_distance_case() {
            location.set_street_side_max_distance(self.default_street_side_max_distance);
        }

        let filter = location
            .search_filter
            .get_or_insert_with(SearchFilter::default);
        if !filter.has_min_road_class_case() {
            filter.set_min_road_class(PbfRoadClass::KServiceOther as i32);
        }
        if !filter.has_max_road_class_case() {
            filter.set_max_road_class(PbfRoadClass::KMotorway as i32);
        }
        if !filter.has_exclude_closures_case() {
            filter.set_exclude_closures(true);
        }
        if !filter.has_level_case() {
            filter.set_level(K_MAX_LEVEL);
        }

        // a 0 radius or threshold doesn't make sense, assume defaults and clamp threshold
        if location.street_radius == 0 {
            location.street_radius = self.default_street_hint_radius;
        } else if location.street_radius > self.max_street_hint_radius {
            location.street_radius = self.max_street_hint_radius;
        }
        if location.street_threshold <= 0.0 {
            location.street_threshold = self.default_street_hint_threshold;
        }
        location.street_threshold = location.street_threshold.clamp(0.0, 1.0);
        modified_search_cutoff
    }

    /// `parse_locations`: parses every location, warns about indoor cutoffs and throws
    /// `required` (110 by default) when there are none.
    pub fn parse_locations(
        &self,
        locations: &mut [Location],
        info: &mut Option<Info>,
        required: Option<ValhallaError>,
    ) -> Result<(), ValhallaError> {
        if locations.is_empty() {
            return match required {
                Some(e) => Err(e),
                None => Ok(()),
            };
        }
        let (mut has_302, mut has_303) = (false, false);
        for location in locations.iter_mut() {
            (has_302, has_303) = self.parse_location(location);
        }
        if has_302 {
            add_warning(info, 302, &K_DEFAULT_INDOOR_SEARCH_CUTOFF.to_string());
        }
        if has_303 {
            add_warning(info, 303, &K_MAX_INDOOR_SEARCH_CUTOFF.to_string());
        }
        Ok(())
    }

    fn costing_ptr(&self, mode: TravelMode) -> Option<CostPtr> {
        self.mode_costing
            .get(mode.0 as usize)
            .and_then(Clone::clone)
    }

    /// `parse_costing`.
    pub fn parse_costing(&mut self, api: &mut Api, allow_none: bool) -> Result<(), ValhallaError> {
        let options = api.options.get_or_insert_with(Default::default);
        // using the costing we can determine what type of edge filtering to use
        if !allow_none && options.costing_type == CostingType::None as i32 {
            return Err(ValhallaError::from_code(124));
        }

        // the C++ resets the exclusions on a copy of the options, so only the warning stays
        if !self.allow_hard_exclusions {
            let exclusion_detected = options.costings.values().any(|c| match &c.has_options {
                Some(costing::HasOptions::Options(o)) => {
                    o.exclude_bridges
                        || o.exclude_tolls
                        || o.exclude_tunnels
                        || o.exclude_highways
                        || o.exclude_ferries
                }
                None => false,
            });
            if exclusion_detected {
                add_warning(&mut api.info, 208, "");
            }
        }

        let options = api.options.get_or_insert_with(Default::default);
        let costing_str = costing_name(options.costing_type);
        // For the begin and end of multimodal we expect you to be walking
        let created = if options.costing_type == CostingType::Multimodal as i32 {
            options.costing_type = CostingType::Pedestrian as i32;
            let r = self.deps.factory.create_mode_costing(options);
            options.costing_type = CostingType::Multimodal as i32;
            r
        } else {
            self.deps.factory.create_mode_costing(options)
        };
        let (mode_costing, mode) =
            created.map_err(|_| ValhallaError::new(125, &format!("'{costing_str}'")))?;
        self.mode_costing = mode_costing;
        self.mode = mode;

        if !options.exclude_polygons.is_empty() {
            let costing = self
                .costing_ptr(self.mode)
                .ok_or_else(|| ValhallaError::new(125, &format!("'{costing_str}'")))?;
            let edges = edges_in_rings(
                options,
                self.reader.as_ref(),
                &costing,
                self.max_exclude_polygons_length,
                self.max_exclude_polygons_vertices,
            )?;
            let ty = options.costing_type;
            let co = costing_options_mut(options, ty);
            co.exclude_edges.reserve(edges.len());
            for edge_id in edges {
                // percent_along is not computed for the origin and destination edges
                co.exclude_edges.push(proto::AvoidEdge {
                    has_id: Some(proto::avoid_edge::HasId::Id(edge_id.value)),
                    has_percent_along: Some(proto::avoid_edge::HasPercentAlong::PercentAlong(0.0)),
                });
            }
        }

        // Process avoid locations. Add to a list of edgeids and percent along the edge.
        if !options.exclude_locations.is_empty() {
            if options.exclude_locations.len() > self.max_exclude_locations {
                return Err(ValhallaError::new(
                    157,
                    &self.max_exclude_locations.to_string(),
                ));
            }
            // swallow all failures on optional avoids
            let mut excludes = std::mem::take(&mut options.exclude_locations);
            let ok = self
                .parse_locations(&mut excludes, &mut api.info, None)
                .is_ok()
                && self
                    .search
                    .search(&mut excludes, self.costing_ptr(self.mode).as_ref())
                    .is_ok();
            self.search.clear();
            let options = api.options.get_or_insert_with(Default::default);
            if ok {
                let mut avoids: HashSet<u64> = HashSet::new();
                let ty = options.costing_type;
                let mut add = Vec::new();
                for result in &excludes {
                    for edge in result.correlation.iter().flat_map(|c| c.edges.iter()) {
                        // add the edge and the shortcut including it
                        if avoids.insert(edge.graph_id) {
                            add.push((edge.graph_id, edge.percent_along as f32));
                            let shortcut =
                                self.reader.get_shortcut(GraphId::from_value(edge.graph_id));
                            if shortcut.is_valid() && avoids.insert(shortcut.value) {
                                add.push((shortcut.value, 0.0));
                            }
                        }
                    }
                }
                let co = costing_options_mut(options, ty);
                for (id, pct) in add {
                    co.exclude_edges.push(proto::AvoidEdge {
                        has_id: Some(proto::avoid_edge::HasId::Id(id)),
                        has_percent_along: Some(proto::avoid_edge::HasPercentAlong::PercentAlong(
                            pct,
                        )),
                    });
                }
            } else {
                tracing::warn!("Failed to find exclude_locations");
            }
            options.exclude_locations = excludes;
        }

        self.resolve_linear_cost_factors(api)?;

        // If more alternates are requested than we support we cap it
        let options = api.options.get_or_insert_with(Default::default);
        if options.action != Action::TraceAttributes as i32
            && options.alternates() > self.max_alternates
        {
            options.set_alternates(self.max_alternates);
        }
        if options.action == Action::TraceAttributes as i32
            && options.alternates() > self.max_trace_alternates
        {
            options.set_alternates(self.max_trace_alternates);
        }
        Ok(())
    }

    /// `resolve_linear_cost_factors`: resolves `cost_factor_lines` into the edges they cover with
    /// a `none` costing, since the lines describe geometry. Lines that can't be edge walked are
    /// reported with warning 216.
    pub fn resolve_linear_cost_factors(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        let options = api.options.get_or_insert_with(Default::default);
        if options.cost_factor_lines.is_empty() {
            return Ok(());
        }

        // first correlate the end points
        let mut endpoints: Vec<Location> = Vec::with_capacity(2 * options.cost_factor_lines.len());
        for line in &options.cost_factor_lines {
            let (Some(first), Some(last)) = (line.shape.first(), line.shape.last()) else {
                return Err(ValhallaError::new(173, "feature coordinates are empty"));
            };
            endpoints.push(first.clone());
            endpoints.push(last.clone());
        }
        for endpoint in &mut endpoints {
            apply_trace_location_defaults(endpoint);
            self.parse_location(endpoint);
        }

        // the provided lines represent subsequent edge shapes so we don't care about costing
        let none_costing = self.deps.factory.create(CostingType::None).map_err(|_| {
            ValhallaError::new(173, "No edges near start/end of linear cost feature.")
        })?;
        let none_mode = none_costing.base().travel_mode;
        let mut none_mode_costing: ModeCosting = Default::default();
        none_mode_costing[none_mode.0 as usize] = Some(none_costing.clone());

        let searched = self.search.search(&mut endpoints, Some(&none_costing));
        self.search.clear();
        if searched.is_err() {
            return Err(ValhallaError::new(
                173,
                "No edges near start/end of linear cost feature.",
            ));
        }

        for (i, line) in options.cost_factor_lines.iter_mut().enumerate() {
            let empty = |l: &Location| l.correlation.as_ref().is_none_or(|c| c.edges.is_empty());
            if empty(&endpoints[2 * i]) || empty(&endpoints[2 * i + 1]) {
                return Err(ValhallaError::new(
                    173,
                    "No edges near start/end of linear cost feature.",
                ));
            }
            // move the correlated start and end back into place
            line.locations.push(std::mem::take(&mut endpoints[2 * i]));
            line.locations
                .push(std::mem::take(&mut endpoints[2 * i + 1]));
        }

        let Some(matcher) = self.deps.route_matcher.clone() else {
            // nothing can be edge walked: every line fails
            let indices: Vec<String> = (0..options.cost_factor_lines.len())
                .map(|i| i.to_string())
                .collect();
            add_warning(&mut api.info, 216, &indices.join(", "));
            return Ok(());
        };
        let failed_lines = add_cost_factor_edges(
            matcher.as_ref(),
            &none_mode_costing,
            none_mode,
            self.reader.as_ref(),
            options,
            self.min_linear_cost_factor,
            self.max_linear_cost_edges,
        )?;
        // the costing used for candidate search predates the resolved edges
        let co = costing_options(options, options.costing_type);
        if let Some(Some(costing)) = self.mode_costing.get_mut(self.mode.0 as usize) {
            if let Some(c) = Arc::get_mut(costing) {
                c.base_mut().set_cost_factor_edges(&co);
            } else {
                tracing::warn!("costing is shared, its cost factor edges were not updated");
            }
        }
        if !failed_lines.is_empty() {
            let indices: Vec<String> = failed_lines.iter().map(ToString::to_string).collect();
            add_warning(&mut api.info, 216, &indices.join(", "));
        }
        Ok(())
    }

    /// `check_hierarchy_distance`: turns off `disable_hierarchy_pruning` with warning 205 when
    /// the locations are further apart than `max_distance_disable_hierarchy_culling`.
    pub fn check_hierarchy_distance(&self, api: &mut Api) {
        let options = api.options.get_or_insert_with(Default::default);
        // bike and pedestrian don't use hierarchies anyway
        if options.costing_type == CostingType::Bicycle as i32
            || options.costing_type == CostingType::Pedestrian as i32
        {
            return;
        }
        if !costing_options(options, options.costing_type).disable_hierarchy_pruning {
            return;
        }
        let limit = self.max_distance_disable_hierarchy_culling;
        let mut exceeded = false;
        if options.action == Action::SourcesToTargets as i32 {
            'outer: for source in &options.sources {
                for target in &options.targets {
                    if (to_ll(source)).distance(&to_ll(target)) > f64::from(limit) {
                        exceeded = true;
                        break 'outer;
                    }
                }
            }
        } else {
            let mut arc_distance = 0.0f32;
            for w in options.locations.windows(2) {
                arc_distance += (to_ll(&w[0])).distance(&to_ll(&w[1])) as f32;
                if arc_distance > limit {
                    exceeded = true;
                    break;
                }
            }
        }
        if exceeded {
            add_warning(&mut api.info, 205, "");
            let ty = options.costing_type;
            costing_options_mut(options, ty).disable_hierarchy_pruning = false;
        }
    }

    /// `measure_scope_time`: the latency statistic of the action.
    fn record_latency(api: &mut Api, start: Instant) {
        let action = action_name(api.options.as_ref().map_or(0, |o| o.action));
        api.info
            .get_or_insert_with(Default::default)
            .statistics
            .push(Statistic {
                key: format!("{action}.info.loki.latency_ms"),
                value: start.elapsed().as_secs_f64() * 1000.0,
                frequency: 0.0,
                r#type: StatisticType::Timing as i32,
            });
    }

    fn timed<T>(
        &mut self,
        api: &mut Api,
        f: impl FnOnce(&mut Self, &mut Api) -> Result<T, ValhallaError>,
    ) -> Result<T, ValhallaError> {
        let start = Instant::now();
        let r = f(self, api);
        Self::record_latency(api, start);
        r
    }

    /// Searches with two costings for `auto_pedestrian`: drive at the first location and walk at
    /// the second.
    fn search_auto_pedestrian(
        &mut self,
        locations: &mut [Location],
        clear_between: bool,
    ) -> Result<(), String> {
        let drive = self.costing_ptr(TravelMode::Drive);
        let walk = self.costing_ptr(TravelMode::Pedestrian);
        let (start, end) = locations.split_at_mut(1);
        self.search.search(start, drive.as_ref())?;
        if clear_between {
            self.search.clear();
        }
        self.search.search(&mut end[..1], walk.as_ref())
    }

    // ---- locate ----

    /// `init_locate`.
    pub fn init_locate(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        let mut locations =
            std::mem::take(&mut api.options.get_or_insert_with(Default::default).locations);
        let r = self.parse_locations(
            &mut locations,
            &mut api.info,
            Some(ValhallaError::from_code(110)),
        );
        api.options.get_or_insert_with(Default::default).locations = locations;
        r?;
        if api.options.as_ref().is_none_or(|o| o.locations.is_empty()) {
            return Err(ValhallaError::from_code(120));
        }
        self.parse_costing(api, true)
    }

    /// `locate`: correlates the locations; `tyr::serializeLocate` renders the result.
    pub fn locate(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.timed(api, |w, api| {
            w.init_locate(api)?;
            let costing_type = api.options.as_ref().map_or(0, |o| o.costing_type);
            let mut locations =
                std::mem::take(&mut api.options.get_or_insert_with(Default::default).locations);
            let r = if costing_name(costing_type) == "auto_pedestrian" {
                if locations.len() > 2 {
                    Err(ValhallaError::new(
                        150,
                        &format!("for auto_pedestrian: {}", locations.len()),
                    ))
                } else {
                    w.search_auto_pedestrian(&mut locations, true)
                        .map_err(|e| ValhallaError::new(199, &e))
                }
            } else {
                let c = w.costing_ptr(w.mode);
                w.search
                    .search(&mut locations, c.as_ref())
                    .map_err(|e| ValhallaError::new(199, &e))
            };
            api.options.get_or_insert_with(Default::default).locations = locations;
            r
        })
    }

    // ---- route ----

    fn check_locations(location_count: usize, max_locations: usize) -> Result<(), ValhallaError> {
        if location_count > max_locations {
            return Err(ValhallaError::new(150, &max_locations.to_string()));
        }
        Ok(())
    }

    fn check_distance(
        locations: &[Location],
        max_distance: f32,
        all_pairs: bool,
    ) -> Result<(), ValhallaError> {
        // the polyline through the locations or, with all_pairs, every pair of locations
        let mut total_path_distance = 0.0f32;
        for i in 0..locations.len() {
            for j in i + 1..locations.len() {
                let dist = (to_ll(&locations[i])).distance(&to_ll(&locations[j])) as f32;
                total_path_distance += if i + 1 == j { dist } else { 0.0 };
                if (!all_pairs && total_path_distance > max_distance)
                    || (all_pairs && dist > max_distance)
                {
                    return Err(ValhallaError::new(
                        154,
                        &format!("{} meters", max_distance as usize),
                    ));
                }
                if !all_pairs {
                    break;
                }
            }
        }
        Ok(())
    }

    /// `init_route`.
    pub fn init_route(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        let mut locations =
            std::mem::take(&mut api.options.get_or_insert_with(Default::default).locations);
        let r = self.parse_locations(
            &mut locations,
            &mut api.info,
            Some(ValhallaError::from_code(110)),
        );
        api.options.get_or_insert_with(Default::default).locations = locations;
        r?;
        // locate needs a different size, so this is checked here
        if api.options.as_ref().map_or(0, |o| o.locations.len()) < 2 {
            return Err(ValhallaError::from_code(120));
        }
        self.parse_costing(api, false)
    }

    fn color_counts(
        &self,
        level: u8,
        locations: &[Location],
        radius: u32,
        counts: &mut HashMap<usize, usize>,
    ) {
        if let Some(map) = &self.deps.connectivity {
            for l in locations {
                for color in map.get_colors(tile_level(level), l, radius as f32) {
                    *counts.entry(color).or_insert(0) += 1;
                }
            }
        }
    }

    /// `route` (also `centroid` and the route `expansion`).
    pub fn route(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.timed(api, Self::route_impl)
    }

    fn route_impl(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.init_route(api)?;
        let options = api.options.get_or_insert_with(Default::default);
        let name = costing_name(options.costing_type);
        if options.action == Action::Centroid as i32 {
            Self::check_locations(
                options.locations.len(),
                self.max_locations.get("centroid").copied().unwrap_or(0),
            )?;
            Self::check_distance(
                &options.locations,
                self.max_distance.get("centroid").copied().unwrap_or(0.0),
                true,
            )?;
        } else {
            Self::check_locations(
                options.locations.len(),
                self.max_locations.get(name).copied().unwrap_or(0),
            )?;
            Self::check_distance(
                &options.locations,
                self.max_distance.get(name).copied().unwrap_or(0.0),
                false,
            )?;
        }

        // check distance for hierarchy pruning
        self.check_hierarchy_distance(api);

        let options = api.options.get_or_insert_with(Default::default);
        let mut connectivity_level = TileHierarchy::levels().last().map_or(2, |l| l.level);
        let mut connectivity_radius = 0u32;
        // Validate walking distances (make sure they are in the accepted range)
        if name == "multimodal" || name == "transit" || name == "auto_pedestrian" {
            let ped = costing_options_mut(options, CostingType::Pedestrian as i32);
            use costing::options::{
                HasMultimodalStartEndMaxDistance as HasMm, HasTransitStartEndMaxDistance as HasTse,
                HasTransitTransferMaxDistance as HasTt,
            };
            // "transit_start_end_max_distance" is deprecated but still allowed
            let tse = match ped.has_transit_start_end_max_distance {
                Some(HasTse::TransitStartEndMaxDistance(v)) => v,
                None => 0,
            };
            if ped.has_transit_transfer_max_distance.is_some() {
                ped.has_multimodal_start_end_max_distance =
                    Some(HasMm::MultimodalStartEndMaxDistance(tse));
            }
            // we have renamed this parameter
            if ped.has_multimodal_start_end_max_distance.is_none() {
                ped.has_multimodal_start_end_max_distance = Some(
                    HasMm::MultimodalStartEndMaxDistance(self.min_multimodal_walking_dist as u32),
                );
            }
            let Some(HasMm::MultimodalStartEndMaxDistance(mm)) =
                ped.has_multimodal_start_end_max_distance
            else {
                unreachable!("set above")
            };
            if ped.has_transit_transfer_max_distance.is_none() {
                ped.has_transit_transfer_max_distance = Some(HasTt::TransitTransferMaxDistance(
                    self.min_multimodal_walking_dist as u32,
                ));
            }
            let Some(HasTt::TransitTransferMaxDistance(tt)) = ped.has_transit_transfer_max_distance
            else {
                unreachable!("set above")
            };
            let range = format!(
                " Min: {} Max: {} (Meters)",
                self.min_multimodal_walking_dist, self.max_multimodal_walking_dist
            );
            let (min, max) = (
                self.min_multimodal_walking_dist,
                self.max_multimodal_walking_dist,
            );
            if (mm as usize) < min || (mm as usize) > max {
                return Err(ValhallaError::new(155, &range));
            }
            if (tt as usize) < min || (tt as usize) > max {
                return Err(ValhallaError::new(156, &range));
            }
            if name != "auto_pedestrian" {
                connectivity_level = TileHierarchy::get_transit_level().level;
            }
            connectivity_radius = tse;
        }

        // correlate the various locations to the underlying graph
        let mut color_counts: HashMap<usize, usize> = HashMap::new();
        let mut locations = std::mem::take(&mut options.locations);
        let result = (|| -> Result<(), ValhallaError> {
            if let Some(first) = locations.first_mut() {
                first.set_minimum_inbound_reachability(0);
            }
            if let Some(last) = locations.last_mut() {
                last.set_minimum_outbound_reachability(0);
            }
            // auto_pedestrian only allows two locations and needs two costings
            if name == "auto_pedestrian" {
                if locations.len() > 2 {
                    return Err(ValhallaError::new(
                        150,
                        &format!("for auto_pedestrian: {}", locations.len()),
                    ));
                }
                self.search_auto_pedestrian(&mut locations, true)
                    .map_err(|_| ValhallaError::from_code(171))?;
            } else {
                let c = self.costing_ptr(self.mode);
                self.search
                    .search(&mut locations, c.as_ref())
                    .map_err(|_| ValhallaError::from_code(171))?;
            }
            // throw if there's a location we did not find any candidates for
            for location in &locations {
                let c = location.correlation.clone().unwrap_or_default();
                if c.edges.is_empty() && c.filtered_edges.is_empty() {
                    return Err(ValhallaError::from_code(171));
                }
            }
            self.color_counts(
                connectivity_level,
                &locations,
                connectivity_radius,
                &mut color_counts,
            );
            Ok(())
        })();
        let n = locations.len();
        api.options.get_or_insert_with(Default::default).locations = locations;
        result?;

        // are all the locations in the same color regions
        if self.deps.connectivity.is_none() {
            return Ok(());
        }
        if !color_counts.values().any(|&c| c == n) {
            return Err(ValhallaError::from_code(170));
        }
        Ok(())
    }

    // ---- matrix ----

    /// `init_matrix`.
    pub fn init_matrix(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        let options = api.options.get_or_insert_with(Default::default);
        if options.action == Action::SourcesToTargets as i32
            || options.action == Action::Expansion as i32
        {
            let mut sources = std::mem::take(&mut options.sources);
            let mut targets = std::mem::take(&mut options.targets);
            let r = self
                .parse_locations(
                    &mut sources,
                    &mut api.info,
                    Some(ValhallaError::from_code(112)),
                )
                .and_then(|()| {
                    self.parse_locations(
                        &mut targets,
                        &mut api.info,
                        Some(ValhallaError::from_code(112)),
                    )
                });
            let options = api.options.get_or_insert_with(Default::default);
            options.sources = sources;
            options.targets = targets;
            r?;
        } else {
            // optimized route uses locations but needs to do a matrix
            let mut locations = std::mem::take(&mut options.locations);
            let r = self.parse_locations(
                &mut locations,
                &mut api.info,
                Some(ValhallaError::from_code(112)),
            );
            let options = api.options.get_or_insert_with(Default::default);
            options.locations = locations;
            r?;
            if options.locations.len() < 2 {
                return Err(ValhallaError::from_code(120));
            }
            options.targets = options.locations.clone();
            options.sources = options.locations.clone();
        }
        let options = api.options.get_or_insert_with(Default::default);
        if options.sources.is_empty() {
            return Err(ValhallaError::from_code(121));
        }
        if options.targets.is_empty() {
            return Err(ValhallaError::from_code(122));
        }
        // no locations!
        options.locations.clear();
        self.parse_costing(api, false)
    }

    /// `matrix` (also `optimized_route` and the matrix `expansion`).
    pub fn matrix(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.timed(api, Self::matrix_impl)
    }

    fn matrix_impl(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.init_matrix(api)?;
        let options = api.options.get_or_insert_with(Default::default);
        let name = costing_name(options.costing_type);
        if name == "multimodal" {
            return Err(ValhallaError::new(140, action_name(options.action)));
        }
        // check that location size does not exceed max
        let max = self.max_matrix_locations.get(name).copied().unwrap_or(0.0);
        if (options.sources.len() * options.targets.len()) as f32 > max {
            return Err(ValhallaError::new(150, &format!("{max:.6}")));
        }

        // check the distances, unsetting the date_time of pairs beyond the time dependent limit
        let matrix_max_distance = self.max_matrix_distance.get(name).copied().unwrap_or(0.0);
        let mut added_warning = false;
        let mut max_location_distance = f32::MIN_POSITIVE;
        let mut warn = false;
        let (sources, targets) = (&mut options.sources, &mut options.targets);
        for source in sources.iter_mut() {
            for target in targets.iter_mut() {
                let path_distance = (to_ll(source)).distance(&to_ll(target)) as f32;
                // only want to log the maximum distance between 2 locations for matrix
                if path_distance >= max_location_distance {
                    max_location_distance = path_distance;
                }
                if path_distance > matrix_max_distance {
                    return Err(ValhallaError::new(
                        154,
                        &format!("{} meters", matrix_max_distance as usize),
                    ));
                }
                if path_distance as usize > self.max_timedep_dist_matrix {
                    source.date_time.clear();
                    target.date_time.clear();
                    if self.max_timedep_dist_matrix != 0 && !added_warning {
                        warn = true;
                        added_warning = true;
                    }
                }
            }
        }
        if warn {
            add_warning(&mut api.info, 200, "");
        }

        // check distance for hierarchy pruning
        self.check_hierarchy_distance(api);

        // correlate the various locations to the underlying graph
        let options = api.options.get_or_insert_with(Default::default);
        let mut sources_targets: Vec<Location> = options
            .sources
            .iter()
            .chain(options.targets.iter())
            .cloned()
            .collect();
        let c = self.costing_ptr(self.mode);
        self.search
            .search(&mut sources_targets, c.as_ref())
            .map_err(|_| ValhallaError::from_code(171))?;
        let n_sources = options.sources.len();
        let level = TileHierarchy::levels().last().map_or(2, |l| l.level);
        let mut color_counts: HashMap<usize, usize> = HashMap::new();
        self.color_counts(level, &sources_targets, 0, &mut color_counts);
        let total = sources_targets.len();
        for (i, l) in sources_targets.into_iter().enumerate() {
            if i < n_sources {
                options.sources[i] = l;
            } else {
                options.targets[i - n_sources] = l;
            }
        }

        // are all the locations in the same color regions
        if self.deps.connectivity.is_none() {
            return Ok(());
        }
        if !color_counts.values().any(|&c| c == total) {
            return Err(ValhallaError::from_code(170));
        }
        Ok(())
    }

    // ---- isochrone ----

    /// `init_isochrones`.
    pub fn init_isochrones(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        let mut locations =
            std::mem::take(&mut api.options.get_or_insert_with(Default::default).locations);
        let r = self.parse_locations(
            &mut locations,
            &mut api.info,
            Some(ValhallaError::from_code(110)),
        );
        let options = api.options.get_or_insert_with(Default::default);
        options.locations = locations;
        r?;
        if options.locations.is_empty() {
            return Err(ValhallaError::from_code(120));
        }
        for l in &mut options.locations {
            l.has_heading = None;
        }
        // check that the number of contours is ok
        if options.contours.is_empty() {
            return Err(ValhallaError::from_code(113));
        } else if options.contours.len() > self.max_contours {
            return Err(ValhallaError::new(152, &self.max_contours.to_string()));
        }
        // check the contour metrics
        for contour in &options.contours {
            if let Some(proto::contour::HasTime::Time(t)) = contour.has_time
                && f64::from(t) > self.max_contour_min as f64
            {
                return Err(ValhallaError::new(151, &self.max_contour_min.to_string()));
            }
            if let Some(proto::contour::HasDistance::Distance(d)) = contour.has_distance
                && f64::from(d) > self.max_contour_km as f64
            {
                return Err(ValhallaError::new(166, &self.max_contour_km.to_string()));
            }
        }
        self.parse_costing(api, false)
    }

    /// `isochrones` (also the isochrone `expansion`).
    pub fn isochrones(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.timed(api, |w, api| {
            w.init_isochrones(api)?;
            let options = api.options.get_or_insert_with(Default::default);
            let max = w.max_locations.get("isochrone").copied().unwrap_or(0);
            if options.locations.len() > max {
                return Err(ValhallaError::new(150, &max.to_string()));
            }
            // check the distances
            let max_iso_distance = w.max_distance.get("isochrone").copied().unwrap_or(0.0);
            for (i, source) in options.locations.iter().enumerate() {
                for target in &options.locations[i + 1..] {
                    if (to_ll(source)).distance(&to_ll(target)) as f32 > max_iso_distance {
                        return Err(ValhallaError::new(
                            154,
                            &format!("{} meters", max_iso_distance as usize),
                        ));
                    }
                }
            }
            let c = w.costing_ptr(w.mode);
            w.search
                .search(&mut options.locations, c.as_ref())
                .map_err(|_| ValhallaError::from_code(171))
        })
    }

    // ---- trace ----

    /// `init_trace`.
    pub fn init_trace(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.parse_costing(api, false)?;
        // check distance for hierarchy pruning
        self.check_hierarchy_distance(api);
        let options = api.options.get_or_insert_with(Default::default);
        // we require shape or encoded polyline but we dont know which at first
        if options.shape.is_empty() {
            return Err(ValhallaError::from_code(114));
        }
        // edge_walk allows more shape
        let max_factor = if options.shape_match == ShapeMatch::EdgeWalk as i32 {
            5.0f32
        } else {
            1.0
        };

        // Validate shape count and distance (only the distance gets the max_factor)
        let shape_len = options.shape.len();
        if shape_len < 2 {
            return Err(ValhallaError::from_code(123));
        } else if shape_len > self.max_trace_shape {
            return Err(ValhallaError::new(
                153,
                &format!("({shape_len}). The limit is {}", self.max_trace_shape),
            ));
        }
        let breakage_distance = if options.has_breakage_distance_case() {
            options.breakage_distance()
        } else {
            self.default_breakage_distance
        };
        let max_distance = self.max_distance.get("trace").copied().unwrap_or(0.0) * max_factor;
        let mut can_be_matched = false;
        let mut crow_distance = 0.0f32;
        for w in options.shape.windows(2) {
            // bail when the distance between two locations exceeds the threshold
            let point_to_point_distance = (to_ll(&w[0])).distance(&to_ll(&w[1])) as f32;
            crow_distance += point_to_point_distance;
            if point_to_point_distance <= breakage_distance {
                can_be_matched = true;
            }
            if crow_distance > max_distance {
                return Err(ValhallaError::new(
                    154,
                    &format!("{} meters", max_distance as usize),
                ));
            }
        }
        if !can_be_matched {
            return Err(ValhallaError::new(
                172,
                &format!("{} meters", breakage_distance as usize),
            ));
        }

        // Validate best paths and best paths shape for `map_snap` requests
        if options.shape_match == ShapeMatch::MapSnap as i32
            && options.alternates() + 1 > 1
            && shape_len > self.max_trace_alternates_shape
        {
            return Err(ValhallaError::new(
                153,
                &format!(
                    "({shape_len}). The best paths shape limit is {}",
                    self.max_trace_alternates_shape
                ),
            ));
        }

        // Validate optional trace options
        if options.has_gps_accuracy_case() {
            let a = options.gps_accuracy();
            if a > self.max_gps_accuracy || a < 0.0 {
                return Err(ValhallaError::from_code(158));
            }
        }
        if options.has_search_radius_case() {
            let r = options.search_radius();
            if r > self.max_search_radius || r < 0.0 {
                return Err(ValhallaError::from_code(158));
            }
        }
        if options.has_turn_penalty_factor_case() && options.turn_penalty_factor() < 0.0 {
            return Err(ValhallaError::from_code(158));
        }

        // Set locations after parsing the shape
        self.locations_from_shape(api)
    }

    /// `trace` (`trace_route` and `trace_attributes`).
    pub fn trace(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.timed(api, |w, api| {
            w.init_trace(api)?;
            let options = api.options.get_or_insert_with(Default::default);
            if options.costing_type == CostingType::Multimodal as i32 {
                return Err(ValhallaError::new(140, action_name(options.action)));
            }
            Ok(())
        })
    }

    /// Side of street of an input point relative to the closest point of an edge shape.
    fn shape_side(&self, edge_id: GraphId, p: &PointLL) -> i32 {
        use proto::location::SideOfStreet;
        let mut tile = None;
        let Some(de) = self.reader.directededge(edge_id, &mut tile) else {
            return SideOfStreet::KNone as i32;
        };
        let shape = tile
            .as_ref()
            .and_then(|t| t.edgeinfo(&de).ok())
            .and_then(|ei| ei.shape().ok())
            .unwrap_or_default();
        let closest = p.closest_point(&shape);
        // Close to centerline - set to no side of street
        if closest.1 < 5.0 {
            return SideOfStreet::KNone as i32;
        }
        let idx = closest.2.max(0) as usize;
        if idx + 1 >= shape.len() {
            return SideOfStreet::KNone as i32;
        }
        let is_left = p.is_left(&shape[idx], &shape[idx + 1]) > 0.0;
        if is_left == de.forward() {
            SideOfStreet::KLeft as i32
        } else {
            SideOfStreet::KRight as i32
        }
    }

    /// `locations_from_shape`: the first and last shape points become the correlated locations;
    /// with two input locations their positions and sides of street are kept.
    pub fn locations_from_shape(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        let options = api.options.get_or_insert_with(Default::default);
        let (orig_dest, has_locations) = if options.locations.len() == 2 {
            (
                Some((to_ll(&options.locations[0]), to_ll(&options.locations[1]))),
                true,
            )
        } else {
            (None, false)
        };
        let (Some(first), Some(last)) = (
            options.shape.first().cloned(),
            options.shape.last().cloned(),
        ) else {
            return Err(ValhallaError::from_code(171));
        };
        let mut locations = vec![first, last];
        for location in &mut locations {
            apply_trace_location_defaults(location);
        }
        self.parse_locations(
            &mut locations,
            &mut api.info,
            Some(ValhallaError::from_code(110)),
        )?;
        let c = self.costing_ptr(self.mode);
        self.search
            .search(&mut locations, c.as_ref())
            .map_err(|_| ValhallaError::from_code(171))?;

        // backfill the origin and destination and their sides of street
        if let (true, Some((orig_ll, dest_ll))) = (has_locations, orig_dest) {
            for (loc, p) in locations.iter_mut().zip([orig_ll, dest_ll]) {
                loc.ll = Some(latlng(&p));
                let ids: Vec<u64> = loc
                    .correlation
                    .iter()
                    .flat_map(|c| c.edges.iter().map(|e| e.graph_id))
                    .collect();
                let sides: Vec<i32> = ids
                    .iter()
                    .map(|&id| self.shape_side(GraphId::from_value(id), &p))
                    .collect();
                if let Some(c) = loc.correlation.as_mut() {
                    for (e, side) in c.edges.iter_mut().zip(sides) {
                        e.side_of_street = side;
                    }
                }
            }
        }
        api.options.get_or_insert_with(Default::default).locations = locations;
        Ok(())
    }

    // ---- height ----

    /// `init_height`: the (resampled) shape to sample.
    pub fn init_height(&mut self, api: &mut Api) -> Result<Vec<PointLL>, ValhallaError> {
        let options = api.options.get_or_insert_with(Default::default);
        // not enough shape
        if options.shape.is_empty() {
            return Err(ValhallaError::from_code(312));
        }
        let mut shape: Vec<PointLL> = options.shape.iter().map(to_ll).collect();

        // resample the shape
        let mut resampled = false;
        if options.has_resample_distance_case() {
            if options.resample_distance() < f64::from(self.min_resample) {
                return Err(ValhallaError::new(
                    313,
                    &format!(" {:.6} meters", self.min_resample),
                ));
            }
            if options.shape.len() > 1 {
                // resample the shape but make sure to keep the first and last shapepoint
                let last = *shape.last().expect("not empty");
                shape = resample_spherical_polyline(&shape, options.resample_distance(), false);
                shape.push(last);
                // put it back
                options.shape = shape
                    .iter()
                    .map(|p| Location {
                        ll: Some(latlng(p)),
                        ..Default::default()
                    })
                    .collect();
                // re-encode it for display if they sent it encoded
                if options.has_encoded_polyline_case() {
                    let precision = if options.shape_format() == ShapeFormat::Polyline5 as i32 {
                        100_000
                    } else {
                        1_000_000
                    };
                    options.set_encoded_polyline(encode(&shape, precision));
                }
                resampled = true;
            }
        }

        // there are limits though
        if options.shape.len() > self.max_elevation_shape {
            return Err(ValhallaError::new(
                314,
                &format!(
                    " ({}{}). The limit is {}",
                    options.shape.len(),
                    if resampled { " after resampling" } else { "" },
                    self.max_elevation_shape
                ),
            ));
        }
        Ok(shape)
    }

    /// `height`: `(heights, ranges)` for `tyr::serializeHeight`; `ranges` is empty unless the
    /// request asked for `range`.
    pub fn height(&mut self, api: &mut Api) -> Result<(Vec<f64>, Vec<f64>), ValhallaError> {
        self.timed(api, |w, api| {
            let shape = w.init_height(api)?;
            // get the elevation of each posting
            let heights = w
                .deps
                .sample
                .as_ref()
                .map_or_else(|| vec![-32768.0; shape.len()], |s| s.get_all(&shape));
            // get the distances between the postings if desired
            let mut ranges = Vec::new();
            if api.options.as_ref().is_some_and(|o| o.range) {
                ranges.reserve(shape.len());
                ranges.push(0.0);
                for w2 in shape.windows(2) {
                    let last = *ranges.last().expect("not empty");
                    ranges.push(last + w2[1].distance(&w2[0]));
                }
            }
            Ok((heights, ranges))
        })
    }

    // ---- transit_available ----

    /// `transit_available`: marks the locations with transit tiles within their radius;
    /// `tyr::serializeTransitAvailable` renders the result.
    pub fn transit_available(&mut self, api: &mut Api) -> Result<(), ValhallaError> {
        self.timed(api, |w, api| {
            let options = api.options.get_or_insert_with(Default::default);
            if options.locations.is_empty() {
                return Err(ValhallaError::from_code(120));
            }
            let Some(connectivity) = w.deps.connectivity.clone() else {
                // the C++ dereferences the missing map, which throws and maps to 170
                return Err(ValhallaError::from_code(170));
            };
            let tiles = &crate::local_level().tiles;
            for location in &mut options.locations {
                // the tiles within the radius of the point
                let p = to_ll(location);
                let latdeg = f64::from(location.radius()) / K_METERS_PER_DEGREE_LAT;
                let lngdeg = f64::from(location.radius())
                    / DistanceApproximator::meters_per_lng_degree(p.lat());
                let bbox = AABB2::new(
                    p.lng() - lngdeg,
                    p.lat() - latdeg,
                    p.lng() + lngdeg,
                    p.lat() + latdeg,
                );
                for id in tiles.tile_list(&bbox) {
                    // transit is level hierarchy level 3
                    if connectivity.get_color(GraphId::new(id as u32, 3, 0)) != 0 {
                        location.transit_available = true;
                    }
                }
            }
            Ok(())
        })
    }

    // ---- status ----

    fn status_tile(&self) -> Option<GraphTilePtr> {
        self.status_tile
            .get_or_init(|| {
                let transit_level = u32::from(TileHierarchy::get_transit_level().level);
                let mut tile = None;
                for tile_id in self.reader.get_tile_set() {
                    tile = self.reader.get_graph_tile(tile_id);
                    if let Some(t) = &tile
                        && t.id().level() < transit_level
                        && t.header().nodecount() > 0
                    {
                        break;
                    }
                }
                tile
            })
            .clone()
    }

    fn tileset_last_modified(&self) -> u32 {
        let path = self.reader.get_tile_set_location();
        std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as u32)
    }

    /// `status`: fills `api.status`. Draining/shutting down (error 102) is the service's job.
    pub fn status(&self, api: &mut Api) -> Result<(), ValhallaError> {
        let verbose = api.options.as_ref().is_some_and(OptionsExt::verbose);
        let status = api.status.get_or_insert_with(Default::default);
        status.version = VALHALLA_VERSION.to_string();
        status.tileset_last_modified = self.tileset_last_modified();
        for (i, allowed) in self.actions.iter().enumerate() {
            if *allowed {
                status
                    .available_actions
                    .push(action_name(i as i32).to_string());
            }
        }
        // only return more info if explicitly asked for (can be very expensive)
        if !verbose || !self.allow_status_verbose {
            return Ok(());
        }
        let tile = self.status_tile();
        let transit_level = TileHierarchy::get_transit_level().level;
        if let Some(map) = &self.deps.connectivity {
            let bbox = map
                .to_geojson(2)
                .map_err(|e| ValhallaError::new(199, &e.to_string()))?;
            status.has_bbox = Some(status::HasBbox::Bbox(bbox));
            status.has_has_transit_tiles = Some(status::HasHasTransitTiles::HasTransitTiles(
                map.level_color_exists(u32::from(transit_level)),
            ));
        } else {
            let has = *self
                .status_has_transit_tiles
                .get_or_init(|| !self.reader.get_tile_set_level(transit_level).is_empty());
            status.has_has_transit_tiles = Some(status::HasHasTransitTiles::HasTransitTiles(has));
        }
        status.has_has_tiles = Some(status::HasHasTiles::HasTiles(tile.is_some()));
        status.has_has_admins = Some(status::HasHasAdmins::HasAdmins(
            tile.as_ref().is_some_and(|t| t.header().admincount() > 0),
        ));
        status.has_has_timezones = Some(status::HasHasTimezones::HasTimezones(
            tile.as_ref()
                .and_then(|t| t.node(0).ok().map(|n| n.timezone() > 0))
                .unwrap_or(false),
        ));
        status.has_has_live_traffic = Some(status::HasHasLiveTraffic::HasLiveTraffic(
            self.reader.has_live_traffic(),
        ));
        status.has_osm_changeset = Some(status::HasOsmChangeset::OsmChangeset(
            tile.as_ref().map_or(0, |t| t.header().dataset_id()),
        ));
        Ok(())
    }

    /// The location a point maps to when the response needs one (`to_ll` helper for callers).
    pub fn location_ll(location: &Location) -> PointLL {
        point_ll(&location.ll.unwrap_or_default())
    }

    /// The point used by tests to build a location.
    pub fn make_location(lng: f64, lat: f64) -> Location {
        Location {
            ll: Some(latlng(&PointLL::new(lng, lat))),
            ..Default::default()
        }
    }
}
