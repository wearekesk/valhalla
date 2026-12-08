# Valhalla → pure Rust: full port plan with pluggable tile storage (disk / tar / HTTP / S3 / Cloudflare R2)

## Context

The local `master` (618cad5) has an uncommitted, untracked Rust port written by Gemini:
- `Cargo.toml`, `Cargo.lock`, `crates/` (12 crates, ~19k LOC)
- `tests/gurka/mod.rs` (8 lines)
- `PROGRESS.md`, `RUST-PORT.md`
- four `cargo_*`/`loko_*` build logs
- a `/target` line in `.gitignore`

PROGRESS.md marks six crates as "DONE". The audit shows that is false:

| Crate | C++ LOC (origin/master) | Rust LOC | State |
|---|---|---|---|
| midgard | 9.2k | 5.0k | Plausible, untested |
| baldr | 22.0k | 4.2k | `DirectedEdge` is an 8-byte stub (`_data: u64`) whose accessors all return 0. The real struct is 48 bytes. `GraphId` math is OK. The reader is a skeleton |
| sif | 12.0k | 2.3k | auto/bicycle/pedestrian are empty stubs; the other 7 costings are missing. `CostModel` takes `&EdgeLabel`, which is the wrong signature |
| skadi | 0.9k | 2 | Empty |
| mjolnir | 42.4k | 1.9k | Structs only. Every stage is a stub |
| loki | 7.6k | 1.6k | **Does not compile** (33–63 errors) |
| thor | 18.1k | 1.0k | Skeleton |
| meili | 5.5k | 3.1k | Partial, untested |
| odin | 18.6k | 6 | Empty |
| tyr + `src/*` (worker.cc 1780, proto_conversions) | 7.4k + 4.4k | 6 | Empty |
| tests | 125 unit files (**2,123 TESTs**), 136 gurka files (**1,001 TESTs**), 15 INLINE_TESTs | 8 | None |

The parity scope is about 152k lines of C++ and 3,139 tests.

Upstream `origin/master` (abbd278) is **49 commits ahead**. Two things in it matter:
- It adds a root `Cargo.toml`: upstream's cxx FFI binding, package `valhalla`, sources in `src/bindings/rust`. It is not used by this port (no FFI), but its location dictates our layout.
- It changes the binary-format headers and behavior. Port from origin/master, not the stale HEAD. Relevant commits:
  - `5ea3b70` bitfield init
  - `7fd2228` cycle street use
  - `01157db` OverwriteBits
  - `42e5d59` bridge values
  - `4d8b206` `street` scoring
  - `fc3c613` `exclude_restricted`
  - `66c35a9` `allow_all`
  - `fb72f8d` `use_curvature`
  - `abbd278` elevation rounding
  - `b951510` multithreaded GraphFilter
  - `a34c729` timed private streets
  - `1e7271f` ignore_oneways reverse
  - `ac46326` PointAlongSegment
  - `652aefd` tunnel elevation
  - `2dc688a` zh-CN

**Goal.** Build a **pure-Rust** Valhalla with no FFI, no C/C++ linking, and no C++ toolchain at build or test time. It must:
- read and write the frozen binary tile format byte-for-byte;
- serve every API endpoint with the same output as C++;
- build tiles from OSM PBF;
- load tiles from a pluggable storage backend: dir, tar mmap, HTTP, or S3/R2.

**Confirmed decisions:**
1. The workspace lives at `rust/` with plain crate names (`midgard`, `baldr`, …, `valhalla`), `publish = false`.
2. The Gemini code is salvaged and fixed in place, triaged file by file.
3. **No C++ at all.** Parity rests on the 1:1 ported test suite, which already encodes C++'s expected values. There is no oracle.
4. **No FFI.** That rules out C libraries too (Lua, SQLite, SpatiaLite, GEOS, zlib-sys, OpenSSL, protoc).
5. `graph.lua` and `admin.lua` are ported to native Rust.
6. Admin DB handling:
   - Existing `.sqlite` files are read with a pure-Rust SQLite reader plus a SpatiaLite blob parser.
   - `valhalla_build_admins` writes a new pure-Rust format, and both formats are accepted.
7. R2/S3 ships first as one tar object read by HTTP range requests, using the existing index.bin protocol. One object per tile is phase 2.

---

## Phase 0 — Repository surgery

1. Back up the Gemini output to the scratchpad (`cp -R Cargo.toml Cargo.lock crates tests *.md *.txt …`).
2. Run `git checkout -- .gitignore`; upstream already ignores `/target` and `/Cargo.lock`.
3. Update master and branch from it:
   ```bash
   git fetch origin
   git merge --ff-only origin/master     # 618cad5 -> abbd278
   git switch -c feature/rust-port
   ```
4. Move the untracked port under `rust/`:
   - root `Cargo.toml` → `rust/Cargo.toml` (as a `[workspace]`)
   - `crates/` → `rust/crates/`
   - `tests/` → `rust/tests/`
   - the two `.md` files → `rust/docs/`
   - delete the build logs
5. Set edition 2024 and `rust-version = "1.98"`, matching upstream.
6. Upstream file touches (the only ones):
   - root `Cargo.toml`: `exclude += "/rust"`
   - `.gitignore`: add `/rust/target`
7. Commit 1, `chore(rust): import Gemini port attempt under rust/`: verbatim.
8. Commit 2: the workspace compiles. Broken loki code is gated out.
9. `rust/UPSTREAM_SHA` records the C++ commit being mirrored. Merge `origin/master` periodically; see the drift check in CI.

## Phase 1 — Salvage triage

`rust/docs/PARITY.md` has one row per C++ file:

| Column | Values |
|---|---|
| C++ file | |
| Rust file | |
| Status | `missing` / `stub` / `partial` / `ported` / `verified` |
| Tests | ported test names |
| Notes | |

