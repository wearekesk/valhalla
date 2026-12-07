---

## Valhalla Rust Port — Proposed Crate Structure

### Overview

The C++ codebase has 10 Norse-mythology-themed modules, a frozen binary tile format with ~1 billion `DirectedEdge`s stored as bit-packed structs, and a pipeline: **OSM PBF → Lua tag parsing → graph build → routing → maneuvers → serialization**. Any Rust port must preserve the exact binary tile layout.

### Top-Level Crate Layout

```
valhalla-rust/
├── Cargo.toml                  # Workspace
├── crates/
│   ├── midgard/                # Geometry primitives (foundation)
│   ├── baldr/                  # Graph data structures, tile format
│   ├── sif/                    # Costing models (hot path)
│   ├── mjolnir/                # Tile builder (PBF → tiles)
│   ├── loki/                   # Location correlation
│   ├── thor/                   # Pathfinding algorithms
│   ├── meili/                  # Map matching (HMM/Viterbi)
│   ├── odin/                   # Maneuver narratives
│   ├── tyr/                    # API layer, serialization
│   ├── skadi/                  # Elevation (DEM) access
│   ├── valhalla/               # Re-export crate + CLI
│   └── proto/                  # Protobuf definitions
├── lua/                        # Vendored Lua scripts (graph.lua, etc.)
├── locales/                    # Translations (pot/po/json)
└── tests/
    └── gurka/                  # Integration tests (ASCII map → full pipeline)
```

### Per-Crate Breakdown

#### `midgard` — Geometry Primitives (Foundation)

**What port:** Core types used by every other crate.

| C++ Header | Rust Module | Notes |
|---|---|---|
| `point2.h` | `geometry::point2<f32/f64>` | `PointXY` — cartesian 2D point, inherits `std::pair` |
| `pointll.h` | `geometry::point_ll` | `GeoPoint<double>` — lat/lng, spherical geometry, 7-digit precision encoding |
| `vector2.h` | `geometry::vector2` | 2D vector operations |
| `polyline2.h` | `geometry::polyline` | Polyline6 encoding (6-digit precision — critical, not 5) |
| `sequence.h` | `collections::sequence<T>` | Contiguous memory sequence wrapper (like a slab) |
| `util.h` / `util_core.h` | `util` | `equal()`, `clamp()`, constants, `kRadPerDeg` |
| `distanceapproximator.h` | `distance::approx` | Approximate distance squared for A* heuristic |
| `encoded.h` | `encoding` | Base-N encoding utilities |
| `aabb2.h`, `obb2.h` | `geometry::bounding_*` | Axis-aligned / oriented bounding boxes |
| `tiles.h`, `point_tile_index.h` | `tiling` | Tile index math from lat/lng |
| `constants.h` | `constants` | `kRadPerDeg`, `kDegPerRad`, etc. |
| `ellipse.h` | `geometry::ellipse` | Ellipse math |
| `gridded_data.h` | `data::gridded` | Gridded lookup tables |
| `logging.h` | `logging` | `LOG_DEBUG`/`LOG_TRACE` macros → `tracing` |

**Key Rust decisions:**
- Use `bytemuck`/`zerocopy` for any bit-packed conversions
- `serde` for serializable types
- `geo-types` for polygon/line operations (or roll custom if performance demands it)
- `f64` for geo coordinates (matches C++ `GeoPoint<double>`), `f32` for cartesian

#### `baldr` — Graph Data Structures & Tile Format

**What port:** The most critical crate — must produce byte-identical tiles.

