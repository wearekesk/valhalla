//! `valhalla/meili/priority_queue.h`: `SPQueue`, a min-queue keyed by label id over a
//! `boost::heap::fibonacci_heap<T, compare<std::greater<T>>>`.
//!
//! The heap is a port of boost's (root list order, `consolidate`, `cut` to the front of the
//! roots and boost's `cascading_cut` marking the grandparent), so labels with equal costs pop
//! in the same order as in C++.

use std::collections::HashMap;
use std::hash::Hash;

/// A label `SPQueue` can hold: `id()` plus the `<`/`>` operators of the C++ label.
pub trait QueueLabel: PartialOrd + Clone {
    type Id: Copy + Eq + Hash;
    fn id(&self) -> Self::Id;
}

const NIL: usize = usize::MAX;

#[derive(Debug, Clone, Copy)]
struct Head {
    first: usize,
    last: usize,
    len: usize,
}

const EMPTY: Head = Head {
    first: NIL,
    last: NIL,
    len: 0,
};

#[derive(Debug, Clone)]
struct Node<T> {
    value: T,
    parent: usize,
    prev: usize,
    next: usize,
    children: Head,
    mark: bool,
}

/// `boost::heap::fibonacci_heap` with `compare = std::greater<T>`: `top()` is the smallest.
#[derive(Debug, Clone)]
pub struct FibonacciHeap<T> {
    nodes: Vec<Option<Node<T>>>,
    free: Vec<usize>,
    roots: Head,
    top: usize,
    size: usize,
}

impl<T> Default for FibonacciHeap<T> {
    fn default() -> Self {
        Self {
            nodes: Vec::new(),
            free: Vec::new(),
            roots: EMPTY,
            top: NIL,
            size: 0,
        }
    }
}

impl<T: PartialOrd + Clone> FibonacciHeap<T> {
    fn node(&self, n: usize) -> &Node<T> {
        self.nodes[n].as_ref().expect("live heap node")
    }

    fn node_mut(&mut self, n: usize) -> &mut Node<T> {
        self.nodes[n].as_mut().expect("live heap node")
    }

    /// `super_t::operator()(a, b)` = `std::greater`
    fn cmp(&self, a: usize, b: usize) -> bool {
        self.node(a).value > self.node(b).value
    }

    fn head_mut(&mut self, owner: usize) -> &mut Head {
        if owner == NIL {
            &mut self.roots
        } else {
            &mut self.node_mut(owner).children
        }
    }

    fn unlink(&mut self, owner: usize, n: usize) {
        let (prev, next) = {
            let node = self.node(n);
            (node.prev, node.next)
        };
        if prev == NIL {
            self.head_mut(owner).first = next;
        } else {
            self.node_mut(prev).next = next;
        }
        if next == NIL {
            self.head_mut(owner).last = prev;
        } else {
            self.node_mut(next).prev = prev;
        }
        self.head_mut(owner).len -= 1;
        let node = self.node_mut(n);
        node.prev = NIL;
        node.next = NIL;
    }

    fn push_back(&mut self, owner: usize, n: usize) {
        let last = self.head_mut(owner).last;
        {
            let node = self.node_mut(n);
            node.prev = last;
            node.next = NIL;
        }
        if last == NIL {
            self.head_mut(owner).first = n;
        } else {
            self.node_mut(last).next = n;
        }
        let head = self.head_mut(owner);
        head.last = n;
        head.len += 1;
    }

    fn push_front(&mut self, owner: usize, n: usize) {
        let first = self.head_mut(owner).first;
        {
            let node = self.node_mut(n);
            node.prev = NIL;
            node.next = first;
        }
        if first == NIL {
            self.head_mut(owner).last = n;
        } else {
            self.node_mut(first).prev = n;
        }
        let head = self.head_mut(owner);
        head.first = n;
        head.len += 1;
    }

    pub fn len(&self) -> usize {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.size == 0
    }

    pub fn clear(&mut self) {
        self.nodes.clear();
        self.free.clear();
        self.roots = EMPTY;
        self.top = NIL;
        self.size = 0;
    }

