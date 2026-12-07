//! Enum dispatch over every costing model, and the port of `valhalla/sif/costfactory.h`.
//!
//! [`Costing`] implements [`DynamicCost`] by matching on the model, so a search that holds a
//! `Costing` (rather than an `Arc<dyn DynamicCost>`) costs edges without virtual calls.

use std::sync::Arc;

use baldr::{
    AccessRestriction, ConditionalEvaluator, DirectedEdge, GraphId, GraphTile, LimitedGraphReader,
    NodeInfo, TimeInfo, TransitDeparture,
};
use proto::Options;
use proto::costing::Type;

use crate::autocost::{AutoCost, BusCost, TaxiCost};
use crate::bicyclecost::BicycleCost;
use crate::cost_constants::{Cost, InternalTurn, TravelMode};
use crate::dynamic_cost::{CostPtr, DynamicCost, DynamicCostBase, ModeCosting};
use crate::edge_label::EdgeLabel;
use crate::error::{Error, Result};
use crate::motorcyclecost::MotorcycleCost;
use crate::motorscootercost::MotorScooterCost;
use crate::nocost::NoCost;
use crate::parse::{costing_enum_name, costing_type_mapping};
use crate::pedestriancost::PedestrianCost;
use crate::transitcost::TransitCost;
use crate::truckcost::TruckCost;

/// One costing model. Variants are stored inline (not boxed) so dispatch needs no indirection.
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Costing {
    Auto(AutoCost),
    Bus(BusCost),
    Taxi(TaxiCost),
    Bicycle(BicycleCost),
    Pedestrian(PedestrianCost),
    Truck(TruckCost),
    Motorcycle(MotorcycleCost),
    MotorScooter(MotorScooterCost),
    Transit(TransitCost),
    NoCost(NoCost),
}

macro_rules! dispatch {
    ($self:expr, $c:ident => $e:expr) => {
        match $self {
            Costing::Auto($c) => $e,
            Costing::Bus($c) => $e,
            Costing::Taxi($c) => $e,
            Costing::Bicycle($c) => $e,
            Costing::Pedestrian($c) => $e,
            Costing::Truck($c) => $e,
            Costing::Motorcycle($c) => $e,
            Costing::MotorScooter($c) => $e,
            Costing::Transit($c) => $e,
            Costing::NoCost($c) => $e,
        }
    };
}

