//! Sizes, bitfield layouts and temp-file round trips of the OSM intermediate structs.

use std::mem::size_of;

use baldr::graphconstants::{
    AccessType, CycleLane, HOVEdgeType, NodeType, RestrictionType, RoadClass, SacScale, Surface,
    Use,
};
use baldr::{ConditionalSpeedLimit, GraphId};
use mjolnir::osmaccessrestriction::{AccessRestrictionDirection, OSMAccessRestriction};
use mjolnir::osmdata::{
    OSMAreaMember, OSMBSSNode, OSMBike, OSMData, OSMLaneConnectivity, OSMWayNode, OSMWayNodeShape,
};
use mjolnir::osmlinguistic::OSMLinguistic;
use mjolnir::osmnode::{K_MAX_NODE_NAME_INDEX, OSMNode};
use mjolnir::osmnodelinguistic::OSMNodeLinguistic;
use mjolnir::osmrestriction::OSMRestriction;
use mjolnir::osmway::OSMWay;

#[test]
fn sizes() {
    assert_eq!(size_of::<OSMWay>(), 320);
    assert_eq!(size_of::<OSMNode>(), 32);
    assert_eq!(size_of::<OSMWayNode>(), 40);
    assert_eq!(size_of::<OSMWayNodeShape>(), 8);
    assert_eq!(size_of::<OSMBSSNode>(), 40);
    assert_eq!(size_of::<OSMRestriction>(), 288);
    assert_eq!(size_of::<OSMAccessRestriction>(), 16);
    assert_eq!(size_of::<OSMLinguistic>(), 8);
    assert_eq!(size_of::<OSMNodeLinguistic>(), 72);
    assert_eq!(size_of::<OSMBike>(), 12);
    assert_eq!(size_of::<OSMAreaMember>(), 16);
    assert_eq!(size_of::<OSMLaneConnectivity>(), 16);
}

fn words<T: bytemuck::Pod>(v: &T) -> Vec<u8> {
    bytemuck::bytes_of(v).to_vec()
}

#[test]
fn osmnode_layout() {
    let mut n = OSMNode::new(7);
    assert_eq!(n.osmid(), 7);
    assert_eq!((n.lng7_, n.lat7_), (u32::MAX, u32::MAX));
    n.set_latlng(-76.5, 39.25);
    assert_eq!(n.lng7_, 1_035_000_000);
    assert_eq!(n.lat7_, 1_292_500_000);
    let ll = n.latlng();
    assert!((ll.lng() + 76.5).abs() < 1e-9 && (ll.lat() - 39.25).abs() < 1e-9);

    let mut n = OSMNode::default();
    n.set_name_index(K_MAX_NODE_NAME_INDEX).unwrap();
    assert!(n.set_name_index(K_MAX_NODE_NAME_INDEX + 1).is_err());
    assert_eq!(n.ref_index(), 0);
    n.set_named_intersection(true);
    // name 21 bits, ref 21, exit_to 21, named_intersection at bit 63
    let w1 = u64::from_le_bytes(words(&n)[8..16].try_into().unwrap());
    assert_eq!(w1, (1u64 << 63) | u64::from(K_MAX_NODE_NAME_INDEX));
    n.set_exit_to_index(1).unwrap();
    let w1 = u64::from_le_bytes(words(&n)[8..16].try_into().unwrap());
    assert_eq!(w1 >> 42 & 0x1f_ffff, 1);

    let mut n = OSMNode::default();
    n.set_linguistic_info_index(3).unwrap();
    n.set_direction(true);
    let w2 = u32::from_le_bytes(words(&n)[16..20].try_into().unwrap());
    assert_eq!(w2, 3 | (1 << 31));

    let mut n = OSMNode::default();
    n.set_access(4095);
    n.set_type(NodeType(15));
    n.set_synthetic(true);
    let w3 = u32::from_le_bytes(words(&n)[20..24].try_into().unwrap());
    assert_eq!(w3, 0xffff | (1 << 27));
    assert_eq!(n.access(), 4095);
    assert_eq!(n.type_(), NodeType(15));
    n.set_flat_loop(true);
    assert!(n.flat_loop() && !n.urban() && n.synthetic());
}

