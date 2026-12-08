//! Reproductions of C++ standard library algorithms whose results are observable in tile bytes.
//!
//! `std::sort` is not stable: when elements compare equal but differ in bytes, their output order
//! depends on the exact introsort implementation. Tiles must be byte-identical to the C++ build
//! (GCC / libstdc++), so [`sort`] ports libstdc++'s `std::sort` step for step. `std::stable_sort`
//! is fully determined by its contract, so Rust's stable `sort_by` gives the same result.

use std::cmp::Ordering;

const S_THRESHOLD: usize = 16;

/// libstdc++ `std::sort(first, last)` with `operator<` given as `less`.
pub fn sort_by_less<T: Clone>(v: &mut [T], less: impl Fn(&T, &T) -> bool) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let depth_limit = 2 * (usize::BITS - 1 - n.leading_zeros()) as usize;
    introsort_loop(v, 0, n, depth_limit, &less);
    final_insertion_sort(v, 0, n, &less);
}

/// libstdc++ `std::sort` using an `Ord` implementation as `operator<`.
pub fn sort<T: Clone + Ord>(v: &mut [T]) {
    sort_by_less(v, |a, b| a < b);
}

/// libstdc++ `std::sort` with a three-way comparator (`a < b` iff `cmp(a, b) == Less`).
pub fn sort_by<T: Clone>(v: &mut [T], cmp: impl Fn(&T, &T) -> Ordering) {
    sort_by_less(v, |a, b| cmp(a, b) == Ordering::Less);
}

fn introsort_loop<T: Clone>(
    v: &mut [T],
    first: usize,
    mut last: usize,
    mut depth_limit: usize,
    less: &impl Fn(&T, &T) -> bool,
) {
    while last - first > S_THRESHOLD {
        if depth_limit == 0 {
            // __partial_sort(first, last, last): heap select then sort heap
            make_heap(v, first, last, less);
            sort_heap(v, first, last, less);
            return;
        }
        depth_limit -= 1;
        let cut = unguarded_partition_pivot(v, first, last, less);
        introsort_loop(v, cut, last, depth_limit, less);
        last = cut;
    }
}

fn move_median_to_first<T>(
    v: &mut [T],
    result: usize,
    a: usize,
    b: usize,
    c: usize,
    less: &impl Fn(&T, &T) -> bool,
) {
    if less(&v[a], &v[b]) {
        if less(&v[b], &v[c]) {
            v.swap(result, b);
        } else if less(&v[a], &v[c]) {
            v.swap(result, c);
        } else {
            v.swap(result, a);
        }
    } else if less(&v[a], &v[c]) {
        v.swap(result, a);
    } else if less(&v[b], &v[c]) {
        v.swap(result, c);
    } else {
        v.swap(result, b);
    }
}

fn unguarded_partition_pivot<T>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &impl Fn(&T, &T) -> bool,
) -> usize {
    let mid = first + (last - first) / 2;
    move_median_to_first(v, first, first + 1, mid, last - 1, less);
    // __unguarded_partition(first + 1, last, first)
    let pivot = first;
    let mut lo = first + 1;
    let mut hi = last;
    loop {
        while less(&v[lo], &v[pivot]) {
            lo += 1;
        }
        hi -= 1;
        while less(&v[pivot], &v[hi]) {
            hi -= 1;
        }
        if lo >= hi {
            return lo;
        }
        v.swap(lo, hi);
        lo += 1;
    }
}

fn unguarded_linear_insert<T: Clone>(v: &mut [T], mut last: usize, less: &impl Fn(&T, &T) -> bool) {
    let val = v[last].clone();
    let mut next = last - 1;
    while less(&val, &v[next]) {
        v[last] = v[next].clone();
        last = next;
        next = next.wrapping_sub(1);
    }
    v[last] = val;
}

fn insertion_sort<T: Clone>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &impl Fn(&T, &T) -> bool,
) {
    if first == last {
        return;
    }
    for i in first + 1..last {
        if less(&v[i], &v[first]) {
            let val = v[i].clone();
            for j in (first..i).rev() {
                v[j + 1] = v[j].clone();
            }
            v[first] = val;
        } else {
            unguarded_linear_insert(v, i, less);
        }
    }
}

fn final_insertion_sort<T: Clone>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &impl Fn(&T, &T) -> bool,
) {
    if last - first > S_THRESHOLD {
        insertion_sort(v, first, first + S_THRESHOLD, less);
        for i in first + S_THRESHOLD..last {
            unguarded_linear_insert(v, i, less);
        }
    } else {
        insertion_sort(v, first, last, less);
    }
}