impl DynamicCost for Costing {
    #[inline]
    fn base(&self) -> &DynamicCostBase {
        dispatch!(self, c => c.base())
    }
    #[inline]
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        dispatch!(self, c => c.base_mut())
    }
    #[inline]
    fn allowed(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        tile: &GraphTile,
        edgeid: GraphId,
        current_time: u64,
        tz_index: u32,
        restriction_idx: &mut u8,
        destonly_access_restr_mask: &mut u8,
        edge_destonly: Option<&mut bool>,
    ) -> bool {
        dispatch!(self, c => c.allowed(
            edge,
            pred,
            tile,
            edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            edge_destonly,
        ))
    }
    #[inline]
    fn allowed_reverse(
        &self,
        edge: &DirectedEdge,
        pred: &EdgeLabel,
        opp_edge: &DirectedEdge,
        tile: &GraphTile,
        opp_edgeid: GraphId,
        current_time: u64,
        tz_index: u32,
        restriction_idx: &mut u8,
        destonly_access_restr_mask: &mut u8,
        edge_destonly: Option<&mut bool>,
    ) -> bool {
        dispatch!(self, c => c.allowed_reverse(
            edge,
            pred,
            opp_edge,
            tile,
            opp_edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            edge_destonly,
        ))
    }
    #[inline]
    fn edge_cost_transit(
        &self,
        edge: &DirectedEdge,
        departure: Option<&TransitDeparture>,
        curr_time: u32,
    ) -> Result<Cost> {
        dispatch!(self, c => c.edge_cost_transit(edge, departure, curr_time))
    }
    #[inline]
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost {
        dispatch!(self, c => c.edge_cost_at(edge, edgeid, tile, time_info, flow_sources))
    }
    #[inline]
    fn a_star_cost_factor(&self) -> f32 {
        dispatch!(self, c => c.a_star_cost_factor())
    }
    #[inline]
    fn allow_multi_pass(&self) -> bool {
        dispatch!(self, c => c.allow_multi_pass())
    }
    #[inline]
    fn pass(&self) -> u32 {
        dispatch!(self, c => c.pass())
    }
    #[inline]
    fn set_pass(&mut self, pass: u32) {
        dispatch!(self, c => c.set_pass(pass));
    }
    #[inline]
    fn get_max_transfer_distance_mm(&self) -> u32 {
        dispatch!(self, c => c.get_max_transfer_distance_mm())
    }
    #[inline]
    fn get_mode_factor(&self) -> f32 {
        dispatch!(self, c => c.get_mode_factor())
    }
    #[inline]
    fn access_mode(&self) -> u32 {
        dispatch!(self, c => c.access_mode())
    }
    #[inline]
    fn allowed_node(&self, node: &NodeInfo) -> bool {
        dispatch!(self, c => c.allowed_node(node))
    }
    #[inline]
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        dispatch!(self, c => c.allowed_edge(edge, tile, edgeid, disallow_mask))
    }
    #[inline]
    fn is_accessible(&self, edge: &DirectedEdge) -> bool {
        dispatch!(self, c => c.is_accessible(edge))
    }
    #[inline]
    fn mode_specific_allowed(&self, restriction: &AccessRestriction) -> bool {
        dispatch!(self, c => c.mode_specific_allowed(restriction))
    }
    #[inline]
    fn edge_cost(&self, edge: &DirectedEdge, edgeid: GraphId, tile: &GraphTile) -> Cost {
        dispatch!(self, c => c.edge_cost(edge, edgeid, tile))
    }
    #[inline]
    fn transition_cost(
        &self,
        edge: &DirectedEdge,
        node: &NodeInfo,
        pred: &EdgeLabel,
        tile: &GraphTile,
        reader: &dyn LimitedGraphReader,
        edge_destonly: bool,
    ) -> Cost {
        dispatch!(self, c => c.transition_cost(edge, node, pred, tile, reader, edge_destonly))
    }
    #[inline]
    fn transition_cost_reverse(
        &self,
        idx: u32,
        node: &NodeInfo,
        opp_edge: &DirectedEdge,
        opp_pred_edge: &DirectedEdge,
        pred_label: &EdgeLabel,
        tile: &GraphTile,
        reader: &dyn LimitedGraphReader,
        has_measured_speed: bool,
        internal_turn: InternalTurn,
        opp_edge_destonly: bool,
    ) -> Cost {
        dispatch!(self, c => c.transition_cost_reverse(
            idx,
            node,
            opp_edge,
            opp_pred_edge,
            pred_label,
            tile,
            reader,
            has_measured_speed,
            internal_turn,
            opp_edge_destonly,
        ))
    }
    #[inline]
    fn evaluate_restrictions(
        &self,
        access_mode: u32,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
        current_time: u64,
        tz_index: u32,
        restriction_idx: &mut u8,
        destonly_access_restr_mask: &mut u8,
        pred_destonly: bool,
        edge_destonly: Option<&mut bool>,
    ) -> bool {
        dispatch!(self, c => c.evaluate_restrictions(
            access_mode,
            edge,
            tile,
            edgeid,
            current_time,
            tz_index,
            restriction_idx,
            destonly_access_restr_mask,
            pred_destonly,
            edge_destonly,
        ))
    }
    #[inline]
    fn meets_access_restrictions(
        &self,
        edge: &DirectedEdge,
        tile: &GraphTile,
        edgeid: GraphId,
    ) -> bool {
        dispatch!(self, c => c.meets_access_restrictions(edge, tile, edgeid))
    }
    #[inline]
    fn partial_edge_cost_at(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        time_info: &TimeInfo,
        flow_sources: &mut u8,
        start: f32,
        end: f32,
    ) -> Cost {
        dispatch!(self, c => c.partial_edge_cost_at(edge, edgeid, tile, time_info, flow_sources, start, end))
    }
    #[inline]
    fn partial_edge_cost(
        &self,
        edge: &DirectedEdge,
        edgeid: GraphId,
        tile: &GraphTile,
        start: f32,
        end: f32,
    ) -> Cost {
        dispatch!(self, c => c.partial_edge_cost(edge, edgeid, tile, start, end))
    }
    #[inline]
    fn is_closed(&self, edge: &DirectedEdge, tile: &GraphTile) -> bool {
        dispatch!(self, c => c.is_closed(edge, tile))
    }
    #[inline]
    fn transfer_cost(&self) -> Cost {
        dispatch!(self, c => c.transfer_cost())
    }
    #[inline]
    fn default_transfer_cost(&self) -> Cost {
        dispatch!(self, c => c.default_transfer_cost())
    }
    #[inline]
    fn unit_size(&self) -> u32 {
        dispatch!(self, c => c.unit_size())
    }
    fn set_allow_destination_only(&mut self, allow: bool) {
        dispatch!(self, c => c.set_allow_destination_only(allow));
    }
    fn set_allow_transit_connections(&mut self, allow: bool) {
        dispatch!(self, c => c.set_allow_transit_connections(allow));
    }
    #[inline]
    fn travel_type(&self) -> u8 {
        dispatch!(self, c => c.travel_type())
    }
    #[inline]
    fn wheelchair(&self) -> bool {
        dispatch!(self, c => c.wheelchair())
    }
    #[inline]
    fn bicycle(&self) -> bool {
        dispatch!(self, c => c.bicycle())
    }
    fn add_to_exclude_list(&mut self, tile: &GraphTile) {
        dispatch!(self, c => c.add_to_exclude_list(tile));
    }
    #[inline]
    fn is_excluded_edge(&self, tile: &GraphTile, edge: &DirectedEdge) -> bool {
        dispatch!(self, c => c.is_excluded_edge(tile, edge))
    }
    #[inline]
    fn is_excluded_node(&self, tile: &GraphTile, node: &NodeInfo) -> bool {
        dispatch!(self, c => c.is_excluded_node(tile, node))
    }
    #[inline]
    fn bss_cost(&self) -> Cost {
        dispatch!(self, c => c.bss_cost())
    }
    fn set_use_tracks(&mut self, use_tracks: f32) {
        dispatch!(self, c => c.set_use_tracks(use_tracks));
    }
    fn set_use_living_streets(&mut self, use_living_streets: f32) {
        dispatch!(self, c => c.set_use_living_streets(use_living_streets));
    }
    fn set_use_lit(&mut self, use_lit: f32) {
        dispatch!(self, c => c.set_use_lit(use_lit));
    }
    fn set_use_curvature(&mut self, use_curvature: f32) {
        dispatch!(self, c => c.set_use_curvature(use_curvature));
    }
    fn get_base_costs(&mut self, costing: &proto::Costing) {
        dispatch!(self, c => c.get_base_costs(costing));
    }
}

