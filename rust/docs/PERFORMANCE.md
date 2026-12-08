# Rust port performance (PLAN.md §4.5)

C++ was not run. The comparison points are the figures in `CLAUDE.md` ("Performance at Planet
Scale" and "Edges touched per route").
A measured C++ vs Rust comparison on the same machine is in
[BENCHMARK_CPP_VS_RUST.md](BENCHMARK_CPP_VS_RUST.md).

## Machine and method

| | |
|---|---|
| Host | Apple M2 Pro, 10 cores (6 performance + 4 efficiency), 16 GiB RAM, macOS (Darwin 27.2) |
| Toolchain | rustc 1.100.0, `--release` (default profile: no LTO, 16 codegen units), `CARGO_INCREMENTAL=0` |
| Load | The host was shared with many concurrent build/test jobs (load average 15–45 on 10 cores) |

Because of that load, wall-clock numbers are noisy (±20–40% between runs). Before/after
comparisons of the perf fixes therefore use **instructions retired** from `/usr/bin/time -l`,
which reproduces to ±0.01% on a fixed workload. Wall times below are indicative only.

Tools:

- Microbenchmarks: `criterion` 0.8 (`default-features = false`).
  - `cargo bench -p valhalla-sif --bench costing`
  - `cargo bench -p valhalla-thor --bench primitives`
- Allocation gate: `cargo test -p valhalla-sif --test zero_alloc`, which uses a counting global allocator.
- Request harness: `cargo build --release -p valhalla-rs --example perf_requests`.
  - `perf_requests actor CONFIG REQUESTS.jsonl N` times each request through `valhalla::Actor`: a cold run, then N warm runs. For routes it also counts edges touched as the number of features of a deduplicated `/expansion` of the same request.
  - `perf_requests http HOST:PORT REQUESTS.jsonl THREADS SECONDS` is a keep-alive HTTP/1.1 load generator against `valhalla_service CONFIG CONCURRENCY`.
  - `perf_requests httplat HOST:PORT REQUESTS.jsonl N [OUTDIR]` times each request N times over one keep-alive connection, after one untimed call whose body it saves to `OUTDIR/<index>.json`. It works against either engine's service.
  - `perf_requests threads CONFIG REQUESTS.jsonl THREADS SECONDS [shared|own]` runs THREADS actors in a loop over one shared `GraphReader` or one reader each. It measures reader sharing without HTTP.
- Profiling: macOS `sample` (no flamegraph, samply or Instruments CLI was installed).

All benches read the utrecht fixture (`VALHALLA_FIXTURES_DIR/test/data/utrecht_tiles`).

## 1. Microbenchmarks

### Costing hot path

Every in-tile `(pred, edge)` transition of the largest utrecht level-2 tile is measured: 222,284
transitions. Times are per transition, measured after all of the perf fixes below.

| Model | `allowed` | `edge_cost` | `transition_cost` |
|---|---|---|---|
| auto | 16 ns | 16 ns | 24 ns |
| bicycle | 8.9 ns | 8.0 ns | 17 ns |
| pedestrian | 9.3 ns | 8.1 ns | 13 ns |
| truck | 7.3 ns | 15 ns | 24 ns |

Dispatch is a `match` over the `sif::Costing` enum. Thor reaches it through
`&dyn DynamicCost`, which is one virtual call, as in C++.

**Zero allocations: gate met.** `sif/tests/zero_alloc.rs` runs these calls under a counting
allocator and asserts 0 allocations for auto, bicycle, pedestrian and truck:

- `allowed`
- `allowed_reverse`
- `edge_cost`
- `transition_cost`
- `transition_cost_reverse`

The one exception is the pedestrian per-level elevator penalty, applied at nodes of type
`Elevator`. It decodes the `levels` tag of both edges through `EdgeInfo::get_tags`/`levels()`,
which allocates (C++ allocates there too). The test leaves those transitions out.

### Primitives (`thor/benches/primitives.rs`)

All numbers are after the fixes.

| Bench | Time | Notes |
|---|---|---|
| `DoubleBucketQueue` add 100k, then pop all | 2.1 ms (~21 ns/label) | A*-shaped costs, bucket size 1 |
| `DoubleBucketQueue` interleaved add/pop, 100k adds | 1.7 ms | |
| `GraphTile::node_edges`, all 28.9k nodes | 195 µs | Was 340 µs before `perf(baldr)` |
| `GraphTile::node_ll`, all nodes | 58 µs | Was 395 µs |
| `directededge` + `opposing_edge_id`, all 75.8k edges | 170 µs | Was 841 µs |
| `GraphTile::get_speed`, all edges | 333 µs | |
| `edgeinfo(e).shape()`, all edges | 3.2 ms | Includes `Vec<PointLL>` allocation |
| `GraphReader::get_graph_tile` (cache hit) ×75.8k | 943 µs (~12 ns) | Flat cache: `ArcSwap` load + `Arc` clone |
| `GraphReader::get_opposing_edge_id` ×75.8k | 398 µs | Was 613 µs before `perf(graph-reader)` |
| polyline6 encode, 5.3k points | 14 µs | |
| polyline6 decode, 5.3k points | 24 µs | |

## 2. Tile builds (Rust `valhalla_build_tiles`, release, 10 threads)

| Extract | PBF | Wall | User CPU | Peak RSS | Peak footprint | Output |
|---|---|---|---|---|---|---|
| Liechtenstein | 3.5 MB | 0.8–1.1 s | 1.2–1.4 s | 215–242 MB | 127 MB | 5 tiles, 4.5 MB; 26,983 graph edges; 21,095 nodes |
| Netherlands | 1.42 GB | 208.5 s | 348 s | 3.44 GB | 2.83 GB | 228 tiles, 910 MB; 11,199,706 directed edges; 4,120,491 nodes |

The admins database was built separately with `valhalla_build_admins`. For the Netherlands that
took 110.6 s wall time and 475 MB RSS, single threaded. No timezone database was built.

Netherlands stage times (wall clock, under host load):

| Stage | Time |
|---|---|
| Parse ways | 57 s |
| Parse relations | 4 s |
| Parse nodes | 40 s |
| Construct edges and build tiles | 12 s |
| Enhance | 12 s |
| Hierarchy | 37 s |
| Shortcuts | 9 s |
| Complex restrictions | 18 s |
| Validate and bin | 14 s |

The Germany extract was not built: the shared disk had less than the required 20 GB headroom.

**Planet extrapolation (rough).** C++ builds the planet (~85 GiB PBF) in ~7 h on an m8gd.8xlarge
(32 vCPU, 128 GiB). Scaling the Netherlands build linearly by PBF size (×60) gives about 3.5 h of
wall time on this 10-core laptop. The same scaling gives about 200 GB peak RSS (170 GB peak
footprint), above the m8gd's 128 GiB. Planet builds are not linear in PBF size, so treat both
figures only as a flag. The parsing stages mostly ran single threaded (user/wall ≈ 1.7×). See
"Known gaps".

## 3. Requests through `valhalla::Actor`

### Liechtenstein

10 requests, 30 warm runs each, measured after the fixes. Cold is the first call after process
start.

| Request | Cold ms | Warm mean ms | p95 ms | Edges touched |
|---|---|---|---|---|
| auto Vaduz→Schaan (3 km) | 19.7 | 2.5 | 3.7 | 5,827 |
| auto Balzers→Ruggell (25 km) | 5.6 | 4.4 | 4.9 | 15,449 |
| bicycle Balzers→Ruggell | 6.3 | 5.3 | 5.9 | 27,052 |
| pedestrian Vaduz→Schaan | 2.7 | 2.4 | 2.6 | 8,374 |
| truck Balzers→Ruggell | 4.6 | 4.0 | 4.3 | 15,145 |
| auto `depart_at` Balzers→Ruggell (unidirectional) | 4.8 | 4.3 | 4.5 | 12,687 |
| matrix auto 5×5 | 31 | 26 | 32 | – |
| matrix pedestrian 3×3 | 16 | 14 | 15 | – |
| isochrone auto 10/20 min | 13 | 12 | 13 | – |
| isochrone pedestrian 15 min | 3.2 | 2.9 | 3.0 | – |

### Netherlands

5 warm runs each, taken before the `perf(thor)` and `perf(mjolnir)` commits.

| Request | Road km | Warm mean ms | Edges touched |
|---|---|---|---|
| auto Amsterdam→Utrecht | ~45 | 23 | 82,454 |
| auto Amsterdam→Rotterdam | ~75 | 31 | 149,914 |
| auto Amsterdam→Eindhoven | ~125 | 37 | 151,237 |
| auto Groningen→Maastricht | ~350 | 76 | 294,152 |
| auto Den Helder→Vaals | ~370 | 20 | 77,743 |
| auto `depart_at` Amsterdam→Eindhoven (unidirectional) | ~125 | 45 | 193,307 |
| auto `depart_at` Groningen→Maastricht (unidirectional) | ~350 | 66 | 300,033 |
| truck Amsterdam→Eindhoven | ~125 | 25 | 116,982 |
| bicycle Amsterdam→Utrecht | ~40 | 112 | 500,585 |
| pedestrian Amsterdam→Haarlem | ~20 | 20 | 84,601 |
| matrix auto 5×10 Randstad | – | 287 | – |
| isochrone auto 15/30 min Utrecht | – | 507 | – |

### Edges touched compared with CLAUDE.md

None of the CLAUDE.md routes (London–Birmingham, Berlin–Prague, Paris–Berlin, SF–NY) lies inside
an extract built here, so the gate "edge counts identical to the CLAUDE.md table" is **not yet
verified**. Same-distance routes land in the same range:

| Route | Distance | Algorithm | Edges |
|---|---|---|---|
| Berlin→Prague (C++, CLAUDE.md) | 350 km | BidirectionalAStar | ~420k |
| Groningen→Maastricht (Rust) | ~350 km | BidirectionalAStar | 294k |
| Berlin→Prague (C++) | 350 km | UnidirectionalAStar | ~3M |
| Groningen→Maastricht `depart_at` (Rust) | ~350 km | UnidirectionalAStar | 300k |
| London→Birmingham (C++) | 190 km | BidirectionalAStar | ~485k |
| Amsterdam→Eindhoven (Rust) | ~125 km | BidirectionalAStar | 151k |

The unidirectional figure is ~10× below the C++ Berlin→Prague number. That can come from the
network (dense Dutch motorway grid, no border crossing) or from the missing timezone database, so
it is listed under "Known gaps" rather than read as a discrepancy.

### HTTP service (`valhalla_service nl.json 8`)

The mix was 5 Netherlands routes (auto ×3, truck, pedestrian), driven by a keep-alive client.

| Client threads | req/s | p50 ms | p95 ms | p99 ms |
|---|---|---|---|---|
| 1 | 32 | 28 | 49 | 75 |
| 4 | 64 | 59 | 92 | 167 |
| 8 | 51–73 | 107–156 | 165–535 | 197–730 |
| 16 | 61 | 235 | 461 | 576 |

Scaling stops at ~4 threads. On this host that is mainly the ~15–45 load average from other jobs.
A `sample` of the service under 8 client threads showed no mutex waits in the request path. It
did show `TileCache::get` + `ArcSwap` load at ~8% of active samples, which is the shared-`Arc`
refcount traffic addressed in part by `perf(thor)` below.

## 4. Profile findings and fixes

Each fix is its own commit. All tests of the touched crates passed, and outputs were unchanged:
identical response bytes and edges-touched counts for all requests, and byte-identical
Liechtenstein tiles.

| Commit | What | Delta |
|---|---|---|
| `perf(baldr)` | `#[inline]` on the hot `GraphTile` accessors (`nodes`, `directed_edges`, `node`, `directededge`, `node_edges`, `node_ll`, `opposing_edge_id`, …), with the `format!` of their error paths moved into `#[cold]` functions. Without LTO these were real cross-crate calls. | Liechtenstein requests: 42.15G → 40.72G instructions (−3.4%), cycles −7%. Microbenchmarks: `node_edges` −42%, `node_ll` −80%, edge + opposing id −79% |
| `perf(loki,baldr)` | New `midgard::fast_hash` (folded-multiply hasher) for `loki::Reach`'s `DenseSet` index and `AttributesController`'s maps. Both were SipHash, and loki's reachability check was ~26% of the main thread in a 25 km route profile. Neither map's iteration order is observable. | 40.72G → 37.29G (−8.4%) |
| `perf(graph-reader,tile-store)` | `get_opposing_edge_id` cloned the caller's tile `Arc` on every call; it now borrows the tile. The flat-cache level offsets were recomputed on each lookup; they are now cached. | 37.29G → 36.86G (−1.1%). `reader_opposing_edge` microbenchmark −35% |
| `perf(thor)` | `BidirectionalAStar::expand` keeps the last expanded tile per direction, skipping the cache lookup and the shared refcount increment when the next node is in the same tile. The tiles are dropped in `clear()`. | Netherlands requests: 37.13G → 36.73G (−1.1%). Service at 8 threads: 67 → 68–73 req/s, within noise |
| `perf(mjolnir)` | Fast hasher for the tag transform's `Kv` table. SipHash was ~11% of the active samples in the Netherlands way pass. `Kv` iteration is order-insensitive by contract. | Liechtenstein build: 15.07G → 14.19G instructions (−5.8%), tiles byte-identical |

Total on the Liechtenstein request set: **42.15G → 36.82G instructions (−12.6%)**, cycles
11.15G → 8.82G.

### Shared tile refcounts in the service

The service shares one `GraphReader` across its worker threads, while C++ gives each worker its
own. Each tile lookup cloned an `Arc<GraphTile>`, and each drop released one, on refcounts that
every thread updates. Under 8 client threads, `sample` put `TileCache::get` at the top of the
active samples (3,631), ahead of every search loop. `get_opposing_edge_with` added 1,137 more.
Scaling stopped at about 1.2× the single-thread throughput.

`graph_reader::TileCursor` is a request-scoped set of 16 direct-mapped tile slots. A search moves
tiles out of it and back in, so each tile's shared refcount is touched once per request rather
than once per lookup. Each algorithm drops it in `clear()`, which `cleanup()` runs after every
request. A held tile stays alive past a cache trim, as a C++ `graph_tile_ptr` does.
`GraphReader::end_node_tile` and `get_opposing_edge_id_in` borrow the edge's tile where the code
used to clone it. `TileEdge` and the address-keyed edge lookups are unchanged: every edge is
still borrowed from the tile it lives in.

Each commit below was checked against the commit before it. A 40-request corpus per extract
(routes for every costing, `depart_at`/`arrive_by`, alternates, matrices that run CostMatrix,
TimeDistanceMatrix and BSS, isochrones forward, reverse and multimodal, expansion,
`trace_route`, `trace_attributes`, `locate`, `optimized_route`, centroid) returned
byte-identical HTTP responses. They were identical sequentially and when replayed 3× in shuffled
order from 8 threads. Edges touched were identical too. Instructions are single-thread
`perf_requests actor` over the same corpus (5 warm runs).

| Commit | What | Liechtenstein | utrecht |
|---|---|---|---|
| `perf(graph-reader,thor)` | `TileCursor`; BidirectionalAStar and UnidirectionalAStar node, reverse-pred, reach-pruning and transition tiles; borrowed end node tile per edge | 43.87G → 43.69G (−0.4%) | 48.11G → 47.57G (−1.1%) |
| `perf(thor)` matrices | CostMatrix, TimeDistanceMatrix, TimeDistanceBSSMatrix | → 42.69G (−2.3%) | → 46.52G (−2.2%) |
| `perf(thor)` Dijkstras | Dijkstras node and opposing tiles; the isochrone hook reuses the node tile | → 42.15G (−1.3%) | → 45.47G (−2.3%) |
| `perf(loki)` | `Reach` scoped cursor, borrowed opposing edges; two fewer clones per bin edge | → 41.55G (−1.4%) | → 44.96G (−1.1%) |
| `perf(meili)` | map-matching label search | → 41.01G (−1.3%) | → 44.76G (−0.4%) |

Single-thread actor cycles: Liechtenstein 13.90G → 11.41G, utrecht 15.10G → 12.39G.

Service (`valhalla_service CONFIG 8`). The load is 10 requests: 6 routes, a multi-stop route,
auto and pedestrian matrices and an auto isochrone. Each figure is the median of 3 alternating
runs of 10 s. Mcyc/req is service CPU cycles per request from `/usr/bin/time -l`. On this
shared host that is the stable number, and wall-clock req/s varied up to 3× between runs.

| Extract | Client threads | req/s before → after | Mcyc/req before → after | Minstr/req before → after |
|---|---|---|---|---|
| Liechtenstein | 1 | 64 → 39 (runs 35–83, noise) | 35.6 → 35.4 | 115.7 → 107.3 |
| Liechtenstein | 4 | 99 → 196 | 86.1 → 36.6 | 116.8 → 107.3 |
| Liechtenstein | 8 | 95 → 203 | 103.4 → 39.5 | 118.2 → 107.7 |
| utrecht | 1 | 42 → 25 (runs 17–51, noise) | 51.3 → 50.5 | 158.0 → 146.3 |
| utrecht | 4 | 58 → 78 | 100.8 → 52.0 | 159.6 → 145.3 |
| utrecht | 8 | 61 → 163 | 138.0 → 54.5 | 161.5 → 145.3 |

Before the change, a request cost 2.4–2.7× more cycles at 4–8 threads than at 1 thread. After
it, a request costs about the same at every thread count. After the change, `TileCache::get`
fell to under 150 samples in the same 8-thread profile. What remains are first-touch lookups and
the owning `TileEdge` handles that `GraphReader::directededge` / `get_opposing_edge*` return.

### The HTTP request path

The ~30 ms single-client latency in the table above was measured on **Netherlands** routes,
whose actor time is 20–112 ms. It is not a fixed HTTP overhead. On Liechtenstein, at 1 client:

- `/route` p50 over HTTP is 4.4–4.8 ms, against a `perf_requests actor` p50 of ~4.5 ms for the
  same 5 routes.
- `/status` answers in 50–80 µs. That covers the whole round trip: axum, the permit, the
  `spawn_blocking` hand-off, `parse_http_api`, the actor, serialization, statsd and the log line.

What did not scale was concurrency. Before the `TileCursor` fix, at 4 clients, per-request
service CPU grew from ~4 ms to ~20 ms. Four separate single-actor processes did not slow down.
`perf_requests threads` isolates the cause: N actors over one shared reader stayed at 176 req/s
from 4 to 8 threads, while N actors with a reader each reached 534 req/s (4) and 1061 req/s (8).

Setup: `valhalla_service li.json 8` over the tar extract, a 5-route mix (auto ×2, bicycle,
pedestrian, truck), medians of 3 alternating 6 s runs on the shared host (load 25–40).
"Merged" is `feature/rust-port` with `TileCursor`. "Per actor" adds
`httpd.service.graph_reader_per_actor: true`.

| Client threads | before | merged (shared reader) | merged, per actor |
|---|---|---|---|
| 1 | 88 req/s, p50 9.0 ms | 87 req/s, p50 9.0 ms | 104 req/s, p50 6.2 ms (noise) |
| 4 | 184 req/s, p50 19.2, p99 73 ms | 409 req/s, p50 7.7, p99 45 ms | 436 req/s, p50 7.1, p99 34 ms |
| 8 | 176 req/s, p50 43.1, p99 126 ms | 667 req/s, p50 8.5, p99 65 ms | 1028 req/s, p50 6.3, p99 39 ms |

Cycles per request from `perf_requests threads` at 8 threads, 3 runs:

- shared reader: 17.8 / 19.2 / 18.4 Mcycles
- reader per actor: 14.2 / 14.1 / 14.2 Mcycles
- 1 thread: 14.5–16.5 Mcycles either way

Instructions per request are equal (51.0M). The remaining ~25% is contention on shared tile
state. A reader per actor removes it, which matches C++, where each worker owns a
`GraphReader`. The service therefore picks it for a memory-mapped `mjolnir.tile_extract`, where
the tiles are views into the shared mmap: the warm footprint after the full corpus at 8 threads
was 363 MB per actor against 356 MB shared. `tile_dir`, `tile_url` and `tile_store` keep one
shared reader, because each actor would cache the tileset separately (up to `max_cache_size` ×
concurrency, each cache warming on its own) and download it separately.
`httpd.service.graph_reader_per_actor: true`/`false` overrides the choice
(`service::run::actor_readers`). The readers of one service share the extract mapping, the
incident watcher and the shortcut recovery cache (`GraphReader::sibling`), as C++ workers share
the process-wide incident and shortcut singletons.

### Reader per actor by default, cheaper cleanup (`feat(service)`, `perf(baldr)`)

Liechtenstein tar extract, `valhalla_service li.json 8`, the 10-request mix above, 6 s runs,
medians of 3 alternating runs (1 client: 5 runs of 10 s), host load 13–27. "before" is the
previous default (shared reader). "after" is the new default, which picks a reader per actor for
the extract. "after, shared" forces `graph_reader_per_actor: false` and so shows the cleanup
change alone. Mcyc/req is service CPU cycles per request from `/usr/bin/time -l`, startup
included.

| Clients | before | after (reader per actor) | after, shared |
|---|---|---|---|
| 1 | 121 req/s, p50 5.2, p99 33 ms, 20.8 Mcyc | 143 req/s, p50 4.9, p99 26 ms, 19.9 Mcyc | 115 req/s, p50 5.4, p99 42 ms, 21.7 Mcyc |
| 4 | 449 req/s, p50 6.2, p99 31 ms, 23.5 Mcyc | 497 req/s, p50 5.0, p99 30 ms, 20.4 Mcyc | 457 req/s, p50 6.1, p99 33 ms, 23.5 Mcyc |
| 8 | 519 req/s, p50 10.0, p99 78 ms, 28.4 Mcyc | 756 req/s, p50 7.5, p99 48 ms, 21.3 Mcyc | 508 req/s, p50 9.9, p99 91 ms, 28.3 Mcyc |

The same service over the tile directory, which stays shared: 451 → 465 req/s at 8 clients,
28.9 → 27.1 Mcyc/req (noise). At 1 client the three columns are within the run-to-run spread
(77–172 req/s).

`/status` at 1 client on a 1-actor service that has first served an auto matrix, an isochrone
and a route expansion: p50 0.17 → 0.05 ms, p99 1.23 → 0.19 ms, 0.72 → 0.17 Mcyc/req. Without
the priming requests `/status` was 0.05–0.06 ms p50 before and after.

The cleanup cost came from `DoubleBucketQueue::clear`. It walked every bucket from the current
one to the end, and after a clear the current bucket is the first, so every later clear of a
queue that had once been sized for a matrix or isochrone walked all of its buckets, used or not.
The queue now remembers the end of the buckets it pushed to since the last clear and clears only
up to it. The buckets past it are empty, so the state after `clear` is the same. The algorithms'
`clear`/`reset` (label reservations, `max_reserved_labels_count`, `clear_reserved_memory`) are
unchanged. A `sample` of the primed `/status` load shows `Actor::cleanup` in 8 of ~2100 samples
of the actor thread.

Response bytes were identical between before and after, for both reader modes and for the
tile directory, over a 24-request corpus. It covers routes for auto, bicycle, pedestrian, truck
and motorcycle, a multi-stop route, `depart_at`, `arrive_by`, alternates, OSRM, auto, pedestrian
and `depart_at` matrices, auto and reverse pedestrian isochrones, route and isochrone expansion,
`trace_route`, `trace_attributes`, verbose `locate`, `optimized_route` and `status`. The corpus
was sent twice sequentially and 3× shuffled from 8 threads.

Response bytes were identical for a 20-request corpus:

- routes for auto, bicycle, pedestrian and truck, `depart_at`, OSRM 3-leg `de-DE`, pbf
- auto 5×5 and pedestrian 3×3 matrices
- auto and pedestrian isochrones
- verbose `locate`, `optimized_route`, route `expansion`, `status`
- `trace_route` (map_snap, edge_walk), `trace_attributes`, `height`

The pbf route is the exception: its trailing timing statistics differ between any two runs, so
it was compared up to them.

Other suspects, measured:

| Suspect | Finding | Outcome |
|---|---|---|
| `TCP_NODELAY` on accepted sockets | Same full-corpus latency at 1 client (median 73 vs 75 req/s). Responses are written whole. | Rejected, reverted |
| HTTP keep-alive | `perf_requests` keeps connections alive; the `/status` floor of ~60 µs leaves nothing to gain | No change |
| Per-request logging | One `info` line per request; not visible in `sample` | No change |
| Tracing spans (`feat(service)`) | `/status` at 4 clients: 26.9k vs 28.7k req/s (noise); route-set instructions 11.2G either way. A disabled `trace!` on every tile-cache hit cost up to ~1%, so hits are not traced | Kept, without hit events |
| Actor cleanup | `ThorWorker::cleanup` clears every algorithm after every request. Once an actor has served a matrix, isochrone or expansion, `CostMatrix::clear`, `TimeDistanceMatrix::reset` and `BidirectionalAStar::clear` walk their `DoubleBucketQueue` buckets on every later request, used or not. `/status` p50 goes from 0.07 to 0.32 ms, so about +0.25 ms on every request, matching C++ `clear()`. | Fixed in `perf(baldr)`: `DoubleBucketQueue::clear` stops after the last bucket used since the previous clear (see "Reader per actor by default, cheaper cleanup") |
| `parse_http_api`, proto round trips, serialization | Inside the 60 µs `/status` floor; serialization is part of the actor time above | No change |

## 5. Remote tile stores

Release builds, under the same host load as above, so treat single runs as noisy.

### Connection reuse (`perf(tile-store)`)

reqwest's defaults already give keep-alive pools (90 s idle, no per-host cap), `TCP_NODELAY`,
and h2 through ALPN, because the workspace enables reqwest's `http2` feature. `object_store`
keeps HTTP/1.1 unless `with_allow_http2` is set. Before this change every `HttpSource` (and so
every `GraphReader` rebuild) built its own `reqwest::Client`, and every resolve built its own
`ObjectStore`. Each new source therefore started with an empty pool. Now there is one client per
process, IO runtime, user agent and connect timeout (`http::client::shared_client`), and one store
per process, IO runtime and `tile_store` config (`object::shared_store`). Index loads, tile
fetches and rebuilds share one warm pool per endpoint. The 5 s connect timeout, total deadline and
retries are unchanged.

`crates/tile-store/tests/bench_transport.rs` (128 synthetic 150 kB tiles in a remote tar, fetched
through `config::resolve` from 1/8/64 threads):

| | before | after |
|---|---|---|
| local HTTP, steady c=1 / 8 / 64 (tiles/s) | 1.2–5.1k / 7.3–11.1k / 5.9–11.3k | 1.2–2.0k / 6.5–7.9k / 6.9–9.2k |
| local HTTP, steady p50 at c=64 | 5.2–8.5 ms | 6.5–7.4 ms |
| local HTTP, rebuild + 64 concurrent fetches, p50 | 12.8–18.0 ms | 7.9–9.5 ms |
| MinIO, rebuild + 64 concurrent fetches, interleaved A/B, p50 | 25.8 / 224 / 221 / 28.3 / 208 / 232 ms (fresh store) | 13.0 / 204 / 207 / 28.2 / 24.8 / 343 ms (shared store) |

The steady-state code path did not change, because a source always built its client once. Its
spread is host load. MinIO in Docker Desktop has a bimodal ~200 ms mode and 1 s outliers, which
look like SYN retransmits through the port forwarder, and these dominate its numbers. The shared
store was as fast or faster in 5 of 6 interleaved runs. In the sixth, p90 went from 1.0 s to 3.0 s
in the same noise.
Pool caps and idle timeouts, an explicit `tcp_nodelay`, and h2 adaptive windows were tried and
left at the defaults, because none measured faster. h2 cannot be exercised locally: both servers
are plain HTTP, and `object_store`'s HTTP/2 would need TLS.

### Neighbour prefetch (`feat(tile-store)`, PLAN.md §2.4)

On a remote source, the first time a request touches a graph tile, its same-level neighbours that
the remote index lists are fetched on the IO runtime. A later request takes the in-flight or
finished fetch instead of issuing its own GET. Prefetch is never applied to local sources,
`{tilePath}` URLs (no index), or tiles already present in `tile_dir`.

- A failed or empty prefetch is dropped. It is never recorded in `failed_downloads` and never
  cached. The request that later wants the tile fetches it itself, with the normal bookkeeping.
- Prefetch tasks run outside every request's interrupt scope. An interrupted request stops
  waiting, and the prefetch completes for the next request.
- Limits per process: `prefetch_max_inflight` concurrent GETs, which do not take
  `max_concurrent_reader_users` slots; and `prefetch_max_bytes` of prefetched tiles no request has
  taken yet (the oldest are dropped). Each tile is prefetched at most once per source.

Cold `route` A→D on `alternates_long` (51 tiles, `bench_cold_route_prefetch` in
`crates/valhalla/tests/remote_prefetch.rs`): remote tar served locally, 30 ms per request, a new
reader per run, 9 runs each, two passes:

| `prefetch_neighbors` | median wall | GETs / route |
|---|---|---|
| 0 | 236 / 232 ms | 7 |
| 1 | 134 / 134 ms | 9 |

On utrecht (3 tiles, no neighbours in the index), times are identical (113–120 ms) with 3 GETs
either way. Responses are byte-identical with prefetch on and off
(`routes_are_identical_with_and_without_prefetch`, utrecht over HTTP remote tar). Batching loki's
per-location tiles through `get_graph_tiles` was also tried. It measured no gain (236–250 ms vs
231–243 ms) and was dropped.

## 6. Tile build stages after parsing

Netherlands, 1.42 GB PBF, 10 threads, release. The parse stages ran once with the starting
binary, and their `.bin` output was kept as a snapshot. Each later stage then ran as its own
process (`valhalla_build_tiles -s <stage> -e <stage>`) on a copy of that snapshot, under
`/usr/bin/time -l`.

The host was shared with other jobs (load average 14–99), so wall times are noisy. User CPU and
instructions retired are the stable figures. Before = median of 5 runs, after = median of 3.
All 228 output tiles were byte-identical to the baseline in every run. They were also identical
with `mjolnir.max_cache_size` set to 30 MB, which forces cache eviction in every stage.

| Stage | Wall before → after | User CPU before → after | Instructions before → after | RSS before → after | Footprint before → after |
|---|---|---|---|---|---|
| constructedges | 7.6 → 7.5 s | 2.0 → 2.0 s | 20.9G → 21.9G | 1.59 → 1.59 GB | 0.18 → 0.17 GB |
| build | 9.2 → 6.2 s | 14.9 → 13.9 s | 127.6G → 126.7G | 3.11 → 2.88 GB | 1.04 → 1.03 GB |
| enhance | 19.7 → 5.4 s | 56.6 → 25.3 s | 500.6G → 258.2G | 1.69 → 1.80 GB | 2.06 → 2.17 GB |
| hierarchy | 25.2 → 3.8 s | 10.7 → 12.0 s | 91.8G → 100.1G | 1.27 → 1.75 GB | 1.71 → 1.55 GB |
| shortcuts | 6.4 → 1.1 s | 2.6 → 2.7 s | 26.6G → 27.0G | 0.36 → 0.49 GB | 0.35 → 0.49 GB |
| restrictions | 10.8 → 2.9 s | 8.8 → 9.7 s | 86.4G → 86.7G | 1.98 → 1.99 GB | 2.58 → 2.27 GB |
| validate | 6.8 → 3.4 s | 22.0 → 11.5 s | 183.8G → 97.0G | 1.62 → 1.87 GB | 2.09 → 2.20 GB |
| **sum** | **85.8 → 30.3 s** | **117.6 → 87.1 s** | | | |

`filter`, `bss` and `elevation` take under 0.1 s here: no elevation data or bike-share stations
were configured. The constructedges and build numbers carry no code change and show the noise
level.

`valhalla_build_admins` on the same PBF went from 64.1 s to 22.0 s wall (1390G → 1050G
instructions), with a byte-identical database and 0.45 GB footprint. What remains is mostly the
three PBF passes, which use the reader in `pbfgraphparser`.

In one full single-process build, the stages after parsing took 143 s before and 92 s after.
Those runs were under shifting load, and the parse stages, which were not changed, took
different times in the two runs. Peak RSS of the whole process was 2.76 → 3.24 GB and peak
footprint 2.64 → 2.72 GB. Both are single runs: the per-stage figures above are the better
comparison.

### Changes

Each change is its own commit.

| Commit | What |
|---|---|
| `perf(mjolnir)` hierarchy/shortcuts | The new tiles of `form_tiles_in_new_level` and `form_shortcuts` are built in parallel. Their output is staged (`.hierarchy` / `.shortcuts` suffixes) and renamed into place only after the whole stage (hierarchy) or level (shortcuts) is done, so every read still sees the input tiles. Before, both ran sequentially and their `TileCache` never evicted. It is now shared and bounded by `mjolnir.max_cache_size`. Local-level hierarchy tiles read only their own base tile, so they skip the cache. |
| `perf(mjolnir)` enhancer | `is_not_thru_edge` uses per-thread scratch buffers and `fast_hash` for its visited set. Before, it allocated a SipHash set and a 2,560-slot `Vec` per edge. `build_density_index` computes the neighbor offsets once per tile and sums the neighbors from a dense grid over the tile bbox, instead of ~4k SipHash lookups per cell. An absent cell adds +0.0 to a non-negative sum, so the result is the same float. |
| `perf(midgard)` | `minimum_bounding_circle` seeded a new mt19937 (624-word init plus a clock hash) for every edge shape. Each thread now seeds one generator. The shuffle stays a uniformly random permutation, as in C++. |
| `perf(mjolnir)` restrictions | The two `HandleOnlyRestrictionProperties` passes run in parallel; each tile is touched at most once per pass and only reads itself. Both readers trim their cache when over budget, as the C++ does after each tile. The first reader is dropped before the second is made. |
| `perf(mjolnir)` admins | geo's `is_valid` compares every pair of ring segments. For hole-free polygons the same checks now run only on pairs whose bounding boxes overlap, which gives the same result (unit test against geo). |

Rejected: processing the enhancer's tiles largest-first. Its wall time was within noise (5.3
vs 5.7 s), so it was reverted.