| C++ Header | Rust Module | Notes |
|---|---|---|
| `graphconstants.h` | `constants` | All enums: `RoadClass`, `Use`, `TaggedValue`, `NodeType`, `Language`, `AccessRestriction`, `TransitType`, etc. |
| `graphid.h` | `graph_id` | 64-bit packed: 3-bit level + 22-bit tile index + 21-bit local ID |
| `directededge.h` | `directed_edge` | **~1 billion instances, bit-packed.** 21 fields as bitfields in a 128-bit struct |
| `nodeinfo.h` | `node_info` | Intersection data, edge index/count |
| `edgeinfo.h` | `edge_info` | Shared by forward/reverse edge pair, polyline, street names |
| `graphtile.h` | `graph_tile` | Container for tile data, memory mapping, speed resolution |
| `graphtileheader.h` | `tile_header` | Binary header with checksum (build_id + per_tile_hash) |
| `graphreader.h` | `reader` | Tile cache (~1 GB), tar extraction, memory-mapped reading |
| `graphmemory.h` | `memory` | Tile memory management |
| `graphtileptr.h` | `tile_ptr` | Arc-based tile pointer |
| `streetname*.h` | `street_names` | Street name resolution by language |
| `turn.h`, `nodetransition.h` | `turn` | Turn types, node transitions |
| `sign.h`, `signinfo.h` | `sign` | Maneuver sign data |
| `admin.h`, `admininfo.h` | `admin` | Admin boundary data |
| `datetime.h`, `time_info.h`, `timedomain.h` | `time` | Timezone handling, time domains for conditional access |
| `accessrestriction.h`, `complexrestriction.h` | `restrictions` | Turn restrictions, OSM-based access rules |
| `laneconnectivity.h` | `lane_connectivity` | Lane connectivity hints |
| `transit*.h` | `transit` | `TransitDeparture`, `TransitRoute`, `TransitSchedule`, `TransitStop` |
| `traffictile.h` | `traffic` | Live traffic overlay tile format |
| `predictedspeeds.h` | `predicted_speeds` | Predicted/historical speed profiles |
| `connectivity_map.h` | `connectivity` | Graph connectivity helpers |
| `double_bucket_queue.h` | `queue` | Double bucket queue for Dijkstra/A* |
| `edgetracker.h` | `edge_tracker` | Edge tracking during search |
| `tilegetter.h`, `curl_tilegetter.h` | `tile_source` | Tile fetching (local files, HTTP) |
| `compression_utils.h` | `compression` | LZ4/zstd tile compression |
| `merge.h` | `merge` | Tile merging utilities |
| `openlr.h` | `open_lr` | Open Location Reference |
| `landmark.h` | `landmark` | Landmark data |
| `verbal_text_formatter*.h` | `text_formatter` | (Mostly in Odin — these are helpers) |
| `json.h`, `rapidjson*.h` | — | **Drop rapidjson.** Use `serde_json` |

**Critical Rust decisions:**
- `DirectedEdge` must be layout-identical to C++. Use `#[repr(C)]` with manual bitfields or `bytemuck::Pod`. **Every bit must match.** The 4 spare bits in `DirectedEdge` and 1 in `NodeInfo` are the only room for growth.
- `GraphTile` uses a flat memory arena (all pointers into one `GraphMemory` blob). Port as `MmapArena` or `bytes::Bytes` for zero-copy.
- Tile cache: `DashMap` or `sharded_slab` for concurrent access, LRU eviction (~1 GB budget).
- `GraphId`: a newtype `u64` with bitfield accessors.

```rust
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DirectedEdge {
    // Bit-packed fields matching C++ exactly
    // 128 bytes total
}
```

#### `sif` — Costing Models (Hot Path)

**What port:** `EdgeCost()`, `TransitionCost()`, `Allowed()` — called millions of times per route.

