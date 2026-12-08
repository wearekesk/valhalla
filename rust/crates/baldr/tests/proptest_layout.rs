//! Property tests of the on-disk layouts. Every field is listed with its absolute position as
//! read off the C++ headers (byte offset of its storage word, word size, bit shift, width), which
//! is independent of the shifts `bitfield!` derives. For random starting bytes and random in-range
//! values: the value reads back, only the field's own bits change, and an all-ones value lands
//! exactly on the expected mask.

// field tables mirror the C++ headers: truncating casts into bitfields and long table builders
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    clippy::type_complexity
)]

use baldr::{
    AccessRestriction, ComplexRestriction, ConditionalSpeedLimit, CycleLane, DirectedEdge,
    EdgeInfoInner, GraphId, GraphTileHeader, HOVEdgeType, IntersectionType, NameInfo, NodeInfo,
    NodeType, RestrictionType, RoadClass, SacScale, SpeedType, Surface, TrafficSpeed, TurnLanes,
    Use,
};
use bytemuck::Pod;
use proptest::prelude::*;

struct F<T> {
    name: &'static str,
    off: usize,
    word: usize,
    shift: u32,
    width: u32,
    min: u64,
    max: u64,
    get: fn(&T) -> u64,
    set: fn(&mut T, u64),
}

macro_rules! f {
    ($name:literal, $off:expr, $word:expr, $shift:expr, $width:expr, $min:expr, $max:expr, $get:expr, $set:expr) => {
        F {
            name: $name,
            off: $off,
            word: $word,
            shift: $shift,
            width: $width,
            min: $min,
            max: $max,
            get: $get,
            set: $set,
        }
    };
    ($name:literal, $off:expr, $word:expr, $shift:expr, $width:expr, $get:expr, $set:expr) => {
        f!(
            $name,
            $off,
            $word,
            $shift,
            $width,
            0,
            if $width >= 64 {
                u64::MAX
            } else {
                (1u64 << $width) - 1
            },
            $get,
            $set
        )
    };
}

fn read_word(bytes: &[u8], off: usize, word: usize) -> u64 {
    let mut b = [0u8; 8];
    b[..word].copy_from_slice(&bytes[off..off + word]);
    u64::from_le_bytes(b)
}

fn mask(width: u32) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1 << width) - 1
    }
}

fn expected_mask_bytes(size: usize, field: &impl FieldPos) -> Vec<u8> {
    let mut out = vec![0u8; size];
    let m = (mask(field.width()) << field.shift()).to_le_bytes();
    out[field.off()..field.off() + field.word()].copy_from_slice(&m[..field.word()]);
    out
}

trait FieldPos {
    fn off(&self) -> usize;
    fn word(&self) -> usize;
    fn shift(&self) -> u32;
    fn width(&self) -> u32;
}

impl<T> FieldPos for F<T> {
    fn off(&self) -> usize {
        self.off
    }
    fn word(&self) -> usize {
        self.word
    }
    fn shift(&self) -> u32 {
        self.shift
    }
    fn width(&self) -> u32 {
        self.width
    }
}

/// Checks placement with all-ones on a zeroed struct, and that the listed fields cover every bit
/// exactly once (spare bits are listed too where they have accessors; `allow_unlisted` bits are
/// spares without accessors).
fn check_static<T: Pod>(fields: &[F<T>], allow_unlisted: &[(usize, usize, u32, u32)]) {
    let size = std::mem::size_of::<T>();
    let mut covered = vec![0u8; size];
    for f in fields {
        if f.max != mask(f.width) || f.min != 0 {
            continue;
        }
        let mut t: T = bytemuck::Zeroable::zeroed();
        (f.set)(&mut t, f.max);
        let got = bytemuck::bytes_of(&t).to_vec();
        assert_eq!(
            got,
            expected_mask_bytes(size, f),
            "field {} misplaced",
            f.name
        );
    }
    for f in fields {
        let m = expected_mask_bytes(size, f);
        for (c, b) in covered.iter_mut().zip(&m) {
            assert_eq!(*c & *b, 0, "field {} overlaps another", f.name);
            *c |= *b;
        }
    }
    for &(off, word, shift, width) in allow_unlisted {
        let m = (mask(width) << shift).to_le_bytes();
        for i in 0..word {
            assert_eq!(covered[off + i] & m[i], 0, "spare overlaps a field");
            covered[off + i] |= m[i];
        }
    }
    assert!(
        covered.iter().all(|&b| b == 0xff),
        "fields do not cover every bit: {covered:02x?}"
    );
}

fn check_dynamic<T: Pod>(fields: &[F<T>], seed: &[u8], picks: &[u64]) {
    let size = std::mem::size_of::<T>();
    let mut t: T = bytemuck::pod_read_unaligned(&seed[..size]);
    for (f, &pick) in fields.iter().zip(picks.iter().cycle()) {
        let v = f.min + pick % (f.max - f.min).saturating_add(1).max(1);
        let before = bytemuck::bytes_of(&t).to_vec();
        let before_vals: Vec<u64> = fields.iter().map(|g| (g.get)(&t)).collect();
        (f.set)(&mut t, v);
        assert_eq!((f.get)(&t), v, "field {} round trip", f.name);
        let after = bytemuck::bytes_of(&t).to_vec();
        let m = expected_mask_bytes(size, f);
        for i in 0..size {
            assert_eq!(
                (before[i] ^ after[i]) & !m[i],
                0,
                "setting {} changed byte {i} outside its bits",
                f.name
            );
        }
        for (g, bv) in fields.iter().zip(&before_vals) {
            if g.name != f.name {
                assert_eq!((g.get)(&t), *bv, "setting {} changed {}", f.name, g.name);
            }
        }
        let raw = read_word(&after, f.off, f.word);
        assert_eq!(
            (raw >> f.shift) & mask(f.width),
            v,
            "field {} stored at the wrong bits",
            f.name
        );
    }
}

