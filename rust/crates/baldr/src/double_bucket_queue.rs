//! Port of `valhalla/baldr/double_bucket_queue.h`.
//!
//! A bucket-sorted priority queue with an overflow bucket. Labels live in an external container;
//! each call that needs costs takes it as a slice (the C++ queue keeps a pointer to the vector).
//! Float/double usage, bucket choice, LIFO pops within a bucket and the lazy cursor advance follow
//! the C++ exactly, since they decide expansion order and therefore routes.

/// `baldr::kInvalidLabel`
pub use crate::graphconstants::K_INVALID_LABEL;

/// Anything that has a sort cost (`label_t::sortcost()`).
pub trait SortCost {
    fn sortcost(&self) -> f32;
}

/// The queue rejected its configuration; messages match upstream's `std::runtime_error`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct BucketQueueError(&'static str);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bucket {
    Low(usize),
    Overflow,
}

#[derive(Debug)]
pub struct DoubleBucketQueue {
    bucketrange: f32,
    bucketsize: f32,
    inv: f32,
    mincost: f64,
    maxcost: f32,
    currentcost: f32,
    buckets: Vec<Vec<u32>>,
    /// index into `buckets`; `buckets.len()` is the C++ `end()` iterator
    currentbucket: usize,
    overflowbucket: Vec<u32>,
    /// every bucket at or past this index is empty, so `clear` stops there
    used_end: usize,
}

impl Default for DoubleBucketQueue {
    /// Empty queue to be initialized with [`DoubleBucketQueue::reuse`].
    fn default() -> Self {
        let mut q = Self {
            bucketrange: 0.0,
            bucketsize: 0.0,
            inv: 0.0,
            mincost: 0.0,
            maxcost: 0.0,
            currentcost: 0.0,
            buckets: Vec::new(),
            currentbucket: 0,
            overflowbucket: Vec::new(),
            used_end: 0,
        };
        // reuse(0.f, 1.f, 1, nullptr) cannot fail
        let _ = q.reuse(0.0, 1.0, 1);
        q
    }
}

impl DoubleBucketQueue {
    /// # Errors
    /// `bucketsize < 1` or `range <= 0`.
    pub fn new(mincost: f32, range: f32, bucketsize: u32) -> Result<Self, BucketQueueError> {
        let mut q = Self::default();
        q.reuse(mincost, range, bucketsize)?;
        Ok(q)
    }

    /// Re-initialize without reallocating; call [`DoubleBucketQueue::clear`] first.
    ///
    /// # Errors
    /// `bucketsize < 1` or `range <= 0`.
    pub fn reuse(
        &mut self,
        mincost: f32,
        range: f32,
        bucketsize: u32,
    ) -> Result<(), BucketQueueError> {
        if bucketsize < 1 {
            return Err(BucketQueueError("Bucketsize must be 1 or greater"));
        }
        if range <= 0.0 {
            return Err(BucketQueueError("Bucketrange must be greater than 0"));
        }
        let c = mincost as u32;
        self.currentcost = (c - (c % bucketsize)) as f32;
        self.mincost = f64::from(self.currentcost);
        self.bucketrange = range;
        self.bucketsize = bucketsize as f32;
        self.inv = 1.0f32 / self.bucketsize;
        self.maxcost = (self.mincost + f64::from(self.bucketrange)) as f32;
        let bucketcount = ((range / self.bucketsize) + 1.0) as usize;
        self.buckets.resize_with(bucketcount, Vec::new);
        self.currentbucket = 0;
        Ok(())
    }

    /// Clear the overflow bucket and the buckets from the current one on.
    pub fn clear(&mut self) {
        self.overflowbucket.clear();
        let end = self.used_end.min(self.buckets.len());
        for bucket in self
            .buckets
            .get_mut(self.currentbucket..end)
            .unwrap_or_default()
        {
            bucket.clear();
        }
        self.used_end = 0;
        self.currentcost = self.mincost as f32;
        self.currentbucket = 0;
    }

    fn get_bucket(&self, cost: f32) -> Bucket {
        if cost < self.currentcost {
            Bucket::Low(self.currentbucket)
        } else if cost < self.maxcost {
            Bucket::Low(((f64::from(cost) - self.mincost) * f64::from(self.inv)) as u32 as usize)
        } else {
            Bucket::Overflow
        }
    }

