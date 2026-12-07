//! libstdc++ `std::sort` (introsort + final insertion sort). Not stable: elements that compare
//! equal end up in the same order as with the C++ library, which Rust's sorts do not promise.

const S_THRESHOLD: usize = 16;

/// `std::sort(first, last, comp)` with `less(a, b)` as the strict weak ordering.
pub fn std_sort<T, F: FnMut(&T, &T) -> bool>(v: &mut [T], mut less: F) {
    let n = v.len();
    if n < 2 {
        return;
    }
    let depth_limit = 2 * (usize::BITS - 1 - n.leading_zeros()) as usize;
    introsort_loop(v, 0, n, depth_limit, &mut less);
    final_insertion_sort(v, 0, n, &mut less);
}

fn introsort_loop<T, F: FnMut(&T, &T) -> bool>(
    v: &mut [T],
    first: usize,
    mut last: usize,
    mut depth_limit: usize,
    less: &mut F,
) {
    while last - first > S_THRESHOLD {
        if depth_limit == 0 {
            partial_sort_heap(v, first, last, less);
            return;
        }
        depth_limit -= 1;
        let cut = unguarded_partition_pivot(v, first, last, less);
        introsort_loop(v, cut, last, depth_limit, less);
        last = cut;
    }
}

fn move_median_to_first<T, F: FnMut(&T, &T) -> bool>(
    v: &mut [T],
    result: usize,
    a: usize,
    b: usize,
    c: usize,
    less: &mut F,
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

fn unguarded_partition_pivot<T, F: FnMut(&T, &T) -> bool>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &mut F,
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

/// `__partial_sort(first, last, last)`: heap select over the whole range then sort_heap.
fn partial_sort_heap<T, F: FnMut(&T, &T) -> bool>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &mut F,
) {
    let s = &mut v[first..last];
    let len = s.len();
    // make_heap
    if len >= 2 {
        let mut parent = (len - 2) / 2;
        loop {
            sift_down(s, parent, len, less);
            if parent == 0 {
                break;
            }
            parent -= 1;
        }
    }
    // sort_heap
    let mut end = len;
    while end > 1 {
        end -= 1;
        s.swap(0, end);
        sift_down(s, 0, end, less);
    }
}

/// `__adjust_heap` from `hole` with the value at `hole`: move the larger child up to the
/// leaves, then push the value back up (`__push_heap`), as libstdc++ does.
fn sift_down<T, F: FnMut(&T, &T) -> bool>(s: &mut [T], hole: usize, len: usize, less: &mut F) {
    let top = hole;
    let mut hole = hole;
    let mut child = hole;
    while child < (len.saturating_sub(1)) / 2 {
        child = 2 * (child + 1);
        if less(&s[child], &s[child - 1]) {
            child -= 1;
        }
        s.swap(hole, child);
        hole = child;
    }
    if len.is_multiple_of(2) && len >= 2 && child == (len - 2) / 2 {
        child = 2 * (child + 1);
        s.swap(hole, child - 1);
        hole = child - 1;
    }
    // __push_heap(first, hole, top, value): the value now sits at `hole`
    let mut parent = if hole > 0 { (hole - 1) / 2 } else { 0 };
    while hole > top && less(&s[parent], &s[hole]) {
        s.swap(hole, parent);
        hole = parent;
        if hole == 0 {
            break;
        }
        parent = (hole - 1) / 2;
    }
}

fn insertion_sort<T, F: FnMut(&T, &T) -> bool>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &mut F,
) {
    if first == last {
        return;
    }
    for i in first + 1..last {
        if less(&v[i], &v[first]) {
            // move_backward(first, i, i + 1); *first = val
            v[first..=i].rotate_right(1);
        } else {
            unguarded_linear_insert(v, i, less);
        }
    }
}

fn unguarded_linear_insert<T, F: FnMut(&T, &T) -> bool>(v: &mut [T], last: usize, less: &mut F) {
    let mut cur = last;
    while less(&v[cur], &v[cur - 1]) {
        v.swap(cur, cur - 1);
        cur -= 1;
    }
}

fn final_insertion_sort<T, F: FnMut(&T, &T) -> bool>(
    v: &mut [T],
    first: usize,
    last: usize,
    less: &mut F,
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

#[cfg(test)]
mod tests {
    use super::std_sort;

    #[test]
    fn sorts() {
        let mut seed = 12345u64;
        for n in [0usize, 1, 2, 5, 16, 17, 100, 1000] {
            let mut v: Vec<u32> = (0..n)
                .map(|_| {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (seed >> 33) as u32 % 50
                })
                .collect();
            let mut expected = v.clone();
            expected.sort_unstable();
            std_sort(&mut v, |a, b| a < b);
            assert_eq!(v, expected);
        }
    }

    #[test]
    fn small_ranges_are_stable() {
        // below the threshold libstdc++ only insertion sorts, which keeps equal elements in order
        let mut v = vec![(1, 'a'), (0, 'b'), (1, 'c'), (0, 'd')];
        std_sort(&mut v, |a, b| a.0 < b.0);
        assert_eq!(v, vec![(0, 'b'), (0, 'd'), (1, 'a'), (1, 'c')]);
    }
}
