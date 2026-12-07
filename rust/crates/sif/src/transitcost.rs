//! Port of `src/sif/transitcost.cc`: costing of the transit legs of multimodal routes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use baldr::{
    ConditionalEvaluator, DirectedEdge, GraphId, GraphTile, K_PEDESTRIAN_ACCESS,
    LimitedGraphReader, NodeInfo, TimeInfo, TransitDeparture, Use,
};
use proto::costing::Type;
use proto::{Costing, FilterAction};
use serde_json::Value;

use crate::cost_constants::{Cost, TravelMode};
use crate::dynamic_cost::{
    DynamicCost, DynamicCostBase, K_MAX_FACTOR, K_MAX_PENALTY, K_MIN_FACTOR, RangedDefault,
};
use crate::edge_label::EdgeLabel;
use crate::error::{Error, Result};
use crate::json;
use crate::options_ext::{CostingExt, OptionsExt};
use crate::parse::{
    Warnings, costing_enum_name, json_pbf_default, json_pbf_ranged_default, pbf_oneof, pbf_v2,
};

const K_UNIT_SIZE: u32 = 1;
const K_IMPOSSIBLE_COST: Cost = Cost::new(10_000_000.0, 10_000_000.0);

const K_MODE_FACTOR: f32 = 1.0;
const K_DEFAULT_TRANSFER_COST: f32 = 15.0;
const K_DEFAULT_TRANSFER_PENALTY: f32 = 300.0;
const K_DEFAULT_USE_BUS: f32 = 0.3;
const K_DEFAULT_USE_RAIL: f32 = 0.6;
const K_DEFAULT_USE_TRANSFERS: f32 = 0.3;

pub const K_MODE_FACTOR_RANGE: RangedDefault<f32> = RangedDefault {
    min: K_MIN_FACTOR,
    def: K_MODE_FACTOR,
    max: K_MAX_FACTOR,
};
pub const K_USE_BUS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_BUS,
    max: 1.0,
};
pub const K_USE_RAIL_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_RAIL,
    max: 1.0,
};
pub const K_USE_TRANSFERS_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_USE_TRANSFERS,
    max: 1.0,
};
pub const K_TRANSFER_COST_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_TRANSFER_COST,
    max: K_MAX_PENALTY,
};
pub const K_TRANSFER_PENALTY_RANGE: RangedDefault<f32> = RangedDefault {
    min: 0.0,
    def: K_DEFAULT_TRANSFER_PENALTY,
    max: K_MAX_PENALTY,
};

/// The onestop id lookups `GraphTile::AssociateOneStopIds` builds for transit tiles.
// port: baldr::GraphTile::GetStopOneStops / GetRouteOneStops / GetOperatorOneStops
struct OneStops {
    stops: HashMap<String, GraphId>,
    routes: HashMap<String, Vec<GraphId>>,
    operators: HashMap<String, Vec<GraphId>>,
}

impl OneStops {
    fn new(tile: &GraphTile) -> Self {
        let mut s = Self {
            stops: HashMap::new(),
            routes: HashMap::new(),
            operators: HashMap::new(),
        };
        let graphid = tile.id();
        // only transit tiles (level 3) carry onestop ids
        if graphid.level() != 3 {
            return s;
        }
        for (i, stop) in tile.transit_stops().iter().enumerate() {
            if let Ok(name) = tile.get_name(stop.one_stop_offset()) {
                s.stops.insert(
                    name,
                    GraphId::new(graphid.tileid(), graphid.level(), i as u32),
                );
            }
        }
        let routes = tile.transit_routes();
        for dep in tile.transit_departures() {
            let Some(t) = routes.get(dep.routeindex() as usize) else {
                continue;
            };
            let line = GraphId::new(graphid.tileid(), graphid.level(), dep.lineid());
            if let Ok(route_one_stop) = tile.get_name(t.one_stop_offset()) {
                s.routes.entry(route_one_stop).or_default().push(line);
            }
            // operators contain all of their route's tile_line pairs
            if let Ok(op_one_stop) = tile.get_name(t.op_by_onestop_id_offset()) {
                s.operators.entry(op_one_stop).or_default().push(line);
            }
        }
        s
    }
}

