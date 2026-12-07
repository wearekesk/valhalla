//! Port of `src/sif/nocost.cc`: costing by length only, every edge but shortcuts allowed.

use std::sync::Arc;

use baldr::{
    ConditionalEvaluator, DirectedEdge, GraphId, GraphTile, K_ALL_ACCESS, LimitedGraphReader,
    NodeInfo, TimeInfo, TransitDeparture,
};
use proto::Costing;
use proto::costing::Type;
use serde_json::Value;

use crate::cost_constants::{Cost, InternalTurn, TravelMode};
use crate::dynamic_cost::{DynamicCost, DynamicCostBase};
use crate::edge_label::EdgeLabel;
use crate::error::{Error, Result};
use crate::options_ext::CostingExt;
use crate::parse::{Warnings, costing_enum_name};

/// `NoCost`.
#[derive(Clone, Debug)]
pub struct NoCost {
    pub base: DynamicCostBase,
}

impl NoCost {
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        Self {
            base: DynamicCostBase::new(
                costing,
                TravelMode::Drive,
                u32::from(K_ALL_ACCESS),
                false,
                evaluator,
            ),
        }
    }
}

impl DynamicCost for NoCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn allowed(
        &self,
        edge: &DirectedEdge,
        _pred: &EdgeLabel,
        _tile: &GraphTile,
        _edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        !edge.is_shortcut()
    }
    fn allowed_reverse(
        &self,
        _edge: &DirectedEdge,
        _pred: &EdgeLabel,
        opp_edge: &DirectedEdge,
        _tile: &GraphTile,
        _opp_edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        !opp_edge.is_shortcut()
    }
    fn allowed_node(&self, _node: &NodeInfo) -> bool {
        true
    }
    fn is_accessible(&self, _edge: &DirectedEdge) -> bool {
        true
    }
    fn is_closed(&self, _edge: &DirectedEdge, _tile: &GraphTile) -> bool {
        false
    }
    fn edge_cost_transit(
        &self,
        _: &DirectedEdge,
        _: Option<&TransitDeparture>,
        _: u32,
    ) -> Result<Cost> {
        Err(Error::runtime(
            "NoCost::EdgeCost does not support transit edges",
        ))
    }
    #[inline]
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        _: GraphId,
        _: &GraphTile,
        _: &TimeInfo,
        _: &mut u8,
    ) -> Cost {
        Cost::new(edge.length() as f32, edge.length() as f32)
    }
    fn transition_cost(
        &self,
        _edge: &DirectedEdge,
        _node: &NodeInfo,
        _pred: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        _edge_destonly: bool,
    ) -> Cost {
        Cost::default()
    }
    fn transition_cost_reverse(
        &self,
        _idx: u32,
        _node: &NodeInfo,
        _opp_edge: &DirectedEdge,
        _opp_pred_edge: &DirectedEdge,
        _pred_label: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        _has_measured_speed: bool,
        _internal_turn: InternalTurn,
        _opp_edge_destonly: bool,
    ) -> Cost {
        Cost::default()
    }
    fn a_star_cost_factor(&self) -> f32 {
        1.0
    }
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        _tile: &GraphTile,
        _edgeid: GraphId,
        _disallow_mask: u16,
    ) -> bool {
        !(edge.is_shortcut() || edge.is_transit_line())
    }
}

/// `ParseNoCostOptions`: nothing to parse beyond the type and name.
pub fn parse_no_cost_options(
    _doc: &Value,
    _costing_options_key: &str,
    c: &mut Costing,
    _warnings: &mut Warnings,
) {
    c.set_costing_type(Type::None);
    c.set_name(costing_enum_name(Type::None).to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;
    use baldr::ConditionalTime;

    struct NoTime;
    impl ConditionalEvaluator for NoTime {
        fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
            false
        }
    }

    #[test]
    fn length_cost_and_shortcuts() {
        let mut c = Costing::default();
        parse_no_cost_options(&Value::Null, "", &mut c, &mut Warnings::new());
        assert_eq!(c.costing_type(), Type::None);
        assert_eq!(c.name(), "none");
        let nc = NoCost::new(&c, Arc::new(NoTime));
        assert_eq!(nc.base.travel_mode(), TravelMode::Drive);
        assert_eq!(nc.access_mode(), u32::from(K_ALL_ACCESS));
        let mut e = DirectedEdge::default();
        e.set_length(123.0).unwrap();
        assert!(nc.is_accessible(&e));
        assert!(nc.edge_cost_transit(&e, None, 0).is_err());
        assert!(nc.allowed_node(&NodeInfo::default()));
        assert_eq!(nc.a_star_cost_factor(), 1.0);
    }
}
