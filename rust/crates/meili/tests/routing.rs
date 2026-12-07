//! Port of `test/routing.cc`: the bucket queue meili's routing uses, and `RoutePathIterator`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::excessive_precision,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::items_after_statements,
    clippy::default_trait_access,
    clippy::needless_pass_by_value,
    clippy::redundant_closure_for_method_calls,
    clippy::assert_is_empty,
    dead_code
)]

use std::collections::HashSet;

use baldr::double_bucket_queue::{DoubleBucketQueue, SortCost};
use baldr::{DirectedEdge, GraphId, K_INVALID_LABEL};
use meili::routing::{LabelSet, RoutePathIterator};
use midgard::random::{Mt19937, generate_canonical_f32};
use sif::{Cost, TravelMode};

#[derive(Debug, Clone, Copy)]
struct SimpleLabel {
    c: f32,
}

impl SortCost for SimpleLabel {
    fn sortcost(&self) -> f32 {
        self.c
    }
}

fn seeded() -> Mt19937 {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(5489, |d| d.as_nanos() as u32);
    Mt19937::new(seed)
}

/// `test::rand01`: `std::uniform_real_distribution<float>(0, 1)`.
fn rand01(g: &mut Mt19937) -> f32 {
    generate_canonical_f32(g)
}

fn add(adjlist: &mut DoubleBucketQueue, costs: &[SimpleLabel]) {
    for idx in 0..costs.len() as u32 {
        adjlist.add(costs, idx);
    }
}

fn try_remove(adjlist: &mut DoubleBucketQueue, num_to_remove: usize, costs: &[SimpleLabel]) {
    let mut previous_cost = f32::NEG_INFINITY;
    for _ in 0..num_to_remove {
        let top = adjlist.pop(costs);
        let cost = costs[top as usize].sortcost();
        assert!(
            previous_cost <= cost,
            "TryAddRemove: expected order test failed"
        );
        previous_cost = cost;
    }
}

fn labels(costs: &[f32]) -> Vec<SimpleLabel> {
    costs.iter().map(|&c| SimpleLabel { c }).collect()
}

#[test]
fn routing_test_add_remove() {
    let costs = labels(&[
        67.0, 325.0, 25.0, 466.0, 1000.0, 10000.0, 758.0, 167.0, 258.0, 16442.0, 278.0,
    ]);
    let mut adjlist = DoubleBucketQueue::new(0.0, 100_000.0, 1).unwrap();
    add(&mut adjlist, &costs);
    try_remove(&mut adjlist, costs.len(), &costs);
    assert_eq!(
        adjlist.pop(&costs),
        K_INVALID_LABEL,
        "TestAddRemove: expect list to be empty"
    );

    // add randomly and remove
    let mut rng = seeded();
    let costs: Vec<SimpleLabel> = (0..10_000)
        .map(|_| SimpleLabel {
            c: (rand01(&mut rng) * 100_000.0).floor(),
        })
        .collect();
    let mut adjlist2 = DoubleBucketQueue::new(0.0, 10_000.0, 1).unwrap();
    add(&mut adjlist2, &costs);
    try_remove(&mut adjlist2, costs.len(), &costs);
    assert_eq!(
        adjlist.pop(&costs),
        K_INVALID_LABEL,
        "TestAddRemove: expect list to be empty"
    );

    // decrease
    let mut costs = labels(&[1000.0, 100.0, 10.0, 9.0, 5.0]);
    let mut adjlist3 = DoubleBucketQueue::new(0.0, 10.0, 1).unwrap();
    for i in 0..5 {
        adjlist3.add(&costs, i);
    }
    adjlist3.decrease(&costs, 3, 3.0);
    costs[3] = SimpleLabel { c: 3.0 };
    let lab = adjlist3.pop(&costs);
    assert_eq!(
        lab, 3,
        "TestAddRemove: After decrease the lowest cost label must be label 3, top = {lab}"
    );
}

fn try_simulation(loop_count: usize, expansion_size: usize, max_increment_cost: usize) {
    let mut costs: Vec<SimpleLabel> = Vec::new();
    let mut track: HashSet<u32> = HashSet::new();
    let mut adjlist = DoubleBucketQueue::new(0.0, 100_000.0, 1).unwrap();

    let idx = costs.len() as u32;
    costs.push(SimpleLabel { c: 10.0 });
    adjlist.add(&costs, idx);
    track.insert(idx);

    let mut rng = seeded();
    for _ in 0..loop_count {
        let key = adjlist.pop(&costs);
        let min_cost = costs[key as usize].sortcost();
        for &k in &track {
            assert!(
                min_cost <= costs[k as usize].sortcost(),
                "Simulation: minimal cost expected"
            );
        }
        track.remove(&key);

        for i in 0..expansion_size {
            let newcost = (min_cost + 1.0 + rand01(&mut rng) * max_increment_cost as f32).floor();
            if i % 2 == 0 && !track.is_empty() {
                let nth = (rand01(&mut rng) * (track.len() - 1) as f32) as usize;
                let idx = *track.iter().nth(nth).unwrap();
                if newcost < costs[idx as usize].sortcost() {
                    adjlist.decrease(&costs, idx, newcost);
                    costs[idx as usize] = SimpleLabel { c: newcost };
                    assert_eq!(
                        costs[idx as usize].sortcost(),
                        newcost,
                        "failed to decrease cost"
                    );
                }
            } else {
                let idx = costs.len() as u32;
                costs.push(SimpleLabel { c: newcost });
                adjlist.add(&costs, idx);
                track.insert(idx);
            }
        }
    }

    try_remove(&mut adjlist, track.len(), &costs);
    assert_eq!(
        adjlist.pop(&costs),
        K_INVALID_LABEL,
        "Simulation: expect list to be empty"
    );
}

