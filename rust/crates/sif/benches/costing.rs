//! `Allowed`, `EdgeCost` and `TransitionCost` of auto, bicycle, pedestrian and truck over every
//! in-tile transition of the largest utrecht level-2 tile. Times are per transition.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::many_single_char_names
)]

use std::hint::black_box;

use baldr::GraphId;
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use proto::costing::Type;
use sif::DynamicCost;

#[path = "fixture/mod.rs"]
mod fixture;

fn costing(c: &mut Criterion) {
    let tiles = fixture::load_tiles();
    for (name, t) in [
        ("auto", Type::Auto),
        ("bicycle", Type::Bicycle),
        ("pedestrian", Type::Pedestrian),
        ("truck", Type::Truck),
    ] {
        let cost = fixture::costing(t);
        let (tile, pairs) = fixture::pairs(&tiles, cost.travel_mode());
        let edges = tile.directed_edges();
        let mut g = c.benchmark_group(name);
        g.throughput(Throughput::Elements(pairs.len() as u64));
        g.bench_function("allowed", |b| {
            b.iter(|| {
                let mut n = 0u32;
                for p in &pairs {
                    let mut restriction_idx = 0u8;
                    let mut mask = 0u8;
                    let id = GraphId::new(p.tile.tileid(), p.tile.level(), p.edge);
                    n += u32::from(cost.allowed(
                        &edges[p.edge as usize],
                        &p.pred,
                        &tile,
                        id,
                        0,
                        0,
                        &mut restriction_idx,
                        &mut mask,
                        None,
                    ));
                }
                black_box(n)
            });
        });
        g.bench_function("edge_cost", |b| {
            b.iter(|| {
                let mut s = 0f32;
                for p in &pairs {
                    let id = GraphId::new(p.tile.tileid(), p.tile.level(), p.edge);
                    s += cost.edge_cost(&edges[p.edge as usize], id, &tile).cost;
                }
                black_box(s)
            });
        });
        g.bench_function("transition_cost", |b| {
            b.iter(|| {
                let mut s = 0f32;
                for p in &pairs {
                    let node = tile.node(p.node as usize).unwrap();
                    s += cost
                        .transition_cost(
                            &edges[p.edge as usize],
                            node,
                            &p.pred,
                            &tile,
                            &tiles,
                            false,
                        )
                        .cost;
                }
                black_box(s)
            });
        });
        g.finish();
    }
}

criterion_group!(benches, costing);
criterion_main!(benches);