### Anonymous vs file-backed memory

On macOS, `maximum resident set size` counts resident pages of the mmapped `.bin` sequences,
which are file-backed and can be reclaimed. `peak memory footprint` counts anonymous and dirty
memory only. constructedges is the extreme case: 1.6 GB RSS, of which 0.17 GB is footprint. The
rest is `ways.bin` (0.90 GB) and `way_nodes.bin` (0.70 GB) mapped and scanned. In build, ~2 GB of
the 2.9 GB RSS is mapped `.bin` files. In the tile stages (enhance … validate), footprint is
above RSS: it includes compressed and swapped dirty pages. It is made up of the graph reader's
tile cache (≤ 1 GB, `mjolnir.max_cache_size`) plus up to `concurrency` tile builders. A
`vmmap` of the hierarchy stage showed 0.9 GB of live `Malloc Large` (cached tiles and builders),
0.58 GB of freed but not yet returned `Malloc Large`, and 0.26 GB of clean mapped sequence
files.

### Planet projection

Scale factors from the Netherlands to the planet:

| Quantity | Factor |
|---|---|
| PBF size | ×60 |
| Directed edges | ×89 |
| Nodes | ×121 |
| Tile bytes | ×104 |

**Time.** CPU in the stages after parsing scales roughly with edges. 87 user-seconds × ~90 gives
~2.2 CPU-hours. Of that, about 80 s per Netherlands is in parallel stages: ~2 h of CPU, or
~5–10 min wall on 32 vCPUs. The rest runs serially:

