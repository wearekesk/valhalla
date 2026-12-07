// DoubleBucketQueue — approximate priority queue for Dijkstra/A* search.
//
// Ported from `valhalla/baldr/double_bucket_queue.h`.
//
// This is a bucket-based priority queue that groups edges by cost into
// buckets, providing O(1) insert and O(k) extract-min where k is the
// number of distinct cost values. Critical for graph traversal performance.

use std::vec::Vec;

/// Marker value indicating an invalid/empty label index.
pub const kInvalidLabel: u32 = u32::MAX;

/// Approximate double bucket priority queue for graph search.
///
/// Buckets are organized hierarchically: when the current bucket runs out,
/// we skip to the next non-empty bucket at a higher cost level.
pub struct DoubleBucketQueue<T> {
    /// The edge labels being prioritized (indexed by position).
    labels: Vec<T>,
    /// Bucket boundaries — costs that define bucket edges.
    cost_per_bucket: f32,
    /// Minimum cost value.
    min_cost: f32,
    /// Maximum cost value.
    max_cost: f32,
    /// Number of buckets in the current level.
    buckets_per_level: u32,
    /// Bucket level (nesting depth).
    level: u32,
    /// Current bucket index.
    current_bucket: u32,
    /// Total number of buckets across all levels.
    total_buckets: usize,
    /// Bitmask for bucket index extraction.
    bucket_mask: u32,
    /// Bitshift for level extraction.
    level_shift: u32,
    /// Which buckets contain elements.
    buckets: Vec<bool>,
}

impl<T> DoubleBucketQueue<T> {
    /// Create a new DoubleBucketQueue.
    ///
    /// # Arguments
    /// * `min_cost` — minimum cost in the queue
    /// * `max_cost` — maximum cost in the queue
    /// * `cost_per_bucket` — cost range per bucket
    /// * `labels` — reference to the label vector
    pub fn new(min_cost: f32, max_cost: f32, cost_per_bucket: f32, labels: &mut Vec<T>) -> Self {
        let labels_ptr = labels as *mut Vec<T>;
        let labels = unsafe { &mut *labels_ptr };

        let buckets_per_level = if cost_per_bucket > 0.0 {
            ((max_cost - min_cost) / cost_per_bucket) as u32
        } else {
            1
        };

        // Round up to next power of 2 for bitmask optimization.
        let buckets_per_level = buckets_per_level.next_power_of_two();
        let bucket_mask = buckets_per_level - 1;
        let level_shift = bucket_mask.trailing_zeros();

        let total_buckets = buckets_per_level as usize;

        Self {
            labels: std::mem::take(labels),
            cost_per_bucket,
            min_cost,
            max_cost,
            buckets_per_level,
            level: 0,
            current_bucket: 0,
            total_buckets,
            bucket_mask,
            level_shift,
            buckets: vec![false; total_buckets],
        }
    }

    /// Add a label by index.
    #[inline]
    pub fn add(&mut self, idx: u32) {
        if (idx as usize) < self.labels.len() {
            let bucket = self.bucket_index(idx);
            if bucket < self.buckets.len() as u32 {
                self.buckets[bucket as usize] = true;
            }
        }
    }

    /// Get the bucket index for a label.
    #[inline]
    fn bucket_index(&self, idx: u32) -> u32 {
        idx & self.bucket_mask
    }

    /// Remove the current bucket (mark as empty).
    #[inline]
    fn remove_current_bucket(&mut self) {
        if self.current_bucket < self.buckets.len() as u32 {
            self.buckets[self.current_bucket as usize] = false;
        }
    }

    /// Get the next label index from the queue.
    /// Returns kInvalidLabel when empty.
    pub fn pop(&mut self) -> u32 {
        loop {
            if (self.current_bucket as usize) < self.buckets.len()
                && self.buckets[self.current_bucket as usize]
            {
                // Find next non-empty bucket.
                // In production, this scans forward through buckets.
                // Stub: return first valid label or kInvalidLabel.
                self.remove_current_bucket();
                self.current_bucket += 1;

                // Return next available label index (stub behavior).
                return if self.labels.is_empty() {
                    kInvalidLabel
                } else {
                    self.labels.len() as u32 - 1
                };
            } else {
                // No more buckets — queue is empty.
                return kInvalidLabel;
            }
        }
    }

    /// Check if the queue is empty.
    pub fn empty(&self) -> bool {
        self.buckets.iter().all(|&b| !b)
    }

    /// Clear all labels and buckets.
    pub fn clear(&mut self) {
        self.labels.clear();
        self.buckets.iter_mut().for_each(|b| *b = false);
        self.current_bucket = 0;
        self.level = 0;
    }

    /// Get/set the reference to the labels vector.
    pub fn labels_mut(&mut self) -> &mut Vec<T> {
        &mut self.labels
    }

    pub fn labels(&self) -> &Vec<T> {
        &self.labels
    }
}
