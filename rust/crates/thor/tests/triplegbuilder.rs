//! `TripLegBuilder` over synthetic tiles (no upstream unit test file; covered by gurka upstream).
#![allow(
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::many_single_char_names,
    clippy::type_complexity,
    clippy::assert_is_empty,
    clippy::too_many_lines
)]

mod common;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use baldr::attributes_controller::FilterAction;
use baldr::{Admin, AttributesController, GraphId, GraphTileHeader, TzConditionalEvaluator};
use common::{GraphSpec, TwoTiles};
use graph_reader::GraphReader;
use midgard::PointLL;
use proto::{Location, Options, TripLeg};
use sif::{Cost, CostFactory, ModeCosting, TravelMode};
use thor::pathalgorithm::PathInfo;
use thor::triplegbuilder::{EdgeTrimmingInfo, TripLegBuilder};

/// Inserts admin records (country text, state text, country iso, state iso) into a serialized
/// tile: the records go where the admin section belongs and their names are appended to the
/// text list, shifting every later section.
fn add_admins(buf: &mut Vec<u8>, admins: &[(&str, &str, &str, &str)]) {
    let mut h: GraphTileHeader = *bytemuck::from_bytes(&buf[..272]);
    let insert_at = h.complex_restriction_forward_offset() as usize;
    let text_end = h.lane_connectivity_offset() as usize;
    let text_len = text_end - h.textlist_offset() as usize;

    // names appended to the text list
    let mut text: Vec<u8> = Vec::new();
    let mut records: Vec<Admin> = Vec::new();
    for (ct, st, ci, si) in admins {
        let c = (text_len + text.len()) as u32;
        text.extend_from_slice(ct.as_bytes());
        text.push(0);
        let s = (text_len + text.len()) as u32;
        text.extend_from_slice(st.as_bytes());
        text.push(0);
        records.push(Admin::new(c, s, ci, si));
    }
    while !text.len().is_multiple_of(8) {
        text.push(0);
    }
    let a = records.len() * std::mem::size_of::<Admin>();
    let t = text.len();
    let mut out = Vec::with_capacity(buf.len() + a + t);
    out.extend_from_slice(&buf[..insert_at]);
    out.extend_from_slice(bytemuck::cast_slice(&records));
    out.extend_from_slice(&buf[insert_at..text_end]);
    out.extend_from_slice(&text);
    out.extend_from_slice(&buf[text_end..]);

    h.set_admincount(records.len() as u32);
    let shift = |o: u32, extra: usize| o + (a + extra) as u32;
    h.set_complex_restriction_forward_offset(shift(h.complex_restriction_forward_offset(), 0));
    h.set_complex_restriction_reverse_offset(shift(h.complex_restriction_reverse_offset(), 0));
    h.set_edgeinfo_offset(shift(h.edgeinfo_offset(), 0));
    h.set_textlist_offset(shift(h.textlist_offset(), 0));
    h.set_lane_connectivity_offset(shift(h.lane_connectivity_offset(), t));
    if h.predictedspeeds_count() > 0 {
        h.set_predictedspeeds_offset(shift(h.predictedspeeds_offset(), t));
    }
    h.set_end_offset(shift(h.end_offset(), t));
    out[..272].copy_from_slice(bytemuck::bytes_of(&h));
    *buf = out;
}

struct Built {
    _tmp: tempfile::TempDir,
    reader: GraphReader,
}

fn build(spec: &GraphSpec, admins: &[(GraphId, Vec<(&str, &str, &str, &str)>)]) -> Built {
    let mut tiles: BTreeMap<GraphId, Vec<u8>> = spec.build();
    for (tile, list) in admins {
        add_admins(tiles.get_mut(tile).unwrap(), list);
    }
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("tiles");
    common::write_tiles(&dir, &tiles);
    let reader = GraphReader::new(&common::dir_config(&dir)).unwrap();
    Built { _tmp: tmp, reader }
}

fn auto_costing() -> ModeCosting {
    let factory = CostFactory::new(Arc::new(TzConditionalEvaluator));
    let mut mc: ModeCosting = Default::default();
    mc[TravelMode::Drive.0 as usize] =
        Some(factory.create_type(proto::costing::Type::Auto).unwrap());
    mc
}

fn info(edge: GraphId, secs: f32, dist: f32) -> PathInfo {
    PathInfo::new(
        TravelMode::Drive,
        Cost::new(secs * 2.0, secs),
        edge,
        0,
        dist,
    )
}

