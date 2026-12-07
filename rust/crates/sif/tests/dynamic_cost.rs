//! The base-class behaviour of `DynamicCost`, exercised through a minimal model.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::cast_sign_loss,
    clippy::unreadable_literal,
    clippy::float_cmp
)]

use std::sync::Arc;

use baldr::graph_tile_header::GraphTileHeader;
use baldr::{
    ComplexRestriction, ConditionalEvaluator, ConditionalTime, DirectedEdge, GraphId, GraphTile,
    NodeInfo, NodeType, RestrictionType, TimeInfo, TransitDeparture, Use,
};
use proto::costing::{HasOptions, Options, options as opt};
use proto::{CostFactorEdge, Costing, HierarchyLimits};
use sif::dynamic_cost::{
    CostEdge, CustomCost, K_CURVATURE_FACTOR, K_DENSITY_FACTOR, K_DISALLOW_SHORTCUT, K_SPEED_FACTOR,
};
use sif::{Cost, DynamicCost, DynamicCostBase, EdgeLabel, InternalTurn, TravelMode};

struct Fixed(bool);
impl ConditionalEvaluator for Fixed {
    fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
        self.0
    }
}

struct Mock {
    base: DynamicCostBase,
}

impl DynamicCost for Mock {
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
        self.is_accessible(edge)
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
        self.is_accessible(opp_edge)
    }
    fn edge_cost_transit(
        &self,
        _edge: &DirectedEdge,
        _departure: Option<&TransitDeparture>,
        _curr_time: u32,
    ) -> sif::Result<Cost> {
        Ok(Cost::default())
    }
    fn edge_cost_at(
        &self,
        edge: &DirectedEdge,
        _: GraphId,
        _: &GraphTile,
        _: &TimeInfo,
        flow_sources: &mut u8,
    ) -> Cost {
        *flow_sources = 1;
        Cost::new(edge.length() as f32, edge.length() as f32 / 10.0)
    }
    fn a_star_cost_factor(&self) -> f32 {
        1.0
    }
}

fn costing(options: Options) -> Costing {
    Costing {
        r#type: proto::costing::Type::Auto as i32,
        has_options: Some(HasOptions::Options(options)),
        ..Default::default()
    }
}

fn mock(options: Options, active: bool) -> Mock {
    let c = costing(options);
    let mut m = Mock {
        base: DynamicCostBase::new(&c, TravelMode::Drive, 1, true, Arc::new(Fixed(active))),
    };
    m.get_base_costs(&c);
    m
}

#[test]
fn constant_tables() {
    assert_eq!(K_SPEED_FACTOR[0], 3600.0);
    assert_eq!(K_SPEED_FACTOR[36], (3600.0f32 * 0.001) / 36.0);
    assert_eq!(K_SPEED_FACTOR[252], (3600.0f32 * 0.001) / 252.0);
    assert_eq!(K_DENSITY_FACTOR[15], 0.85 + 15.0 * 0.025);
    assert_eq!(K_CURVATURE_FACTOR[10][0], 1.0);
    assert_eq!(K_CURVATURE_FACTOR[20][0], 7.0);
    assert_eq!(K_CURVATURE_FACTOR[20][15], 1.0);
}

#[test]
fn base_costs_from_options() {
    let o = Options {
        has_use_ferry: Some(opt::HasUseFerry::UseFerry(0.25)),
        has_ferry_cost: Some(opt::HasFerryCost::FerryCost(300.0)),
        has_gate_cost: Some(opt::HasGateCost::GateCost(30.0)),
        has_gate_penalty: Some(opt::HasGatePenalty::GatePenalty(300.0)),
        has_private_access_penalty: Some(opt::HasPrivateAccessPenalty::PrivateAccessPenalty(450.0)),
        has_use_tracks: Some(opt::HasUseTracks::UseTracks(0.25)),
        has_use_curvature: Some(opt::HasUseCurvature::UseCurvature(1.0)),
        has_top_speed: Some(opt::HasTopSpeed::TopSpeed(120.9)),
        exclude_tolls: true,
        ..Default::default()
    };
    let m = mock(o, false);
    let b = m.base();
    // use_ferry < 0.5: penalty = (uint32_t)(6h * (1 - 2 * use_ferry)), factor = 10 - 18 * use_ferry
    assert_eq!(b.ferry_transition_cost, Cost::new(300.0 + 10800.0, 300.0));
    assert_eq!(b.ferry_factor, 10.0 - 0.25 * 18.0);
    assert_eq!(b.gate_cost, Cost::new(330.0, 30.0));
    assert_eq!(b.private_access_cost, Cost::new(480.0, 30.0));
    assert_eq!(b.track_penalty, 300.0 * 0.5);
    assert_eq!(b.track_factor, 4.0 - 2.0 * 0.25 * 3.0);
    assert_eq!(b.curvature_step, 20);
    assert_eq!(b.top_speed, 120);
    assert!(b.exclude_tolls && b.has_excludes);
    assert_eq!(b.hierarchy_limits().len(), 3);
    assert!(b.default_hierarchy_limits);
    assert_eq!(b.hierarchy_limits()[1].max_up_transitions, u32::MAX);
}