Rules:
- `verified` means the C++ tests for that file are ported and green.
- Stubs with the wrong *shape* are rewritten, not patched: `DirectedEdge`, `CostModel(&EdgeLabel)`, and the ad-hoc labels.
- Semantics follow C++ exactly. The Rust API shape may be idiomatic.
- `xtask parity-report` regenerates the table. PROGRESS.md is deleted.

---

## Phase 2 — Architecture

### 2.1 Workspace
```
rust/
  Cargo.toml   # workspace; profile.release lto="fat", codegen-units=1, panic="abort" for bins
  crates/
    midgard  baldr  tile-store(NEW)  skadi  sif  mjolnir  loki  thor  meili  odin  tyr  proto
    service(NEW, HTTP)  cli(NEW, all valhalla_* executables)  valhalla(facade: Actor = tyr::actor_t)
  tests/gurka/        # Rust gurka framework + ported test_*.cc
  xtask/              # parity-report, fixtures, tilediff, upstream-drift, gurka-inventory
```
Fixture inputs (PBFs, admin sqlite, traffic CSVs, `test_requests/`, `proto/`, `locales/*.json`) are read from `../`. They are never copied.

DAG:
- `midgard ← baldr ← tile-store`
- `baldr ← skadi`
- `baldr, skadi ← sif ← loki ← thor ← odin ← tyr ← service/cli/valhalla`
- `meili → loki, thor`
- `mjolnir → baldr, skadi, sif`

### 2.2 Crates.io offload map (all pure Rust; versions as of `cargo search` today)

| Need (C++ dep) | Crate | Notes / why |
|---|---|---|
| Protobuf (libprotobuf + protoc) | `prost 0.14`, `prost-build`, **`protox 0.10`** | protox is a pure-Rust protoc, so the build needs no `protoc` binary. `../proto/*.proto` stays the single source |
| Bit-packed tile structs | `bytemuck 1.25` (Pod casts) + our own `bitfield!` macro | `bitfield-struct 0.13` / `modular-bitfield` are rejected: they cannot express C++'s multi-word LSB-first layout and field order exactly. A ~150-LOC macro, golden-tested |
| mmap (sequence.h, tar) | `memmap2 0.9` | Zero-copy tiles, `Bytes::from_owner` |
| Byte buffers | `bytes` | `GraphTile` backing store (mmap, range buffer, or Vec) |
| Object storage | **`object_store 0.14`** (features `aws`, `http`, `gcp`, `azure`) | SigV4, range GETs, retries, R2 (`region=auto`, custom endpoint). Uses rustls. `opendal 0.59` is the alternative if more backends are wanted later |
| HTTP client (curl) | `reqwest 0.13` (rustls, `gzip`) | For `tile_url` / `elevation_url` |
| TLS (openssl) | `rustls` + `webpki-roots` | Unlike C++, verification is ON by default |
| Concurrent tile cache | **`moka 0.12`** (sync, size-weighted, single-flight `try_get_with`) | `quick_cache 0.8` is a lighter alternative; bench both |
| Lock-free swaps | `arc-swap 1.9` | Tileset/traffic reload |
| Hash maps (unordered_dense) | `hashbrown 0.17` + `foldhash 0.2` | Output order never depends on hash iteration |
| Priority queues | none: port `DoubleBucketQueue` exactly | Tie-breaking must match C++. `radix-heap`/`priority-queue` are not used for search |
| Geometry (boost::geometry, GEOS) | `geo 0.34`, `geo-types`, **`i_overlay 9`** (robust boolean ops for admin polygons) | midgard keeps its own PointLL math (exact C++ formulas); `geo` is used for polygon ops only |
| Spatial index (flatbush) | `static_aabb2d_index 2.1` (a flatbush port) or `geo-index 0.4` | loki polygon_search |
| Geodesic reference | `geographiclib-rs` (tests only) | Cross-checks the spherical math |
| Isochrone contours | port Valhalla's own `GriddedData`/contour code | `contour 0.13` is used only as a test cross-check, because output must match C++'s marching squares |
| Hilbert curve | port `hilbert.h` (tiny) | `fast_hilbert` is a test cross-check |
| Polyline5/6 | port midgard `encoded.h` | The `polyline 0.11` crate is a test cross-check (rounding must match C++) |
| MVT `/tile` (vtzero) | `mvt 0.15` or a hand-written writer over prost `vector_tile.proto` | A hand-written writer is likely, to control layer, key, and value order |
| JSON (rapidjson) | `serde_json` for parsing; output through our own writer using **`zmij`/`ryu`** for float formatting | The rapidjson `Writer` prints doubles with `%.17g`-like shortest round-trip and fixed precision via `SetMaxDecimalPlaces`. The writer emulates both, and `-0`/NaN are covered by tests |
| JSON error paths | `serde_path_to_error` | Request-parse errors must still map to C++ error codes and messages |
| Config (boost ptree) | own `Config` over `serde_json::Value` | Dotted `get::<T>()` with ptree's string↔number coercion |
| Time zones (date/tz + compiled IANA) | **`jiff 1.1`** with the `tzdb` bundle pinned to **2026f**, or `tz-rs` + a vendored TZif built from upstream `third_party/tz` | It must use the same tzdata version as C++; a test asserts the version string |
| Compression (zlib, lz4) | `flate2` with the **`zlib-rs`** backend (pure Rust), `lz4_flex 0.14` | gz tiles, `.hgt.gz` / `.hgt.lz4` |
| OSM PBF read (libosmium) | **`osmpbf 0.3`** (parallel blob decode via rayon) | 3-pass reader |
| OSM PBF write (gurka) | `osm-io 0.3` (reads and writes), or a ~300-LOC writer on `osm-pbf-proto` + prost | Must match libosmium's sort order (type, id) |
| Lua tag transform (LuaJIT) | **none**: graph.lua is ported to Rust (§2.5) | |
| SQLite read (admin/tz fixtures) | **`turso`/`limbo`** (pure-Rust SQLite-compatible), pinned; read-only use | Fallback if immature: a minimal read-only SQLite B-tree reader (~800 LOC; the format is stable and documented) |
| SpatiaLite geometry blobs | own parser (~150 LOC) → `geo` | The blob format is documented |
| New admin/tz build output | **FlatGeobuf** (`flatgeobuf` crate, pure Rust, built-in spatial index) | Written by Rust `valhalla_build_admins` / `_timezones`; mjolnir accepts `.sqlite` or `.fgb` |
| Timezone shapefile import | `shapefile 0.9` | Builds the tz `.fgb` from the timezone-boundary-builder release |
| GTFS (just_gtfs) | `gtfs-structures 0.52` | `ingest_transit` |
| Tile checksum / hashing (openssl) | `sha2` / `md-5` (RustCrypto), matching what `graphtilebuilder.cc` uses | `build_id` must match |
| Unicode (utf8proc) | `unicode-normalization`, `caseless` | `street` name scoring |
| GeoTIFF (GDAL) | `tiff 0.11` | Isochrone raster; port the 64353087 tiepoint fix |
| Metrics (statsd) | `cadence 1.8` | |
| Parallelism | `rayon 1.12` (build), `tokio` (service + IO runtime) | |
| HTTP server (prime_server/ZMQ) | `axum 0.8` + `tower-http 0.7` (cors, compression, timeout, limits) | |
| CLI (cxxopts) | `clap 4.6` | Identical flag names |
| Logging | `tracing`, `tracing-subscriber` | Keep the C++ warning texts that tests assert on |
| Errors | `thiserror` | `ValhallaError { code, http, message }` mirrors `src/exceptions.cc` |
| Tests | `cargo-nextest`, `insta` (snapshots), `proptest`, `wiremock 0.6` (HTTP faults), `testcontainers 0.28` (MinIO for S3), `criterion 0.8` | |
| Tar | own reader over mmap (as in `midgard::tar`) plus the `tar 0.4` crate for writing extracts | index.bin must be the first entry |
| Locales | `include_str!` of `../locales/*.json` | No gettext at runtime; the `.po` files stay the source |