fn directed_edge_fields() -> Vec<F<DirectedEdge>> {
    vec![
        f!("endnode", 0, 8, 0, 46, |e| e.endnode().value, |e, v| e
            .set_endnode(GraphId::from_value(v))),
        f!(
            "restrictions",
            0,
            8,
            46,
            8,
            |e| u64::from(e.restrictions()),
            |e, v| e.set_restrictions(v as u32)
        ),
        f!(
            "opp_index",
            0,
            8,
            54,
            7,
            |e| u64::from(e.opp_index()),
            |e, v| e.set_opp_index(v as u32)
        ),
        f!(
            "forward",
            0,
            8,
            61,
            1,
            |e| u64::from(e.forward()),
            |e, v| e.set_forward(v != 0)
        ),
        f!(
            "leaves_tile",
            0,
            8,
            62,
            1,
            |e| u64::from(e.leaves_tile()),
            |e, v| e.set_leaves_tile(v != 0)
        ),
        f!(
            "ctry_crossing",
            0,
            8,
            63,
            1,
            |e| u64::from(e.ctry_crossing()),
            |e, v| e.set_ctry_crossing(v != 0)
        ),
        f!(
            "edgeinfo_offset",
            8,
            8,
            0,
            25,
            |e| e.edgeinfo_offset(),
            |e, v| e.set_edgeinfo_offset(v as u32).unwrap()
        ),
        f!(
            "access_restriction",
            8,
            8,
            25,
            12,
            |e| e.access_restriction(),
            |e, v| e.set_access_restriction(v as u32)
        ),
        f!(
            "start_restriction",
            8,
            8,
            37,
            12,
            |e| u64::from(e.start_restriction()),
            |e, v| e.set_start_restriction(v as u32)
        ),
        f!(
            "end_restriction",
            8,
            8,
            49,
            12,
            |e| u64::from(e.end_restriction()),
            |e, v| e.set_end_restriction(v as u32)
        ),
        f!(
            "complex_restriction",
            8,
            8,
            61,
            1,
            |e| u64::from(e.part_of_complex_restriction()),
            |e, v| e.set_complex_restriction(v != 0)
        ),
        f!(
            "dest_only",
            8,
            8,
            62,
            1,
            |e| u64::from(e.destonly()),
            |e, v| e.set_dest_only(v != 0)
        ),
        f!(
            "not_thru",
            8,
            8,
            63,
            1,
            |e| u64::from(e.not_thru()),
            |e, v| e.set_not_thru(v != 0)
        ),
        f!(
            "speed",
            16,
            8,
            0,
            8,
            0,
            140,
            |e| u64::from(e.speed()),
            |e, v| e.set_speed(v as u32)
        ),
        f!(
            "free_flow_speed",
            16,
            8,
            8,
            8,
            0,
            140,
            |e| u64::from(e.free_flow_speed()),
            |e, v| e.set_free_flow_speed(v as u32)
        ),
        f!(
            "constrained_flow_speed",
            16,
            8,
            16,
            8,
            0,
            140,
            |e| u64::from(e.constrained_flow_speed()),
            |e, v| e.set_constrained_flow_speed(v as u32)
        ),
        f!(
            "truck_speed",
            16,
            8,
            24,
            8,
            0,
            140,
            |e| u64::from(e.truck_speed()),
            |e, v| e.set_truck_speed(v as u32)
        ),
        f!(
            "name_consistency",
            16,
            8,
            32,
            8,
            |e| u64::from(e.name_consistency()),
            |e, v| e.set_name_consistency(v as u8)
        ),
        f!(
            "use",
            16,
            8,
            40,
            6,
            |e| u64::from(e.use_type().0),
            |e, v| e.set_use(Use(v as u8))
        ),
        f!(
            "lanecount",
            16,
            8,
            46,
            4,
            1,
            15,
            |e| u64::from(e.lanecount()),
            |e, v| e.set_lanecount(v as u32)
        ),
        f!(
            "density",
            16,
            8,
            50,
            4,
            |e| u64::from(e.density()),
            |e, v| e.set_density(v as u32)
        ),
        f!(
            "classification",
            16,
            8,
            54,
            3,
            |e| u64::from(e.classification().0),
            |e, v| e.set_classification(RoadClass(v as u8))
        ),
        f!(
            "surface",
            16,
            8,
            57,
            3,
            |e| u64::from(e.surface().0),
            |e, v| e.set_surface(Surface(v as u8))
        ),
        f!("toll", 16, 8, 60, 1, |e| u64::from(e.toll()), |e, v| e
            .set_toll(v != 0)),
        f!(
            "roundabout",
            16,
            8,
            61,
            1,
            |e| u64::from(e.roundabout()),
            |e, v| e.set_roundabout(v != 0)
        ),
        f!(
            "truck_route",
            16,
            8,
            62,
            1,
            |e| u64::from(e.truck_route()),
            |e, v| e.set_truck_route(v != 0)
        ),
        f!(
            "has_predicted_speed",
            16,
            8,
            63,
            1,
            |e| u64::from(e.has_predicted_speed()),
            |e, v| e.set_has_predicted_speed(v != 0)
        ),
        f!(
            "forwardaccess",
            24,
            8,
            0,
            12,
            |e| u64::from(e.forwardaccess()),
            |e, v| e.set_forwardaccess(v as u32)
        ),
        f!(
            "reverseaccess",
            24,
            8,
            12,
            12,
            |e| u64::from(e.reverseaccess()),
            |e, v| e.set_reverseaccess(v as u32)
        ),
        f!(
            "sac_scale",
            24,
            8,
            34,
            3,
            |e| u64::from(e.sac_scale().0),
            |e, v| e.set_sac_scale(SacScale(v as u8))
        ),
        f!(
            "cycle_lane",
            24,
            8,
            37,
            2,
            |e| u64::from(e.cyclelane().0),
            |e, v| e.set_cyclelane(CycleLane(v as u8))
        ),
        f!(
            "bike_network",
            24,
            8,
            39,
            1,
            |e| u64::from(e.bike_network()),
            |e, v| e.set_bike_network(v != 0)
        ),
        f!(
            "use_sidepath",
            24,
            8,
            40,
            1,
            |e| u64::from(e.use_sidepath()),
            |e, v| e.set_use_sidepath(v != 0)
        ),
        f!(
            "dismount",
            24,
            8,
            41,
            1,
            |e| u64::from(e.dismount()),
            |e, v| e.set_dismount(v != 0)
        ),
        f!(
            "sidewalk_left",
            24,
            8,
            42,
            1,
            |e| u64::from(e.sidewalk_left()),
            |e, v| e.set_sidewalk_left(v != 0)
        ),
        f!(
            "sidewalk_right",
            24,
            8,
            43,
            1,
            |e| u64::from(e.sidewalk_right()),
            |e, v| e.set_sidewalk_right(v != 0)
        ),
        f!(
            "shoulder",
            24,
            8,
            44,
            1,
            |e| u64::from(e.shoulder()),
            |e, v| e.set_shoulder(v != 0)
        ),
        f!(
            "lane_conn",
            24,
            8,
            45,
            1,
            |e| u64::from(e.laneconnectivity()),
            |e, v| e.set_laneconnectivity(v != 0)
        ),
        f!(
            "turnlanes",
            24,
            8,
            46,
            1,
            |e| u64::from(e.turnlanes()),
            |e, v| e.set_turnlanes(v != 0)
        ),
        f!("sign", 24, 8, 47, 1, |e| u64::from(e.sign()), |e, v| e
            .set_sign(v != 0)),
        f!(
            "internal",
            24,
            8,
            48,
            1,
            |e| u64::from(e.internal()),
            |e, v| e.set_internal(v != 0)
        ),
        f!("tunnel", 24, 8, 49, 1, |e| u64::from(e.tunnel()), |e, v| e
            .set_tunnel(v != 0)),
        f!("bridge", 24, 8, 50, 1, |e| u64::from(e.bridge()), |e, v| e
            .set_bridge(v != 0)),
        f!(
            "traffic_signal",
            24,
            8,
            51,
            1,
            |e| u64::from(e.traffic_signal()),
            |e, v| e.set_traffic_signal(v != 0)
        ),
        f!(
            "deadend",
            24,
            8,
            53,
            1,
            |e| u64::from(e.deadend()),
            |e, v| e.set_deadend(v != 0)
        ),
        f!(
            "bss_connection",
            24,
            8,
            54,
            1,
            |e| u64::from(e.bss_connection()),
            |e, v| e.set_bss_connection(v != 0)
        ),
        f!(
            "stop_sign",
            24,
            8,
            55,
            1,
            |e| u64::from(e.stop_sign()),
            |e, v| e.set_stop_sign(v != 0)
        ),
        f!(
            "yield_sign",
            24,
            8,
            56,
            1,
            |e| u64::from(e.yield_sign()),
            |e, v| e.set_yield_sign(v != 0)
        ),
        f!(
            "hov_type",
            24,
            8,
            57,
            1,
            |e| u64::from(e.hov_type().0),
            |e, v| e.set_hov_type(HOVEdgeType(v as u8))
        ),
        f!("indoor", 24, 8, 58, 1, |e| u64::from(e.indoor()), |e, v| e
            .set_indoor(v != 0)),
        f!("lit", 24, 8, 59, 1, |e| u64::from(e.lit()), |e, v| e
            .set_lit(v != 0)),
        f!(
            "dest_only_hgv",
            24,
            8,
            60,
            1,
            |e| u64::from(e.destonly_hgv()),
            |e, v| e.set_dest_only_hgv(v != 0)
        ),
        f!(
            "length",
            32,
            8,
            32,
            24,
            1,
            (1 << 24) - 1,
            |e| u64::from(e.length()),
            |e, v| e.set_length(v as f64).unwrap()
        ),
        f!(
            "weighted_grade",
            32,
            8,
            56,
            4,
            |e| u64::from(e.weighted_grade()),
            |e, v| e.set_weighted_grade(v as u32)
        ),
        f!(
            "curvature",
            32,
            8,
            60,
            4,
            |e| u64::from(e.curvature()),
            |e, v| e.set_curvature(v as u32)
        ),
        f!("lineid", 40, 4, 0, 32, |e| u64::from(e.lineid()), |e, v| e
            .set_lineid(v as u32)),
        f!(
            "localedgeidx",
            44,
            4,
            0,
            7,
            |e| u64::from(e.localedgeidx()),
            |e, v| e.set_localedgeidx(v as u32)
        ),
        f!(
            "opp_local_idx",
            44,
            4,
            7,
            7,
            |e| u64::from(e.opp_local_idx()),
            |e, v| e.set_opp_local_idx(v as u32)
        ),
        f!(
            "speed_type",
            44,
            4,
            29,
            1,
            |e| u64::from(e.speed_type().0),
            |e, v| e.set_speed_type(SpeedType(v as u8))
        ),
        f!("named", 44, 4, 30, 1, |e| u64::from(e.named()), |e, v| e
            .set_named(v != 0)),
        f!("link", 44, 4, 31, 1, |e| u64::from(e.link()), |e, v| e
            .set_link(v != 0)),
    ]
}

