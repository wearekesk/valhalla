//! Port of `src/thor/matrix_action.cc`: `thor_worker_t::matrix` and `get_matrix_algorithm`.
//!
//! The request is filled up to serialization (`tyr::serializeMatrix` is tyr's).

use std::time::Instant;

use loki::pbf::OptionsExt;
use proto::Api;
use proto::matrix::Algorithm;
use sif::TravelMode;

use crate::matrixalgorithm::{add_warning, check_matrix_time};
use crate::pathalgorithm::{Result, std_exception};
use crate::worker::{ThorWorker, costing_mut};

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

impl ThorWorker {
    /// `get_matrix_algorithm`
    pub fn get_matrix_algorithm(
        &self,
        request: &mut Api,
        has_time: bool,
        costing: &str,
    ) -> MatrixAlgo {
        if costing == "bikeshare" {
            return MatrixAlgo::TimeDistanceBssMatrix;
        }
        let options = request.options.clone().unwrap_or_default();

        let mut config_algo = Algorithm::CostMatrix;
        match self.source_to_target_algorithm {
            SourceToTargetAlgorithm::SelectOptimal => {
                if self.mode == TravelMode::Pedestrian || self.mode == TravelMode::Bicycle {
                    if options.sources.len() as u32 <= K_COST_MATRIX_THRESHOLD
                        || options.targets.len() as u32 <= K_COST_MATRIX_THRESHOLD
                    {
                        config_algo = Algorithm::TimeDistanceMatrix;
                    }
                } else if self.mode == TravelMode::PublicTransit {
                    config_algo = Algorithm::TimeDistanceMatrix;
                }
            }
            SourceToTargetAlgorithm::CostMatrix => {}
            SourceToTargetAlgorithm::TimeDistanceMatrix => {
                config_algo = Algorithm::TimeDistanceMatrix;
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

    /// `matrix`: fills `request.matrix` (`tyr::serializeMatrix` is tyr's).
    ///
    /// # Errors
    /// Costing errors and the errors of the matrix algorithms.
    pub fn matrix(&mut self, request: &mut Api) -> Result<()> {
        let start = Instant::now();
        let r = (|| {
            Self::adjust_locations(request);
            let costing = self.parse_costing(request)?;
            self.matrix_with_costing(request, &costing)
        })();
        Self::record_latency(request, start);
        r
    }

    /// `matrix` from `parse_costing` on: runs on the worker's current `mode_costing`/`mode`.
    ///
    /// # Errors
    /// The errors of the matrix algorithms.
    pub fn matrix_with_costing(&mut self, request: &mut Api, costing: &str) -> Result<()> {
        let options = request.options.clone().unwrap_or_default();
        let has_time = check_matrix_time(
            request,
            if options.prioritize_bidirectional {
                Algorithm::CostMatrix
            } else {
                Algorithm::TimeDistanceMatrix
            },
        );

        // allow all algos to be cancelled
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

        let algo = self.get_matrix_algorithm(request, has_time, costing);
        // the algorithms must not hold the costing while it is changed
        self.costmatrix.release_costing();
        let config = self.hierarchy_limits_config_costmatrix.clone();
        if self.check_costing_hierarchy_limits(&options, &config)? {
            // maybe warn if we needed to change user provided hierarchy limits
            let code = if self.allow_hierarchy_limits_modifications {
                210
            } else {
                209
            };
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
            .ok_or_else(|| std_exception(format!("No max_matrix_distance for {costing}")))?;

        match algo {
            MatrixAlgo::TimeDistanceMatrix => {
                self.time_distance_matrix.source_to_target(
                    request,
                    &self.reader,
                    &self.mode_costing,
                    self.mode,
                    max_matrix_distance,
                )?;
                return Ok(());
            }
            MatrixAlgo::TimeDistanceBssMatrix => {
                self.time_distance_bss_matrix.source_to_target(
                    request,
                    &self.reader,
                    &self.mode_costing,
                    self.mode,
                    max_matrix_distance,
                )?;
                return Ok(());
            }
            MatrixAlgo::CostMatrix => {}
        }

        // no matrix_locations for CostMatrix
        if options.matrix_locations() != u32::MAX {
            add_warning(request, 211, "");
        }

        // for costmatrix try a second pass if the first didn't work out
        {
            let cost = costing_mut(&mut self.mode_costing, self.mode)?;
            cost.set_allow_destination_only(false);
            cost.set_pass(0);
        }

        let found = self.costmatrix.source_to_target(
            request,
            &self.reader,
            &self.mode_costing,
            self.mode,
            max_matrix_distance,
        )?;
        let allow_multi_pass = self
            .mode_costing
            .get(self.mode.0 as usize)
            .and_then(Option::as_ref)
            .is_some_and(|c| c.allow_multi_pass());
        if !found && allow_multi_pass && self.costmatrix_allow_second_pass {
            // the filtered edges become candidates too, like the second pass of route_action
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
                let cost = costing_mut(&mut self.mode_costing, self.mode)?;
                cost.set_pass(1);
                cost.base_mut().relax_hierarchy_limits(true);
                cost.set_allow_destination_only(true);
            }
            self.costmatrix.base.not_thru_pruning = false;
            self.costmatrix.source_to_target(
                request,
                &self.reader,
                &self.mode_costing,
                self.mode,
                max_matrix_distance,
            )?;

            // add a warning that we needed to open destonly etc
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