**TLS (user decision): `ring` is the single allowed C dependency (rustls crypto provider). Everything else must be pure Rust.**

Allocator: the system default. No jemalloc or mimalloc, since they are C. `cargo deny` with an `exclude *-sys` policy and a CI check that `cargo tree` contains no `-sys`/`cc`-building crates. The exception is `ring`, if rustls pulls it in; prefer the `aws-lc-rs`-free `rustls` + RustCrypto provider (`rustls-rustcrypto`) to stay C-free.

### 2.3 Binary tile format (baldr) — rules
- Every on-disk struct is `#[repr(C)]` and `bytemuck::Pod` over `u64`/`u32` words, with accessors from `bitfield!(word, shift, width)` in C++ declaration order (GCC/Clang LSB-first, little-endian). There is a `const` size assert for each:

  | Struct | Bytes |
  |---|---|
  | GraphTileHeader | 272 |
  | DirectedEdge | 48 |
  | DirectedEdgeExt | 8 |
  | NodeInfo | 32 |
  | NodeTransition | 8 |
  | EdgeInfoInner | 12 |
  | NameInfo | 4 |
  | Sign | 8 |
  | Admin | 16 |
  | AccessRestriction | 16 |
  | ComplexRestriction | 24 + 8·vias |
  | TransitDeparture | 24 |
  | TransitStop | 8 |
  | TransitRoute | 40 |
  | TransitSchedule | 16 |
  | TransitTransfer | 12 |
  | TurnLanes | 8 |
  | LaneConnectivity | 24 |
  | TrafficTileHeader | 32 |
  | TrafficSpeed | 8 |
  | DiscretizedBoundingCircle | 4 |
  | ConditionalSpeedLimit | 8 |

  `compile_error!` on big-endian targets.
- Section order, ported line-for-line from `graphtile.cc` ~325–431:
  1. header
  2. nodes
  3. transitions
  4. edges
  5. edge-ext (if flagged)
  6. access restrictions
  7. transit departures, stops, routes, schedules, transfers
  8. signs
  9. turn lanes
  10. admins
  11. edge bins
  12. bounding circles
  13. complex restrictions (forward, reverse)
  14. edgeinfo
  15. text list
  16. lane connectivity
  17. predicted speeds (u32 offset per edge + i16×200 DCT-II, decoded by DCT-III)
- `GraphTile` is a zero-copy view over `Bytes` (mmap, range buffer, or decompressed Vec). Validation happens once: `end_offset == len`.
  - Misaligned buffers (a tar offset is 512-aligned, so this is fine; an arbitrary range buffer may not be) are copied into an 8-aligned Vec.
- Live traffic is mutated in place by external writers. Read `TrafficSpeed` with `AtomicU64::load(Relaxed)` over the mmap, never through a `&[T]`. `traffic_tile_version` must be 3, otherwise the speed is `INVALID_SPEED`.
- **Proof of bit layout without C++:**
  - (a) port `test/directededge.cc`, `nodeinfo.cc`, `graphtileheader.cc`, `edgeinfo.cc`, `nodetransition.cc`, `traffictile.cc`, `transit*.cc`, `complexrestriction.cc`, `laneconnectivity.cc`, `signinfo.cc` and the other format unit tests, which assert specific bit values;
  - (b) the two committed real tiles `test/data/bin_tiles/no_bin/2/000/501/{522,523}.gph`, which were built by C++, must parse with sane invariants (`opp_index` round-trips, endnodes in range, edge counts sum, shapes decode inside the tile bbox) and **re-serialize byte-identically** through `GraphTileBuilder`;
  - (c) round-trip property tests: set every field to random in-range values, encode, decode, compare, with field-isolation checks (setting field X leaves all other bits unchanged);
  - (d) `json()` dumps compared to the C++ test expectations.
- An optional *manual* compatibility check, documented but not in CI: download any public Valhalla tileset and run `xtask verify-tiles <tar>`, which checks invariants for every tile and byte round-trips.