/// Bits of `DirectedEdge` without a plain setter: the two slopes, spare1, spare4, turn types,
/// edge-to-left and the shortcut/superseded/`is_shortcut` group. They are covered by dedicated
/// accessors and the fixed-value tests below.
const DE_UNLISTED: &[(usize, usize, u32, u32)] = &[
    (24, 8, 24, 5),
    (24, 8, 29, 5),
    (24, 8, 52, 1),
    (24, 8, 61, 3),
    (32, 8, 0, 24),
    (32, 8, 24, 8),
    (44, 4, 14, 7),
    (44, 4, 21, 7),
    (44, 4, 28, 1),
];

fn node_info_fields() -> Vec<F<NodeInfo>> {
    vec![
        f!("access", 0, 8, 52, 12, |n| u64::from(n.access()), |n, v| n
            .set_access(v as u32)),
        f!(
            "edge_index",
            8,
            8,
            0,
            21,
            |n| u64::from(n.edge_index()),
            |n, v| n.set_edge_index(v as u32).unwrap()
        ),
        f!(
            "edge_count",
            8,
            8,
            21,
            7,
            |n| u64::from(n.edge_count()),
            |n, v| n.set_edge_count(v as u32)
        ),
        f!(
            "admin_index",
            8,
            8,
            28,
            12,
            |n| u64::from(n.admin_index()),
            |n, v| n.set_admin_index(v as u16)
        ),
        f!(
            "intersection",
            8,
            8,
            49,
            4,
            |n| u64::from(n.intersection().0),
            |n, v| n.set_intersection(IntersectionType(v as u8))
        ),
        f!(
            "type",
            8,
            8,
            53,
            4,
            |n| u64::from(n.node_type().0),
            |n, v| n.set_type(NodeType(v as u8))
        ),
        f!(
            "density",
            8,
            8,
            57,
            4,
            |n| u64::from(n.density()),
            |n, v| n.set_density(v as u32)
        ),
        f!(
            "traffic_signal",
            8,
            8,
            61,
            1,
            |n| u64::from(n.traffic_signal()),
            |n, v| n.set_traffic_signal(v != 0)
        ),
        f!(
            "mode_change",
            8,
            8,
            62,
            1,
            |n| u64::from(n.mode_change()),
            |n, v| n.set_mode_change(v != 0)
        ),
        f!(
            "named",
            8,
            8,
            63,
            1,
            |n| u64::from(n.named_intersection()),
            |n, v| n.set_named_intersection(v != 0)
        ),
        f!(
            "transition_index",
            16,
            8,
            0,
            21,
            |n| u64::from(n.transition_index()),
            |n, v| n.set_transition_index(v as u32)
        ),
        f!(
            "transition_count",
            16,
            8,
            21,
            3,
            |n| u64::from(n.transition_count()),
            |n, v| n.set_transition_count(v as u32)
        ),
        f!(
            "drive_on_right",
            16,
            8,
            43,
            1,
            |n| u64::from(n.drive_on_right()),
            |n, v| n.set_drive_on_right(v != 0)
        ),
        f!(
            "tagged_access",
            16,
            8,
            44,
            1,
            |n| u64::from(n.tagged_access()),
            |n, v| n.set_tagged_access(v != 0)
        ),
        f!(
            "private_access",
            16,
            8,
            45,
            1,
            |n| u64::from(n.private_access()),
            |n, v| n.set_private_access(v != 0)
        ),
        f!(
            "cash_only_toll",
            16,
            8,
            46,
            1,
            |n| u64::from(n.cash_only_toll()),
            |n, v| n.set_cash_only_toll(v != 0)
        ),
        f!(
            "connecting_wayid",
            24,
            8,
            0,
            63,
            |n| n.connecting_wayid(),
            |n, v| n.set_connecting_wayid(v).unwrap()
        ),
    ]
}

