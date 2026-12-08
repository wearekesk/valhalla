//! `Allowed`, `AllowedReverse`, `EdgeCost` and `TransitionCost(Reverse)` must not touch the
//! heap: they run millions of times per request. The one exception, as in C++, is the
//! pedestrian per-level elevator penalty, which decodes both edges' `levels` tags, so
//! transitions through elevator nodes are left out.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::many_single_char_names
)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use baldr::{GraphId, NodeType};
use proto::costing::Type;
use sif::{DynamicCost, InternalTurn};

#[path = "../benches/fixture/mod.rs"]
mod fixture;

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|a| a.set(a.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCS.with(|a| a.set(a.get() + 1));
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    ALLOCS.with(|a| a.set(0));
    COUNTING.with(|c| c.set(true));
    let r = f();
    COUNTING.with(|c| c.set(false));
    (r, ALLOCS.with(Cell::get))
}

fn at_elevator(tile: &baldr::GraphTile, p: &fixture::Pair) -> bool {
    tile.node(p.node as usize).unwrap().node_type() == NodeType::Elevator
}

#[test]
fn costing_hot_path_does_not_allocate() {
    let tiles = fixture::load_tiles();
    for t in [Type::Auto, Type::Bicycle, Type::Pedestrian, Type::Truck] {
        let cost = fixture::costing(t);
        let (tile, pairs) = fixture::pairs(&tiles, cost.travel_mode());
        assert!(pairs.len() > 1000, "too few transitions: {}", pairs.len());
        let edges = tile.directed_edges();
        let ((allowed, sum), allocs) = count(|| {
            let mut allowed = 0usize;
            let mut sum = 0f32;
            for p in pairs.iter().filter(|p| !at_elevator(&tile, p)) {
                let edge = &edges[p.edge as usize];
                let id = GraphId::new(p.tile.tileid(), p.tile.level(), p.edge);
                let node = tile.node(p.node as usize).unwrap();
                let (mut ridx, mut mask) = (0u8, 0u8);
                if cost.allowed(edge, &p.pred, &tile, id, 0, 0, &mut ridx, &mut mask, None) {
                    allowed += 1;
                }
                let opp_pred = &edges[p.pred.edgeid().id() as usize];
                let _ = cost.allowed_reverse(
                    edge, &p.pred, opp_pred, &tile, id, 0, 0, &mut ridx, &mut mask, None,
                );
                sum += cost.edge_cost(edge, id, &tile).cost;
                sum += cost
                    .transition_cost(edge, node, &p.pred, &tile, &tiles, false)
                    .cost;
                sum += cost
                    .transition_cost_reverse(
                        p.edge - node.edge_index(),
                        node,
                        opp_pred,
                        edge,
                        &p.pred,
                        &tile,
                        &tiles,
                        false,
                        InternalTurn::NoTurn,
                        false,
                    )
                    .cost;
            }
            (allowed, sum)
        });
        assert!(allowed > 0 && sum > 0.0);
        assert_eq!(
            allocs,
            0,
            "{t:?}: {allocs} allocations over {} transitions",
            pairs.len()
        );
    }
}
