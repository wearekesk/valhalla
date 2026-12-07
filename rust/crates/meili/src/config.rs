// Valhalla meili — Configuration for map matching.
//
// Ported from `valhalla/meili/config.h`.
//
// Contains all tunable parameters for the HMM map matching algorithm: candidate search radius,
// emission cost sigma, transition cost parameters, and routing interpolation distance.

/// Configuration for the map matching algorithm.
///
/// Mirrors the C++ `Config` struct with all sub-configurations for candidate search, transition
/// costs, emission costs, and routing parameters.
#[derive(Clone, Debug)]
pub struct Config {
    /// Candidate search configuration.
    pub candidate_search: CandidateSearchConfig,
    /// Transition cost configuration.
    pub transition_cost: TransitionCostConfig,
    /// Emission cost configuration.
    pub emission_cost: EmissionCostConfig,
    /// Routing configuration.
    pub routing: RoutingConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            candidate_search: CandidateSearchConfig::default(),
            transition_cost: TransitionCostConfig::default(),
            emission_cost: EmissionCostConfig::default(),
            routing: RoutingConfig::default(),
        }
    }
}

/// Configuration for candidate edge search.
#[derive(Clone, Debug)]
pub struct CandidateSearchConfig {
    /// Default search radius in meters for measurements.
    pub search_radius_meters: f32,
    /// Whether search radius can be customized from user request.
    pub is_search_radius_customizable: bool,
    /// Maximum allowed difference between GPS point and route point in meters.
    pub max_search_radius_meters: f32,
    /// Cache size for candidate search grid.
    pub cache_size: usize,
    /// Grid size in meters.
    pub grid_size: f32,
}

impl Default for CandidateSearchConfig {
    fn default() -> Self {
        Self {
            search_radius_meters: 50.0,
            is_search_radius_customizable: true,
            max_search_radius_meters: 200.0,
            cache_size: 100_240,
            grid_size: 500.0,
        }
    }
}

/// Configuration for transition cost calculation.
#[derive(Clone, Debug)]
pub struct TransitionCostConfig {
    /// Beta parameter of exponential distribution for transition probability.
    pub beta: f32,
    /// Maximum allowed difference between route distance and great circle distance in meters.
    pub breakage_distance_meters: f32,
    /// Whether breakage distance can be customized.
    pub is_breakage_distance_customizable: bool,
    /// Maximum allowed ratio of route distance to great circle distance.
    pub max_route_distance_factor: f32,
    /// Maximum allowed ratio of route time distance to measurement time distance.
    pub max_route_time_factor: f32,
    /// Turn penalty factor depending on turn degree.
    pub turn_penalty_factor: f32,
    /// Whether turn penalty factor can be customized.
    pub is_turn_penalty_factor_customizable: bool,
}

impl Default for TransitionCostConfig {
    fn default() -> Self {
        Self {
            beta: 3.0,
            breakage_distance_meters: 2000.0,
            is_breakage_distance_customizable: false,
            max_route_distance_factor: 5.0,
            max_route_time_factor: 5.0,
            turn_penalty_factor: 200.0,
            is_turn_penalty_factor_customizable: true,
        }
    }
}

/// Configuration for emission cost calculation.
#[derive(Clone, Debug)]
pub struct EmissionCostConfig {
    /// Standard deviation of GPS measurements (sigma_z).
    pub sigma_z: f32,
    /// Default GPS accuracy in meters.
    pub gps_accuracy_meters: f32,
    /// Whether GPS accuracy can be customized.
    pub is_gps_accuracy_customizable: bool,
}

impl Default for EmissionCostConfig {
    fn default() -> Self {
        Self {
            sigma_z: 4.07,
            gps_accuracy_meters: 5.0,
            is_gps_accuracy_customizable: false,
        }
    }
}

/// Configuration for route interpolation.
#[derive(Clone, Debug)]
pub struct RoutingConfig {
    /// Interpolation distance in meters - threshold for merging close points.
    pub interpolation_distance_meters: f32,
    /// Whether interpolation distance can be customized.
    pub is_interpolation_distance_customizable: bool,
}

impl Default for RoutingConfig {
    fn default() -> Self {
        Self {
            interpolation_distance_meters: 10.0,
            is_interpolation_distance_customizable: false,
        }
    }
}
