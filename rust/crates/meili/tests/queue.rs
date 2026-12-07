//! Port of `test/queue.cc` (`SPQueue`).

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

use meili::priority_queue::{QueueLabel, SPQueue};
use midgard::random::Mt19937;

#[derive(Debug, Clone, Copy)]
struct Label {
    id: u32,
    cost: f64,
}

impl Label {
    fn new(id: u32, cost: f64) -> Self {
        Self { id, cost }
    }

    fn sortcost(&self) -> f64 {
        self.cost
    }
}

impl PartialEq for Label {
    fn eq(&self, other: &Self) -> bool {
        self.sortcost() == other.sortcost()
    }
}

impl PartialOrd for Label {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.sortcost().partial_cmp(&other.sortcost())
    }
}

impl QueueLabel for Label {
    type Id = u32;
    fn id(&self) -> u32 {
        self.id
    }
}

#[test]
fn queue_simple_test_queue() {
    let mut queue: SPQueue<Label> = SPQueue::new();
    assert_eq!(queue.len(), 0);
    assert!(queue.is_empty());

    queue.push(Label::new(1, 3.0));
    assert_eq!(*queue.top(), Label::new(1, 3.0), "top should be <1 3>");
    assert_eq!(queue.len(), 1, "queue should have one label");

    // comparisons
    assert_eq!(*queue.top(), Label::new(2, 3.0), "should be equal");
    assert!(*queue.top() > Label::new(2, 2.0), "should be larger");
    assert!(*queue.top() < Label::new(2, 4.0), "should be smaller");
    assert_ne!(*queue.top(), Label::new(2, 4.0), "should not be equal");

    queue.push(Label::new(2, 2.0));
    assert_eq!(*queue.top(), Label::new(2, 2.0), "top should be <2, 2>");
    assert_eq!(queue.len(), 2, "queue should have 2 labels now");

    queue.push(Label::new(2, 4.0));
    assert_eq!(
        *queue.top(),
        Label::new(2, 2.0),
        "top should still be <2, 2>"
    );
    assert_eq!(queue.len(), 2, "queue size should not change");

    queue.push(Label::new(2, 2.0));
    assert_eq!(
        *queue.top(),
        Label::new(2, 2.0),
        "top should still be <2, 2>"
    );
    assert_eq!(queue.len(), 2, "nothing should change");

    queue.push(Label::new(1, 1.0));
    assert_eq!(
        *queue.top(),
        Label::new(1, 1.0),
        "top should be changed now"
    );
    assert_eq!(
        queue.len(),
        2,
        "the old label 1 should be replaced so size should be 2"
    );

    queue.pop();
    assert_eq!(*queue.top(), Label::new(2, 2.0), "<2, 2> should be popped");
    assert_eq!(queue.len(), 1, "now there should be only one label");

    queue.pop();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
}

#[test]
fn queue_test_queue() {
    const N: u32 = 100_000;
    let mut queue: SPQueue<Label> = SPQueue::new();

    for i in (0..N).filter(|i| i % 2 == 0) {
        queue.push(Label::new(i, f64::from(i + 1)));
    }
    for i in (0..N).filter(|i| i % 2 != 0) {
        queue.push(Label::new(i, f64::from(i + 1)));
    }
    assert_eq!(queue.len(), N as usize, "all should be pushed");
    assert!(!queue.is_empty());

    for i in 0..N {
        queue.push(Label::new(i, f64::from(i + 2)));
    }
    assert_eq!(
        queue.len(),
        N as usize,
        "size should not be changes since no new id introduced"
    );
    assert!(!queue.is_empty());

    let mut labels = Vec::new();
    while !queue.is_empty() {
        labels.push(*queue.top());
        queue.pop();
    }
    assert_eq!(labels.len(), N as usize, "all labels should be popped");
    assert_eq!(queue.len(), 0);
    assert!(queue.is_empty());

    for (i, label) in labels.iter().enumerate() {
        assert_eq!(label.id as usize, i, "id should be matched");
        assert_eq!(
            label.sortcost(),
            (i + 1) as f64,
            "sortcost should be matched"
        );
    }

    for label in &labels {
        queue.push(*label);
    }
    queue.clear();
    assert_eq!(queue.len(), 0, "nothing should be left");
    assert!(queue.is_empty());
}

#[test]
fn queue_test_sorting() {
    // C++ draws the costs from std::rand()
    let mut rng = Mt19937::new(5489);
    let mut queue: SPQueue<Label> = SPQueue::new();
    const N: u32 = 10_000;
    for id in 0..N {
        let cost = f64::from(rng.next_u32() >> 1);
        queue.push(Label::new(id, cost));
    }
    assert_eq!(queue.len(), N as usize, "all labels should be pushed");

    let mut previous = Label::new(N + 1, f64::NEG_INFINITY);
    while !queue.is_empty() {
        let label = *queue.top();
        queue.pop();
        assert!(previous.sortcost() <= label.sortcost(), "should be sorted");
        previous = label;
    }
}

/// Ties pop in boost's fibonacci heap order: pushes keep the first equal top; after a pop,
/// `consolidate` links roots left to right and takes the last equal root as the top.
#[test]
fn queue_ties_follow_boost_fibonacci_heap() {
    let mut queue: SPQueue<Label> = SPQueue::new();
    for id in 0..5 {
        queue.push(Label::new(id, 1.0));
    }
    assert_eq!(queue.top().id, 0, "push keeps the first of equal tops");
    queue.pop();
    // roots 4 3 2 1 (push_front): 3 takes 4 as a child, then 1 takes 2, then 1 takes 3
    assert_eq!(queue.top().id, 1);
    queue.pop();
    // children of 1 (2, then 3 with child 4) become roots: 2 3; 3 takes 2 as a child
    assert_eq!(queue.top().id, 3);
    let mut rest = Vec::new();
    while !queue.is_empty() {
        rest.push(queue.top().id);
        queue.pop();
    }
    rest.sort_unstable();
    assert_eq!(rest, vec![2, 3, 4]);
}