/// lat/lon offsets, timezone (9 + ext 1), local driveability, local edge count, elevation,
/// spare2 and bit 63 of the headings word.
const NI_UNLISTED: &[(usize, usize, u32, u32)] = &[
    (0, 8, 0, 52),
    (8, 8, 40, 9),
    (16, 8, 24, 16),
    (16, 8, 40, 3),
    (16, 8, 47, 15),
    (16, 8, 62, 2),
    (24, 8, 63, 1),
];

fn header_fields() -> Vec<F<GraphTileHeader>> {
    vec![
        f!("graphid", 0, 8, 0, 46, |h| h.graphid().value, |h, v| h
            .set_graphid(GraphId::from_value(v))),
        f!(
            "density",
            0,
            8,
            46,
            4,
            |h| u64::from(h.density()),
            |h, v| h.set_density(v as u32)
        ),
        f!(
            "name_quality",
            0,
            8,
            50,
            4,
            |h| u64::from(h.name_quality()),
            |h, v| h.set_name_quality(v as u32)
        ),
        f!(
            "speed_quality",
            0,
            8,
            54,
            4,
            |h| u64::from(h.speed_quality()),
            |h, v| h.set_speed_quality(v as u32)
        ),
        f!(
            "exit_quality",
            0,
            8,
            58,
            4,
            |h| u64::from(h.exit_quality()),
            |h, v| h.set_exit_quality(v as u32)
        ),
        f!(
            "has_elevation",
            0,
            8,
            62,
            1,
            |h| u64::from(h.has_elevation()),
            |h, v| h.set_has_elevation(v != 0)
        ),
        f!(
            "has_ext_directededge",
            0,
            8,
            63,
            1,
            |h| u64::from(h.has_ext_directededge()),
            |h, v| h.set_has_ext_directededge(v != 0)
        ),
        f!("dataset_id", 32, 8, 0, 64, |h| h.dataset_id(), |h, v| h
            .set_dataset_id(v)),
        f!(
            "nodecount",
            40,
            8,
            0,
            21,
            |h| u64::from(h.nodecount()),
            |h, v| h.set_nodecount(v as u32)
        ),
        f!(
            "directededgecount",
            40,
            8,
            21,
            21,
            |h| u64::from(h.directededgecount()),
            |h, v| h.set_directededgecount(v as u32)
        ),
        f!(
            "predictedspeeds_count",
            40,
            8,
            42,
            21,
            |h| u64::from(h.predictedspeeds_count()),
            |h, v| h.set_predictedspeeds_count(v as u32)
        ),
        f!(
            "transitioncount",
            48,
            4,
            0,
            22,
            |h| u64::from(h.transitioncount()),
            |h, v| h.set_transitioncount(v as u32)
        ),
        f!(
            "turnlane_count",
            52,
            4,
            0,
            21,
            |h| u64::from(h.turnlane_count()),
            |h, v| h.set_turnlane_count(v as u32)
        ),
        f!(
            "transfercount",
            56,
            8,
            0,
            16,
            |h| u64::from(h.transfercount()),
            |h, v| h.set_transfercount(v as u32).unwrap()
        ),
        f!(
            "departurecount",
            56,
            8,
            23,
            24,
            |h| u64::from(h.departurecount()),
            |h, v| h.set_departurecount(v as u32).unwrap()
        ),
        f!(
            "stopcount",
            56,
            8,
            47,
            16,
            |h| u64::from(h.stopcount()),
            |h, v| h.set_stopcount(v as u32).unwrap()
        ),
        f!(
            "routecount",
            64,
            8,
            0,
            12,
            |h| u64::from(h.routecount()),
            |h, v| h.set_routecount(v as u32).unwrap()
        ),
        f!(
            "schedulecount",
            64,
            8,
            12,
            12,
            |h| u64::from(h.schedulecount()),
            |h, v| h.set_schedulecount(v as u32).unwrap()
        ),
        f!(
            "signcount",
            64,
            8,
            24,
            24,
            |h| u64::from(h.signcount()),
            |h, v| h.set_signcount(v as u32)
        ),
        f!(
            "access_restriction_count",
            72,
            8,
            0,
            24,
            |h| u64::from(h.access_restriction_count()),
            |h, v| h.set_access_restriction_count(v as u32)
        ),
        f!(
            "admincount",
            72,
            8,
            24,
            16,
            |h| u64::from(h.admincount()),
            |h, v| h.set_admincount(v as u32)
        ),
        f!("checksum", 88, 8, 0, 64, |h| h.raw_checksum(), |h, v| h
            .set_raw_checksum(v)),
        f!(
            "complex_restriction_forward_offset",
            96,
            4,
            0,
            32,
            |h| u64::from(h.complex_restriction_forward_offset()),
            |h, v| h.set_complex_restriction_forward_offset(v as u32)
        ),
        f!(
            "complex_restriction_reverse_offset",
            100,
            4,
            0,
            32,
            |h| u64::from(h.complex_restriction_reverse_offset()),
            |h, v| h.set_complex_restriction_reverse_offset(v as u32)
        ),
        f!(
            "edgeinfo_offset",
            104,
            4,
            0,
            32,
            |h| u64::from(h.edgeinfo_offset()),
            |h, v| h.set_edgeinfo_offset(v as u32)
        ),
        f!(
            "textlist_offset",
            108,
            4,
            0,
            32,
            |h| u64::from(h.textlist_offset()),
            |h, v| h.set_textlist_offset(v as u32)
        ),
        f!(
            "date_created",
            112,
            4,
            0,
            32,
            |h| u64::from(h.date_created()),
            |h, v| h.set_date_created(v as u32)
        ),
        f!(
            "lane_connectivity_offset",
            216,
            4,
            0,
            32,
            |h| u64::from(h.lane_connectivity_offset()),
            |h, v| h.set_lane_connectivity_offset(v as u32)
        ),
        f!(
            "predictedspeeds_offset",
            220,
            4,
            0,
            32,
            |h| u64::from(h.predictedspeeds_offset()),
            |h, v| h.set_predictedspeeds_offset(v as u32)
        ),
        f!(
            "tile_size",
            224,
            4,
            0,
            32,
            |h| u64::from(h.end_offset()),
            |h, v| h.set_end_offset(v as u32)
        ),
    ]
}