### 2.4 Pluggable tile storage — `tile-store` crate

**Answer to "must everything be on disk?": no.** C++ already has a non-disk path. When `mjolnir.tile_url` has no `{tilePath}`, `GraphReader` (`src/baldr/graphreader.cc:155`, `load_remote_tar_offsets`) does three things:
1. range-GETs the first 512-byte tar header and checks that it is `index.bin`;
2. range-GETs the index (16-byte LE records `<u64 offset, u32 tile_id, u32 size>`, written first in the tar by `scripts/valhalla_build_extract`);
3. range-GETs each tile.

It only supports anonymous or basic-auth HTTP, so private R2/S3 buckets don't work today. Routing nodes need **no** other runtime files:
- Admin, tz and landmarks data are baked into tiles.
- tz rules are compiled into the binary.
- Predicted speeds live inside tiles.
- Traffic, incidents and elevation are optional.

C++ weaknesses that the Rust design fixes:
- The index is loaded per GraphReader, i.e. per worker thread.
- TLS verification is disabled.
- There is no total timeout and no retry.
- `DoesTileExist`/`GetTileSet` ignore remote sources.
- Gzip and URL tiles never get traffic attached (`graphtile.cc:139`).
- The `id.txt` checksum is const and never refreshed.
- mmap tiles are LRU-accounted at a fixed 1024 bytes.
- Duplicate concurrent downloads.

C++ behaviors that must be preserved:
- Validate-before-cache (`end_offset == size`, gzip inflate).
- A `build_id` mismatch raises **error 446** "Remote tar file has changed" and is never cached.
- `id.txt` semantics: line 1 = URL (a change throws), line 2 = build id.
- `failed_downloads_` keyed by HTTP code; `ClearRetryableFailures` (0/408/429/5xx) after each request.
- Tmp+rename write-through into `tile_dir` as individual files.
- Interrupt aborts transfers.
- Resolution precedence:
  - `tile_extract` wins, and a miss returns null with **no** fallthrough;
  - otherwise `tile_dir` (`.gph`, then `.gph.gz`);
  - otherwise `tile_url`.
- Cache types and keys: Flat (default, no eviction, `Trim` = `Clear`), Simple, LRU SOFT/HARD, `max_cache_size` (1 GiB), `global_synchronized_cache`. `OverCommitted`/`Trim` run between requests.

Trait:
```rust
pub trait TileSource: Send + Sync + 'static {
    /// Ok(None) = absent (ocean / not in index). Err = transient or integrity failure (never cached).
    fn get(&self, key: TileKey) -> Result<Option<TileBytes>, StoreError>;          // sync facade
    fn get_many(&self, keys: &[TileKey]) -> Vec<Result<Option<TileBytes>, StoreError>>;
    fn contains(&self, key: TileKey) -> Option<bool>;   // from index if known
    fn list(&self, level: Option<u8>) -> Option<Vec<GraphId>>;  // GetTileSet, now backend-aware
    fn tileset_id(&self) -> Option<u16>;                // build_id
    fn describe(&self) -> SourceInfo;                   // for /status
}
pub enum TileKey { Graph(GraphId), Traffic(GraphId), Elevation { lat: i16, lon: i16 } }
```
Async backends implement `AsyncTileSource`. A `BlockingAdapter` runs them on a dedicated IO tokio runtime; it never blocks the axum runtime, because the service runs every request in `spawn_blocking`, as C++ workers are synchronous.

| Backend | Config | Behavior |
|---|---|---|
| `DirSource` | `mjolnir.tile_dir` | `GraphTile::FileSuffix` paths (`2/000/756/425.gph`, zero-padded to multiples of 3 digits), `.gph.gz` fallback |
| `TarSource` | `mjolnir.tile_extract` | mmap. Use `index.bin` when it is the first entry, otherwise scan all entries with `GraphId::FromTilePath`. `scan_tar` warm-up option |
| `HttpSource` | `tile_url` (+ `_gz`, `_user_pw`), `user_agent`, `max_concurrent_reader_users` | `{tilePath}` mode or remote-tar mode, exactly as in C++ |
| **`ObjectTarSource`** (first) | `mjolnir.tile_store: {type: "s3"\|"r2"\|"gcs"\|"azure", bucket, key, endpoint, region, credentials: env\|profile\|explicit}` | The same remote-tar protocol over `object_store` with SigV4. Today's `valhalla_build_extract` tar works unmodified on R2 |
| `ObjectDirSource` (phase 2) | `layout: "per_tile"`, `prefix` | One object per tile, same keys as `DirSource` |
| `LayeredSource` | `tile_store.local_cache_dir`, `local_cache_max_bytes` | memory → bounded local disk cache (tmp+rename, keyed by build_id) → remote. Generalizes `tile_url` + `tile_dir` write-through |

Runtime design:
- **One thread-safe `GraphReader` per process**: `Arc<GraphReader>`, with tiles as `Arc<GraphTile>`.
  - Flat cache: `Vec<OnceLock<Arc<GraphTile>>>`, indexed like C++ `cache_indices_`.
  - LRU: `moka` weighted by `end_offset`. This fixes the 1024-byte accounting for mmap tiles, which then cost ~0 because they are page cache.
  - `global_synchronized_cache` is accepted and becomes a no-op.
