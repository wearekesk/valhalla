//! `valhalla/meili/emission_cost_model.h`: the cost of a candidate from its squared distance to
//! the measurement.

use std::sync::Arc;

use crate::config;
use crate::error::{Error, Result};
use crate::pbf::edges;
use crate::shared::Shared;
use crate::state::StateContainer;
use crate::stateid::StateId;
use crate::viterbi_search::EmissionCostFn;

/// `EmissionCostModel`
#[derive(Debug)]
pub struct EmissionCostModel {
    container: Shared<StateContainer>,
    sigma_z: f32,
    inv_double_sq_sigma_z: f64,
}

impl EmissionCostModel {
    /// `EmissionCostModel(graphreader, container, sigma_z)`.
    ///
    /// # Errors
    /// A non-positive `sigma_z`.
    pub fn new(container: Shared<StateContainer>, sigma_z: f32) -> Result<Self> {
        if sigma_z <= 0.0 {
            return Err(Error::InvalidArgument(
                "Expect sigma_z to be positive".into(),
            ));
        }
        Ok(Self {
            container,
            sigma_z,
            inv_double_sq_sigma_z: f64::from(1.0f32 / (sigma_z * sigma_z * 2.0)),
        })
    }

    pub fn from_config(
        container: Shared<StateContainer>,
        config: &config::EmissionCost,
    ) -> Result<Self> {
        Self::new(container, config.sigma_z)
    }

    pub fn sigma_z(&self) -> f32 {
        self.sigma_z
    }

    /// `CalculateEmissionCost`
    pub fn calculate_emission_cost(&self, sq_distance: f32) -> f32 {
        (f64::from(sq_distance) * self.inv_double_sq_sigma_z) as f32
    }

    /// `operator()`: the first correlated edge's squared distance.
    pub fn cost(&self, stateid: StateId) -> f32 {
        let container = self.container.borrow();
        let distance = edges(container.state(stateid).candidate())[0].distance;
        self.calculate_emission_cost(distance as f32)
    }

    /// The model as a Viterbi emission cost closure.
    pub fn as_fn(self: &Arc<Self>) -> EmissionCostFn {
        let model = Arc::clone(self);
        Arc::new(move |stateid| model.cost(stateid))
    }
}