| C++ Header | Rust Module | Notes |
|---|---|---|
| `dynamiccost.h` | `dynamic_cost` | Core costing interface. `Allowed()`, `EdgeCost()`, `TransitionCost()`, `Restricted()`, `EvaluateRestrictions()` |
| `costfactory.h` | `cost_factory` | Factory for creating costing instances from JSON |
| `edgelabel.h` | `edge_label` | Search state: predecessor, cost, sort cost, mode, restrictions |
| `costconstants.h` | `constants` | `kSpeedFactor` [253 entries], `kDensityFactor`, costing weights |
| `autocost.h` | `auto_costing` | Auto/motorcar costing |
| `bicyclecost.h` | `bicycle_costing` | Bicycle costing |
| `pedestriancost.h` | `pedestrian_costing` | Walking costing |
| `truckcost.h` | `truck_costing` | Truck costing (height/width/weight/axle limits) |
| `transitcost.h` | `transit_costing` | Public transit costing |
| `motorcyclecost.h` | `motorcycle_costing` | Motorcycle costing |
| `motorscootercost.h` | `motor_scooter_costing` | Motor scooter costing |
| `nocost.h` | `no_cost` | Disabled edges |
| `recost.h` | `recost` | Re-costing (updating costs after graph changes) |
| `hierarchylimits.h` | `hierarchy_limits` | Hierarchy level constraints |
| `osrm_car_duration.h` | `osrm_compat` | OSRM-compatible duration costing |
| `linear_cost_factors.h` | `linear_costs` | Linear cost factors |

**Key Rust decisions:**
- Trait-based costing: `trait CostModel { fn allowed(&self, ...) -> bool; fn edge_cost(&self, ...) -> Cost; fn transition_cost(&self, ...) -> Cost; }`
- `DynamicCost` uses virtual dispatch through `CostModel` trait objects — consider `enum CostingKind` with match for zero-cost dispatch since the costing type is known at graph traversal time.
- `EdgeCost`/`TransitionCost` must be `#[inline]` or monomorphized. This is the hottest path — microbenchmark everything.
- `EdgeLabel` mirrors `DirectedEdge` in memory intensity during search — use cache-conscious layout.

#### `mjolnir` — Tile Builder

**What port:** OSM PBF → binary tiles. Data tools path.

| C++ Header | Rust Module | Notes |
|---|---|---|
| `pbfgraphparser.h` | `parser` | **5400+ lines.** Three-pass OSM PBF parser (ways → relations → nodes) |
| `graphbuilder.h` | `builder` | Ways split at intersections → DirectedEdge + NodeInfo |
| `graphenhancer.h` | `enhancer` | Post-parse graph enhancement |
| `graphfilter.h` | `filter` | Filter out pedestrian/cycle/etc. edges |
| `hierarchybuilder.h` | `hierarchy` | Build 3-level hierarchy |
| `shortcutbuilder.h` | `shortcut` | Contract graph for shortcuts |
| `elevationbuilder.h` | `elevation` | DEM elevation assignment |
| `restrictionbuilder.h`, `complexrestrictionbuilder.h` | `restriction_builder` | Turn restriction processing |
| `graphvalidator.h` | `validator` | Graph integrity checks |
| `graphtilebuilder.h` | `tile_builder` | Tile serialization |
| `directededgebuilder.h` | `edge_builder` | DirectedEdge construction |
| `edgeinfobuilder.h` | `edge_info_builder` | EdgeInfo construction |
| `node_expander.h` | `node_expander` | Node expansion during parsing |
| `linkclassification.h` | `link_classification` | OSM link/segment classification |
| `osmway.h`, `osmnode.h` | `osm_types` | OSM data structures |
| `osmdata.h` | `osm_data` | OSM data container |
| `osmrestriction.h` | `osm_restriction` | OSM turn restrictions |
| `osmaccess.h`, `osmaccessrestriction.h` | `osm_access` | OSM access tag parsing |
| `osmlinguistic.h`, `osmnode linguistic.h` | `osm_linguistic` | Multilingual OSM names |
| `adminbuilder.h`, `admin.h`, `adminconstants.h` | `admin_builder` | Admin boundary building |
| `areabuilder.h` | `area_builder` | Area (polygon) features |
| `landmarks.h` | `landmarks` | Landmark extraction |
| `transitbuilder.h`, `ingest_transit.h`, `convert_transit.h` | `transit_builder` | Transit data ingestion |
| `bssbuilder.h` | `bss_builder` | Bike-share station building |
| `ferry_connections.h` | `ferry` | Ferry connection detection |
| `hilbert.h` | `hilbert` | Hilbert curve spatial indexing |
| `way_edges_processor.h` | `way_edges` | Way edge processing |
| `uniquenames.h` | `unique_names` | Edge name uniqueness |
| `countryaccess.h` | `country_access` | Country-specific access rules |
| `timeparsing.h` | `time_parse` | OSM time string parsing |
| `servicedays.h` | `service_days` | Service day parsing for transit |
| `validatetransit.h` | `transit_validate` | Transit data validation |
| `dataquality.h` | `data_quality` | Build quality counters |
| `luatagtransform.h` | `lua_transform` | Lua tag transformation binding |
| `add_predicted_speeds.h` | `predicted_speeds` | Live traffic integration |
| `util.h` | `util` | `build_tile_set()`, `BuildStage`, stats, `log_stage()` |
| `sqlite3.h` | — | SQLite bindings (admin/timezone DBs) |