#[test]
fn osmway_layout() {
    let mut w = OSMWay::new(42);
    w.set_destination_only(true);
    w.set_sac_scale(SacScale(7));
    let attr = u32::from_le_bytes(words(&w)[292..296].try_into().unwrap());
    assert_eq!(attr, 1 | (7 << 29));
    assert_eq!(w.sac_scale(), SacScale(7));
    w.set_surface(Surface(7));
    w.set_bike_network(15);
    assert_eq!(w.surface(), Surface(7));
    assert_eq!(w.bike_network(), 15);
    assert!(w.destination_only() && !w.no_thru_traffic());

    w.set_road_class(RoadClass(7));
    w.set_link(true);
    w.set_use(Use(63));
    w.set_lanes(99);
    w.set_pedestrian_backward(true);
    w.set_hov_type(HOVEdgeType(1));
    let class = u32::from_le_bytes(words(&w)[296..300].try_into().unwrap());
    assert_eq!(class & 0x3ff, 0x3ff);
    assert_eq!(class >> 10 & 0xf, 15);
    assert_eq!(class >> 31, 1);
    assert_eq!(w.lanes(), 15);
    assert_eq!(w.forward_lanes(), 0);

    w.set_moped_backward(true);
    w.set_cyclelane_left(CycleLane(3));
    w.set_area(true);
    let access = u16::from_le_bytes(words(&w)[300..302].try_into().unwrap());
    let bike = u16::from_le_bytes(words(&w)[302..304].try_into().unwrap());
    assert_eq!(access, 1 << 15);
    assert_eq!(bike, (3 << 2) | (1 << 14));

    w.set_node_count(70000);
    assert_eq!(w.node_count(), 65535);
    w.set_speed(200.0);
    assert_eq!(w.speed(), 140);
    w.set_speed(49.5);
    assert_eq!(w.speed(), 50);
    w.set_speed_limit(255.0);
    assert_eq!(w.speed_limit(), 255);
    w.set_layer(-2);
    let b = words(&w);
    assert_eq!(u16::from_le_bytes(b[304..306].try_into().unwrap()), 65535);
    assert_eq!(b[307], 50);
    assert_eq!(b[313].cast_signed(), -2);
    assert_eq!(u64::from_le_bytes(b[0..8].try_into().unwrap()), 42);
    w.set_duration(9);
    assert_eq!(
        u32::from_le_bytes(words(&w)[288..292].try_into().unwrap()),
        9
    );
}

#[test]
fn restriction_layout_and_order() {
    let mut r = OSMRestriction::new();
    r.set_type(RestrictionType::OnlyProbable);
    r.set_modes(4095);
    r.set_probability(127);
    let attr = u32::from_le_bytes(words(&r)[280..284].try_into().unwrap());
    assert_eq!(attr, 0xa | (0xfff << 4) | (0x7f << 16));
    r.set_vias(&[5, 6]);
    assert_eq!(r.vias(), vec![5, 6]);
    r.set_vias(&[1; 32]);
    assert_eq!(r.vias(), vec![5, 6]);
    r.set_via_graphid(GraphId { value: 99 });
    assert_eq!(r.via(), 99);

    let mut a = OSMRestriction::new();
    a.set_from(1);
    a.set_to(2);
    let mut b = a;
    b.set_time_domain(1);
    assert!(a < b);
    b.set_type(RestrictionType::NoUTurn);
    b.set_time_domain(0);
    assert_eq!(a, b);
    b.set_vias(&[3]);
    assert!(a < b);
}

#[test]
fn access_restriction_layout() {
    let mut r = OSMAccessRestriction::new();
    r.set_type(AccessType::MaxAxles);
    r.set_modes(4095);
    r.set_except_destination(true);
    r.set_direction(AccessRestrictionDirection::Backward);
    r.set_value(77);
    let b = words(&r);
    assert_eq!(u64::from_le_bytes(b[0..8].try_into().unwrap()), 77);
    assert_eq!(
        u16::from_le_bytes(b[8..10].try_into().unwrap()),
        9 | (4095 << 4)
    );
    assert_eq!(u16::from_le_bytes(b[10..12].try_into().unwrap()), 1);
    assert_eq!(b[12], 2);
    assert_eq!(r.type_(), AccessType::MaxAxles);
    assert_eq!(r.direction(), AccessRestrictionDirection::Backward);
}

#[test]
fn linguistic_layout() {
    let l = OSMLinguistic::new(3, 4, 1234);
    let b = words(&l);
    assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), 1234);
    assert_eq!(b[4], 3);
    assert_eq!(b[5], 4);
    assert_eq!((l.key_type(), l.key_alpha(), l.name_offset()), (3, 4, 1234));
    let mut nl = OSMNodeLinguistic::new();
    assert!(nl.is_empty());
    nl.set_ref_pronunciation_jeita_lang_index(1);
    assert!(!nl.is_empty());
    assert_eq!(&words(&nl)[68..72], &[1, 0, 0, 0]);
}