#[test]
fn routing_test_simulation() {
    try_simulation(1000, 40, 100);
    try_simulation(222, 40, 100);
    try_simulation(333, 60, 100);
    try_simulation(333, 60, 100);
}

#[test]
fn routing_benchmark() {
    let mut rng = seeded();
    let n = 1_000_000usize;
    let costs: Vec<SimpleLabel> = (0..n)
        .map(|_| SimpleLabel {
            c: (rand01(&mut rng) * n as f32).floor(),
        })
        .collect();
    let start = std::time::Instant::now();
    let mut adjlist5 = DoubleBucketQueue::new(0.0, n as f32, 1).unwrap();
    add(&mut adjlist5, &costs);
    try_remove(&mut adjlist5, costs.len(), &costs);
    println!("{}", start.elapsed().as_millis());
}

#[test]
fn routing_test_route_path_iterator() {
    let mut labelset = LabelSet::new(100.0, 1.0).unwrap();
    // travel mode is insignificant here
    let travelmode = TravelMode(0);
    let de = DirectedEdge::default();

    // two poor trees:
    //  0         1
    //         3     4
    //        5
    labelset.put_dest_origin(0, travelmode, None);
    labelset.put_dest_origin(1, travelmode, None);
    labelset.put_dest_origin(2, travelmode, None);
    let zero = Cost::new(0.0, 0.0);
    for (dest, pred) in [(3u16, 1u32), (4, 1), (5, 3), (6, 3)] {
        labelset
            .put_dest(
                dest,
                GraphId::INVALID,
                0.0,
                1.0,
                zero,
                0.0,
                0.0,
                pred,
                &de,
                travelmode,
                u8::MAX,
            )
            .unwrap();
    }

    let ls = Some(&labelset);
    let the_end = RoutePathIterator::new(ls, K_INVALID_LABEL);
    let mut it0 = RoutePathIterator::new(ls, 0);
    let it1 = RoutePathIterator::new(ls, 1);
    let it3 = RoutePathIterator::new(ls, 3);
    let it4 = RoutePathIterator::new(ls, 4);
    let mut it5 = RoutePathIterator::new(ls, 5);

    assert_ne!(
        it0, the_end,
        "TestRoutePathIterator: wrong equality testing"
    );
    assert!(
        std::ptr::eq(it0.get(), labelset.label(0)),
        "TestRoutePathIterator: wrong dereferencing"
    );
    assert_eq!(
        it0.get().predecessor(),
        K_INVALID_LABEL,
        "TestRoutePathIterator: wrong dereferencing pointer"
    );
    it0.advance();
    assert_eq!(
        it0, the_end,
        "TestRoutePathIterator: wrong prefix increment"
    );
    assert_eq!(
        it3.advanced(1),
        it1,
        "TestRoutePathIterator: wrong forwarding"
    );
    assert_eq!(
        it3.advanced(2),
        the_end,
        "TestRoutePathIterator: wrong forwarding 2"
    );
    assert_eq!(
        it4.advanced(1),
        it1,
        "TestRoutePathIterator: wrong forwarding 3"
    );
    assert_eq!(
        it4.advanced(2),
        the_end,
        "TestRoutePathIterator: wrong forwarding 4"
    );
    assert_eq!(
        it4.get().predecessor(),
        1,
        "TestRoutePathIterator: wrong dereferencing pointer 2"
    );

    // (it5++)->predecessor()
    let before = it5;
    it5.advance();
    assert_eq!(
        before.get().predecessor(),
        3,
        "TestRoutePathIterator: wrong postfix increment"
    );
    assert_eq!(
        it5, it3,
        "TestRoutePathIterator: wrong after postfix increment"
    );
    it5.advance();
    assert_eq!(it5, it1, "TestRoutePathIterator: wrong prefix increment");
    it5.advance();
    assert_eq!(it5, the_end, "TestRoutePathIterator: wrong advance");

    // walking yields the labels of the route backwards
    let walked: Vec<u32> = RoutePathIterator::new(ls, 5)
        .map(meili::Label::predecessor)
        .collect();
    assert_eq!(walked, vec![3, 1, K_INVALID_LABEL]);
}