**Key Rust decisions:**
- OSM PBF parser: Use the `pbf` crate or `flatbuffers`/`prost` for Protobuf parsing. OSM PBF is a simple Protobuf format.
- Lua binding: Use `mlua` crate to embed Lua for `graph.lua` tag transformation.
- Parallel tile building: `rayon` for parallel tile construction (tiles are independent).
- Intermediate `.bin` files: Use `memmap2` + custom binary format matching C++ layout.
- The three-pass parser (ways → relations → nodes) maps naturally to an iterator-based pipeline.

#### `loki` — Location Correlation

**What port:** lat/lng → graph edges.

| C++ Header | Rust Module |
|---|---|
| `search.h` | `search` | Bin search → projection → filtering → reachability |
| `node_search.h` | `node_search` | Node-level search |
| `polygon_search.h` | `polygon_search` | Bounding box / polygon queries |
| `reach.h` | `reach` | Graph reachability checks |
| `tiles.h` | `tiles` | Tile queries for locations |
| `worker.h` | `worker` | Worker orchestration |
| `linear_cost_factors.h` (in loki/) | `cost_factors` | Linear cost factor application |

**Key Rust decisions:**
- 5×5 spatial bin index per tile → use `DashMap<GraphId, BinIndex>` or embed bins directly in `GraphTile`.
- Point projection onto edges → use `midgard::geometry` for closest-point-on-polyline.

#### `thor` — Pathfinding Algorithms

**What port:** A* variants, matrices, isochrones.

| C++ Header | Rust Module |
|---|---|
| `bidirectional_astar.h` | `bidir_astar` | Primary routing algorithm |
| `unidirectional_astar.h` | `uni_astar` | Time-dependent routing |
| `timedep_forward/reverse` | `timedep_*` | Time-dependent search |
| `multimodal_astar.h` | `multimodal` | Multimodal routing |
| `multimodal_transit.h` | `multimodal_transit` | Transit integration |
| `dijkstras.h` | `dijkstra` | Fallback Dijkstra |
| `pathalgorithm.h` | `algorithms` | Algorithm selection, `RouteAction` |
| `pathinfo.h`, `edgestatus.h` | `path_info` | Path construction |
| `costmatrix.h`, `timedistancematrix.h` | `matrix` | Time/distance matrices |
| `isochrone.h` | `isochrone` | Reachability polygons |
| `alternates.h` | `alternates` | Alternate route finding |
| `triplegbuilder.h` | `trip_builder` | Trip leg construction |
| `map_matcher.h` | `map_matcher_thor` | Map matching path construction |
| `route_matcher.h` | `route_matcher` | Route matching |
| `optimizer.h` | `optimizer` | TSP optimization |
| `centroid.h` | `centroid` | Centroid calculation |
| `astarheuristic.h` | `heuristic` | A* heuristic (distance approximation) |
| `worker.h` | `worker` | Worker orchestration |