    fn bucket_mut(&mut self, b: Bucket) -> &mut Vec<u32> {
        match b {
            Bucket::Low(i) => {
                self.used_end = self.used_end.max(i + 1);
                &mut self.buckets[i]
            }
            Bucket::Overflow => &mut self.overflowbucket,
        }
    }

    fn bucket(&self, b: Bucket) -> &Vec<u32> {
        match b {
            Bucket::Low(i) => &self.buckets[i],
            Bucket::Overflow => &self.overflowbucket,
        }
    }

    /// Add a label index, bucketed by its current sort cost.
    pub fn add<L: SortCost>(&mut self, labels: &[L], label: u32) {
        let b = self.get_bucket(labels[label as usize].sortcost());
        self.bucket_mut(b).push(label);
    }

    /// The label now has `newcost`; `labels` must still hold its previous sort cost.
    pub fn decrease<L: SortCost>(&mut self, labels: &[L], label: u32, newcost: f32) {
        let prev = self.get_bucket(labels[label as usize].sortcost());
        let new = self.get_bucket(newcost);
        // upstream compares the bucket vectors by value, not identity
        if self.bucket(prev) != self.bucket(new) {
            self.bucket_mut(new).push(label);
            let prevbucket = self.bucket_mut(prev);
            // prevbucket.erase(std::remove(begin, end, label)): compact the kept elements in place
            // (the tail keeps its old values) and erase the single element at the new end
            let mut write = 0;
            for read in 0..prevbucket.len() {
                if prevbucket[read] != label {
                    prevbucket[write] = prevbucket[read];
                    write += 1;
                }
            }
            if write < prevbucket.len() {
                prevbucket.remove(write);
            }
        }
    }

    /// Remove and return the lowest cost label index, or [`K_INVALID_LABEL`] when empty.
    pub fn pop<L: SortCost>(&mut self, labels: &[L]) -> u32 {
        if self.empty() {
            if self.overflowbucket.is_empty() {
                // point back at the last bucket in case the adjacency list is accessed again
                self.currentbucket = self.currentbucket.wrapping_sub(1);
                return K_INVALID_LABEL;
            }
            self.empty_overflow(labels);
            if self.empty() {
                return K_INVALID_LABEL;
            }
        }
        self.buckets[self.currentbucket]
            .pop()
            .unwrap_or(K_INVALID_LABEL)
    }

    fn empty(&mut self) -> bool {
        while self.currentbucket != self.buckets.len()
            && self.buckets[self.currentbucket].is_empty()
        {
            self.currentbucket += 1;
            self.currentcost += self.bucketsize;
        }
        self.currentbucket == self.buckets.len()
    }

    fn empty_overflow<L: SortCost>(&mut self, labels: &[L]) {
        let cost = |l: u32| labels[l as usize].sortcost();
        // std::min_element: first of the minimal elements
        let mut min_it: Option<u32> = None;
        for &l in &self.overflowbucket {
            match min_it {
                Some(m) if cost(l) < cost(m) => min_it = Some(l),
                Some(_) => {}
                None => min_it = Some(l),
            }
        }

        if let Some(m) = min_it {
            let min = cost(m);
            self.mincost += ((f64::from(min) - self.mincost) / f64::from(self.bucketrange)).floor()
                * f64::from(self.bucketrange);
            if self.mincost > f64::from(min) {
                self.mincost -= f64::from(self.bucketrange);
            } else if self.mincost + f64::from(self.bucketrange) < f64::from(min) {
                self.mincost += f64::from(self.bucketrange);
            }
            self.maxcost = (self.mincost + f64::from(self.bucketrange)) as f32;

            // std::remove_if keeps the relative order of the remaining labels
            let mut kept = Vec::with_capacity(self.overflowbucket.len());
            for &label in &self.overflowbucket {
                let c = cost(label);
                if c < self.maxcost {
                    let idx = ((f64::from(c) - self.mincost) * f64::from(self.inv)) as u32 as usize;
                    self.buckets[idx].push(label);
                    self.used_end = self.used_end.max(idx + 1);
                } else {
                    kept.push(label);
                }
            }
            self.overflowbucket = kept;
        }

        self.currentcost = self.mincost as f32;
        self.currentbucket = 0;
    }
}
