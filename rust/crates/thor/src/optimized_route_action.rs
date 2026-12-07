//! Port of `src/thor/optimized_route_action.cc`: a cost matrix between all locations, the
//! annealed visiting order, then the route through the reordered locations.

use std::time::Instant;

use errors::ValhallaError;
use proto::Api;
use proto::matrix::Algorithm;

use crate::matrixalgorithm::{K_MAX_COST, check_matrix_time};
use crate::optimizer::Optimizer;
use crate::pathalgorithm::{Result, std_exception};
use crate::worker::{ThorWorker, attributes_controller, costing_mut};

impl ThorWorker {
    /// `optimized_route`: reorders `options.locations` and routes through them.
    ///
    /// # Errors
    /// `441` when a location is unreachable, and the matrix, optimizer and route errors.
    pub fn optimized_route(&mut self, request: &mut Api) -> Result<()> {
        let start = Instant::now();
        let r = (|| {
            Self::adjust_locations(request);
            let costing = self.parse_costing(request)?;
            self.controller = attributes_controller(&request.options.clone().unwrap_or_default());
            self.optimize_locations(request, &costing)?;
            self.path_depart_at(request, &costing)
        })();
        Self::record_latency(request, start);
        r
    }

    /// `optimized_route` from `parse_costing` up to the route: puts the locations in the
    /// optimal order, on the worker's current `mode_costing`/`mode`.
    ///
    /// # Errors
    /// `441` when a location is unreachable, and the matrix and optimizer errors.
    pub fn optimize_locations(&mut self, request: &mut Api, costing: &str) -> Result<()> {
        let options = request.options.clone().unwrap_or_default();

        // the original hierarchy limits for the final route
        self.costmatrix.release_costing();
        let original_hierarchy_limits = costing_mut(&mut self.mode_costing, self.mode)?
            .base()
            .hierarchy_limits()
            .to_vec();
        let config = self.hierarchy_limits_config_costmatrix.clone();
        self.check_costing_hierarchy_limits(&options, &config)?;

        let max_matrix_distance = *self
            .max_matrix_distance
            .get(costing)
            .ok_or_else(|| std_exception(format!("No max_matrix_distance for {costing}")))?;
        self.costmatrix.base.interrupt.clone_from(&self.interrupt);
        self.costmatrix.base.has_time = check_matrix_time(request, Algorithm::CostMatrix);
        self.costmatrix.source_to_target(
            request,
            &self.reader,
            &self.mode_costing,
            self.mode,
            max_matrix_distance,
        )?;
        self.costmatrix.release_costing();

        let options = request.options.clone().unwrap_or_default();
        let correlated = if options.sources.len() > options.targets.len() {
            &options.sources
        } else {
            &options.targets
        };
        let n = correlated.len().max(1);

        // any completely unreachable location means there is no connected path
        let mut time_costs: Vec<f32> = Vec::new();
        let mut reachable = true;
        let tds = request.matrix.as_ref().map_or(&[][..], |m| &m.times[..]);
        for (i, &t) in tds.iter().enumerate() {
            if i % n == 0 {
                if !reachable {
                    return Err(ValhallaError::new(441, &format!(" at index {}", i / n)));
                }
                reachable = false;
            }
            reachable = reachable || t != K_MAX_COST;
            time_costs.push(t);
        }

        let mut optimizer = Optimizer::new();
        optimizer.set_interrupt(self.interrupt.clone());
        let optimal_order = optimizer.solve(correlated.len() as u32, &time_costs)?;
        let locations = optimal_order
            .iter()
            .map(|&i| correlated[i as usize].clone())
            .collect();
        request
            .options
            .get_or_insert_with(Default::default)
            .locations = locations;

        costing_mut(&mut self.mode_costing, self.mode)?
            .base_mut()
            .set_hierarchy_limits(original_hierarchy_limits);
        Ok(())
    }
}