fn complex_restriction_fields() -> Vec<F<ComplexRestriction>> {
    vec![
        f!(
            "from_graphid",
            0,
            8,
            0,
            46,
            |r| r.from_graphid().value,
            |r, v| r.set_from_id(GraphId::from_value(v))
        ),
        f!("has_dt", 0, 8, 46, 1, |r| u64::from(r.has_dt()), |r, v| r
            .set_dt(v != 0)),
        f!(
            "begin_day_dow",
            0,
            8,
            47,
            5,
            |r| u64::from(r.begin_day_dow()),
            |r, v| r.set_begin_day_dow(v as u8)
        ),
        f!(
            "begin_month",
            0,
            8,
            52,
            4,
            |r| u64::from(r.begin_month()),
            |r, v| r.set_begin_month(v as u8)
        ),
        f!(
            "begin_week",
            0,
            8,
            56,
            3,
            |r| u64::from(r.begin_week()),
            |r, v| r.set_begin_week(v as u8)
        ),
        f!(
            "begin_hrs",
            0,
            8,
            59,
            5,
            |r| u64::from(r.begin_hrs()),
            |r, v| r.set_begin_hrs(v as u8)
        ),
        f!(
            "to_graphid",
            8,
            8,
            0,
            46,
            |r| r.to_graphid().value,
            |r, v| r.set_to_id(GraphId::from_value(v))
        ),
        f!(
            "dt_type",
            8,
            8,
            46,
            1,
            |r| u64::from(r.dt_type()),
            |r, v| r.set_dt_type(v != 0)
        ),
        f!(
            "end_day_dow",
            8,
            8,
            47,
            5,
            |r| u64::from(r.end_day_dow()),
            |r, v| r.set_end_day_dow(v as u8)
        ),
        f!(
            "end_month",
            8,
            8,
            52,
            4,
            |r| u64::from(r.end_month()),
            |r, v| r.set_end_month(v as u8)
        ),
        f!(
            "end_week",
            8,
            8,
            56,
            3,
            |r| u64::from(r.end_week()),
            |r, v| r.set_end_week(v as u8)
        ),
        f!(
            "end_hrs",
            8,
            8,
            59,
            5,
            |r| u64::from(r.end_hrs()),
            |r, v| r.set_end_hrs(v as u8)
        ),
        f!(
            "type",
            16,
            8,
            0,
            4,
            |r| u64::from(r.restriction_type().0),
            |r, v| r.set_type(RestrictionType(v as u8))
        ),
        f!("modes", 16, 8, 4, 12, |r| u64::from(r.modes()), |r, v| r
            .set_modes(v as u16)),
        f!(
            "via_count",
            16,
            8,
            16,
            5,
            0,
            31,
            |r| u64::from(r.via_count()),
            |r, v| r.set_via_count(v as u8)
        ),
        f!("dow", 16, 8, 21, 7, |r| u64::from(r.dow()), |r, v| r
            .set_dow(v as u8)),
        f!(
            "begin_mins",
            16,
            8,
            28,
            6,
            |r| u64::from(r.begin_mins()),
            |r, v| r.set_begin_mins(v as u8)
        ),
        f!(
            "end_mins",
            16,
            8,
            34,
            6,
            |r| u64::from(r.end_mins()),
            |r, v| r.set_end_mins(v as u8)
        ),
        f!(
            "probability",
            16,
            8,
            40,
            7,
            |r| u64::from(r.probability()),
            |r, v| r.set_probability(v as u8)
        ),
    ]
}