- **Single-flight** misses via `moka::try_get_with`.
- **Remote index:** loaded once per process, shared, and persisted to `local_cache_dir/index-<etag>.bin`.
- **Connection pools:** one `reqwest::Client` per process, IO runtime and client settings, and one `ObjectStore` per `tile_store` config. Reader rebuilds, sources, index loads and tile fetches therefore share one warm keep-alive pool per endpoint.
- **Prefetch** (`crate::prefetch`): on the first touch of a tile from an indexed remote source (remote tar over `tile_url`, or `tile_store`), its same-level neighbors that the index lists are fetched in the background on the IO runtime.
  - Config keys under `mjolnir.tile_store`, which apply to `tile_url` as well:
    - `prefetch_neighbors`: rings of neighbors; 1 means the 8 surrounding tiles, 0 turns prefetch off. Default 1 for remote sources; local sources never prefetch.
    - `prefetch_max_inflight`: default 16 concurrent prefetch GETs per process, separate from `max_concurrent_reader_users`.
    - `prefetch_max_bytes`: default 64 MiB of prefetched tiles not yet taken by a request; the oldest are dropped.
  - A request that wants a tile being prefetched awaits that fetch instead of issuing its own GET.
  - Failed prefetches are dropped. They are never recorded in `failed_downloads` and never cached.
  - Prefetches ignore request interrupts. An interrupted request only stops waiting.
  - Batching Loki's candidate tiles through `get_many` measured no gain and is not done (PERFORMANCE.md §5).
- **Latency budget:**
  - Cold R2 GETs take ~20–60 ms; with 64-way parallelism, a cold 190 km route takes ~2–4 round trips.
  - Warm requests run at memory speed.
  - A route touches tens to low hundreds of tiles.
  - R2 has zero egress fees, and Class B ops cost ~$0.36/M. Phase 7 measures and records all of this.
- **Integrity:**
  - The range response length must equal the index size, and `Content-Range` is checked.
  - The header `end_offset` is checked.
  - The `build_id` must equal the tileset id.
  - Optional `verify_checksum` recomputes the 48-bit tile hash.
  - On failure: evict, retry once, then fail the request.
- **Failures:**
  - Exponential backoff with jitter (3 attempts).
  - A per-request deadline, so the total timeout exists (unlike C++).
  - 429 honors `Retry-After`.
  - Transport errors are never negative-cached; "absent" is cached only from the index.
  - Exhausted retries surface as a `ValhallaError` (an HTTP 5xx from the service), never as a silently wrong route.
- **Tileset atomicity:** objects are immutable under a versioned key `.../<build_id>/tiles.tar`. A swap is a config reload through `ArcSwap<GraphReader>`; in-flight requests keep their old `Arc`s, so they never see a mix of tilesets. An ETag change mid-session is a hard error.
- **Traffic:**
  - `traffic_extract` stays local mmap with atomic reads.
  - Writers (`valhalla_traffic_*` tools) use atomic stores.
  - Traffic is attached to tiles from **every** source, fixing the C++ gzip/URL gap.
  - Remote traffic (periodic object refresh + `ArcSwap`) is phase 2.
- **Elevation:**
  - skadi uses `TileSource` with `TileKey::Elevation`.
  - Supports `.hgt`, `.hgt.gz` and `.hgt.lz4`, named `/N37/N37W122.hgt`.
  - Concurrent unpacks are deduplicated, and unpacked buffers come from a bounded pool.
  - Runtime `/height` can also run from R2. This is additive; C++ runtime elevation is local only.
- **Incidents:** the local `incident_log`/`incident_dir` modes are ported. Remote incidents are phase 2.
- **Writing tilesets:**
  - `valhalla_build_extract` is ported to Rust, with the same index.bin-first layout and `--with-traffic`.
  - New `valhalla_upload_tiles --store r2://bucket/prefix`: a multipart upload of the tar under `<build_id>/`, then a small `latest.json` pointer written last.
  - `set_tileset_build_id` semantics are preserved.
- **Feature flags:** `tile-store/{http,s3,gcs,azure}`. The default build is local-only.

### 2.4b Where parallelism (rayon / tokio) helps and where it doesn't

| Area | Use | Why |
|---|---|---|
| Tile build (mjolnir) | **rayon, heavily** | Most stages are per-tile and independent: PBF blob decode (`osmpbf` par_iter), graph construction per tile, enhancer, filter, hierarchy, shortcuts, elevation, restrictions, validator, checksums. C++ uses manual `std::thread` pools; rayon gives work-stealing for uneven tile sizes. The rule is to **collect then sort** before writing, so output bytes are independent of thread count (CI checks this) |
| Fixture/test builds | rayon + nextest | Parallel fixture tilesets; nextest runs each gurka test in its own process |
| Matrix / isochrone / optimized_route | **No per-request parallelism by default** | Results must match C++ exactly, and the service already gets parallelism from concurrent requests. Splitting one request across cores only helps a lone huge matrix and hurts tail latency under load. A later opt-in (`matrix.parallel_sources`) can be added since each source row is independent |
| A* / bidirectional search | **No** | It is inherently sequential. C++ alternates forward and reverse expansion in lockstep; running the two directions on separate threads would change expansion order, and therefore routes and edge counts |
| Meili map matching | No (per request) | The Viterbi is sequential over the trace |
| Service | tokio (IO) + `spawn_blocking` pool (CPU) | One request per blocking thread, like C++ workers; the pool size is the `valhalla_service` concurrency argument, else the available parallelism |
| Tile storage | tokio IO runtime | Parallel range GETs for Loki candidates and neighbor prefetch, single-flight per tile |
| Tile loading at startup | rayon | `scan_tar` warm-up and remote-index parsing |

### 2.5 Tag transform without Lua
- `graph.lua` (~2.7k LOC: `highway`, `road_class`, `default_speed`, `restriction` tables, `filter_tags_generic`, node/relation functions) and `admin.lua` are ported to `mjolnir::tags`:
  - Data tables become `rust/crates/mjolnir/data/tags.toml`, embedded with `include_str!`. The filename can be overridden in config, which keeps today's "change behavior without recompiling" for table data.
  - Logic becomes Rust functions with the same structure and names, so future upstream Lua diffs map line-to-line.
