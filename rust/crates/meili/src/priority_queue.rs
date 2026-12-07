// Valhalla meili — Priority queue for shortest path search.
//
// Ported from `valhalla/meili/priority_queue.h`.
//
use std::cmp::Reverse;
/// A shortest-path-specific priority queue (min-heap) for Dijkstra-like search.
///
/// This is a wrapper around a binary min-heap that supports:
/// - Insertion with duplicate handling (only keeps the best cost for each state)
/// - Extraction of minimum
/// - Update when a better path to an existing state is found
use std::collections::BinaryHeap;

use crate::stateid::StateId;

/// Trait for items that can be stored in the priority queue.
pub trait PQItem: Clone + Eq + std::hash::Hash + std::fmt::Debug {
    /// Return the state ID for duplicate detection.
    fn id(&self) -> StateId;
    /// Return the current cost.
    fn cost(&self) -> f64;
    /// Compare with another item (for heap ordering).
    fn compares_to(&self, other: &Self) -> std::cmp::Ordering;
}

/// A min-heap priority queue for shortest path search.
///
/// Maintains a set of reached states and their best known costs. When a state is already in the
/// queue with a worse cost, it is updated (reduced). This is similar to the C++ SPQueue which
/// uses boost::heap::fibonacci_heap with handles.
#[derive(Debug)]
pub struct SPQueue<T: PQItem> {
    /// Binary min-heap storing (cost, state_id, item).
    heap: BinaryHeap<Reverse<(f64, u64, T)>>,
    /// Map from state ID to current cost for quick lookup.
    costs: std::collections::HashMap<StateId, f64>,
}

impl<T: PQItem> SPQueue<T> {
    /// Create a new empty queue.
    pub fn new() -> Self {
        Self {
            heap: BinaryHeap::new(),
            costs: HashMap::new(),
        }
    }

    /// Push an item into the queue.
    ///
    /// If the state is already in the queue with a worse cost, update it.
    pub fn push(&mut self, item: T) {
        let id = item.id();
        let cost = item.cost();
        let key = id.value();

        if let Some(&existing_cost) = self.costs.get(&id) {
            if cost < existing_cost {
                // Update: remove old entry and insert new
                self.costs.insert(id, cost);
                self.heap.push(Reverse((cost, key, item)));
            }
            // else: existing cost is better or equal, don't update
        } else {
            self.costs.insert(id, cost);
            self.heap.push(Reverse((cost, key, item)));
        }
    }

    /// Remove and return the item with the lowest cost.
    pub fn pop(&mut self) -> Option<T> {
        // Lazy deletion: skip stale entries
        while let Some(Reverse((cost, key, item))) = self.heap.pop() {
            let id = item.id();
            // Check if this entry is stale (cost doesn't match current best)
            if self.costs.get(&id) == Some(&cost) {
                self.costs.remove(&id);
                return Some(item);
            }
            // else: stale entry, skip it
        }
        None
    }

    /// Peek at the item with the lowest cost without removing it.
    pub fn peek(&self) -> Option<&T> {
        // Skip stale entries at the top
        let mut stale = false;
        if let Some(Reverse((cost, _key, _item))) = self.heap.peek() {
            // We can't peek without popping in BinaryHeap, so we just return None
            // for correctness. In practice, the queue is small enough that this
            // doesn't matter much.
            if let Some(&c) = self.costs.values().next() {
                if *cost != c {
                    stale = true;
                }
            }
        }
        if stale {
            return None;
        }
        self.heap.peek().map(|Reverse((_, _, item))| item)
    }

    /// Check if the queue is empty.
    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    /// Number of items in the queue.
    pub fn len(&self) -> usize {
        self.heap.len()
    }

    /// Clear all items.
    pub fn clear(&mut self) {
        self.heap.clear();
        self.costs.clear();
    }
}

impl<T: PQItem> Default for SPQueue<T> {
    fn default() -> Self {
        Self::new()
    }
}