/// `TransitCost`.
#[derive(Clone, Debug)]
pub struct TransitCost {
    pub base: DynamicCostBase,
    pub wheelchair: bool,
    pub bicycle: bool,
    pub mode_factor: f32,
    pub use_bus: f32,
    pub use_rail: f32,
    pub bus_factor: f32,
    pub rail_factor: f32,
    pub use_transfers: f32,
    pub transfer_factor: f32,
    pub transfer_cost: f32,
    pub transfer_penalty: f32,
    /// `float` in C++; converted to the level of the GraphIds it builds.
    pub transit_tile_level: f32,
    pub stop_exclude_onestops: HashSet<String>,
    pub stop_include_onestops: HashSet<String>,
    pub operator_exclude_onestops: HashSet<String>,
    pub operator_include_onestops: HashSet<String>,
    pub route_exclude_onestops: HashSet<String>,
    pub route_include_onestops: HashSet<String>,
    pub exclude_routes: HashSet<GraphId>,
    pub exclude_stops: HashSet<GraphId>,
}

fn add_filter(
    action: i32,
    ids: &[String],
    exclude: &mut HashSet<String>,
    include: &mut HashSet<String>,
) {
    for id in ids {
        if action == FilterAction::Exclude as i32 {
            exclude.insert(id.clone());
        } else if action == FilterAction::Include as i32 {
            include.insert(id.clone());
        }
    }
}

impl TransitCost {
    #[must_use]
    pub fn new(costing: &Costing, evaluator: Arc<dyn ConditionalEvaluator>) -> Self {
        let base = DynamicCostBase::new(
            costing,
            TravelMode::PublicTransit,
            u32::from(K_PEDESTRIAN_ACCESS),
            false,
            evaluator,
        );
        let co = costing.options();
        let use_bus = co.use_bus();
        let use_rail = co.use_rail();
        let use_transfers = co.use_transfers();
        let mut c = Self {
            base,
            wheelchair: co.wheelchair,
            bicycle: co.bicycle,
            mode_factor: co.mode_factor(),
            use_bus,
            use_rail,
            // factors above 0.5 reduce the weight for this mode, below 0.5 increase it
            bus_factor: if use_bus >= 0.5 {
                1.5 - use_bus
            } else {
                5.0 - use_bus * 8.0
            },
            rail_factor: if use_rail >= 0.5 {
                1.5 - use_rail
            } else {
                5.0 - use_rail * 8.0
            },
            use_transfers,
            transfer_factor: if use_transfers >= 0.5 {
                1.5 - use_transfers
            } else {
                5.0 - use_transfers * 8.0
            },
            transfer_cost: co.transfer_cost(),
            transfer_penalty: co.transfer_penalty(),
            transit_tile_level: 3.0,
            stop_exclude_onestops: HashSet::new(),
            stop_include_onestops: HashSet::new(),
            operator_exclude_onestops: HashSet::new(),
            operator_include_onestops: HashSet::new(),
            route_exclude_onestops: HashSet::new(),
            route_include_onestops: HashSet::new(),
            exclude_routes: HashSet::new(),
            exclude_stops: HashSet::new(),
        };

        add_filter(
            co.filter_stop_action,
            &co.filter_stop_ids,
            &mut c.stop_exclude_onestops,
            &mut c.stop_include_onestops,
        );
        add_filter(
            co.filter_operator_action,
            &co.filter_operator_ids,
            &mut c.operator_exclude_onestops,
            &mut c.operator_include_onestops,
        );
        add_filter(
            co.filter_route_action,
            &co.filter_route_ids,
            &mut c.route_exclude_onestops,
            &mut c.route_include_onestops,
        );

        // Normalize so the favored mode has factor == 1
        if c.rail_factor < c.bus_factor {
            let ratio = c.bus_factor / c.rail_factor;
            c.rail_factor = 1.0;
            c.bus_factor *= ratio;
        } else {
            let ratio = c.rail_factor / c.bus_factor;
            c.bus_factor = 1.0;
            c.rail_factor *= ratio;
        }
        c
    }