- constructedges: a scan and sort of `way_nodes.bin`, ~110 GiB at planet.
- In build: `build_edge_shapes`, `reclassify_links`, `reclassify_ferry_connections` and
  `compute_ferry_speeds`, about 7–8 s of the Netherlands' 14 s of build CPU.

At ×90 these serial parts come to roughly 15–40 min. So the stages after parsing should take
well under an hour, and parsing stays the dominant cost.

**Memory, before these changes.** Three stages kept every tile they read:

- `hierarchy` and `shortcuts`, through a non-evicting `TileCache`. The hierarchy reads the
  whole local level.
- `restrictions`, through a reader that never trimmed.

At planet scale that is the full level-2 tile set in the heap, ~80–90 GB. On top come the
mapped `.bin` files and the tile builders. This, not file-backed pages, is what put the ×60
extrapolation of the earlier 3.44 GB figure near 200 GB.

**Memory, after.** Each stage from enhance to validate holds at most `max_cache_size` (1 GB)
of cached tiles, plus `concurrency` tile builders. Those builders scale with the largest tile,
not with the planet. Planet level-0/1 tiles are estimated at a few hundred MB as builders. With
32 threads, these stages should stay within ~5–15 GB of anonymous memory.

The parse, constructedges and build stages map their `.bin` files. Their RSS grows with the
planet (`way_nodes.bin` alone is ~110 GiB), but those pages are file-backed. The kernel evicts
them under pressure, at the cost of re-reads, and they do not need to fit in RAM.

