//! Port of `test/double_bucket_queue.cc`. `EdgeLabel.test_sizeof` is a sif EdgeLabel test and
//! lives with sif.

// literals and conversions are transcribed from the C++ test
#![allow(
    clippy::unreadable_literal,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::too_many_lines,
    clippy::assert_is_empty,
    clippy::doc_markdown,
    clippy::format_collect,
    clippy::if_not_else,
    clippy::map_unwrap_or,
    clippy::trivially_copy_pass_by_ref
)]

use std::collections::BTreeSet;

use baldr::double_bucket_queue::{DoubleBucketQueue, K_INVALID_LABEL, SortCost};

#[derive(Clone, Copy, Default)]
struct SimpleLabel {
    c: f32,
}

impl SortCost for SimpleLabel {
    fn sortcost(&self) -> f32 {
        self.c
    }
}

/// xorshift64* standing in for the randomly seeded `std::mt19937` of the C++ test
struct Rng(u64);

impl Rng {
    fn rand01(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let v = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D);
        (v >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn try_add_remove(costs: &[u32], expectedorder: &[u32]) {
    let mut edgelabels: Vec<SimpleLabel> = Vec::new();
    let mut adjlist = DoubleBucketQueue::new(0.0, 10000.0, 1).unwrap();
    for (i, &cost) in costs.iter().enumerate() {
        edgelabels.push(SimpleLabel { c: cost as f32 });
        adjlist.add(&edgelabels, i as u32);
    }
    for &expected in expectedorder {
        let labelindex = adjlist.pop(&edgelabels);
        let mut edgelabel = SimpleLabel::default();
        if labelindex != K_INVALID_LABEL {
            edgelabel = edgelabels[labelindex as usize];
        }
        assert_eq!(
            edgelabel.sortcost(),
            expected as f32,
            "TryAddRemove: expected order test failed"
        );
    }
}

#[test]
fn double_bucket_queue_test_invalid_construction() {
    assert!(
        DoubleBucketQueue::new(0.0, 10000.0, 0).is_err(),
        "Invalid bucket size not caught"
    );
    assert!(
        DoubleBucketQueue::new(0.0, 0.0, 1).is_err(),
        "Invalid cost range not caught"
    );
}

#[test]
fn double_bucket_queue_test_add_remove() {
    let costs = [
        67,
        325,
        25,
        466,
        1000,
        100_005,
        758,
        167,
        258,
        16442,
        278,
        111_111_000,
    ];
    let mut expectedorder = costs.to_vec();
    expectedorder.sort_unstable();
    try_add_remove(&costs, &expectedorder);
}

fn try_clear(costs: &[u32]) {
    let mut edgelabels: Vec<SimpleLabel> = Vec::new();
    let mut adjlist = DoubleBucketQueue::new(0.0, 10000.0, 50).unwrap();
    for (i, &cost) in costs.iter().enumerate() {
        edgelabels.push(SimpleLabel { c: cost as f32 });
        adjlist.add(&edgelabels, i as u32);
    }
    adjlist.clear();
    let idx = adjlist.pop(&edgelabels);
    assert_eq!(
        idx, K_INVALID_LABEL,
        "TryClear: failed to return invalid edge index after Clear"
    );
}

#[test]
fn double_bucket_queue_test_clear() {
    let costs = [
        67,
        325,
        25,
        466,
        1000,
        100_005,
        758,
        167,
        258,
        16442,
        278,
        111_111_000,
    ];
    try_clear(&costs);
}

#[test]
fn double_bucket_queue_rc4_float_precision_errors() {
    // what happens when the internal floats in DoubleBucketQueue lose precision
    let costs = [1_320_209_856];
    try_add_remove(&costs, &costs);
}

fn try_remove(dbqueue: &mut DoubleBucketQueue, num_to_remove: usize, costs: &[SimpleLabel]) {
    let mut previous_cost = f32::NEG_INFINITY;
    for _ in 0..num_to_remove {
        let top = dbqueue.pop(costs);
        assert_ne!(
            top, K_INVALID_LABEL,
            "TryAddRemove: expected {num_to_remove} labels to remove"
        );
        let cost = costs[top as usize].sortcost();
        assert!(
            previous_cost <= cost,
            "TryAddRemove: expected order test failed"
        );
        previous_cost = cost;
    }
    let top = dbqueue.pop(costs);
    assert_eq!(top, K_INVALID_LABEL, "Simulation: expect list to be empty");
}

fn try_simulation(
    dbqueue: &mut DoubleBucketQueue,
    costs: &mut Vec<SimpleLabel>,
    loop_count: usize,
    expansion_size: usize,
    max_increment_cost: usize,
    seed: u64,
) {
    // track all label indexes in the queue (ordered so the run is reproducible)
    let mut added_labels: BTreeSet<u32> = BTreeSet::new();
    let idx = costs.len() as u32;
    costs.push(SimpleLabel { c: 10.0 });
    dbqueue.add(costs, idx);

    let mut rng = Rng(seed);
    for _ in 0..loop_count {
        let key = dbqueue.pop(costs);
        if key == K_INVALID_LABEL {
            break;
        }
        let min_cost = costs[key as usize].sortcost();
        // must be the minimal one among the tracked labels
        for &k in &added_labels {
            assert!(
                min_cost <= costs[k as usize].sortcost(),
                "Simulation: minimal cost expected"
            );
        }
        added_labels.remove(&key);

        for i in 0..expansion_size {
            let newcost = (min_cost + 1.0 + rng.rand01() * max_increment_cost as f32).floor();
            if i % 2 == 0 && !added_labels.is_empty() {
                // decrease cost
                let pick = (rng.rand01() * added_labels.len() as f32) as usize;
                let idx = *added_labels
                    .iter()
                    .nth(pick.min(added_labels.len() - 1))
                    .unwrap();
                if newcost < costs[idx as usize].sortcost() {
                    dbqueue.decrease(costs, idx, newcost);
                    costs[idx as usize] = SimpleLabel { c: newcost };
                }
            } else {
                // add new label
                let idx = costs.len() as u32;
                costs.push(SimpleLabel { c: newcost });
                dbqueue.add(costs, idx);
                added_labels.insert(idx);
            }
        }
    }
    try_remove(dbqueue, added_labels.len(), costs);
}

#[test]
fn double_bucket_queue_test_simulation() {
    let cases: [(f32, u32, usize, usize, usize); 4] = [
        (1.0, 100_000, 1000, 10, 1000),
        (1.0, 100_000, 222, 40, 100),
        (1.0, 100_000, 333, 60, 100),
        (1.0, 1000, 333, 60, 100),
    ];
    for (n, (range, bucketsize, loops, expansion, max_inc)) in cases.into_iter().enumerate() {
        let mut costs: Vec<SimpleLabel> = Vec::new();
        let mut dbqueue = DoubleBucketQueue::new(0.0, range, bucketsize).unwrap();
        try_simulation(
            &mut dbqueue,
            &mut costs,
            loops,
            expansion,
            max_inc,
            0x9E37_79B9_7F4A_7C15 ^ n as u64,
        );
    }
}

/// Clearing only the buckets used since the last clear leaves the queue as empty as a full sweep:
/// labels from every bucket, the overflow and a decrease never pop again, across reuses.
#[test]
fn double_bucket_queue_clear_after_reuse() {
    let mut labels: Vec<SimpleLabel> = Vec::new();
    let mut q = DoubleBucketQueue::default();
    for round in 0..4u32 {
        q.reuse(0.0, 1000.0 + 500.0 * round as f32, 1 + round)
            .unwrap();
        labels.clear();
        for (i, c) in [3.0, 999.0, 400.0, 5000.0, 12.0, 700.0]
            .into_iter()
            .enumerate()
        {
            labels.push(SimpleLabel { c });
            q.add(&labels, i as u32);
        }
        q.decrease(&labels, 2, 1.0);
        labels[2].c = 1.0;
        assert_eq!(q.pop(&labels), 2);
        assert_eq!(q.pop(&labels), 0);
        q.clear();
        assert_eq!(q.pop(&labels), K_INVALID_LABEL);
        q.clear();
        q.clear();
        // a cleared queue pops what is added afterwards, in order, and nothing else
        for (i, c) in [50.0, 20.0, 900.0].into_iter().enumerate() {
            labels[i].c = c;
            q.add(&labels, i as u32);
        }
        assert_eq!(q.pop(&labels), 1);
        assert_eq!(q.pop(&labels), 0);
        assert_eq!(q.pop(&labels), 2);
        assert_eq!(q.pop(&labels), K_INVALID_LABEL);
        q.clear();
    }
}