    #[inline]
    fn level(&self) -> u32 {
        self.transit_tile_level as u32
    }
}

impl DynamicCost for TransitCost {
    fn base(&self) -> &DynamicCostBase {
        &self.base
    }
    fn base_mut(&mut self) -> &mut DynamicCostBase {
        &mut self.base
    }
    fn wheelchair(&self) -> bool {
        self.wheelchair
    }
    fn bicycle(&self) -> bool {
        self.bicycle
    }
    fn get_mode_factor(&self) -> f32 {
        self.mode_factor
    }
    fn access_mode(&self) -> u32 {
        0
    }
    fn allowed(
        &self,
        edge: &DirectedEdge,
        _pred: &EdgeLabel,
        tile: &GraphTile,
        _edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        // the end node may be in another tile, skip it then as it will be checked later
        if !self.exclude_stops.is_empty()
            && edge.endnode().tileid() == tile.id().tileid()
            && let Ok(node) = tile.node_by_id(edge.endnode())
            && self.exclude_stops.contains(&GraphId::new(
                tile.id().tileid(),
                self.level(),
                node.stop_index(),
            ))
        {
            return false;
        }
        match edge.use_type() {
            Use::Bus => self.use_bus > 0.0,
            Use::Rail => self.use_rail > 0.0,
            _ => true,
        }
    }
    fn allowed_reverse(
        &self,
        _edge: &DirectedEdge,
        _pred: &EdgeLabel,
        _opp_edge: &DirectedEdge,
        _tile: &GraphTile,
        _opp_edgeid: GraphId,
        _current_time: u64,
        _tz_index: u32,
        _restriction_idx: &mut u8,
        _destonly_access_restr_mask: &mut u8,
        _edge_destonly: Option<&mut bool>,
    ) -> bool {
        // time based routes do not use bidirectional A*
        false
    }
    fn allowed_node(&self, _node: &NodeInfo) -> bool {
        true
    }
    fn edge_cost_transit(
        &self,
        edge: &DirectedEdge,
        departure: Option<&TransitDeparture>,
        curr_time: u32,
    ) -> Result<Cost> {
        let departure = departure
            .ok_or_else(|| Error::logic("TransitCost::EdgeCost requires a transit departure"))?;
        // Separate wait time from time on transit (unsigned difference, as in C++)
        let wait_time = departure.departure_time().wrapping_sub(curr_time) as f32;
        // Cost is modulated by mode-based weight factor
        let mut weight = 1.0f32;
        if edge.use_type() == Use::Bus {
            weight *= self.bus_factor;
        } else if edge.use_type() == Use::Rail {
            weight *= self.rail_factor;
        }
        Ok(Cost::new(
            wait_time + (departure.elapsed_time() as f32 * weight),
            wait_time + departure.elapsed_time() as f32,
        ))
    }
    /// Transit costing only works on transit edges: C++ throws
    /// `"TransitCost::EdgeCost only supports transit edges"` here. The trait cannot fail, so the
    /// file's `kImpossibleCost` is returned instead.
    fn edge_cost_at(
        &self,
        _: &DirectedEdge,
        _: GraphId,
        _: &GraphTile,
        _: &TimeInfo,
        _: &mut u8,
    ) -> Cost {
        tracing::error!("TransitCost::EdgeCost only supports transit edges");
        K_IMPOSSIBLE_COST
    }
    fn is_closed(&self, _edge: &DirectedEdge, _tile: &GraphTile) -> bool {
        false
    }
    fn transition_cost(
        &self,
        edge: &DirectedEdge,
        _node: &NodeInfo,
        pred: &EdgeLabel,
        _tile: &GraphTile,
        _reader: &dyn LimitedGraphReader,
        _edge_destonly: bool,
    ) -> Cost {
        if pred.mode() == TravelMode::Pedestrian {
            // Apply any mode-based penalties when boarding transit
            if edge.use_type() == Use::Bus {
                return Cost::new(0.5 + self.bus_factor, 0.0);
            } else if edge.use_type() == Use::Rail {
                return Cost::new(0.5 + self.rail_factor, 0.0);
            }
        }
        Cost::new(0.0, 0.0)
    }
    fn transfer_cost(&self) -> Cost {
        // Defaults...15 seconds for in station transfer and 1 minute otherwise
        Cost::new(
            (self.transfer_cost + self.transfer_penalty) * self.transfer_factor,
            self.transfer_cost * 4.0,
        )
    }
    fn default_transfer_cost(&self) -> Cost {
        Cost::new(
            self.transfer_cost + self.transfer_penalty,
            self.transfer_cost,
        )
    }
    fn a_star_cost_factor(&self) -> f32 {
        0.0
    }
    fn unit_size(&self) -> u32 {
        K_UNIT_SIZE
    }
    /// Used to conflate stops to OSM ways: no ferries or bike share connections.
    fn allowed_edge(
        &self,
        edge: &DirectedEdge,
        _tile: &GraphTile,
        _edgeid: GraphId,
        disallow_mask: u16,
    ) -> bool {
        self.base.allowed_edge_base(edge, disallow_mask)
            && edge.use_type() < Use::Ferry
            && !edge.bss_connection()
    }
    fn add_to_exclude_list(&mut self, tile: &GraphTile) {
        let needs_stops =
            !self.stop_exclude_onestops.is_empty() || !self.stop_include_onestops.is_empty();
        let needs_operators = !self.operator_exclude_onestops.is_empty()
            || !self.operator_include_onestops.is_empty();
        let needs_routes =
            !self.route_exclude_onestops.is_empty() || !self.route_include_onestops.is_empty();
        if !(needs_stops || needs_operators || needs_routes) {
            return;
        }
        let one_stops = OneStops::new(tile);

        if needs_stops && !one_stops.stops.is_empty() {
            for e in &self.stop_exclude_onestops {
                if let Some(id) = one_stops.stops.get(e) {
                    self.exclude_stops.insert(*id);
                }
            }
            // exclude all stops but the ones the user wants to use
            if !self.stop_include_onestops.is_empty() {
                for (name, id) in &one_stops.stops {
                    if !self.stop_include_onestops.contains(name) {
                        self.exclude_stops.insert(*id);
                    }
                }
            }
        }

        let exclude_lines = |lookup: &HashMap<String, Vec<GraphId>>,
                             exclude: &HashSet<String>,
                             include: &HashSet<String>,
                             out: &mut HashSet<GraphId>| {
            if lookup.is_empty() {
                return;
            }
            for e in exclude {
                if let Some(lines) = lookup.get(e) {
                    out.extend(lines.iter().copied());
                }
            }
            if !include.is_empty() {
                for (name, lines) in lookup {
                    if !include.contains(name) {
                        out.extend(lines.iter().copied());
                    }
                }
            }
        };

        if needs_operators {
            exclude_lines(
                &one_stops.operators,
                &self.operator_exclude_onestops,
                &self.operator_include_onestops,
                &mut self.exclude_routes,
            );
        }
        if needs_routes {
            exclude_lines(
                &one_stops.routes,
                &self.route_exclude_onestops,
                &self.route_include_onestops,
                &mut self.exclude_routes,
            );
        }
    }
    fn is_excluded_edge(&self, tile: &GraphTile, edge: &DirectedEdge) -> bool {
        self.exclude_routes.contains(&GraphId::new(
            tile.id().tileid(),
            self.level(),
            edge.lineid(),
        ))
    }
    fn is_excluded_node(&self, tile: &GraphTile, node: &NodeInfo) -> bool {
        self.exclude_stops.contains(&GraphId::new(
            tile.id().tileid(),
            self.level(),
            node.stop_index(),
        ))
    }
}

