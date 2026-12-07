//! `valhalla/meili/config.h`, `src/meili/config.cc`: the `meili` config section.

use crate::error::{Error, Result};

fn read_optional<T: ::config::FromPtree>(value: &mut T, params: &::config::Config, name: &str) {
    if let Some(item) = params.get_optional::<T>(name) {
        *value = item;
    }
}

/// `FindValue`: does the `customizable` array hold `value`?
fn find_value(node: &::config::Config, value: &str) -> bool {
    node.children()
        .iter()
        .any(|(_, item)| item.value::<String>().is_ok_and(|v| v == value))
}

fn check(condition: bool, message: impl FnOnce() -> String) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(Error::InvalidArgument(message()))
    }
}

fn nonnegative_msg(value: f32, name: &str) -> String {
    format!(
        "Expect '{name}' to be nonnegative (got: {:.6})",
        f64::from(value)
    )
}

fn positive_msg(value: f32, name: &str) -> String {
    format!(
        "Expect '{name}' to be positive (got: {:.6})",
        f64::from(value)
    )
}

/// `Config::CandidateSearch`
#[derive(Debug, Clone, PartialEq)]
pub struct CandidateSearch {
    pub search_radius_meters: f32,
    pub is_search_radius_customizable: bool,
    pub max_search_radius_meters: f32,
    pub cache_size: usize,
    pub grid_size: usize,
}

impl Default for CandidateSearch {
    fn default() -> Self {
        Self {
            search_radius_meters: 50.0,
            is_search_radius_customizable: true,
            max_search_radius_meters: 200.0,
            cache_size: 100_240,
            grid_size: 500,
        }
    }
}

impl CandidateSearch {
    pub fn read(&mut self, params: &::config::Config) -> Result<()> {
        read_optional(
            &mut self.search_radius_meters,
            params,
            "default.search_radius",
        );
        check(self.search_radius_meters >= 0.0, || {
            nonnegative_msg(self.search_radius_meters, "search_radius")
        })?;
        if let Some(node) = params.get_child_optional("customizable") {
            self.is_search_radius_customizable = find_value(&node, "search_radius");
        }
        read_optional(
            &mut self.max_search_radius_meters,
            params,
            "default.max_search_radius",
        );
        check(self.max_search_radius_meters > 0.0, || {
            positive_msg(self.max_search_radius_meters, "max_search_radius")
        })?;
        read_optional(&mut self.cache_size, params, "grid.cache_size");
        read_optional(&mut self.grid_size, params, "grid.size");
        Ok(())
    }
}

/// `Config::TransitionCost`
#[derive(Debug, Clone, PartialEq)]
pub struct TransitionCost {
    pub beta: f32,
    pub breakage_distance_meters: f32,
    pub is_breakage_distance_customizable: bool,
    pub max_route_distance_factor: f32,
    pub max_route_time_factor: f32,
    pub turn_penalty_factor: f32,
    pub is_turn_penalty_factor_customizable: bool,
}

impl Default for TransitionCost {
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

impl TransitionCost {
    pub fn read(&mut self, params: &::config::Config) -> Result<()> {
        read_optional(&mut self.beta, params, "default.beta");
        check(self.beta > 0.0, || positive_msg(self.beta, "beta"))?;
        read_optional(
            &mut self.breakage_distance_meters,
            params,
            "default.breakage_distance",
        );
        check(self.breakage_distance_meters > 0.0, || {
            positive_msg(self.breakage_distance_meters, "breakage_distance")
        })?;
        if let Some(node) = params.get_child_optional("customizable") {
            self.is_breakage_distance_customizable = find_value(&node, "breakage_distance");
        }
        read_optional(
            &mut self.max_route_distance_factor,
            params,
            "default.max_route_distance_factor",
        );
        check(self.max_route_distance_factor > 0.0, || {
            positive_msg(self.max_route_distance_factor, "max_route_distance_factor")
        })?;
        read_optional(
            &mut self.max_route_time_factor,
            params,
            "default.max_route_time_factor",
        );
        check(self.max_route_time_factor > 0.0, || {
            positive_msg(self.max_route_time_factor, "max_route_time_factor")
        })?;
        read_optional(
            &mut self.turn_penalty_factor,
            params,
            "default.turn_penalty_factor",
        );
        check(self.turn_penalty_factor >= 0.0, || {
            nonnegative_msg(self.turn_penalty_factor, "turn_penalty_factor")
        })?;
        if let Some(node) = params.get_child_optional("customizable") {
            self.is_turn_penalty_factor_customizable = find_value(&node, "turn_penalty_factor");
        }
        Ok(())
    }
}

/// `Config::EmissionCost`
#[derive(Debug, Clone, PartialEq)]
pub struct EmissionCost {
    pub sigma_z: f32,
    pub gps_accuracy_meters: f32,
    pub is_gps_accuracy_customizable: bool,
}

impl Default for EmissionCost {
    fn default() -> Self {
        Self {
            sigma_z: 4.07,
            gps_accuracy_meters: 5.0,
            is_gps_accuracy_customizable: false,
        }
    }
}

impl EmissionCost {
    pub fn read(&mut self, params: &::config::Config) -> Result<()> {
        read_optional(&mut self.sigma_z, params, "default.sigma_z");
        check(self.sigma_z > 0.0, || positive_msg(self.sigma_z, "sigma_z"))?;
        read_optional(
            &mut self.gps_accuracy_meters,
            params,
            "default.gps_accuracy",
        );
        check(self.gps_accuracy_meters >= 0.0, || {
            nonnegative_msg(self.gps_accuracy_meters, "gps_accuracy")
        })?;
        if let Some(node) = params.get_child_optional("customizable") {
            self.is_gps_accuracy_customizable = find_value(&node, "gps_accuracy");
        }
        Ok(())
    }
}

/// `Config::Routing`
#[derive(Debug, Clone, PartialEq)]
pub struct Routing {
    pub interpolation_distance_meters: f32,
    pub is_interpolation_distance_customizable: bool,
}

impl Default for Routing {
    fn default() -> Self {
        Self {
            interpolation_distance_meters: 10.0,
            is_interpolation_distance_customizable: false,
        }
    }
}

impl Routing {
    pub fn read(&mut self, params: &::config::Config) -> Result<()> {
        read_optional(
            &mut self.interpolation_distance_meters,
            params,
            "default.interpolation_distance",
        );
        check(self.interpolation_distance_meters > 0.0, || {
            positive_msg(self.interpolation_distance_meters, "interpolation_distance")
        })?;
        if let Some(node) = params.get_child_optional("customizable") {
            self.is_interpolation_distance_customizable =
                find_value(&node, "interpolation_distance");
        }
        Ok(())
    }
}

/// `meili::Config`
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Config {
    pub candidate_search: CandidateSearch,
    pub transition_cost: TransitionCost,
    pub emission_cost: EmissionCost,
    pub routing: Routing,
}

impl Config {
    /// `Config(params)`: the defaults overridden by `params` (the `meili` section).
    pub fn from_params(params: &::config::Config) -> Result<Self> {
        let mut config = Self::default();
        config.read(params)?;
        Ok(config)
    }

    /// `Read`: like C++, members read before a failing check keep their new values.
    pub fn read(&mut self, params: &::config::Config) -> Result<()> {
        self.candidate_search.read(params)?;
        self.transition_cost.read(params)?;
        self.emission_cost.read(params)?;
        self.routing.read(params)
    }
}