**Key Rust decisions:**
- `EdgeLabel` is pushed/popped from the search frontier thousands of times — use a `Vec`-backed priority queue (`binary-heap` or `rustc_data_structures::min_heap`) rather than `BinaryHeap` (allocations).
- Bidirectional search: need to share search state between forward and backward searches — use `Rc<RefCell<>>` or `Arc<Mutex<>>` for the shared path intersection logic.
- `RouteAction` → enum dispatch to the right algorithm.

#### `meili` — Map Matching

| C++ Header | Rust Module |
|---|---|
| `map_matcher.h` | `matcher` | HMM-based map matching |
| `viterbi_search.h` | `viterbi` | Viterbi algorithm for HMM decoding |
| `candidate_search.h` | `candidates` | Candidate edge generation |
| `topk_search.h` | `topk` | Top-K candidate search |
| `grid_range_query.h`, `grid_traversal.h` | `grid` | Spatial grid for candidate lookup |
| `transition_cost_model.h` | `transition_model` | State transition costs |
| `emission_cost_model.h` | `emission_model` | Emission probabilities |
| `state.h`, `stateid.h` | `state` | HMM state representation |
| `measurement.h` | `measurement` | GPS measurement type |
| `match_result.h` | `result` | Match output |
| `routing.h` | `routing` | Route construction |
| `priority_queue.h` | `prio_queue` | Priority queue (same as thor) |
| `config.h` | `config` | Map matching config |
| `geometry_helpers.h` | `geometry` | Geometry utilities |
| `map_matcher_factory.h` | `factory` | Factory for matcher instances |

**Key Rust decisions:**
- Viterbi is essentially dynamic programming over a lattice — `Vec`-based DP table, no recursion needed.

#### `odin` — Maneuver Generation & Narratives

| C++ Header | Rust Module |
|---|---|
| `maneuversbuilder.h` | `maneuvers` | Turn-by-turn maneuver generation |
| `narrativebuilder.h`, `narrative_builder_factory.h` | `narrative` | Route narrative generation |
| `directionsbuilder.h` | `directions` | Direction instructions |
| `maneuver.h` | `maneuver` | Maneuver type/structure |
| `sign.h`, `signs.h` | `signs` | Directional signs |
| `transitrouteinfo.h` | `transit_info` | Transit route display info |
| `util.h` | `util` | Maneuver utilities |
| `worker.h` | `worker` | Worker orchestration |

**Key Rust decisions:**
- Locale-driven narratives: embed the `locales/*.json` as `include_str!()` or use `rust-i18n`. The `msgctxt` → JSON path mapping in the C++ gettext files becomes direct JSON key lookups.

#### `tyr` — API Layer & Serialization

| C++ Header | Rust Module |
|---|---|
| `actor.h` | `actor` | Request/response orchestration |
| `serializers.h`, `serializer_constants.h` | `serializers` | JSON/GPX/Protobuf output |
| `valhalla_service.cc` | `service` | HTTP server (actix-web or hyper) |
| `worker.cc` | `worker` | Request parsing, option handling |
| `proto_conversions.cc` | `proto` | Protobuf ↔ JSON conversions |
| `config.cc` | `config` | Configuration loading |
| `exceptions.cc` | `errors` | Error handling with error codes |

**Key Rust decisions:**
- Protobuf: `prost` + `tonic` (modern Rust gRPC stack) or `protobuf` crate for Valhalla's non-gRPC Protobuf.
- HTTP: `axum` or `actix-web` for the service layer.
- JSON: `serde_json` for request/response parsing. Replace the entire rapidjson dependency.
- Error types: `thiserror` + `anyhow`.

#### `skadi` — Elevation

| C++ Header | Rust Module |
|---|---|
| `sample.h` | `samples` | DEM elevation sampling |
| `util.h` | `util` | Elevation utilities |

**Key Rust decisions:**
- GeoTIFF/DEM reading: `geotiff` crate or raw GeoTIFF parsing.

### Dependencies

