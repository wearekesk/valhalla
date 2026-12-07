// Auto/motorcar costing model.
// Ported from valhalla/sif/autocost.h and autocost.cc

use crate::cost_constants::CostModel;

/// Auto costing configuration.
#[derive(Debug, Default)]
pub struct AutoCost {
    /// DynamicCost holds all the state
    inner: crate::dynamic_cost::DynamicCost,
}

impl AutoCost {
    pub fn new() -> Self {
        Self {
            inner: crate::cost_factory::create_auto_cost(),
        }
    }
}

impl CostModel for AutoCost {
    fn travel_mode(&self) -> crate::cost_constants::TravelMode {
        self.inner.travel_mode()
    }

    fn allowed(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        self.inner.allowed(edge)
    }

    fn edge_cost(&self, edge: &crate::edge_label::EdgeLabel) -> crate::cost_constants::Cost {
        self.inner.edge_cost(edge)
    }

    fn transition_cost(
        &self,
        pred: &crate::edge_label::EdgeLabel,
        cur: &crate::edge_label::EdgeLabel,
    ) -> crate::cost_constants::Cost {
        self.inner.transition_cost(pred, cur)
    }

    fn transition_cost_reverse(
        &self,
        pred: &crate::edge_label::EdgeLabel,
        cur: &crate::edge_label::EdgeLabel,
    ) -> crate::cost_constants::Cost {
        self.inner.transition_cost_reverse(pred, cur)
    }

    fn restricted(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        self.inner.restricted(edge)
    }

    fn evaluate_restrictions(&self, edge: &crate::edge_label::EdgeLabel) -> bool {
        self.inner.evaluate_restrictions(edge)
    }

    fn maneuver_penalty(&self) -> f32 {
        self.inner.maneuver_penalty()
    }

    fn alley_penalty(&self) -> f32 {
        self.inner.alley_penalty()
    }

    fn destination_only_penalty(&self) -> f32 {
        self.inner.destination_only_penalty()
    }
}