128 GiB is plausible for the stages after parsing. The open items are listed below.

### Remaining risks

- **Anonymous memory of the build stage was not broken down.** It is 1.0 GB footprint on the
  Netherlands. If it is dominated by data that grows with the planet (`OSMData` maps, link
  reclassification state, per-thread inputs), ×60–90 gives 60–90 GB. That is the largest
  unverified term; the parse stages (other owner) carry the same question.
- **`validate` keeps every tweener bin in a `BTreeMap`** until all tiles are validated (C++
  does the same). This grows with the number of edges that cross tile bins.
- **Serial work in build.** `reclassify_links` mutates the edges it later reads, so it cannot
  be split by tile without changing results. It and the ferry passes stay sequential, as in C++.
- **md5 tile hashing** runs on every tile write: up to ~12% of a stage's samples (hierarchy), and
  every stage rewrites tiles. Only the last write per tile needs the hash. Skipping the
  others needs care, because the header checksum is copied between levels.
- **Only measured on the Netherlands and utrecht.** A large-region build (Germany, ~4 GB PBF)
  should confirm the per-stage footprint stays flat before the planet machine is sized.

## Known gaps and risks

- **`max_concurrent_reader_users`** is a per-reader curl pool in C++, where each worker has its
  own reader. The Rust service's shared reader therefore gets that value × concurrency transfer
  slots (see PARITY.md "Known deviations"), so the `valhalla_build_config` default of 1 no longer
  serializes the process's remote fetches. Prefetch has its own limit.