- `trait TagTransform { fn way(&self, tags) -> Option<WayResults>; fn node(...); fn relation(...) }`, with `DefaultTransform` implementing graph.lua. Advanced users can plug in their own.
- The config key `mjolnir.graph_lua_name` is accepted. If it is set, the build errors with a clear message telling the user to use the TOML or the trait instead.
- Parity: port `test/lua.cc`, `graphparser.cc` and `test_parse_osm.cc`. Also add an exhaustive table test, generated from graph.lua by an `xtask` that parses the Lua tables, so each key/value maps to the same output.
- Upstream-drift CI flags any change to `lua/*.lua`.

---

## Phase 3 — Code first: one agent per crate (Workflow tool)

Execution:
- Each wave is a separate workflow run of fewer than 10 agents.
- Every agent gets its own worktree and sub-branch, `feature/rust-port-<crate>`.
- Between waves I merge in dependency order, run `cargo check --workspace`, and reconcile interfaces myself.
- Every agent's brief includes:
  - (a) its C++ file list from origin/master;
  - (b) its PARITY.md rows;
  - (c) the frozen upstream crate APIs;
  - (d) no `todo!`, `unimplemented!` or placeholder return values; a missing dependency is reported, not stubbed;
  - (e) no `-sys`, `cc` or `cxx` dependencies.

**Wave 0 (1 agent, blocks everything): interfaces.**
- The `bitfield!` macro and all on-disk structs.
- `GraphId`, the `GraphTile` view.
- The `TileSource` trait.
- `proto` crate codegen through protox.
- The `EdgeLabel` family.
- The `DynamicCost` trait, copied exactly from `valhalla/sif/dynamiccost.h`, with enum dispatch for the hot path.
- `ValhallaError` codes from `src/exceptions.cc`.
- The `Config` wrapper.
- The JSON writer.

Wave 0 placement decisions (the crate map in §2.1 gains these):
- `errors`: `ValhallaError { code, message, http_code, http_message, osrm_error, statsd_key }` and the warning table, generated from `src/exceptions.cc`. No dependencies, so every crate can use it.
- `json`: the `baldr/json.h` DOM plus a rapidjson-compatible streaming `Writer` (`WriterWrapper` = `writer_wrapper_t`) with rapidjson's Grisu2 `dtoa` ported verbatim from the pinned submodule commit. No runtime dependencies.
- `config`: `Config` over `serde_json::Value` (with `preserve_order`) and ptree-style `get::<T>("a.b.c")` coercion.
- Bit layouts: `baldr::bitfield!` declares each storage word's fields in C++ order and fails to compile unless their widths fill the word; `baldr::c_enum!` declares `#[repr(transparent)]` newtypes with associated consts, so values read from tiles that have no enum name stay representable as in C++.
- Timed restrictions in sif go through `baldr::ConditionalEvaluator`, held by `DynamicCostBase`; Wave 1 implements it on the tz database.
- `TileSource` returns uncompressed bytes; `DirSource` gunzips `.gph.gz`. `GraphTile::new` validates and aligns.

**Wave 1 (4 agents):**

| Agent | Scope | Must-handle |
|---|---|---|
| A1 midgard | all 9.2k LOC | `PointLL` (Distance, Heading, PointAlongSegment close-points fix), DistanceApproximator, polyline encode, `Tiles<>`, AABB2/OBB2/Ellipse, `sequence<T>` file-backed, the tar reader, GriddedData, varints, elevation rounding |
| A2 baldr | 22k LOC minus storage | Every struct and accessor. DateTime/TimeDomain/conditional restrictions. TimeInfo without the UTC clock. EdgeInfo names and TaggedValues. Signs, Admin, StreetNames*, lanes, Transit* (frequency departures past end). DoubleBucketQueue (exact tie-break). EdgeTracker, connectivity_map, merge, openlr, landmark. `GetSpeed` priority (live→predicted→constrained→freeflow→base). DCT speed decode. Verbal text formatters |
| A3 tile-store + GraphReader | §2.4 | Every backend, cache, failure mode, traffic attach, incidents |
| A4 skadi | 0.9k | hgt sizes (1″/3″), voids (-32768), bilinear interpolation, edges, compressed formats, TileSource |

**Wave 2 (3 agents):**

| Agent | Scope | Must-handle |
|---|---|---|
| B1 sif | 12k | All 11 costings, recost, hierarchylimits (incl. optimized-route matrix), osrm_car_duration, every option with defaults and clamps (`ParseBaseCostOptions`). Destination-only and conditional-destination semantics. Timed private streets. ignore_oneways in reverse. `TransitionCostReverse` parameter order. Cycle-street preference, ladder, use_curvature. **Float parity:** the same f32/f64 per variable, the same summation order, no `mul_add` (clippy `suboptimal_flops` allowed off) |
| B2 loki | 7.6k | Bin search, projection, heading, radius, reachability, search_cutoff, `street` scoring, exclude_restricted, allow_all, linear cost factors that warn instead of throwing, side of street, `/locate` verbose, `/tile` MVT, all service limits, exceptions kept |
| B3 mjolnir-parse + tags | pbfgraphparser 5.5k, osmway 2.7k + 1.2k, §2.5, uniquenames, timeparsing, countryaccess, admin readers (sqlite + fgb) | 3 passes. `osm_id` determinism. Conditional grammar. `.bin` intermediates with the same struct layouts (`OSMWay`, `OSMWayNode`, `OSMRestriction`, `OSMAccessRestriction` 16 B…), so gurka `findWay`/`findWayNodes` work |

**Wave 3 (4 agents):**