/// `FilterAction_Enum_Parse`.
fn filter_action_parse(action: &str) -> Option<FilterAction> {
    match action {
        "exclude" => Some(FilterAction::Exclude),
        "include" => Some(FilterAction::Include),
        _ => None,
    }
}

/// Parses `/filters/<kind>/action` and `/filters/<kind>/ids`; returns the action and the ids
/// when the json provides an id array.
fn parse_filter(json: &Value, kind: &str) -> Option<(FilterAction, Option<Vec<String>>)> {
    let action = json::get_optional::<String>(json, &format!("/filters/{kind}/action"))?;
    let action = filter_action_parse(&action)?;
    let ids = json::get_child_optional(json, &format!("/filters/{kind}/ids"))
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or_default().to_owned())
                .collect()
        });
    Some((action, ids))
}

/// `ParseTransitCostOptions`. Transit parses none of the base options.
pub fn parse_transit_cost_options(
    doc: &Value,
    costing_options_key: &str,
    c: &mut Costing,
    warnings: &mut Warnings,
) {
    c.set_costing_type(Type::Transit);
    c.set_name(costing_enum_name(Type::Transit).to_owned());
    let json = json::get_child_or_null(doc, costing_options_key);
    let co = c.mutable_options();

    macro_rules! ranged {
        ($range:expr, $key:literal, $get:ident, $set:ident, $has:ident) => {{
            let v = json_pbf_ranged_default(
                &$range,
                json,
                $key,
                pbf_oneof(co.$has(), co.$get()),
                warnings,
            );
            co.$set(v);
        }};
    }

    ranged!(
        K_MODE_FACTOR_RANGE,
        "/mode_factor",
        mode_factor,
        set_mode_factor,
        has_mode_factor_case
    );
    co.wheelchair = json_pbf_default(false, json, "/wheelchair", pbf_v2(co.wheelchair));
    co.bicycle = json_pbf_default(false, json, "/bicycle", pbf_v2(co.bicycle));
    ranged!(
        K_USE_BUS_RANGE,
        "/use_bus",
        use_bus,
        set_use_bus,
        has_use_bus_case
    );
    ranged!(
        K_USE_RAIL_RANGE,
        "/use_rail",
        use_rail,
        set_use_rail,
        has_use_rail_case
    );
    ranged!(
        K_USE_TRANSFERS_RANGE,
        "/use_transfers",
        use_transfers,
        set_use_transfers,
        has_use_transfers_case
    );
    ranged!(
        K_TRANSFER_COST_RANGE,
        "/transfer_cost",
        transfer_cost,
        set_transfer_cost,
        has_transfer_cost_case
    );
    ranged!(
        K_TRANSFER_PENALTY_RANGE,
        "/transfer_penalty",
        transfer_penalty,
        set_transfer_penalty,
        has_transfer_penalty_case
    );

    if let Some((action, ids)) = parse_filter(json, "stops") {
        co.filter_stop_action = action as i32;
        if let Some(ids) = ids {
            co.filter_stop_ids = ids;
        }
    }
    if let Some((action, ids)) = parse_filter(json, "operators") {
        co.filter_operator_action = action as i32;
        if let Some(ids) = ids {
            co.filter_operator_ids = ids;
        }
    }
    if let Some((action, ids)) = parse_filter(json, "routes") {
        co.filter_route_action = action as i32;
        if let Some(ids) = ids {
            co.filter_route_ids = ids;
        }
    }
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

    /// The costing part of `ParseApi` for a transit request.
    fn make_transitcost_from_json(property: &str, test_val: f32) -> TransitCost {
        let doc: Value = serde_json::from_str(&format!(
            r#"{{"costing": "transit", "costing_options":{{"transit":{{"{property}":{test_val}}}}}}}"#
        ))
        .unwrap();
        let mut options = proto::Options {
            costing_type: Type::Transit as i32,
            ..Default::default()
        };
        let mut warnings = Warnings::new();
        crate::parse::parse_costing(
            &doc,
            "/costing_options/transit",
            options.costings.entry(Type::Transit as i32).or_default(),
            &mut warnings,
            Some(Type::Transit),
        )
        .unwrap();
        TransitCost::new(&options.costings[&(Type::Transit as i32)], Arc::new(NoTime))
    }

    /// Deterministic stand-in for `std::mt19937` + `uniform_real_distribution` over
    /// `[min - len, max + len]`: only the range matters to the assertions.
    struct Distributor {
        state: u64,
        lo: f32,
        hi: f32,
    }
    impl Distributor {
        fn new(range: &RangedDefault<f32>, seed: u64) -> Self {
            let len = range.max - range.min;
            Self {
                state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15),
                lo: range.min - len,
                hi: range.max + len,
            }
        }
        fn sample(&mut self) -> f32 {
            self.state ^= self.state << 13;
            self.state ^= self.state >> 7;
            self.state ^= self.state << 17;
            let u = (self.state >> 11) as f64 / (1u64 << 53) as f64;
            (f64::from(self.lo) + u * f64::from(self.hi - self.lo)) as f32
        }
    }

    fn is_between(v: f32, r: &RangedDefault<f32>) -> bool {
        r.min <= v && v <= r.max
    }

    #[test]
    fn test_transit_cost_params() {
        const ITERS: usize = 250;
        type Case = (&'static str, RangedDefault<f32>, fn(&TransitCost) -> f32);
        let cases: [Case; 6] = [
            ("mode_factor", K_MODE_FACTOR_RANGE, |c| c.mode_factor),
            ("use_bus", K_USE_BUS_RANGE, |c| c.use_bus),
            ("use_rail", K_USE_RAIL_RANGE, |c| c.use_rail),
            ("use_transfers", K_USE_TRANSFERS_RANGE, |c| c.use_transfers),
            ("transfer_cost", K_TRANSFER_COST_RANGE, |c| c.transfer_cost),
            ("transfer_penalty", K_TRANSFER_PENALTY_RANGE, |c| {
                c.transfer_penalty
            }),
        ];
        for (i, (key, range, get)) in cases.iter().enumerate() {
            let mut d = Distributor::new(range, i as u64);
            for _ in 0..ITERS {
                let v = d.sample();
                let tester = make_transitcost_from_json(key, v);
                assert!(
                    is_between(get(&tester), range),
                    "{key}={v} -> {}",
                    get(&tester)
                );
            }
        }
    }

    #[test]
    fn parse_filters() {
        let doc: Value = serde_json::from_str(
            r#"{"t":{"filters":{"stops":{"action":"exclude","ids":["a","b"]},"routes":{"action":"bogus","ids":["x"]},"operators":{"action":"include"}}}}"#,
        )
        .unwrap();
        let mut c = Costing::default();
        let mut w = Warnings::new();
        parse_transit_cost_options(&doc, "/t", &mut c, &mut w);
        let co = c.options();
        assert_eq!(co.filter_stop_action, FilterAction::Exclude as i32);
        assert_eq!(co.filter_stop_ids, vec!["a".to_owned(), "b".to_owned()]);
        assert_eq!(co.filter_route_action, FilterAction::NoAction as i32);
        assert_eq!(co.filter_route_ids.len(), 0);
        assert_eq!(co.filter_operator_action, FilterAction::Include as i32);
        assert_eq!(co.mode_factor(), K_MODE_FACTOR);
        assert_eq!(c.name(), "transit");

        let tc = TransitCost::new(&c, Arc::new(NoTime));
        assert!(tc.stop_exclude_onestops.contains("a") && tc.stop_exclude_onestops.contains("b"));
        // default use_bus 0.3 -> 2.6, use_rail 0.6 -> 0.9: rail favored and normalized to 1
        assert_eq!(tc.rail_factor, 1.0);
        let (b, r) = (5.0f32 - 0.3 * 8.0, 1.5f32 - 0.6);
        assert_eq!(tc.bus_factor, b * (b / r));
    }

    #[test]
    fn transfer_and_departure_costs() {
        let mut c = Costing::default();
        let mut w = Warnings::new();
        parse_transit_cost_options(&Value::Null, "/x", &mut c, &mut w);
        let tc = TransitCost::new(&c, Arc::new(NoTime));
        assert_eq!(tc.default_transfer_cost(), Cost::new(315.0, 15.0));
        assert_eq!(
            tc.transfer_cost(),
            Cost::new((15.0 + 300.0) * (5.0 - 0.3 * 8.0), 60.0)
        );
        assert_eq!(tc.a_star_cost_factor(), 0.0);
        let edge = DirectedEdge::default();
        assert!(tc.edge_cost_transit(&edge, None, 0).is_err());
    }
}
