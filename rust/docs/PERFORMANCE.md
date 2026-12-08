# Rust port performance (PLAN.md §4.5)

C++ was not run. The comparison points are the figures in `CLAUDE.md` ("Performance at Planet
Scale" and "Edges touched per route").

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
  - `cargo bench -p sif --bench costing`
  - `cargo bench -p thor --bench primitives`
- Allocation gate: `cargo test -p sif --test zero_alloc`, which uses a counting global allocator.
- Request harness: `cargo build --release -p valhalla --example perf_requests`.
  - `perf_requests actor CONFIG REQUESTS.jsonl N` times each request through `valhalla::Actor`: a cold run, then N warm runs. For routes it also counts edges touched as the number of features of a deduplicated `/expansion` of the same request.
  - `perf_requests http HOST:PORT REQUESTS.jsonl THREADS SECONDS` is a keep-alive HTTP/1.1 load generator against `valhalla_service CONFIG CONCURRENCY`.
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

## 5. Tile build stages after parsing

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

- **Edge-count parity is not verified** against the CLAUDE.md routes. Doing so needs a Great
  Britain or Germany+Czechia build, which did not fit the shared disk. Run
  `perf_requests actor` on such an extract with the London→Birmingham and Berlin→Prague requests.
- **Build memory at planet scale.** The stages after parsing are now bounded by the tile cache
  budget (see §5, "Planet projection"). The anonymous memory of the build and parse stages still
  has to be measured on a large-region build before trusting the 128 GiB machine size.
- **Build parallelism.** Way and node parsing (~45% of build time) run essentially single
  threaded, as in C++.
- **Shared `Arc<GraphTile>` refcounts across service threads.** C++ workers each own a
  `GraphReader`, so their `shared_ptr` counts are per thread. The Rust service shares one reader,
  so every `get_graph_tile` that is not reused bumps a refcount shared by all threads.
  `perf(thor)` removes the most frequent one, in `expand`. The transition-tile lookups, Dijkstra,
  CostMatrix and the unidirectional searches still go through the cache on every expansion. A
  borrowed tile accessor (or per-thread tile handles) would remove the rest.
- **Release profile.** No LTO and 16 codegen units. `lto = "thin"` / `codegen-units = 1` were not
  tried, to keep build times and disk use of the shared machine down. They would likely recover
  more of the cross-crate inlining that `perf(baldr)` did by hand.
- **criterion 0.8 pulls `alloca`**, which compiles C through `cc` on unix. It is a
  dev-dependency only (`sif`, `thor` benches), so it never reaches a non-dev build. A
  `cargo tree` check for C crates must exclude dev edges (`-e normal,build`).
- **Timing noise.** Wall-clock figures were taken under heavy host load. Re-run the commands above
  on an idle machine before using them as absolute numbers.
