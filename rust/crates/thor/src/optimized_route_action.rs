//! Port of `src/thor/optimized_route_action.cc`: a cost matrix between all locations, the
//! annealed visiting order, then the route through the reordered locations.

use graph_reader::GraphReader;
use proto::Api;
use proto::matrix::Algorithm;
use sif::{ModeCosting, TravelMode};

use crate::costmatrix::CostMatrix;
use crate::matrix_action::{HierarchyLimitsCheck, cost_mut};
use crate::matrixalgorithm::{K_MAX_COST, check_matrix_time};
use crate::optimizer::Optimizer;
use crate::pathalgorithm::{InterruptFn, Result};
use errors::ValhallaError;

/// `thor_worker_t::optimized_route`. `route` is `path_depart_at` (the route action), run on the
/// reordered `options.locations` with the original hierarchy limits restored.
#[allow(clippy::too_many_arguments)]
pub fn optimized_route(
    costmatrix: &mut CostMatrix,
    request: &mut Api,
    reader: &GraphReader,
    mode_costing: &mut ModeCosting,
    mode: TravelMode,
    max_matrix_distance: f32,
    interrupt: Option<InterruptFn>,
    hierarchy_check: HierarchyLimitsCheck<'_>,
    route: &mut dyn FnMut(&mut Api, &mut ModeCosting) -> Result<()>,
) -> Result<()> {
    crate::worker::ThorWorker::adjust_locations(request);
    let options = request.options.clone().unwrap_or_default();

    costmatrix.release_costing();
    let original_hierarchy_limits = {
        let cost = cost_mut(mode_costing, mode)?;
        let original = cost.base().hierarchy_limits().to_vec();
        // the C++ ignores whether a warning would be due here
        let _ = hierarchy_check(cost, &options);
        original
    };

    costmatrix.base.interrupt.clone_from(&interrupt);
    costmatrix.base.has_time = check_matrix_time(request, Algorithm::CostMatrix);
    costmatrix.source_to_target(request, reader, mode_costing, mode, max_matrix_distance)?;
    costmatrix.release_costing();

    let options = request.options.clone().unwrap_or_default();
    let correlated = if options.sources.len() > options.targets.len() {
        &options.sources
    } else {
        &options.targets
    };
    let n = correlated.len().max(1);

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
    optimizer.set_interrupt(interrupt);
    let optimal_order = optimizer.solve(correlated.len() as u32, &time_costs)?;
    let locations = optimal_order
        .iter()
        .map(|&i| correlated[i as usize].clone())
        .collect();
    request
        .options
        .get_or_insert_with(Default::default)
        .locations = locations;

    cost_mut(mode_costing, mode)?
        .base_mut()
        .set_hierarchy_limits(original_hierarchy_limits);

    route(request, mode_costing)
}