fn small_fields() -> (
    Vec<F<EdgeInfoInner>>,
    Vec<F<NameInfo>>,
    Vec<F<TrafficSpeed>>,
    Vec<F<TurnLanes>>,
    Vec<F<AccessRestriction>>,
    Vec<F<ConditionalSpeedLimit>>,
) {
    (
        vec![
            f!("wayid", 0, 4, 0, 32, |e| u64::from(e.wayid()), |e, v| e
                .set_wayid(v as u32)),
            f!(
                "mean_elevation",
                4,
                4,
                0,
                12,
                |e| u64::from(e.mean_elevation()),
                |e, v| e.set_mean_elevation(v as u32)
            ),
            f!(
                "bike_network",
                4,
                4,
                12,
                4,
                |e| u64::from(e.bike_network()),
                |e, v| e.set_bike_network(v as u32)
            ),
            f!(
                "speed_limit",
                4,
                4,
                16,
                8,
                |e| u64::from(e.speed_limit()),
                |e, v| e.set_speed_limit(v as u32)
            ),
            f!(
                "extended_wayid0",
                4,
                4,
                24,
                8,
                |e| u64::from(e.extended_wayid0()),
                |e, v| e.set_extended_wayid0(v as u8)
            ),
            f!(
                "name_count",
                8,
                4,
                0,
                4,
                |e| u64::from(e.name_count()),
                |e, v| e.set_name_count(v as u32)
            ),
            f!(
                "encoded_shape_size",
                8,
                4,
                4,
                16,
                |e| u64::from(e.encoded_shape_size()),
                |e, v| e.set_encoded_shape_size(v as u32)
            ),
            f!(
                "extended_wayid1",
                8,
                4,
                20,
                8,
                |e| u64::from(e.extended_wayid1()),
                |e, v| e.set_extended_wayid1(v as u8)
            ),
            f!(
                "extended_wayid_size",
                8,
                4,
                28,
                2,
                |e| u64::from(e.extended_wayid_size()),
                |e, v| e.set_extended_wayid_size(v as u32)
            ),
            f!(
                "has_elevation",
                8,
                4,
                30,
                1,
                |e| u64::from(e.has_elevation()),
                |e, v| e.set_has_elevation(v != 0)
            ),
        ],
        vec![
            f!(
                "name_offset",
                0,
                4,
                0,
                24,
                |n| u64::from(n.name_offset()),
                |n, v| n.set_name_offset(v as u32)
            ),
            f!(
                "additional_fields",
                0,
                4,
                24,
                4,
                |n| u64::from(n.additional_fields()),
                |n, v| n.set_additional_fields(v as u32)
            ),
            f!(
                "is_route_num",
                0,
                4,
                28,
                1,
                |n| u64::from(n.is_route_num()),
                |n, v| n.set_is_route_num(v != 0)
            ),
            f!("tagged", 0, 4, 29, 1, |n| u64::from(n.tagged()), |n, v| n
                .set_tagged(v != 0)),
        ],
        vec![
            f!(
                "overall_encoded_speed",
                0,
                8,
                0,
                7,
                |t| u64::from(t.overall_encoded_speed()),
                |t, v| t.set_overall_encoded_speed(v as u32)
            ),
            f!(
                "encoded_speed1",
                0,
                8,
                7,
                7,
                |t| u64::from(t.encoded_speed1()),
                |t, v| t.set_encoded_speed1(v as u32)
            ),
            f!(
                "encoded_speed2",
                0,
                8,
                14,
                7,
                |t| u64::from(t.encoded_speed2()),
                |t, v| t.set_encoded_speed2(v as u32)
            ),
            f!(
                "encoded_speed3",
                0,
                8,
                21,
                7,
                |t| u64::from(t.encoded_speed3()),
                |t, v| t.set_encoded_speed3(v as u32)
            ),
            f!(
                "breakpoint1",
                0,
                8,
                28,
                8,
                |t| u64::from(t.breakpoint1()),
                |t, v| t.set_breakpoint1(v as u32)
            ),
            f!(
                "breakpoint2",
                0,
                8,
                36,
                8,
                |t| u64::from(t.breakpoint2()),
                |t, v| t.set_breakpoint2(v as u32)
            ),
            f!(
                "congestion1",
                0,
                8,
                44,
                6,
                |t| u64::from(t.congestion1()),
                |t, v| t.set_congestion1(v as u32)
            ),
            f!(
                "congestion2",
                0,
                8,
                50,
                6,
                |t| u64::from(t.congestion2()),
                |t, v| t.set_congestion2(v as u32)
            ),
            f!(
                "congestion3",
                0,
                8,
                56,
                6,
                |t| u64::from(t.congestion3()),
                |t, v| t.set_congestion3(v as u32)
            ),
            f!(
                "has_incidents",
                0,
                8,
                62,
                1,
                |t| u64::from(t.has_incidents()),
                |t, v| t.set_has_incidents(v != 0)
            ),
        ],
        vec![f!(
            "edgeindex",
            0,
            4,
            0,
            22,
            |t| u64::from(t.edgeindex()),
            |t, v| t.set_edgeindex(v as u32)
        )],
        vec![
            f!(
                "edgeindex",
                0,
                8,
                0,
                22,
                |r| u64::from(r.edgeindex()),
                |r, v| r.set_edgeindex(v as u32)
            ),
            f!(
                "except_destination",
                0,
                8,
                40,
                1,
                |r| u64::from(r.except_destination()),
                |r, v| r.set_except_destination(v != 0)
            ),
            f!("value", 8, 8, 0, 64, |r| r.value(), |r, v| r.set_value(v)),
        ],
        vec![f!(
            "speed",
            0,
            8,
            54,
            8,
            |c| u64::from(c.speed()),
            |c, v| c.set_speed(v as u32)
        )],
    )
}