/// `CostFactory`: builds a costing model from its request options. Timed restrictions are
/// evaluated by the evaluator every created costing shares.
#[derive(Clone)]
pub struct CostFactory {
    evaluator: Arc<dyn ConditionalEvaluator>,
}

impl std::fmt::Debug for CostFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CostFactory").finish_non_exhaustive()
    }
}

/// The factory C++ has: timed restrictions are evaluated against the timezone database.
impl Default for CostFactory {
    fn default() -> Self {
        Self::new(Arc::new(baldr::TzConditionalEvaluator))
    }
}

impl CostFactory {
    #[must_use]
    pub fn new(evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        Self { evaluator }
    }

    /// `Create(const Costing&)` as an enum, for callers that want static dispatch.
    pub fn create_model(&self, costing: &proto::Costing) -> Result<Costing> {
        let ev = Arc::clone(&self.evaluator);
        Ok(match Type::try_from(costing.r#type) {
            Ok(Type::Auto) => Costing::Auto(AutoCost::new(costing, ev)),
            Ok(Type::Bicycle) => Costing::Bicycle(BicycleCost::new(costing, ev)),
            Ok(Type::Bus) => Costing::Bus(BusCost::new(costing, ev)),
            Ok(Type::Taxi) => Costing::Taxi(TaxiCost::new(costing, ev)),
            Ok(Type::MotorScooter) => Costing::MotorScooter(MotorScooterCost::new(costing, ev)),
            Ok(Type::Motorcycle) => Costing::Motorcycle(MotorcycleCost::new(costing, ev)),
            Ok(Type::Pedestrian) => Costing::Pedestrian(PedestrianCost::new(costing, ev)),
            Ok(Type::Truck) => Costing::Truck(TruckCost::new(costing, ev)),
            Ok(Type::Transit) => Costing::Transit(TransitCost::new(costing, ev)),
            // multimodal, bikeshare and auto_pedestrian are dummies so they behave like the rest
            Ok(Type::Multimodal | Type::None | Type::Bikeshare | Type::AutoPedestrian) => {
                Costing::NoCost(NoCost::new(costing, ev))
            }
            Err(_) => {
                return Err(Error::runtime(format!(
                    "No costing method found for '{}'",
                    ""
                )));
            }
        })
    }