fn admin_lists(
    t: &TwoTiles,
) -> Vec<(
    GraphId,
    Vec<(&'static str, &'static str, &'static str, &'static str)>,
)> {
    vec![
        (t.tile_a, vec![("Netherlands", "Utrecht", "NL", "UT")]),
        (t.tile_b, vec![("Germany", "Bayern", "DE", "BY")]),
    ]
}

/// a0 -(half)- a1 - a2 - b0 -(half)- b1 path with the origin halfway along a0a1 and the
/// destination halfway along b0b1.
struct Route {
    t: TwoTiles,
    path: Vec<PathInfo>,
    origin: Location,
    dest: Location,
}

fn route() -> Route {
    let mut t = common::two_tiles();
    // local edge indexes at a1: a1->a0, a1->a2, a1->a3
    t.spec.modify(t.a1a2, true, |de| de.set_localedgeidx(1));
    t.spec.modify(t.a1a3, true, |de| de.set_localedgeidx(2));
    for n in &mut t.spec.nodes {
        n.attrs = Some(|ni| ni.set_access(u32::from(baldr::K_ALL_ACCESS)));
    }
    let s = &t.spec;
    let path = vec![
        info(s.edge_id(t.a0a1, true), 50.0, 685.0),
        info(s.edge_id(t.a1a2, true), 150.0, 2055.0),
        info(s.edge_id(t.a2b0, true), 250.0, 3425.0),
        info(s.edge_id(t.b0b1, true), 300.0, 4110.0),
    ];
    let origin = common::location(vec![common::spec_path_edge(s, t.a0a1, true, 0.5)]);
    let dest = common::location(vec![common::spec_path_edge(s, t.b0b1, true, 0.5)]);
    Route {
        t,
        path,
        origin,
        dest,
    }
}

fn run(
    b: &Built,
    controller: &AttributesController,
    options: &Options,
    r: &mut Route,
) -> Result<TripLeg, errors::ValhallaError> {
    let mut leg = TripLeg::default();
    TripLegBuilder::build(
        options,
        controller,
        &b.reader,
        &auto_costing(),
        &r.path,
        &mut r.origin,
        &mut r.dest,
        &mut leg,
        &["bidirectional_a*".to_owned()],
        None,
        &HashMap::new(),
        &[],
    )?;
    Ok(leg)
}

fn decode(shape: &str) -> Vec<PointLL> {
    midgard::encoded::decode::<PointLL>(shape.as_bytes(), 1e-6).unwrap()
}

fn close(a: PointLL, b: PointLL) -> bool {
    (a.lng() - b.lng()).abs() < 1e-6 && (a.lat() - b.lat()).abs() < 1e-6
}