#[test]
fn static_layouts() {
    check_static(&directed_edge_fields(), DE_UNLISTED);
    check_static(&node_info_fields(), NI_UNLISTED);
    check_static(
        &header_fields(),
        &[
            (8, 8, 0, 64),
            (16, 8, 0, 64),
            (24, 8, 0, 64),
            (40, 8, 63, 1),
            (48, 4, 22, 10),
            (52, 4, 21, 11),
            (56, 8, 16, 7),
            (56, 8, 63, 1),
            (64, 8, 48, 16),
            (72, 8, 40, 24),
            (80, 8, 0, 64),
            (116, 8, 0, 64),
            (124, 8, 0, 64),
            (132, 8, 0, 64),
            (140, 8, 0, 64),
            (148, 8, 0, 64),
            (156, 8, 0, 64),
            (164, 8, 0, 64),
            (172, 8, 0, 64),
            (180, 8, 0, 64),
            (188, 8, 0, 64),
            (196, 8, 0, 64),
            (204, 8, 0, 64),
            (212, 4, 0, 32),
            (228, 4, 0, 32),
            (232, 8, 0, 64),
            (240, 8, 0, 64),
            (248, 8, 0, 64),
            (256, 8, 0, 64),
            (264, 8, 0, 64),
        ],
    );
    check_static(&complex_restriction_fields(), &[(16, 8, 47, 17)]);
    let (ei, ni, ts, tl, ar, csl) = small_fields();
    check_static(&ei, &[(8, 4, 31, 1)]);
    check_static(&ni, &[(0, 4, 30, 2)]);
    check_static(&ts, &[(0, 8, 63, 1)]);
    check_static(&tl, &[(0, 4, 22, 10), (4, 4, 0, 32)]);
    check_static(&ar, &[(0, 8, 22, 18), (0, 8, 41, 23)]);
    check_static(&csl, &[(0, 8, 0, 54), (0, 8, 62, 2)]);
}