| Agent | Scope | Must-handle |
|---|---|---|
| C1 thor-route | bidir/unidir A*, timedep, multimodal, heuristic, route_action (algorithm selection, `max_timedep_distance`), alternates, triplegbuilder 2.3k, attributes_controller, route_matcher, map_matcher | Shortcut recovery. Hierarchy transitions. Connection thresholds. Waypoint types. Deterministic tie-breaks |
| C2 thor-matrix-iso | costmatrix, timedistance(bss)matrix, isochrone, dijkstras, expansion, optimizer (TSP), centroid | The TSP RNG must reproduce C++ exactly (port its RNG, not `rand`). Contours. Partial matrices. Limits |
| C3 meili | 5.5k + trace_route_action | Candidate grid, emission/transition models, Viterbi/top-k, breakage, interpolation, edge_walk |
| C4 mjolnir-build | builder, enhancer, filter (MT), hierarchy, shortcuts, restrictions, complex restrictions, elevation (portal interpolation), validator, tilebuilder, edge/edgeinfo builders, node_expander, linkclassification, ferry_connections, bss, landmarks, admin build, transit (ingest/convert/validate), predicted speeds, hilbert, util (`build_tile_set`, BuildStage, build_stats, checksums/build_id), all `valhalla_build_*` / `valhalla_add_*` tools | **Deterministic, byte-stable output:** the same input gives the same bytes across runs and thread counts, so outputs are sorted before write |

**Wave 4 (3 agents):**

| Agent | Scope | Must-handle |
|---|---|---|
| D1 odin | narrativebuilder 5k, maneuversbuilder 4.1k, enhancedtrippath, maneuver, signs, markup, formatters | All 36 locales from `../locales/*.json`. Combine/collapse rules. Roundabouts. Lanes. Units. Language fallback. directions_type |
| D2 tyr | all serializers (OSRM 2.5k), actor, GPX, pbf, geotiff | Exact rapidjson-equivalent number formatting and key order. Error JSON shape |
| D3 service + cli + worker | worker.cc 1.8k (all option parsing and validation), proto_conversions, valhalla_service (HTTP + one-shot CLI), status endpoint (has_tiles, tileset info, store kind), statsd | GET `?json=` / POST. CORS. Status codes per error. Interrupt on client disconnect (cancellation checked in search loops, like C++ `interrupt`). Graceful shutdown. Body limits |

Definition of done for each agent:
- `cargo clippy -D warnings` passes.
- The stub-grep gate passes.
- The no-`-sys` gate passes.
- Every PARITY row is ≥ `ported`.
- The crate's ported unit tests compile.

---

## Phase 4 — Tests: 1:1 parity, pure Rust

