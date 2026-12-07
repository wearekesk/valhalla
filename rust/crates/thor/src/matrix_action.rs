//! Port of `src/thor/matrix_action.cc` (`thor_worker_t::matrix` and `get_matrix_algorithm`)
//! plus the matrix parts of the `thor_worker_t` constructor (`max_matrix_distance`,
//! `source_to_target_algorithm`, `costmatrix_allow_second_pass`).
//!
//! The request is filled up to serialization (`tyr::serializeMatrix` is tyr's).

use std::collections::HashMap;
use std::sync::Arc;

use config::Config;
use graph_reader::GraphReader;
use proto::matrix::Algorithm;
use proto::{Api, Options};
use sif::{DynamicCost, ModeCosting, TravelMode};

use crate::costmatrix::CostMatrix;
use crate::matrixalgorithm::{add_warning, check_matrix_time};
use crate::search_support::{Interrupt, Result, ThorError, adjust_locations, opt_matrix_locations};
use crate::timedistancebssmatrix::TimeDistanceBSSMatrix;
use crate::timedistancematrix::TimeDistanceMatrix;

/// `kCostMatrixThreshold`
const K_COST_MATRIX_THRESHOLD: u32 = 5;

/// `thor.source_to_target_algorithm`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceToTargetAlgorithm {
    SelectOptimal,
    TimeDistanceMatrix,
    CostMatrix,
}

/// The algorithm `get_matrix_algorithm` picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatrixAlgo {
    CostMatrix,
    TimeDistanceMatrix,
    TimeDistanceBssMatrix,
}

/// The service limit keys that are not costings (skipped when reading `max_matrix_distance`).
const NON_COSTING_LIMITS: [&str; 20] = [
    "max_exclude_locations",
    "max_reachability",
    "max_radius",
    "max_street_radius",
    "max_timedep_distance",
    "max_timedep_distance_matrix",
    "max_alternates",
    "max_exclude_polygons_length",
    "max_exclude_polygons_vertices",
    "skadi",
    "trace",
    "isochrone",
    "centroid",
    "status",
    "tile",
    "max_distance_disable_hierarchy_culling",
    "allow_hard_exclusions",
    "hierarchy_limits",
    "min_linear_cost_factor",
    "max_linear_cost_edges",
];

/// Called with the request's costing and options to apply `check_hierarchy_limits` (worker.cc);
/// returns the warning code to add, if any.
pub type HierarchyLimitsCheck<'a> =
    &'a mut dyn FnMut(&mut dyn DynamicCost, &Options) -> Option<u32>;

/// The matrix state of `thor_worker_t`.
pub struct MatrixWorker {
    pub costmatrix: CostMatrix,
    pub time_distance_matrix: TimeDistanceMatrix,
    pub time_distance_bss_matrix: TimeDistanceBSSMatrix,
    pub source_to_target_algorithm: SourceToTargetAlgorithm,
    pub costmatrix_allow_second_pass: bool,
    pub max_matrix_distance: HashMap<String, f32>,
    pub interrupt: Option<Interrupt>,
}

impl std::fmt::Debug for MatrixWorker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MatrixWorker")
            .field(
                "source_to_target_algorithm",
                &self.source_to_target_algorithm,
            )
            .field(
                "costmatrix_allow_second_pass",
                &self.costmatrix_allow_second_pass,
            )
            .field("max_matrix_distance", &self.max_matrix_distance)
            .finish_non_exhaustive()
    }
}

/// `get_unfound_indices`: the comma separated indices of the connections still to find.
fn get_unfound_indices(result: &[bool]) -> String {
    let mut indices = String::new();
    for (i, r) in result.iter().enumerate() {
        if *r {
            indices.push_str(&i.to_string());
            indices.push(',');
        }
    }
    indices.pop();
    indices
}

/// `mode_costing[mode]` for in-place changes.
pub fn cost_mut(
    mode_costing: &mut ModeCosting,
    mode: TravelMode,
) -> Result<&mut (dyn DynamicCost + 'static)> {
    let slot = mode_costing
        .get_mut(mode.0 as usize)
        .and_then(Option::as_mut)
        .ok_or_else(|| ThorError::runtime("No costing for travel mode"))?;
    Arc::get_mut(slot).ok_or_else(|| ThorError::runtime("Costing is shared and cannot be modified"))
}