#[test]
fn directed_edge_special_fields() {
    let mut e: DirectedEdge = bytemuck::Zeroable::zeroed();
    e.set_max_up_slope(100.0);
    e.set_max_down_slope(-100.0);
    let w3 = u64::from_le_bytes(bytemuck::bytes_of(&e)[24..32].try_into().unwrap());
    assert_eq!(w3, (0x1f << 24) | (0x1f << 29));

    let mut e: DirectedEdge = bytemuck::Zeroable::zeroed();
    for i in 0..8 {
        e.set_turntype(i, baldr::TurnType::SlightLeft);
        e.set_edge_to_left(i, true);
    }
    let w4 = u64::from_le_bytes(bytemuck::bytes_of(&e)[32..40].try_into().unwrap());
    assert_eq!(w4, 0xffff_ffff);

    let mut e: DirectedEdge = bytemuck::Zeroable::zeroed();
    for i in 0..8 {
        e.set_stopimpact(i, 7);
        e.set_edge_to_right(i, true);
    }
    assert_eq!(e.lineid(), u32::MAX);

    let mut e: DirectedEdge = bytemuck::Zeroable::zeroed();
    e.set_shortcut(7);
    e.set_superseded(7);
    let w5 = u32::from_le_bytes(bytemuck::bytes_of(&e)[44..48].try_into().unwrap());
    assert_eq!(w5, (64 << 14) | (64 << 21) | (1 << 28));
    assert_eq!(e.superseded_idx(), 7);
    e.set_hierarchy_roadclass(RoadClass::Tertiary, true);
    assert_eq!(e.shortcut(), 4);
    assert!(!e.is_shortcut());
}

#[test]
fn node_info_special_fields() {
    let mut n: NodeInfo = bytemuck::Zeroable::zeroed();
    n.set_timezone(1023).unwrap();
    let raw = bytemuck::bytes_of(&n);
    let w1 = u64::from_le_bytes(raw[8..16].try_into().unwrap());
    let w2 = u64::from_le_bytes(raw[16..24].try_into().unwrap());
    assert_eq!(w1, 0x1ff << 40);
    assert_eq!(w2, 1 << 62);

    let mut n: NodeInfo = bytemuck::Zeroable::zeroed();
    n.set_elevation(1e9);
    n.set_local_edge_count(8);
    for i in 0..8 {
        n.set_local_driveability(i, baldr::Traversability::Both);
    }
    let w2 = u64::from_le_bytes(bytemuck::bytes_of(&n)[16..24].try_into().unwrap());
    assert_eq!(w2, (0xffff << 24) | (7 << 40) | (0x7fff << 47));

    let mut n: NodeInfo = bytemuck::Zeroable::zeroed();
    n.set_latlng(
        PointLLExt::new(0.0, 0.0),
        PointLLExt::new(4.194_303, 4.194_303),
    );
    let w0 = u64::from_le_bytes(bytemuck::bytes_of(&n)[0..8].try_into().unwrap());
    // 4194303 in the 6-digit fields, 0 in the 7th-digit fields
    assert_eq!(w0, 0x3f_ffff | (0x3f_ffff << 26));
}

type PointLLExt = midgard::PointLL;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn directed_edge_fields_round_trip(seed in proptest::collection::vec(any::<u8>(), 48), picks in proptest::collection::vec(any::<u64>(), 64)) {
        check_dynamic(&directed_edge_fields(), &seed, &picks);
    }

    #[test]
    fn node_info_fields_round_trip(seed in proptest::collection::vec(any::<u8>(), 32), picks in proptest::collection::vec(any::<u64>(), 32)) {
        // connecting_wayid needs the headings word below 2^63 to read back
        let mut seed = seed;
        seed[31] &= 0x7f;
        check_dynamic(&node_info_fields(), &seed, &picks);
    }

    #[test]
    fn header_fields_round_trip(seed in proptest::collection::vec(any::<u8>(), 272), picks in proptest::collection::vec(any::<u64>(), 32)) {
        let mut fields = header_fields();
        // these setters reject out-of-range input instead of truncating
        for f in &mut fields {
            match f.name {
                "transfercount" => f.max = u64::from(baldr::K_MAX_TRANSFERS),
                "departurecount" => f.max = u64::from(baldr::K_MAX_TRANSIT_DEPARTURES),
                "stopcount" => f.max = u64::from(baldr::K_MAX_TRANSIT_STOPS),
                "routecount" => f.max = u64::from(baldr::K_MAX_TRANSIT_ROUTES),
                "schedulecount" => f.max = u64::from(baldr::K_MAX_TRANSIT_SCHEDULES),
                _ => {}
            }
        }
        check_dynamic(&fields, &seed, &picks);
    }

    #[test]
    fn complex_restriction_fields_round_trip(seed in proptest::collection::vec(any::<u8>(), 24), picks in proptest::collection::vec(any::<u64>(), 32)) {
        check_dynamic(&complex_restriction_fields(), &seed, &picks);
    }

    #[test]
    fn small_struct_fields_round_trip(seed in proptest::collection::vec(any::<u8>(), 16), picks in proptest::collection::vec(any::<u64>(), 16)) {
        let (ei, ni, ts, tl, ar, csl) = small_fields();
        check_dynamic(&ei, &seed, &picks);
        check_dynamic(&ni, &seed, &picks);
        check_dynamic(&ts, &seed, &picks);
        check_dynamic(&tl, &seed, &picks);
        check_dynamic(&ar, &seed, &picks);
        check_dynamic(&csl, &seed, &picks);
    }
}
