//! Port of `test/signinfo.cc`.

#![allow(
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::cast_possible_truncation,
    clippy::manual_midpoint,
    clippy::field_reassign_with_default,
    unused_variables,
    unused_assignments
)]

use std::collections::BTreeMap;

use baldr::SignInfo;
use baldr::sign::SignType;
use mjolnir::graphbuilder::create_sign_info_list;
use mjolnir::osmdata::OSMData;
use mjolnir::osmnode::OSMNode;
use mjolnir::osmnodelinguistic::OSMNodeLinguistic;
use mjolnir::osmway::{LinguisticMap, OSMWay};
use mjolnir::seq::Sequence;

struct Ctx {
    osmdata: OSMData,
    pronunciation_map: LinguisticMap,
    lang_map: LinguisticMap,
    linguistic_node: Sequence<OSMNodeLinguistic>,
}

impl Ctx {
    fn signs(&self, node: &OSMNode, way: &OSMWay, ramp: bool, tc: bool) -> (bool, Vec<SignInfo>) {
        let mut signs = Vec::new();
        let mut linguistics = Vec::new();
        let has_guide = create_sign_info_list(
            node,
            way,
            &self.pronunciation_map,
            &self.lang_map,
            &self.osmdata,
            &[],
            &self.linguistic_node,
            &mut signs,
            &mut linguistics,
            false,
            true,
            ramp,
            tc,
        );
        (has_guide, signs)
    }
}

fn check(signs: &[SignInfo], expected: &[(SignType, &str)]) {
    assert_eq!(signs.len(), expected.len(), "{signs:?}");
    for (s, (t, text)) in signs.iter().zip(expected) {
        assert_eq!(s.type_(), *t);
        assert_eq!(s.text(), *text);
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn signinfo_exit_to_test() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("test_sign_linguistic_node.bin")
        .to_string_lossy()
        .into_owned();
    let mut ctx = Ctx {
        osmdata: OSMData::default(),
        pronunciation_map: BTreeMap::new(),
        lang_map: BTreeMap::new(),
        linguistic_node: Sequence::open(&file, true).unwrap(),
    };
    let mut node = OSMNode::new(1234);
    let mut exit_node = OSMNode::new(1234);
    let way = OSMWay::default();
    exit_node
        .set_ref_index(ctx.osmdata.node_names.index("5"))
        .unwrap();
    exit_node
        .set_name_index(ctx.osmdata.node_names.index("PATP West Exit"))
        .unwrap();

    let (g, s) = ctx.signs(&exit_node, &way, true, false);
    assert!(!g, "Exits should not be Guides");
    check(
        &s,
        &[
            (SignType::ExitNumber, "5"),
            (SignType::ExitName, "PATP West Exit"),
        ],
    );

    let toward4 = [
        (SignType::ExitToward, "US 11"),
        (SignType::ExitToward, "I 81"),
        (SignType::ExitToward, "Carlisle"),
        (SignType::ExitToward, "Harrisburg"),
    ];
    node.set_exit_to_index(
        ctx.osmdata
            .node_names
            .index("US 11;To I 81;Carlisle;Harrisburg"),
    )
    .unwrap();
    let (g, s) = ctx.signs(&node, &way, true, false);
    assert!(!g);
    check(&s, &toward4);

    node.set_exit_to_index(
        ctx.osmdata
            .node_names
            .index("US 11;Toward I 81;Carlisle;Harrisburg"),
    )
    .unwrap();
    let (g, s) = ctx.signs(&node, &way, true, false);
    assert!(!g);
    check(&s, &toward4);

    node.set_exit_to_index(ctx.osmdata.node_names.index("I 95 To I 695"))
        .unwrap();
    let (g, s) = ctx.signs(&node, &way, true, false);
    assert!(!g);
    check(
        &s,
        &[
            (SignType::ExitBranch, "I 95"),
            (SignType::ExitToward, "I 695"),
        ],
    );

    node.set_exit_to_index(ctx.osmdata.node_names.index("I 495 Toward I 270"))
        .unwrap();
    let (g, s) = ctx.signs(&node, &way, true, false);
    assert!(!g);
    check(
        &s,
        &[
            (SignType::ExitBranch, "I 495"),
            (SignType::ExitToward, "I 270"),
        ],
    );

    node.set_exit_to_index(ctx.osmdata.node_names.index("I 495 Toward I 270 To I 95"))
        .unwrap();
    let (g, s) = ctx.signs(&node, &way, true, false);
    assert!(!g);
    check(&s, &[(SignType::ExitToward, "I 495 Toward I 270 To I 95")]);

    let mut way = OSMWay::default();
    way.destination_ref_index_ = ctx.osmdata.name_offset_map.index("I 495 North");
    let (g, s) = ctx.signs(&node, &way, true, false);
    assert!(!g);
    check(&s, &[(SignType::ExitBranch, "I 495 North")]);
    assert!(s[0].is_route_num());

    let (g, s) = ctx.signs(&node, &way, false, true);
    assert!(g, "Guides should not be Exits");
    check(&s, &[(SignType::GuideBranch, "I 495 North")]);
    assert!(s[0].is_route_num());

    let mut way2 = OSMWay::default();
    way2.destination_ref_to_index_ = ctx.osmdata.name_offset_map.index("I 695 North");
    let (g, s) = ctx.signs(&node, &way2, true, false);
    assert!(!g);
    check(&s, &[(SignType::ExitToward, "I 695 North")]);
    assert!(s[0].is_route_num());

    // way3 is set up like way2 but, as in the C++ test, way2 is used
    let mut way3 = OSMWay::default();
    way3.destination_ref_to_index_ = ctx.osmdata.name_offset_map.index("I 695 North");
    let (g, s) = ctx.signs(&node, &way2, false, true);
    assert!(g);
    check(&s, &[(SignType::GuideToward, "I 695 North")]);
    assert!(s[0].is_route_num());

    let (g, s) = ctx.signs(&exit_node, &way2, false, true);
    assert!(g);
    check(&s, &[(SignType::GuideToward, "I 695 North")]);
    assert!(s[0].is_route_num());
}