    /// `Create(const Costing&)`.
    pub fn create(&self, costing: &proto::Costing) -> Result<CostPtr> {
        Ok(Arc::new(self.create_model(costing)?))
    }

    /// `Create(Costing::Type)`: a costing with default (unparsed) options.
    pub fn create_type(&self, costing_type: Type) -> Result<CostPtr> {
        let costing = proto::Costing {
            r#type: costing_type as i32,
            ..Default::default()
        };
        self.create(&costing)
    }

    /// `Create(const Options&)`: the costing of the request's costing type.
    pub fn create_from_options(&self, options: &Options) -> Result<CostPtr> {
        let costing = options
            .costings
            .get(&options.costing_type)
            .ok_or_else(|| Error::runtime("No costing options provided to cost factory"))?;
        self.create(costing)
    }

    /// `CreateModeCosting`: one costing per travel mode the request needs, and the travel mode
    /// the search starts in.
    pub fn create_mode_costing(&self, options: &Options) -> Result<(ModeCosting, TravelMode)> {
        let costing_type = Type::try_from(options.costing_type)
            .map_err(|_| Error::runtime("No costing method found for ''"))?;
        let mut models: [Option<Costing>; TravelMode::MaxTravelMode.0 as usize] =
            Default::default();
        let mut mode = TravelMode::MaxTravelMode;
        for &t in costing_type_mapping(costing_type) {
            let costing = options.costings.get(&(t as i32)).ok_or_else(|| {
                Error::runtime(format!(
                    "No costing options provided for '{}'",
                    costing_enum_name(t)
                ))
            })?;
            let cost = self.create_model(costing)?;
            mode = cost.base().travel_mode();
            models[mode.0 as usize] = Some(cost);
        }
        if matches!(
            costing_type,
            Type::Multimodal | Type::Transit | Type::Bikeshare
        ) {
            mode = TravelMode::Pedestrian;
            if let Some(c) = models[mode.0 as usize].as_mut() {
                c.base_mut()
                    .set_project_on_bss_connection(costing_type == Type::Bikeshare);
            }
        } else if costing_type == Type::AutoPedestrian {
            mode = TravelMode::Drive;
        }
        if mode == TravelMode::MaxTravelMode {
            return Err(Error::runtime(format!(
                "sif::CostFactory couldn't find a valid TravelMode for {}",
                costing_enum_name(costing_type)
            )));
        }
        let mode_costing: ModeCosting = models.map(|m| m.map(|c| Arc::new(c) as CostPtr));
        Ok((mode_costing, mode))
    }
}