#[test]
fn hierarchy_limits_and_relaxing() {
    let mut o = Options::default();
    o.hierarchy_limits.insert(
        1,
        HierarchyLimits {
            up_transition_count: 7,
            max_up_transitions: 400,
            expand_within_dist: 100_000.0,
        },
    );
    let mut m = mock(o, false);
    assert!(!m.base().default_hierarchy_limits);
    assert_eq!(m.base().hierarchy_limits()[1].up_transition_count, 0);
    m.base_mut().relax_hierarchy_limits(true);
    assert_eq!(m.base().hierarchy_limits()[1].max_up_transitions, 3200);
    assert_eq!(m.base().hierarchy_limits()[1].expand_within_dist, 200_000.0);
    assert_eq!(m.base().hierarchy_limits()[0].max_up_transitions, u32::MAX);
}

#[test]
fn access_checks() {
    let m = mock(Options::default(), false);
    let mut e = DirectedEdge::default();
    e.set_forwardaccess(1);
    let tile_bytes = empty_tile();
    let tile = GraphTile::new(GraphId::new(0, 2, 0), tile_bytes).unwrap();
    assert!(m.allowed_edge(&e, &tile, GraphId::INVALID, 0));
    e.set_shortcut(1);
    assert!(!m.allowed_edge(&e, &tile, GraphId::INVALID, K_DISALLOW_SHORTCUT));
    e.set_use(Use::Construction);
    assert!(!m.allowed_edge(&e, &tile, GraphId::INVALID, 0));
    e.set_forwardaccess(2);
    assert!(!m.is_accessible(&e));

    let mut n = NodeInfo::default();
    n.set_access(1);
    assert!(m.allowed_node(&n));
    n.set_access(2);
    assert!(!m.allowed_node(&n));
}

#[test]
fn base_transition_cost_terms() {
    let o = Options {
        has_gate_cost: Some(opt::HasGateCost::GateCost(30.0)),
        has_gate_penalty: Some(opt::HasGatePenalty::GatePenalty(300.0)),
        has_alley_penalty: Some(opt::HasAlleyPenalty::AlleyPenalty(5.0)),
        has_maneuver_penalty: Some(opt::HasManeuverPenalty::ManeuverPenalty(7.0)),
        has_destination_only_penalty: Some(opt::HasDestinationOnlyPenalty::DestinationOnlyPenalty(
            600.0,
        )),
        ..Default::default()
    };
    let m = mock(o, false);
    let mut node = NodeInfo::default();
    node.set_type(NodeType::Gate);
    let mut edge = DirectedEdge::default();
    edge.set_use(Use::Alley);
    edge.set_dest_only(true);
    let pred_edge = DirectedEdge::default();
    let pred = EdgeLabel::new(
        0,
        GraphId::new(0, 2, 0),
        &pred_edge,
        Cost::default(),
        0.0,
        TravelMode::Drive,
        0,
        0,
        false,
        false,
        InternalTurn::NoTurn,
        0,
        false,
        false,
        0,
    );
    let c = m
        .base()
        .base_transition_cost(&node, &edge, &pred, 0, false, false);
    // gate (30 + 300, 30), dest-only 600, alley 5, name change 7
    assert_eq!(c, Cost::new(330.0 + 600.0 + 5.0 + 7.0, 30.0));
    // same terms when the predecessor is the opposing edge of a reverse search
    assert_eq!(
        m.base()
            .base_transition_cost(&node, &edge, &pred_edge, 0, false, false),
        c
    );
}

#[test]
fn linear_cost_factors() {
    let mut cc = CustomCost {
        ranges: vec![
            CostEdge {
                start: 0.5,
                end: 1.0,
                factor: 3.0,
            },
            CostEdge {
                start: 0.0,
                end: 0.25,
                factor: 0.5,
            },
        ],
        ..Default::default()
    };
    assert_eq!(cc.sort_and_find_smallest(), 0.5);
    assert_eq!(cc.ranges[0].start, 0.0);
    assert_eq!(cc.avg_factor, 0.25 * 0.5 + 0.5 * 3.0 + 0.25);

    let id = GraphId::new(3, 2, 1);
    let o = Options {
        cost_factor_edges: vec![
            CostFactorEdge {
                id: id.value,
                factor: 2.0,
                start: 0.0,
                end: 0.5,
                allow_types: 0,
            },
            CostFactorEdge {
                id: GraphId::new(4, 2, 1).value,
                factor: 0.0,
                start: 0.25,
                end: 1.0,
                allow_types: 0,
            },
        ],
        ..Default::default()
    };
    let m = mock(o, false);
    let b = m.base();
    assert_eq!(b.edge_factor(id), 1.5);
    assert_eq!(b.partial_edge_factor(id, 0.0, 1.0), 1.5);
    assert_eq!(b.partial_edge_factor(id, 0.0, 0.5), 2.0);
    assert!(b.is_user_avoid_edge(GraphId::new(4, 2, 1)));
    assert!(b.avoid_as_origin_edge(GraphId::new(4, 2, 1), 0.2));
    assert!(!b.avoid_as_origin_edge(GraphId::new(4, 2, 1), 0.3));
    assert_eq!(b.min_linear_cost_factor, 1.0);
}