fn adjust_heap<T: Clone>(
    v: &mut [T],
    first: usize,
    mut hole: usize,
    len: usize,
    value: T,
    less: &impl Fn(&T, &T) -> bool,
) {
    let top = hole;
    let mut second = hole;
    while second < (len.saturating_sub(1)) / 2 {
        second = 2 * (second + 1);
        if less(&v[first + second], &v[first + second - 1]) {
            second -= 1;
        }
        v[first + hole] = v[first + second].clone();
        hole = second;
    }
    if len & 1 == 0 && second == (len - 2) / 2 {
        second = 2 * (second + 1);
        v[first + hole] = v[first + second - 1].clone();
        hole = second - 1;
    }
    // __push_heap
    let mut parent = hole.wrapping_sub(1) / 2;
    while hole > top && less(&v[first + parent], &value) {
        v[first + hole] = v[first + parent].clone();
        hole = parent;
        parent = hole.wrapping_sub(1) / 2;
    }
    v[first + hole] = value;
}

fn make_heap<T: Clone>(v: &mut [T], first: usize, last: usize, less: &impl Fn(&T, &T) -> bool) {
    let len = last - first;
    if len < 2 {
        return;
    }
    let mut parent = (len - 2) / 2;
    loop {
        let value = v[first + parent].clone();
        adjust_heap(v, first, parent, len, value, less);
        if parent == 0 {
            return;
        }
        parent -= 1;
    }
}

fn sort_heap<T: Clone>(v: &mut [T], first: usize, mut last: usize, less: &impl Fn(&T, &T) -> bool) {
    while last - first > 1 {
        last -= 1;
        let value = v[last].clone();
        v[last] = v[first].clone();
        adjust_heap(v, first, 0, last - first, value, less);
    }
}

/// libstdc++ `std::priority_queue` over a vector: `less(a, b)` is the comparator (the top is the
/// "largest"). Equal elements pop in the same order as in C++.
#[derive(Debug, Clone)]
pub struct PriorityQueue<T, F> {
    v: Vec<T>,
    less: F,
}

impl<T: Clone, F: Fn(&T, &T) -> bool> PriorityQueue<T, F> {
    pub fn new(less: F) -> Self {
        Self {
            v: Vec::new(),
            less,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.v.is_empty()
    }

    pub fn len(&self) -> usize {
        self.v.len()
    }

    pub fn top(&self) -> Option<&T> {
        self.v.first()
    }

    /// `push`: `push_back` then `std::push_heap`.
    pub fn push(&mut self, value: T) {
        self.v.push(value.clone());
        let mut hole = self.v.len() - 1;
        let mut parent = hole.wrapping_sub(1) / 2;
        while hole > 0 && (self.less)(&self.v[parent], &value) {
            self.v[hole] = self.v[parent].clone();
            hole = parent;
            parent = hole.wrapping_sub(1) / 2;
        }
        self.v[hole] = value;
    }

    /// `pop`: `std::pop_heap` then `pop_back`; returns the former top.
    pub fn pop(&mut self) -> Option<T> {
        let n = self.v.len();
        if n == 0 {
            return None;
        }
        if n > 1 {
            let last = n - 1;
            let value = self.v[last].clone();
            self.v[last] = self.v[0].clone();
            adjust_heap(&mut self.v, 0, 0, last, value, &self.less);
        }
        self.v.pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_like_a_sort() {
        let mut seed = 12345u64;
        for n in [0usize, 1, 2, 5, 16, 17, 33, 100, 1000, 5000] {
            let mut v: Vec<(u32, usize)> = (0..n)
                .map(|i| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (((seed >> 33) % 50) as u32, i)
                })
                .collect();
            sort_by_less(&mut v, |a, b| a.0 < b.0);
            assert!(v.windows(2).all(|w| w[0].0 <= w[1].0));
            let mut idx: Vec<usize> = v.iter().map(|x| x.1).collect();
            idx.sort_unstable();
            assert_eq!(idx, (0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn small_inputs_are_stable() {
        // libstdc++ uses plain insertion sort for <= 16 elements, which is stable
        let mut v: Vec<(u32, usize)> = (0..16).map(|i| ((i % 3) as u32, i)).collect();
        sort_by_less(&mut v, |a, b| a.0 < b.0);
        let mut w: Vec<(u32, usize)> = (0..16).map(|i| ((i % 3) as u32, i)).collect();
        w.sort_by_key(|x| x.0);
        assert_eq!(v, w);
    }
}