### 4.1 Unit tests
- Each `test/X.cc` becomes a `rust/crates/<module>/tests/X.rs`.
- `TEST(Suite, Name)` becomes `#[test] fn suite_name()`, with the same inputs, assertions, and tolerances.
- The 15 `INLINE_TEST`s become `#[cfg(test)]` modules.
- `test/geometry.cc` (unregistered upstream) and `elevation_builder` (disabled, #3740) are ported as `#[ignore]` with the reason.
- `xtask fixtures` builds every fixture tileset **with the Rust tools**, mirroring the CMake targets:
  - `utrecht_tiles`: 4 staged builds with `grid_divisions_within_tile=32`, netherlands_admin.sqlite and tz, then add_predicted_traffic from `test/data/traffic_tiles/`, then build_extract `--with-traffic`.
  - whitelion (+reversed), bayfront_singapore, roma, paris_bss (bike share), melborne, ny/pa/nh_ar, all with `concurrency:1`.
  - tz: from the timezone-boundary-builder 2026f shapefile, cached in CI.

### 4.2 Gurka framework (`rust/tests/gurka`)
- Port `gurka.h/.cc` (1.7k) and `test.h/.cc` (0.8k):
  - `map_to_coordinates`, the PBF writer, `buildtiles` with start/end stage, `do_action` (5 overloads), `findEdge*`/`findNode`/`findWay`/`findWayNodes`;
  - every `assert::raw` and `assert::osrm` helper;
  - `make_config`, `make_clean_graphreader`, `customize_live_traffic_data`, `customize_historical_traffic`, `customize_edges`, `json_equality`, `shape_equality`, `pbf_equals`.
- All 136 `test_<name>.cc` files become `test_<name>.rs` with the same maps and assertions.
- `xtask gurka-inventory` diffs the C++ `TEST*` names against the Rust names and fails CI on any gap.
- Each gurka test builds into its own tempdir, so they run in parallel under nextest.

### 4.3 Test-port agents (Wave 5, starting as each crate lands)

| Agent | Tests |
|---|---|
| T1 | midgard + skadi |
| T2 | baldr (~45 files) |
| T3 | sif + loki + meili |
| T4 | thor |
| T5 | odin + tyr + misc |
| T6 | mjolnir unit tests |
| T7 | gurka framework + test.h |
| G1–G6 | gurka files by size: G1 `test_languages` (6.9k); G2 the phonemes files; G3 matrix + search_filter + route; G4–G6 the rest, round-robin by LOC |

### 4.4 Storage tests (`tile-store`)
- **Tar:**
  - first entry, last entry, the 512-byte block boundary, an empty entry;
  - index missing (scan fallback), index corrupt, an index entry past EOF;
  - an unaligned buffer copy.
- **HTTP/S3 faults** via `wiremock`:
  - timeout, 5xx, 429 + Retry-After;
  - truncated 200, a 206 with a wrong `Content-Range`, 416;
  - an ETag change mid-session (hard error, no mixed tileset);
  - `build_id` mismatch → error 446, not cached;
  - `id.txt` rules;
  - `failed_downloads_` plus clearing of retryable failures.
- **Real S3 API:** MinIO via `testcontainers` in CI, and a nightly R2 bucket job using secrets.
- **Concurrency:** single-flight under 64 threads, LRU eviction under the byte budget, a flat cache never evicting, and an `ArcSwap` tileset reload during load.
- **Equivalence:** the full gurka suite and the `test_requests/` corpus are re-run against Dir, Tar, HTTP (local axum static server) and MinIO-tar, and the results must be identical across backends.
- **Benchmarks** (`criterion`): cold vs warm latency, plus a GET-count-per-route assertion that guards against prefetch storms.

### 4.5 Performance gates
- `EdgeCost`/`TransitionCost`/`Allowed` microbenchmarks: zero allocations, enum dispatch.
- Edge counts touched per route are identical to the CLAUDE.md table, measured on locally built tilesets for the same routes.
- Tile build time and peak RSS are tracked on the Liechtenstein, Netherlands and Germany extracts.
- The wall-time target is "no slower than the documented C++ numbers" (7 h planet on m8gd.8xlarge). C++ is never run.

---

## Phase 5 — Edge-case register (each one gets a named test)

**Format**
- Misaligned buffers.
- A header version mismatch (same behavior as C++).
- An empty tile; an absent ocean tile; level-3 transit tiles.
- u32 offset limits.
- `DirectedEdgeExt` present or absent.

**Graph**
- Edges crossing tiles; `opp_index` across tiles.
- `superseded` edges and `RecoverShortcut` across levels.
- not_thru regions.
- Multi-via complex restrictions, forward and reverse; timed restrictions.
- Destination-only chains; conditional destination.

**Search**
- Origin == destination; the same edge in both orders; locations at nodes.
- Tile borders, the antimeridian, the poles.
- Unreachable (442); `max_distance` limits.
- `through`/`via`/`break_through`.

**Time**
- DST transitions; crossing midnight and timezones.
- `date_time.type=3`.
- Transit frequency departures past the end time.
- The pinned tzdata version.

**Numbers**
- `-0.0`, NaN.
- Polyline rounding of negative coordinates.
- Float summation order in costs.
- JSON double formatting matching rapidjson.

**Text**
- Unicode and RTL names.
- Missing locale keys falling back to en-US.

**Storage**
- Everything in §4.4, plus config reload.

**Service**
- Request floods; client disconnect; oversized bodies.
- Malformed JSON → the exact C++ error code and message.

**Build**
- Deterministic output across thread counts.
- Resumable stages (`start_stage` > kInitialize keeps the bins).

---

## Phase 6 — Milestones

| Milestone | Exit criterion |
|---|---|
| M0 surgery | `cargo check --workspace` green on `feature/rust-port`; PARITY.md generated |
| M1 W0 + W1 code | Struct round-trip tests and the format unit tests green; the two committed `.gph` tiles parse and round-trip byte-identically |
| M2 W2–W4 code | Workspace compiles; zero stubs; zero `-sys` dependencies |
| M3 unit tests ported | 100% of the 2,123 present; ≥ 95% green |
| M4 Rust mjolnir builds every fixture tileset | Deterministic bytes; mjolnir unit tests green |
| M5 gurka ported | 100% of the 1,001 present; 100% green |
| M6 storage | All backends equivalent; MinIO + R2 suites green; `valhalla_upload_tiles` works |
| M7 production readiness | Perf gates met; docs at `rust/docs/storage.md`; Liechtenstein end-to-end on R2 |
| M8 phase 2 | Per-tile object layout; remote traffic/incidents |

## Phase 7 — Critical files (read-only sources of truth)

- `valhalla/baldr/{directededge,nodeinfo,graphtileheader,edgeinfo,graphconstants,graphreader,graphtile,graphmemory,tilegetter,curl_tilegetter,traffictile}.h`
- `src/baldr/{graphreader,graphtile,curler,graphid}.cc`
- `valhalla/midgard/sequence.h` (tar)
- `scripts/valhalla_build_extract`, `scripts/valhalla_build_config`
- `valhalla/sif/dynamiccost.h`
- `src/worker.cc`, `src/exceptions.cc`, `src/thor/route_action.cc`
- `src/mjolnir/{util,pbfgraphparser,graphbuilder,graphtilebuilder}.cc`
- `lua/graph.lua`, `lua/admin.lua`
- `src/skadi/sample.cc`, `src/baldr/incident_singleton.h`
- `test/gurka/gurka.{h,cc}`, `test/test.{h,cc}`, `test/CMakeLists.txt` (fixture recipes)
- `proto/*.proto`, `locales/*.json`

Upstream files we modify: only root `Cargo.toml` (`exclude`) and `.gitignore`. Everything else is new, under `rust/` plus `.github/workflows/rust_port.yml`.

## Phase 8 — Verification
```bash
cd rust
cargo check --workspace && cargo clippy --workspace --all-targets -- -D warnings
cargo deny check && cargo xtask no-sys            # zero C/C++ in the dependency tree
cargo xtask fixtures                               # Rust-built utrecht/whitelion/... tilesets
cargo nextest run --workspace                      # 2,123 unit + 1,001 gurka + inline
cargo xtask gurka-inventory && cargo xtask parity-report   # no gaps; all rows `verified`
cargo nextest run -p tile-store --features s3      # MinIO via testcontainers
# R2 end-to-end
cargo run -p cli -- build_tiles -c valhalla.json ../test/data/liechtenstein-latest.osm.pbf
cargo run -p cli -- build_extract -c valhalla.json
cargo run -p cli -- upload_tiles -c valhalla.json --store r2://<bucket>/li
cargo run -p cli -- service valhalla-r2.json route '{"locations":[{"lat":47.141,"lon":9.521},{"lat":47.165,"lon":9.510}],"costing":"auto"}'
# identical JSON to the same request with tile_extract (local) config
```

## Phase 9 — CI (`.github/workflows/rust_port.yml`)
- **Per PR:**
  - fmt, clippy, the stub gate, the no-sys gate;
  - nextest, sharded;
  - gurka-inventory;
  - MinIO storage tests.
- **Nightly:**
  - the R2 suite;
  - perf gates;
  - Netherlands and Germany build determinism (two runs at different thread counts, compared with `cmp`).
- **Upstream drift:** diff `origin/master` against `rust/UPSTREAM_SHA`. If any C++, Lua, proto or locale file mapped in PARITY.md changed, fail and list the Rust files to update.

## Non-goals
- FFI or C++ interop of any kind, including using the C++ build as an oracle.
- ZMQ worker mode; the HTTP service replaces it.
- Python/Node bindings.
- Any change to the tile format.
- Running unmodified user Lua scripts; that is replaced by TOML tables plus the `TagTransform` trait.