impl MatrixWorker {
    /// The matrix part of `thor_worker_t(config)`: `config` is the whole service config.
    pub fn new(config: &Config) -> Result<Self> {
        let thor = config.get_child_optional("thor").unwrap_or_default();
        let mut max_matrix_distance = HashMap::new();
        if let Some(limits) = config.get_child_optional("service_limits") {
            for (key, _) in limits.children() {
                if NON_COSTING_LIMITS.contains(&key.as_str()) {
                    continue;
                }
                let d: f32 = config
                    .get(&format!("service_limits.{key}.max_matrix_distance"))
                    .map_err(|e| ThorError::runtime(e.to_string()))?;
                max_matrix_distance.insert(key, d);
            }
        }
        let conf_algorithm: String = config.get_or(
            "thor.source_to_target_algorithm",
            "select_optimal".to_string(),
        );
        let source_to_target_algorithm = match conf_algorithm.as_str() {
            "timedistancematrix" => SourceToTargetAlgorithm::TimeDistanceMatrix,
            "costmatrix" => SourceToTargetAlgorithm::CostMatrix,
            _ => SourceToTargetAlgorithm::SelectOptimal,
        };
        Ok(Self {
            costmatrix: CostMatrix::new(&thor),
            time_distance_matrix: TimeDistanceMatrix::new(&thor),
            time_distance_bss_matrix: TimeDistanceBSSMatrix::new(&thor),
            source_to_target_algorithm,
            costmatrix_allow_second_pass: config.get_or("thor.costmatrix.allow_second_pass", false),
            max_matrix_distance,
            interrupt: None,
        })
    }

    /// `cleanup`: clears the three algorithms.
    pub fn clear(&mut self) {
        self.costmatrix.clear();
        self.time_distance_matrix.clear();
        self.time_distance_bss_matrix.clear();
    }

    /// `get_matrix_algorithm`
    pub fn get_matrix_algorithm(
        &self,
        request: &mut Api,
        has_time: bool,
        costing: &str,
        mode: TravelMode,
    ) -> MatrixAlgo {
        if costing == "bikeshare" {
            return MatrixAlgo::TimeDistanceBssMatrix;
        }
        let options = request.options.clone().unwrap_or_default();

        let mut config_algo = Algorithm::CostMatrix;
        match self.source_to_target_algorithm {
            SourceToTargetAlgorithm::SelectOptimal => {
                if mode == TravelMode::Pedestrian || mode == TravelMode::Bicycle {
                    if options.sources.len() as u32 <= K_COST_MATRIX_THRESHOLD
                        || options.targets.len() as u32 <= K_COST_MATRIX_THRESHOLD
                    {
                        config_algo = Algorithm::TimeDistanceMatrix;
                    }
                } else if mode == TravelMode::PublicTransit {
                    config_algo = Algorithm::TimeDistanceMatrix;
                }
            }
            SourceToTargetAlgorithm::CostMatrix => {}
            SourceToTargetAlgorithm::TimeDistanceMatrix => {
                config_algo = Algorithm::TimeDistanceMatrix
            }
        }

        let prioritize = options.prioritize_bidirectional;
        if has_time
            && !prioritize
            && self.source_to_target_algorithm != SourceToTargetAlgorithm::CostMatrix
        {
            MatrixAlgo::TimeDistanceMatrix
        } else if has_time
            && prioritize
            && self.source_to_target_algorithm != SourceToTargetAlgorithm::TimeDistanceMatrix
        {
            MatrixAlgo::CostMatrix
        } else if config_algo == Algorithm::CostMatrix {
            if has_time && !prioritize {
                add_warning(request, 301, "");
            }
            MatrixAlgo::CostMatrix
        } else {
            if has_time && prioritize {
                add_warning(request, 300, "");
            }
            MatrixAlgo::TimeDistanceMatrix
        }
    }