- **Edge-count parity is not verified** against the CLAUDE.md routes. Doing so needs a Great
  Britain or Germany+Czechia build, which did not fit the shared disk. Run
  `perf_requests actor` on such an extract with the London→Birmingham and Berlin→Prague requests.
- **Build memory at planet scale.** The stages after parsing are now bounded by the tile cache
  budget (see §5, "Planet projection"). The anonymous memory of the build and parse stages still
  has to be measured on a large-region build before trusting the 128 GiB machine size.
- **Build parallelism.** The PBF passes now overlap blob decoding and the tag transform (on the
  pool) with the serial consumer, which must stay in file order for `ways.bin`, `way_nodes.bin`
  and the first-come `UniqueNames` indices. Netherlands, 10 threads, shared host, medians of 3:

  | Change | Parse wall (to `parsenodes`) | Ways | Nodes | Peak footprint |
  |---|---|---|---|---|
  | Before | 74.1 s | 40.8 s | 22.0 s | 1937 MB |
  | Decode batch N+1 while consuming batch N (16-blob batches) | 61.0 s | 28.7 s | 18.6 s | 1290 MB |
  | Free consumed ways/nodes on the pool | 48.4 s | 23.6 s | 14.2 s | 1173 MB |
  | Share the transformed empty node tags | 50.2 s (noise) | 26.6 s | 11.3 s | 1268 MB |

  Full build: 115.3 s → 97.9 s wall, footprint unchanged (2.77 → 2.73 GB, the peak is now in a
  later stage). Intermediate `.bin` files and all 228 tiles are byte-identical. The consumer is
  now the bottleneck of the way pass: `process_way` is serial and interns names first-come in the
  middle of tag handling. Splitting it into a parallel record builder and a serial merge is the
  remaining step. Transforming the tagged way nodes on the pool per blob was tried and dropped:
  the extra pool wake-ups made the node pass slower.
- **Shared `Arc<GraphTile>` refcounts across service threads.** Mostly addressed by
  `TileCursor` (see "Shared tile refcounts in the service"). The rest is ~25% of cycles per
  request at 8 threads. A reader per actor removes it; the service uses one per actor for a tar
  extract, but a shared one for `tile_dir`, `tile_url` and `tile_store` (see "The HTTP request
  path"). Several paths still clone per
  call, because they return owning `TileEdge`s or run once per request: the multimodal searches,
  `TripLegBuilder`, loki's node `crawl`, and the `GraphReader` helpers that return `TileEdge`.
- **Release profile.** No LTO and 16 codegen units. `lto = "thin"` / `codegen-units = 1` were not
  tried, to keep build times and disk use of the shared machine down. They would likely recover
  more of the cross-crate inlining that `perf(baldr)` did by hand.
- **criterion 0.8 pulls `alloca`**, which compiles C through `cc` on unix. It is a
  dev-dependency only (`sif`, `thor` benches), so it never reaches a non-dev build. A
  `cargo tree` check for C crates must exclude dev edges (`-e normal,build`).
- **Timing noise.** Wall-clock figures were taken under heavy host load. Re-run the commands above
  on an idle machine before using them as absolute numbers.