#[test]
fn multi_edge_path() {
    let mut r = route();
    let b = build(&r.t.spec, &admin_lists(&r.t));
    let leg = run(
        &b,
        &AttributesController::default(),
        &Options::default(),
        &mut r,
    )
    .unwrap();

    assert_eq!(leg.algorithms, vec!["bidirectional_a*".to_owned()]);
    assert_eq!(leg.node.len(), 5);
    assert!(leg.node[4].edge.is_none());
    assert_eq!(leg.location.len(), 2);

    // shape: trimmed first and last edges, shared points between edges
    let shape = decode(&leg.shape);
    let n = |i: usize| r.t.spec.nodes[i].ll;
    assert_eq!(shape.len(), 5);
    assert!(close(shape[0], PointLL::new(5.21, 52.10)));
    assert!(close(shape[1], n(r.t.a1)));
    assert!(close(shape[2], n(r.t.a2)));
    assert!(close(shape[3], n(r.t.b0)));
    assert!(close(shape[4], PointLL::new(5.27, 52.10)));

    let edges: Vec<&proto::trip_leg::Edge> = leg.node[..4]
        .iter()
        .map(|n| n.edge.as_ref().unwrap())
        .collect();
    let idx: Vec<(u32, u32)> = edges
        .iter()
        .map(|e| (e.begin_shape_index, e.end_shape_index))
        .collect();
    assert_eq!(idx, vec![(0, 1), (1, 2), (2, 3), (3, 4)]);

    // lengths (km) of the partial and full edges
    let lengths: Vec<f32> = edges.iter().map(|e| e.length_km).collect();
    assert!((lengths[0] - 0.685).abs() < 1e-4);
    assert!((lengths[1] - 1.37).abs() < 1e-4);
    assert!((lengths[3] - 0.685).abs() < 1e-4);
    assert_eq!(edges[0].source_along_edge, 0.5);
    assert_eq!(edges[0].target_along_edge, 1.0);
    assert_eq!(edges[3].source_along_edge, 0.0);
    assert_eq!(edges[3].target_along_edge, 0.5);

    // names: "e<spec>" of each edge
    let names: Vec<&str> = edges.iter().map(|e| e.name[0].value.as_str()).collect();
    assert_eq!(names, vec!["e0", "e1", "e3", "e4"]);
    assert_eq!(edges[0].id, r.path[0].edgeid.value);
    assert_eq!(edges[0].way_id, 1000);
    assert_eq!(edges[0].travel_mode, proto::TravelMode::KDrive as i32);

    // elapsed time at each node is the elapsed time at the end of the previous edge
    let elapsed: Vec<f64> = leg
        .node
        .iter()
        .map(|n| n.cost.as_ref().unwrap().elapsed_cost.unwrap().seconds)
        .collect();
    assert_eq!(elapsed, vec![0.0, 50.0, 150.0, 250.0, 300.0]);

    // admins: one per tile, in the order met
    let admins: Vec<(&str, &str)> = leg
        .admin
        .iter()
        .map(|a| (a.country_code.as_str(), a.state_text.as_str()))
        .collect();
    assert_eq!(admins, vec![("NL", "Utrecht"), ("DE", "Bayern")]);
    let admin_index: Vec<u32> = leg.node.iter().map(|n| n.admin_index).collect();
    assert_eq!(admin_index, vec![0, 0, 0, 1, 1]);

    // the projected origin/destination and the single remaining candidate edges
    let o = leg.location[0].correlation.as_ref().unwrap();
    assert_eq!(o.edges.len(), 1);
    let p = o.projected_ll.unwrap();
    assert!(close(
        PointLL::new(
            thor::pathalgorithm::latlng_lng(&p),
            thor::pathalgorithm::latlng_lat(&p)
        ),
        PointLL::new(5.21, 52.10)
    ));

    // intersecting edge a1 -> a3 at the second node
    assert_eq!(leg.node[1].intersecting_edge.len(), 1);
    assert!(leg.node[0].intersecting_edge.is_empty());

    let bbox = leg.bbox.unwrap();
    let min = bbox.min_ll.unwrap();
    assert!((thor::pathalgorithm::latlng_lng(&min) - 5.21).abs() < 1e-6);
    let summary = leg.summary.unwrap();
    // synthetic edges are motorways (road class 0)
    assert!(summary.has_highway);
    assert!(!summary.has_toll);
}

#[test]
fn missing_admins_fail_like_upstream() {
    let mut r = route();
    let b = build(&r.t.spec, &[]);
    let err = run(
        &b,
        &AttributesController::default(),
        &Options::default(),
        &mut r,
    )
    .unwrap_err();
    assert!(err.message.contains("AdminInfo index out of bounds"));
}

#[test]
fn controller_filters_attributes() {
    let mut r = route();
    let b = build(&r.t.spec, &[]);
    // admin.* and node.admin_index off, so the tiles need no admins
    let controller = AttributesController::from_options(
        FilterAction::Exclude,
        &[
            "edge.names",
            "shape",
            "node.admin_index",
            "admin.country_code",
            "admin.country_text",
            "admin.state_code",
            "admin.state_text",
            "edge.length",
            "node.elapsed_time",
        ],
        0.0,
        false,
    );
    let leg = run(&b, &controller, &Options::default(), &mut r).unwrap();
    assert!(leg.shape.is_empty());
    assert!(leg.admin.is_empty());
    for n in &leg.node[..4] {
        let e = n.edge.as_ref().unwrap();
        assert!(e.name.is_empty());
        assert_eq!(e.length_km, 0.0);
        // still set: begin/end shape index
        assert!(e.end_shape_index > e.begin_shape_index);
    }
    assert!(
        leg.node[0]
            .cost
            .as_ref()
            .is_none_or(|c| c.elapsed_cost.is_none())
    );

    // include-only: just the edge ids
    let controller =
        AttributesController::from_options(FilterAction::Include, &["edge.id"], 0.0, true);
    let leg = run(&b, &controller, &Options::default(), &mut r).unwrap();
    let e = leg.node[0].edge.as_ref().unwrap();
    assert_eq!(e.id, r.path[0].edgeid.value);
    assert_eq!(e.way_id, 0);
    assert!(e.name.is_empty());
    assert!(leg.shape.is_empty());
}

