//! The data structures every path search leans on: `DoubleBucketQueue` add/pop, `GraphTile`
//! and `GraphReader` accessors over the utrecht fixture, and polyline6 encode/decode.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::many_single_char_names
)]

use std::hint::black_box;
use std::path::{Path, PathBuf};

use baldr::GraphId;
use baldr::double_bucket_queue::{DoubleBucketQueue, K_INVALID_LABEL, SortCost};
use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use graph_reader::GraphReader;
use midgard::PointLL;
use midgard::encoded::{decode, encode};

struct Label(f32);

impl SortCost for Label {
    fn sortcost(&self) -> f32 {
        self.0
    }
}

/// Costs shaped like an A* expansion: mostly a little above the last popped cost.
fn costs(n: usize) -> Vec<f32> {
    let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
    (0..n)
        .map(|i| {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            i as f32 * 0.5 + ((x >> 40) % 2000) as f32 * 0.1
        })
        .collect()
}

fn queue(c: &mut Criterion) {
    const N: usize = 100_000;
    let labels: Vec<Label> = costs(N).into_iter().map(Label).collect();
    let mut g = c.benchmark_group("double_bucket_queue");
    g.throughput(Throughput::Elements(N as u64));
    g.bench_function("add_then_pop_100k", |b| {
        b.iter_batched_ref(
            || DoubleBucketQueue::new(0.0, 50_000.0, 1).unwrap(),
            |q| {
                for i in 0..N as u32 {
                    q.add(&labels, i);
                }
                let mut n = 0u32;
                while q.pop(&labels) != K_INVALID_LABEL {
                    n += 1;
                }
                black_box(n)
            },
            BatchSize::LargeInput,
        );
    });
    g.bench_function("interleaved_100k", |b| {
        b.iter_batched_ref(
            || DoubleBucketQueue::new(0.0, 50_000.0, 1).unwrap(),
            |q| {
                let mut n = 0u32;
                for i in 0..N as u32 {
                    q.add(&labels, i);
                    if i % 3 == 2 {
                        n ^= q.pop(&labels);
                    }
                }
                black_box(n)
            },
            BatchSize::LargeInput,
        );
    });
    g.finish();
}

fn fixture_dir() -> PathBuf {
    std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            PathBuf::from,
        )
        .join("test/data/utrecht_tiles")
}

#[allow(clippy::too_many_lines)]
fn tile_accessors(c: &mut Criterion) {
    let dir = fixture_dir();
    let reader =
        GraphReader::from_json(&serde_json::json!({ "tile_dir": dir.to_str().unwrap() })).unwrap();
    // the largest level-2 tile of the fixture
    let id = GraphId::new(818_660, 2, 0);
    let tile = reader.get_graph_tile(id).expect("utrecht tile 2/818660");
    let nodes = tile.nodes().len();
    let edges = tile.directed_edges().len();
    let mut g = c.benchmark_group("graph_tile");
    g.throughput(Throughput::Elements(nodes as u64));
    g.bench_function("node_edges_all_nodes", |b| {
        b.iter(|| {
            let mut len = 0u64;
            for i in 0..nodes {
                for e in tile.node_edges(i).unwrap() {
                    len += u64::from(e.length());
                }
            }
            black_box(len)
        });
    });
    g.bench_function("node_ll_all_nodes", |b| {
        b.iter(|| {
            let mut s = 0f64;
            for i in 0..nodes as u32 {
                s += tile.node_ll(GraphId::new(id.tileid(), 2, i)).unwrap().lat();
            }
            black_box(s)
        });
    });
    g.throughput(Throughput::Elements(edges as u64));
    g.bench_function("directededge_opposing_edge_id", |b| {
        b.iter(|| {
            let mut s = 0u64;
            for i in 0..edges {
                let e = tile.directededge(i).unwrap();
                if e.endnode().tile_base() == id {
                    s += tile.opposing_edge_id(e).unwrap().value;
                }
            }
            black_box(s)
        });
    });
    g.bench_function("get_speed", |b| {
        b.iter(|| {
            let mut s = 0u32;
            for e in tile.directed_edges() {
                s += tile.get_speed(e, 0xff, 3600 * 30, false, None, 0);
            }
            black_box(s)
        });
    });
    g.bench_function("edgeinfo_shape", |b| {
        b.iter(|| {
            let mut s = 0usize;
            for e in tile.directed_edges() {
                s += tile.edgeinfo(e).unwrap().shape().unwrap().len();
            }
            black_box(s)
        });
    });
    g.bench_function("reader_get_graph_tile_hit", |b| {
        b.iter(|| {
            let mut s = 0usize;
            for i in 0..edges as u32 {
                s += usize::from(
                    reader
                        .get_graph_tile(GraphId::new(id.tileid(), 2, i))
                        .is_some(),
                );
            }
            black_box(s)
        });
    });
    g.bench_function("reader_opposing_edge", |b| {
        b.iter(|| {
            let mut s = 0u64;
            let mut t = None;
            for i in 0..edges as u32 {
                let e = GraphId::new(id.tileid(), 2, i);
                s += reader.get_opposing_edge_id(e, &mut t).value;
            }
            black_box(s)
        });
    });
    g.finish();

    let shape: Vec<PointLL> = tile
        .directed_edges()
        .iter()
        .take(2000)
        .flat_map(|e| tile.edgeinfo(e).unwrap().shape().unwrap())
        .collect();
    let encoded = encode(&shape, 1_000_000);
    let mut g = c.benchmark_group("polyline6");
    g.throughput(Throughput::Elements(shape.len() as u64));
    g.bench_function("encode", |b| {
        b.iter(|| black_box(encode(&shape, 1_000_000)));
    });
    g.bench_function("decode", |b| {
        b.iter(|| black_box(decode::<PointLL>(encoded.as_bytes(), 1e-6).unwrap()));
    });
    g.finish();
}

criterion_group!(benches, queue, tile_accessors);
criterion_main!(benches);
