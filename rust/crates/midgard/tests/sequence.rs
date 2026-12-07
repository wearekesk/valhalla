//! Port of test/sequence.cc
//!
//! Files live in a per-test temp dir because cargo runs tests in parallel; the C++
//! `Iterator` test reuses the file `ReadWrite` wrote, so it writes its own here.
#![allow(
    clippy::unreadable_literal,
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::float_cmp,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::needless_raw_string_hashes,
    clippy::manual_assert,
    clippy::manual_midpoint,
    clippy::doc_markdown,
    clippy::items_after_statements,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::explicit_counter_loop,
    clippy::uninlined_format_args,
    clippy::const_is_empty,
    clippy::bool_assert_comparison,
    clippy::assert_is_empty
)]
mod common;

use bytemuck::{Pod, Zeroable};
use midgard::Sequence;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
struct OsmNode {
    id: u64,
    lng: f32,
    lat: f32,
    attributes: u32,
    // the C++ struct has this as implicit tail padding
    _pad: u32,
}

/// Stand-in for `mjolnir::OSMWayNode` (only the sorted fields matter).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
struct OsmNodeRecord {
    osmid: u64,
    other: [u32; 6],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
struct OsmWayNode {
    node: OsmNodeRecord,
    way_index: u32,
    way_shape_node_index: u32,
}

fn write_nodes(file_name: &str, count: u64) {
    let mut sequence = Sequence::<OsmNode>::new(file_name, true, 512).expect("open");
    let mut i = count - 1;
    while i < count {
        sequence
            .push_back(OsmNode {
                id: i,
                ..Default::default()
            })
            .expect("push");
        i = i.wrapping_sub(1);
    }
}

fn sort_nodes(file_name: &str) {
    let mut sequence = Sequence::<OsmNode>::new(file_name, false, 512).expect("open");
    sequence
        .sort(
            |a, b| a.id < b.id,
            1,
            Sequence::<OsmNode>::default_sort_buffer_size(),
        )
        .expect("sort");
}

fn read_nodes(file_name: &str, count: u64) {
    let mut sequence = Sequence::<OsmNode>::new(file_name, false, 512).expect("open");
    let less_than = |a: &OsmNode, b: &OsmNode| a.id < b.id;
    for i in 0..count {
        let element = sequence.at(i as usize);
        let mut node = sequence.get_at(element);
        assert_eq!(node.id, i, "Found wrong node at: {i}");
        node.lat = 7.0;
        node.lng = 7.0;
        sequence.set_at(element, node);
        let target = OsmNode {
            id: i,
            ..Default::default()
        };
        assert_ne!(
            sequence.find(&target, less_than).expect("find"),
            sequence.end(),
            "Didn't find node {i}"
        );
    }
}

#[test]
fn sequence_read_write() {
    let dir = common::test_dir("sequence_read_write");
    let file_name = dir.join("nodes.nd").to_string_lossy().to_string();
    let count = 1024;
    write_nodes(&file_name, count);
    sort_nodes(&file_name);
    read_nodes(&file_name, count);
    let _ = std::fs::remove_dir_all(dir);
}

// deterministic bit mix so every element's payload is derivable from its insertion index
fn mix(mut x: u64) -> u64 {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 29;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^= x >> 32;
    x
}

#[test]
fn sequence_parallel_sort() {
    const COUNT: usize = 1_000_001;
    let osmid = |i: u64| 12_000_000_000u64 + mix(i) % (COUNT as u64 * 8);
    let by_osmid = |a: &OsmWayNode, b: &OsmWayNode| a.node.osmid < b.node.osmid;
    let by_way_shape = |a: &OsmWayNode, b: &OsmWayNode| {
        if a.way_index == b.way_index {
            return a.way_shape_node_index < b.way_shape_node_index;
        }
        a.way_index < b.way_index
    };

    let dir = common::test_dir("sequence_parallel_sort");
    let file_name = dir
        .join("sequence_way_nodes.bin")
        .to_string_lossy()
        .to_string();
    {
        let mut way_nodes = Sequence::<OsmWayNode>::open(&file_name, true).expect("open");
        let (mut way, mut shape, mut shape_length) = (0u32, 0u32, 2u32);
        for i in 0..COUNT as u64 {
            let mut way_node = OsmWayNode::default();
            way_node.node.osmid = osmid(i);
            way_node.way_index = way;
            way_node.way_shape_node_index = shape;
            way_nodes.push_back(way_node).expect("push");

            // ways of between 2 and 22 nodes each, cycling
            shape += 1;
            if shape == shape_length {
                way += 1;
                shape = 0;
                shape_length = (way % 21) + 2;
            }
        }
    }

    // a full cycle of 21 ways holds 252 nodes, so way w's first node index has a closed form
    let way_offset = |w: u64| w / 21 * 252 + (w % 21) * (w % 21 + 3) / 2;

    let verify_insertion_order = || {
        let way_nodes = Sequence::<OsmWayNode>::open(&file_name, false).expect("open");
        assert_eq!(way_nodes.size(), COUNT);
        for i in 0..COUNT {
            let way_node = way_nodes.get(i);
            assert_eq!(
                way_offset(u64::from(way_node.way_index))
                    + u64::from(way_node.way_shape_node_index),
                i as u64,
                "Out of order at {i}"
            );
        }
    };

    // small buffers force the chunked parallel path
    let configs: [(usize, usize); 4] = [
        (100_000, 4),  // 11 chunks, the last one holds a single element
        (33333, 8),    // 31 chunks, the last one holds only 11 elements
        (300_000, 16), // more workers than chunks, clamped in both phases
        (100_000, 1),  // single worker still takes the chunked path
    ];
    for (buffer_size, concurrency) in configs {
        let trace = format!("buffer_size={buffer_size} concurrency={concurrency}");
        Sequence::<OsmWayNode>::open(&file_name, false)
            .expect("open")
            .sort(by_osmid, concurrency, buffer_size)
            .expect("sort");

        {
            let way_nodes = Sequence::<OsmWayNode>::open(&file_name, false).expect("open");
            assert_eq!(way_nodes.size(), COUNT, "{trace}");
            let mut seen = vec![false; COUNT];
            let mut prev = 0u64;
            for i in 0..COUNT {
                let way_node = way_nodes.get(i);
                assert!(prev <= way_node.node.osmid, "{trace}: Out of order at {i}");
                prev = way_node.node.osmid;
                let index = way_offset(u64::from(way_node.way_index))
                    + u64::from(way_node.way_shape_node_index);
                assert!(index < COUNT as u64, "{trace}: Torn element at {i}");
                assert!(!seen[index as usize], "{trace}: Duplicated element at {i}");
                seen[index as usize] = true;
                assert_eq!(
                    way_node.node.osmid,
                    osmid(index),
                    "{trace}: Torn element at {i}"
                );
            }
        }

        Sequence::<OsmWayNode>::open(&file_name, false)
            .expect("open")
            .sort(by_way_shape, concurrency, buffer_size)
            .expect("sort");
        verify_insertion_order();
    }

    // sorting an already sorted file must preserve the order
    Sequence::<OsmWayNode>::open(&file_name, false)
        .expect("open")
        .sort(by_way_shape, 4, 100_000)
        .expect("sort");
    verify_insertion_order();

    let _ = std::fs::remove_dir_all(dir);
}

// duplicate-heavy node ids stress the splitters: equal samples collapse partitions to empty ones
#[test]
fn sequence_parallel_sort_duplicate_keys() {
    const COUNT: usize = 500_000;
    let by_osmid = |a: &OsmWayNode, b: &OsmWayNode| a.node.osmid < b.node.osmid;

    let dir = common::test_dir("sequence_parallel_sort_duplicate_keys");
    let file_name = dir
        .join("sequence_way_nodes_duplicates.bin")
        .to_string_lossy()
        .to_string();
    for distinct in [1u64, 16u64] {
        {
            let mut way_nodes = Sequence::<OsmWayNode>::open(&file_name, true).expect("open");
            for i in 0..COUNT as u64 {
                let mut way_node = OsmWayNode::default();
                way_node.node.osmid = 12_000_000_000u64 + mix(i) % distinct;
                way_node.way_index = i as u32;
                way_node.way_shape_node_index = (mix(i) >> 32) as u32;
                way_nodes.push_back(way_node).expect("push");
            }
        }

        Sequence::<OsmWayNode>::open(&file_name, false)
            .expect("open")
            .sort(by_osmid, 8, 33333)
            .expect("sort");

        let way_nodes = Sequence::<OsmWayNode>::open(&file_name, false).expect("open");
        assert_eq!(way_nodes.size(), COUNT);
        let mut seen = vec![false; COUNT];
        let mut prev = 0u64;
        for i in 0..COUNT {
            let way_node = way_nodes.get(i);
            assert!(
                prev <= way_node.node.osmid,
                "distinct={distinct}: Out of order at {i}"
            );
            prev = way_node.node.osmid;
            assert!((way_node.way_index as usize) < COUNT);
            assert!(
                !seen[way_node.way_index as usize],
                "distinct={distinct}: Duplicated element at {i}"
            );
            seen[way_node.way_index as usize] = true;
            assert_eq!(
                way_node.node.osmid,
                12_000_000_000u64 + mix(u64::from(way_node.way_index)) % distinct,
                "distinct={distinct}: Torn element at {i}"
            );
            assert_eq!(
                way_node.way_shape_node_index,
                (mix(u64::from(way_node.way_index)) >> 32) as u32,
                "distinct={distinct}: Torn element at {i}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sequence_iterator() {
    let dir = common::test_dir("sequence_iterator");
    let file_name = dir.join("nodes.nd").to_string_lossy().to_string();
    write_nodes(&file_name, 1024);

    let sequence = Sequence::<OsmNode>::new(&file_name, false, 512).expect("open");
    let mut i = sequence.begin();
    let j = i + 1;
    assert_eq!(j.position(), 1, "Plus operator wasn't right");

    i.inc();
    assert_eq!(i.position(), 1, "Pre-increment operator wasn't right");

    let k = i - 1;
    assert_eq!(k.position(), 0, "Minus operator wasn't right");

    i.dec();
    assert_eq!(i.position(), 0, "Pre-decrement operator wasn't right");
    let _ = std::fs::remove_dir_all(dir);
}