#[test]
fn osmdata_temp_files_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let tile_dir = format!("{}/", dir.path().display());

    let mut data = OSMData::new();
    data.max_changeset_id_ = 1;
    data.osm_node_count = 2;
    data.max_node_id = 12;
    let mut r = OSMRestriction::new();
    r.set_from(10);
    r.set_to(11);
    r.set_vias(&[3, 4]);
    data.restrictions.insert(10, r);
    data.via_set.insert(5);
    data.via_set.insert((1u64 << 32) + 6);
    let mut ar = OSMAccessRestriction::new();
    ar.set_value(3);
    data.access_restrictions.insert(8, ar);
    data.access_restrictions
        .insert(8, OSMAccessRestriction::new());
    data.bike_relations.insert(9, OSMBike::new(2, 3, 4));
    data.area_relations.insert(1, OSMAreaMember::new(77, true));
    data.add_to_name_map(100, "north", "I 95", true);
    data.add_to_name_map(100, "SOUTH (inner)", "US 1", true);
    data.add_to_name_map(100, "up", "X", true);
    data.add_to_name_map(101, "West", "A 1", false);
    let n = data.node_names.index("node name");
    data.lane_connectivity_map.insert(
        4,
        OSMLaneConnectivity {
            to_way_id: 4,
            from_way_id: 5,
            to_lanes_index: 1,
            from_lanes_index: 2,
        },
    );
    data.pronunciations.insert(1, OSMLinguistic::new(1, 2, 3));
    data.langs.insert(2, OSMLinguistic::new(4, 5, 6));
    let mut cs = ConditionalSpeedLimit::default();
    cs.set_speed(30);
    data.conditional_speeds.insert(3, cs);
    data.write_to_temp_files(&tile_dir).unwrap();

    let names = data.name_offset_map.name(data.way_ref[&100]).into_owned();
    assert_eq!(names, "I 95|North;US 1|South (inner)");
    assert_eq!(
        data.name_offset_map.name(data.way_ref_rev[&101]),
        "A 1|West"
    );

    // the record sizes match the C++ temp structs
    let len = |f: &str| std::fs::metadata(format!("{tile_dir}{f}")).unwrap().len();
    assert_eq!(len("osmdata_counts.bin"), 96);
    assert_eq!(len("osmdata_restrictions.bin"), 4 + 296);
    assert_eq!(len("osmdata_viaset.bin"), 4 + 2 * 4);
    assert_eq!(len("osmdata_access_restrictions.bin"), 4 + 2 * 24);
    assert_eq!(len("osmdata_bike_relations.bin"), 4 + 24);
    assert_eq!(len("osmdata_area_relations.bin"), 4 + 24);
    assert_eq!(len("osmdata_way_refs.bin"), 4 + 16);
    assert_eq!(len("osmdata_lane_connectivity.bin"), 4 + 24);
    assert_eq!(len("osmdata_pronunciation_file.bin"), 4 + 16);
    assert_eq!(len("osmdata_conditional_speed_limit_file.bin"), 4 + 16);
    assert_eq!(len("osmdata_node_names.bin"), 4 + 4 + 4 + 10);

    let mut read = OSMData::new();
    read.read_from_temp_files(dir.path().to_str().unwrap())
        .unwrap();
    assert!(read.initialized);
    assert_eq!(read.max_changeset_id_, 1);
    assert_eq!(read.osm_node_count, 2);
    assert_eq!(read.max_node_id, 12);
    assert_eq!(read.restrictions.equal_range(10), &[r]);
    // via ids are stored as uint32_t
    assert!(read.via_set.contains(&5) && read.via_set.contains(&6));
    assert_eq!(read.access_restrictions.equal_range(8).len(), 2);
    assert_eq!(read.access_restrictions.equal_range(8)[0].value(), 3);
    assert_eq!(read.bike_relations.equal_range(9), &[OSMBike::new(2, 3, 4)]);
    assert!(read.area_relations.equal_range(1)[0].outer());
    assert_eq!(read.name_offset_map.name(read.way_ref[&100]), names);
    assert_eq!(read.node_names.name(n), "node name");
    assert_eq!(read.lane_connectivity_map.equal_range(4)[0].from_way_id, 5);
    assert_eq!(read.pronunciations.equal_range(1)[0].name_offset(), 3);
    assert_eq!(read.langs.equal_range(2)[0].key_alpha(), 5);
    assert_eq!(read.conditional_speeds.equal_range(3)[0].speed(), 30);

    OSMData::cleanup_temp_files(&tile_dir);
    assert!(!std::path::Path::new(&format!("{tile_dir}osmdata_counts.bin")).exists());
}