    /// `thor_worker_t::matrix` up to serialization: fills `request.matrix`.
    pub fn matrix(
        &mut self,
        request: &mut Api,
        reader: &GraphReader,
        mode_costing: &mut ModeCosting,
        mode: TravelMode,
        hierarchy_check: HierarchyLimitsCheck<'_>,
    ) -> Result<()> {
        adjust_locations(request);
        let options = request.options.clone().unwrap_or_default();
        let costing = sif::parse::costing_enum_name_i32(options.costing_type);

        let has_time = check_matrix_time(
            request,
            if options.prioritize_bidirectional {
                Algorithm::CostMatrix
            } else {
                Algorithm::TimeDistanceMatrix
            },
        );

        self.costmatrix.base.interrupt.clone_from(&self.interrupt);
        self.costmatrix.base.has_time = has_time;
        self.time_distance_matrix
            .base
            .interrupt
            .clone_from(&self.interrupt);
        self.time_distance_matrix.base.has_time = has_time;
        self.time_distance_bss_matrix
            .base
            .interrupt
            .clone_from(&self.interrupt);
        self.time_distance_bss_matrix.base.has_time = has_time;

        let algo = self.get_matrix_algorithm(request, has_time, costing, mode);
        // the algorithms must not hold the costing while it is changed
        self.costmatrix.release_costing();
        if let Some(code) = hierarchy_check(cost_mut(mode_costing, mode)?, &options) {
            add_warning(request, code, "");
        }
        let algo_name = match algo {
            MatrixAlgo::CostMatrix => self.costmatrix.name(),
            MatrixAlgo::TimeDistanceMatrix => self.time_distance_matrix.name(),
            MatrixAlgo::TimeDistanceBssMatrix => self.time_distance_bss_matrix.name(),
        };
        tracing::info!("matrix::{algo_name}");

        let max_matrix_distance = *self
            .max_matrix_distance
            .get(costing)
            .ok_or_else(|| ThorError::runtime(format!("No max_matrix_distance for {costing}")))?;

        match algo {
            MatrixAlgo::TimeDistanceMatrix => {
                self.time_distance_matrix.source_to_target(
                    request,
                    reader,
                    mode_costing,
                    mode,
                    max_matrix_distance,
                )?;
                return Ok(());
            }
            MatrixAlgo::TimeDistanceBssMatrix => {
                self.time_distance_bss_matrix.source_to_target(
                    request,
                    reader,
                    mode_costing,
                    mode,
                    max_matrix_distance,
                )?;
                return Ok(());
            }
            MatrixAlgo::CostMatrix => {}
        }

        if opt_matrix_locations(&options) != u32::MAX {
            add_warning(request, 211, "");
        }

        {
            let cost = cost_mut(mode_costing, mode)?;
            cost.set_allow_destination_only(false);
            cost.set_pass(0);
        }

        let found = self.costmatrix.source_to_target(
            request,
            reader,
            mode_costing,
            mode,
            max_matrix_distance,
        )?;
        let allow_multi_pass = mode_costing
            .get(mode.0 as usize)
            .and_then(Option::as_ref)
            .is_some_and(|c| c.allow_multi_pass());
        if !found && allow_multi_pass && self.costmatrix_allow_second_pass {
            if let Some(options) = request.options.as_mut() {
                for location in options.sources.iter_mut().chain(options.targets.iter_mut()) {
                    if let Some(c) = location.correlation.as_mut() {
                        let filtered = c.filtered_edges.clone();
                        c.edges.extend(filtered);
                    }
                }
            }

            self.costmatrix.clear();
            {
                let cost = cost_mut(mode_costing, mode)?;
                cost.set_pass(1);
                cost.base_mut().relax_hierarchy_limits(true);
                cost.set_allow_destination_only(true);
            }
            self.costmatrix.base.not_thru_pruning = false;
            self.costmatrix.source_to_target(
                request,
                reader,
                mode_costing,
                mode,
                max_matrix_distance,
            )?;

            let unfound = get_unfound_indices(
                request
                    .matrix
                    .as_ref()
                    .map_or(&[][..], |m| &m.second_pass[..]),
            );
            add_warning(request, 400, &unfound);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfound_indices() {
        assert_eq!(get_unfound_indices(&[true, false, false, true]), "0,3");
        assert_eq!(get_unfound_indices(&[false]), "");
    }
}