#[test]
fn trivial_one_edge_path() {
    let t = common::two_tiles();
    let b = build(&t.spec, &admin_lists(&t));
    let e = t.spec.edge_id(t.a0a1, true);
    let path = vec![info(e, 25.0, 685.0)];
    let mut origin = common::location(vec![common::spec_path_edge(&t.spec, t.a0a1, true, 0.25)]);
    let mut dest = common::location(vec![common::spec_path_edge(&t.spec, t.a0a1, true, 0.75)]);
    let mut leg = TripLeg::default();
    TripLegBuilder::build(
        &Options::default(),
        &AttributesController::default(),
        &b.reader,
        &auto_costing(),
        &path,
        &mut origin,
        &mut dest,
        &mut leg,
        &[],
        None,
        &HashMap::new(),
        &[],
    )
    .unwrap();
    assert_eq!(leg.node.len(), 2);
    let shape = decode(&leg.shape);
    assert_eq!(shape.len(), 2);
    assert!(close(shape[0], PointLL::new(5.205, 52.10)));
    assert!(close(shape[1], PointLL::new(5.215, 52.10)));
    let edge = leg.node[0].edge.as_ref().unwrap();
    assert!((edge.length_km - 0.685).abs() < 1e-4);
    assert_eq!((edge.begin_shape_index, edge.end_shape_index), (0, 1));
    assert_eq!(edge.source_along_edge, 0.25);
    assert_eq!(edge.target_along_edge, 0.75);
}

#[test]
fn intermediate_location_trimming() {
    let mut r = route();
    let b = build(&r.t.spec, &admin_lists(&r.t));
    // a through location halfway along a1a2 splits that edge into two path entries
    let mid = r.t.spec.edge_id(r.t.a1a2, true);
    r.path = vec![
        info(r.path[0].edgeid, 50.0, 685.0),
        info(mid, 100.0, 1370.0),
        info(mid, 150.0, 2055.0),
        info(r.path[2].edgeid, 250.0, 3425.0),
        info(r.path[3].edgeid, 300.0, 4110.0),
    ];
    let mut through =
        common::location(vec![common::spec_path_edge(&r.t.spec, r.t.a1a2, true, 0.5)]);
    through.correlation.as_mut().unwrap().leg_shape_index = 1;
    let vertex = PointLL::new(5.23, 52.10);
    let mut trimming = HashMap::new();
    trimming.insert(
        1usize,
        (
            EdgeTrimmingInfo::default(),
            EdgeTrimmingInfo {
                trim: true,
                vertex,
                distance_along: 0.5,
            },
        ),
    );
    trimming.insert(
        2usize,
        (
            EdgeTrimmingInfo {
                trim: true,
                vertex,
                distance_along: 0.5,
            },
            EdgeTrimmingInfo::default(),
        ),
    );
    let mut leg = TripLeg::default();
    TripLegBuilder::build(
        &Options::default(),
        &AttributesController::default(),
        &b.reader,
        &auto_costing(),
        &r.path,
        &mut r.origin,
        &mut r.dest,
        &mut leg,
        &[],
        None,
        &trimming,
        &[through],
    )
    .unwrap();
    assert_eq!(leg.location.len(), 3);
    let shape = decode(&leg.shape);
    assert_eq!(shape.len(), 6);
    assert!(close(shape[2], vertex));
    let through = leg.location[1].correlation.as_ref().unwrap();
    assert_eq!(through.leg_shape_index, 2);
    assert!((through.distance_from_leg_origin - 1370.0).abs() < 1e-3);
    let e1 = leg.node[1].edge.as_ref().unwrap();
    let e2 = leg.node[2].edge.as_ref().unwrap();
    assert_eq!((e1.source_along_edge, e1.target_along_edge), (0.0, 0.5));
    assert_eq!((e2.source_along_edge, e2.target_along_edge), (0.5, 1.0));
    // the repeated edge keeps its start node, whose intersecting edge is listed again
    assert_eq!(
        leg.node[2].intersecting_edge.len(),
        leg.node[1].intersecting_edge.len()
    );
}

#[test]
fn recosting_adds_costs_per_node() {
    let mut r = route();
    let b = build(&r.t.spec, &admin_lists(&r.t));
    let options = Options {
        recostings: vec![proto::Costing {
            r#type: proto::costing::Type::Auto as i32,
            ..Default::default()
        }],
        ..Default::default()
    };
    let leg = run(&b, &AttributesController::default(), &options, &mut r).unwrap();
    for n in &leg.node {
        assert_eq!(n.recosts.len(), 1);
    }
    let first = &leg.node[0].recosts[0];
    assert_eq!(first.elapsed_cost.unwrap().seconds, 0.0);
    let last = &leg.node[4].recosts[0];
    assert!(last.elapsed_cost.unwrap().seconds > 0.0);
    assert_eq!(last.transition_cost.unwrap().seconds, 0.0);
    // elapsed time grows along the leg
    let secs: Vec<f64> = leg
        .node
        .iter()
        .map(|n| n.recosts[0].elapsed_cost.unwrap().seconds)
        .collect();
    assert!(secs.windows(2).all(|w| w[0] < w[1]));
}