```toml
# Core (shared)
bytemuck = { version = "1", features = ["extern_crate_std"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
prost = "0.13"
bytes = "1"
memmap2 = "0.9"
tracing = "0.1"
thiserror = "2"
ahash = "0.8"            # Fast hash for GraphId, hot-path maps
fxhash = "0.2"           # Alternative for inner loops

# Tile builder (data path)
rayon = "1"              # Parallel tile construction
mlua = { version = "0.9", features = ["lua54"] }  # Lua tag transforms
pbf = "*"                # OSM PBF parsing
flate2 = "1"             # LZ4/decompression

# Routing (compute path)
binary-heap = "*"        # Or custom Vec-based priority queue
geo-types = "0.7"
geographiclib-rs = "0.2" # Haversine, Vincenty calculations

# Service layer
axum = "0.8"             # HTTP server
tokio = "1"              # Async runtime
tonic = "0.12"           # gRPC if needed

# Tile storage
tar = "0.4"              # Tar extract extraction

# Elevation
geotiff = "0.14"         # DEM tile reading
```

### Build System

Replace CMake with Cargo workspace + optional `justfile` for common commands:

```
just build          # cargo build --release
just test           # cargo test
just gurka-test     # cargo test --test gurka_access (integration tests)
just fmt            # cargo fmt + cargo clippy
just lint           # just + spellcheck
```

### Phased Port Strategy

| Phase | Crate(s) | Risk | Parallelism |
|-------|----------|------|-------------|
| **1** | `midgard` | Low — pure math/geometry, well-tested | Can start day 1 |
| **2** | `baldr` | **High** — must produce byte-identical tiles | Critical path |
| **3** | `sif` | Medium — hot path, microbenchmarking needed | After `baldr` |
| **4** | `loki` → `thor` → `odin` → `tyr` | Medium — integration with ported graph | In parallel after 2-3 |
| **5** | `mjolnir` | High — 5400-line parser, Lua dependency | After `baldr` + `sif` |
| **6** | `meili` | Low-medium — algorithm-heavy | After `thor` |
| **7** | `skadi` | Low — simple DEM reading | Any time |

### Key Risks

1. **Binary tile compatibility** — `DirectedEdge` is 128 bytes with hand-tuned bitfields. One wrong field order breaks every existing tileset (~205k planet tiles, ~7-hour rebuilds). Port must include a **bit-for-bit verification test** comparing C++ and Rust tile dumps.

2. **Planet-scale performance** — ~1 billion edges, ~500k edges touched per route. `Vec`-backed priority queues, `ahash` maps, and avoiding allocations in `EdgeCost`/`Allowed` are non-negotiable.

3. **Lua tag transformation** — `graph.lua` is a complex Lua script mapping OSM tags to C++ structs. The `mlua` crate works but adds FFI overhead. Consider compiling it with `mlua`'s embedded Lua.

4. **Protobuf serialization** — Valhalla's JSON API is its most-used surface. The `tyr` serialization layer needs careful porting to maintain API compatibility.

5. **Locale/embedded translations** — The CMake `bin2header` approach for embedding locale JSONs has a Cargo equivalent: `include_str!()` with build-time generation.

### Suggested `Cargo.toml` Workspace

```toml
# Root Cargo.toml
[workspace]
resolver = "2"
members = [
    "crates/midgard",
    "crates/baldr",
    "crates/sif",
    "crates/mjolnir",
    "crates/loki",
    "crates/thor",
    "crates/meili",
    "crates/odin",
    "crates/tyr",
    "crates/skadi",
    "crates/valhalla",
    "crates/proto",
]

[workspace.dependencies]
bytemuck = { version = "1.19", features = ["extern_crate_std"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
prost = "0.13"
bytes = "1.7"
tracing = "0.1"
thiserror = "2.0"
ahash = "0.8"

[workspace.lints.clippy]
all = { level = "warn" }
pedantic = { level = "warn" }
perf = { level = "warn" }
correctness = { level = "deny" }
```