fn tile_with_section(restrictions: &[u8]) -> bytes::Bytes {
    let mut h = GraphTileHeader::default();
    h.set_graphid(GraphId::new(0, 2, 0));
    let start = 272u32;
    let end = start + restrictions.len() as u32;
    h.set_complex_restriction_forward_offset(start);
    h.set_complex_restriction_reverse_offset(end);
    h.set_edgeinfo_offset(end);
    h.set_textlist_offset(end);
    h.set_lane_connectivity_offset(end);
    h.set_end_offset(end);
    let mut out = bytemuck::bytes_of(&h).to_vec();
    out.extend_from_slice(restrictions);
    bytes::Bytes::from(out)
}

fn empty_tile() -> bytes::Bytes {
    tile_with_section(&[])
}

#[test]
fn restricted_walks_vias() {
    let a = GraphId::new(0, 2, 10);
    let v = GraphId::new(0, 2, 11);
    let e_id = GraphId::new(0, 2, 12);
    let mut cr = ComplexRestriction::default();
    cr.set_from_id(a);
    cr.set_to_id(e_id);
    cr.set_type(RestrictionType::NoLeftTurn);
    cr.set_modes(1);
    cr.set_via_count(1);
    let mut section = bytemuck::bytes_of(&cr).to_vec();
    section.extend_from_slice(&v.value.to_le_bytes());

    let plain = DirectedEdge::default();
    let label = |pred: u32, id: GraphId| {
        EdgeLabel::new(
            pred,
            id,
            &plain,
            Cost::default(),
            0.0,
            TravelMode::Drive,
            0,
            0,
            false,
            false,
            InternalTurn::NoTurn,
            0,
            false,
            false,
            0,
        )
    };
    let labels = vec![label(baldr::K_INVALID_LABEL, a), label(0, v)];
    let mut edge = DirectedEdge::default();
    edge.set_end_restriction(1);

    let tile = GraphTile::new(GraphId::new(0, 2, 0), tile_with_section(&section)).unwrap();
    let m = mock(Options::default(), false);
    let mut reset = Vec::new();
    let mut on_reset = |id: GraphId| reset.push(id);
    assert!(m.base().restricted(
        &edge,
        &labels[1],
        &labels,
        &tile,
        e_id,
        true,
        Some(&mut on_reset),
        0,
        0
    ));
    assert_eq!(reset, vec![v]);

    // a different via does not match
    let other = vec![
        label(baldr::K_INVALID_LABEL, a),
        label(0, GraphId::new(0, 2, 99)),
    ];
    assert!(
        !m.base()
            .restricted(&edge, &other[1], &other, &tile, e_id, true, None, 0, 0)
    );
    // without the end-restriction bit for this mode nothing is checked
    let mut free = edge;
    free.set_end_restriction(2);
    assert!(
        !m.base()
            .restricted(&free, &labels[1], &labels, &tile, e_id, true, None, 0, 0)
    );

    // timed restrictions need a time and an active condition
    cr.set_dt(true);
    let mut section = bytemuck::bytes_of(&cr).to_vec();
    section.extend_from_slice(&v.value.to_le_bytes());
    let tile = GraphTile::new(GraphId::new(0, 2, 0), tile_with_section(&section)).unwrap();
    assert!(
        !m.base()
            .restricted(&edge, &labels[1], &labels, &tile, e_id, true, None, 0, 0)
    );
    assert!(!m.base().restricted(
        &edge,
        &labels[1],
        &labels,
        &tile,
        e_id,
        true,
        None,
        1_700_000_000,
        1
    ));
    let active = mock(Options::default(), true);
    assert!(active.base().restricted(
        &edge,
        &labels[1],
        &labels,
        &tile,
        e_id,
        true,
        None,
        1_700_000_000,
        1
    ));
}

#[test]
fn default_edge_cost_uses_invalid_time() {
    let m = mock(Options::default(), false);
    let tile = GraphTile::new(GraphId::new(0, 2, 0), empty_tile()).unwrap();
    let mut e = DirectedEdge::default();
    e.set_length(100.0).unwrap();
    assert_eq!(
        m.edge_cost(&e, GraphId::INVALID, &tile),
        Cost::new(100.0, 10.0)
    );
    let p = m.partial_edge_cost(&e, GraphId::INVALID, &tile, 0.25, 0.75);
    assert_eq!(p, Cost::new(50.0, 5.0));
    assert_eq!(
        m.transition_cost_reverse(
            0,
            &NodeInfo::default(),
            &e,
            &e,
            &EdgeLabel::default(),
            &tile,
            &NoTiles,
            false,
            InternalTurn::NoTurn,
            false
        ),
        Cost::default()
    );
}

struct NoTiles;
impl baldr::LimitedGraphReader for NoTiles {
    fn get_graph_tile(&self, _: GraphId) -> Option<baldr::GraphTilePtr> {
        None
    }
}