    /// `push`: returns the handle.
    pub fn push(&mut self, value: T) -> usize {
        self.size += 1;
        let node = Node {
            value,
            parent: NIL,
            prev: NIL,
            next: NIL,
            children: EMPTY,
            mark: false,
        };
        let n = if let Some(slot) = self.free.pop() {
            self.nodes[slot] = Some(node);
            slot
        } else {
            self.nodes.push(Some(node));
            self.nodes.len() - 1
        };
        self.push_front(NIL, n);
        if self.top == NIL || self.cmp(self.top, n) {
            self.top = n;
        }
        n
    }

    pub fn top(&self) -> &T {
        &self.node(self.top).value
    }

    /// The value behind a handle.
    pub fn get(&self, handle: usize) -> &T {
        &self.node(handle).value
    }

    pub fn pop(&mut self) -> T {
        assert!(!self.is_empty(), "pop on an empty heap");
        let element = self.top;
        self.unlink(NIL, element);
        // add_children_to_root
        let mut child = self.node(element).children.first;
        while child != NIL {
            let next = self.node(child).next;
            self.node_mut(child).parent = NIL;
            self.node_mut(child).prev = NIL;
            self.node_mut(child).next = NIL;
            self.push_back(NIL, child);
            child = next;
        }
        let node = self.nodes[element].take().expect("live heap node");
        self.free.push(element);
        self.size -= 1;
        if self.is_empty() {
            self.top = NIL;
        } else {
            self.consolidate();
        }
        node.value
    }

    fn consolidate(&mut self) {
        if self.roots.len == 0 {
            return;
        }
        let mut aux = [NIL; 64];
        let mut it = self.roots.first;
        self.top = it;
        loop {
            let mut n = it;
            it = self.node(n).next;
            let mut rank = self.node(n).children.len;
            if aux[rank] == NIL {
                aux[rank] = n;
            } else {
                loop {
                    let mut other = aux[rank];
                    if self.cmp(n, other) {
                        std::mem::swap(&mut n, &mut other);
                    }
                    let other_parent = self.node(other).parent;
                    self.unlink(other_parent, other);
                    self.push_back(n, other);
                    self.node_mut(other).parent = n;
                    aux[rank] = NIL;
                    rank = self.node(n).children.len;
                    if aux[rank] == NIL {
                        break;
                    }
                }
                aux[rank] = n;
            }
            if !self.cmp(n, self.top) {
                self.top = n;
            }
            if it == NIL {
                break;
            }
        }
    }

    fn cut(&mut self, n: usize) {
        let parent = self.node(n).parent;
        self.unlink(parent, n);
        self.push_front(NIL, n);
        let node = self.node_mut(n);
        node.parent = NIL;
        node.mark = false;
    }

    fn cascading_cut(&mut self, n: usize) {
        let parent = self.node(n).parent;
        if parent != NIL {
            if self.node(parent).mark {
                self.cut(n);
                self.cascading_cut(parent);
            } else {
                self.node_mut(parent).mark = true;
            }
        }
    }

    /// `update(handle, v)` for a value that sorts before the current one (`increase`).
    pub fn increase(&mut self, handle: usize, value: T) {
        self.node_mut(handle).value = value;
        let parent = self.node(handle).parent;
        if parent != NIL && self.cmp(parent, handle) {
            self.cut(handle);
            self.cascading_cut(parent);
        }
        if self.cmp(self.top, handle) {
            self.top = handle;
        }
    }
}

/// `SPQueue<T>`: one entry per label id; pushing an id again keeps the better label.
#[derive(Debug, Clone)]
pub struct SPQueue<T: QueueLabel> {
    heap: FibonacciHeap<T>,
    handlers: HashMap<T::Id, usize>,
}

impl<T: QueueLabel> Default for SPQueue<T> {
    fn default() -> Self {
        Self {
            heap: FibonacciHeap::default(),
            handlers: HashMap::new(),
        }
    }
}

impl<T: QueueLabel> SPQueue<T> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, label: T) {
        let id = label.id();
        match self.handlers.get(&id) {
            None => {
                let handle = self.heap.push(label);
                self.handlers.insert(id, handle);
            }
            Some(&handle) => {
                if label < *self.heap.get(handle) {
                    self.heap.increase(handle, label);
                }
            }
        }
    }

    pub fn pop(&mut self) {
        let top = self.heap.pop();
        self.handlers.remove(&top.id());
    }

    pub fn top(&self) -> &T {
        self.heap.top()
    }

    pub fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    pub fn clear(&mut self) {
        self.heap.clear();
        self.handlers.clear();
    }

    pub fn len(&self) -> usize {
        self.heap.len()
    }
}
