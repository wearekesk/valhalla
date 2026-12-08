# C++ vs Rust Valhalla: head-to-head benchmark

Both engines were run on the same machine, with the same OSM extracts, the same configuration
and the same requests, and their responses were compared. C++ Valhalla was used only as an
outside reference, through its official Docker image. It is not linked, built or used by the
Rust workspace or its CI.

**Summary.**

- **Parity.** On the same tiles, Rust's responses were byte-identical to C++'s in 61 of 62
  request/tileset pairs: every route, matrix, isochrone, locate and map-matching request.
  The one exception is one isochrone on Rust-built Netherlands tiles. It comes from
  floating-point contraction in the arm64 C++ build, not from Rust: the amd64 C++ image
  returns the same bytes as Rust there. Edges touched per route were identical for both
  engines on every route.
- **Serving speed.** Both ran in the same Linux VM. Rust had lower single-request latency for
  routes, locate and pedestrian isochrones:
  - 0.24–0.9× of the C++ time on the Netherlands, 0.63–0.75× on Liechtenstein.
  - Much of the gain is a per-request cost that C++ pays and Rust does not.
  - Auto isochrones, map matching and long routes were within ±20%.
  - Matrices were mixed. C++ was 1.3× faster on the 25×25 Liechtenstein matrix, Rust 0.9× on
    the 25×25 Netherlands matrix.
- **Throughput.** Rust's HTTP throughput was higher at 1 and 4 client threads: by 4–10% on
  Liechtenstein and 20–25% on the Netherlands. At 8 threads the two were equal within noise.
- **Memory.** The Rust service used about half the memory: 2.1 GiB vs 4.2 GiB on the
  Netherlands.
- **Tile builds.** Rust was 1.3× faster on the Netherlands (92 s vs 124 s, same CPU time) and
  2× faster on Liechtenstein. Its peak RSS was lower on the Netherlands and equal on
  Liechtenstein.

## Versions

| | C++ | Rust |
|---|---|---|
| Source | `ghcr.io/valhalla/valhalla:3.9.3`, digest `sha256:cf618ccafdead96829282acc81a70aa00947c2f28ddcf118f0194acf2fbc7e9d`, linux/arm64 (Ubuntu 24.04). `valhalla_service --version` reports `3.9.3` | `feature/rust-port` at `8f723ece4`, which mirrors upstream `abbd278e7` (`3.9.3-7-gabbd278e7`) |
| Image used | The C++ image above, plus GNU `time` (`apt-get install time`) | `valhalla-rs:dev` (`rust/Dockerfile`, rustc 1.100, release, features `http,s3`), with its binaries copied into `debian:bookworm-slim` with GNU `time`. The distroless image has no shell or `time` |
| Native (secondary) | – | Same commit, `cargo build --release -p valhalla-cli --bins --features http`, rustc 1.100.0, macOS arm64 |

The version gap is 7 upstream commits after the 3.9.3 tag:

- bridge tag values in `graph.lua`;
- `street` scoring of correlated edges;
- `PointAlongSegment` near-duplicate points;
- rounding of encoded elevation;
- Turkish narrative strings;
- two docs commits.

None of them is exercised by these requests or data: there is no elevation and no `street`
parameter, and every narrative is in English. The bridge tags only change `bridge=*` edges
with uncommon values.

## Environment

| | |
|---|---|
| Host | Apple M2 Pro, 10 cores (6P + 4E), 16 GiB, macOS 27.2.1 |
| Docker | OrbStack 2.2.5, Docker 29.8.2, Linux 7.2.12 VM: **10 CPUs, 7.8 GiB RAM**. Both engines ran natively as arm64 (no emulation) |
| Disk | `/h2h` was a bind mount of a host directory (virtiofs) for PBFs, tiles and configs |
| Host load | A shared development machine. The 1-minute load average was 3–11 during the measured runs. It is logged with every run (`load:` lines); one outlier is noted below |
| Data | Geofabrik `liechtenstein-latest.osm.pbf` (3.5 MB) and `netherlands-latest.osm.pbf` (1.415 GB, md5 `c9a78a46e837f2a03889b0f9c6b99d80`), downloaded 2026-12-08 |

## Method

**Configuration.** It was generated once with C++'s `valhalla_build_config`, inside the C++
image:

```
--mjolnir-tile-dir /h2h/tiles/ENGINE/REGION --mjolnir-tile-extract /h2h/tiles/ENGINE/REGION.tar
--mjolnir-traffic-extract "" --mjolnir-admin "" --mjolnir-timezone "" --mjolnir-transit-dir ""
--mjolnir-concurrency 10 --additional-data-elevation ""
```

Both engines read the **same JSON file**, with only the tile paths substituted. There was no
admin, timezone, elevation, transit or traffic data for either engine. Builds used 10 threads
(`mjolnir.concurrency`). Both services were started as `valhalla_service CONFIG 8` and served
from the tar extract (`mjolnir.tile_extract`).

**A. Tile builds.** C++ and Rust runs were interleaved (C++, Rust, C++, Rust, …): 5 runs each
for Liechtenstein and 3 each for the Netherlands. Each run was a fresh container:

```
/usr/bin/time -v valhalla_build_tiles -c CONFIG PBF
```

followed by `valhalla_build_extract -c CONFIG`. In C++ 3.9.3 that is the Python script; in Rust
it is a binary. The tile directory was emptied inside a container just before each run.

**B. Serving.** One server ran at a time, on host port 18801. Before any measurement, each run
was confirmed bound by its log line:

- Rust: `Listening on 0.0.0.0:8002`.
- C++: `Tile extract successfully loaded`. prime_server logs no listen line, so a `/status`
  response was also required.

Each round ran four scenarios in this order:

1. C++ on C++ tiles.
2. Rust on Rust tiles.
3. Rust on C++ tiles.
4. C++ on Rust tiles.

There were 3 rounds per region. Both engines read both tilesets: the tile format and version
are the same.

Each scenario ran three measurements:

- **Warm-up.** Every request twice, untimed.
- **Single-request latency.** Each request 30 times (Liechtenstein) or 20 times (Netherlands),
  back to back over one keep-alive connection.
- **Throughput.** A closed-loop keep-alive load for 10 s (Liechtenstein) or 15 s (Netherlands)
  at 1, 4 and 8 client threads.
  - The mix is the request set minus the 25×25 matrix and the isochrones.
  - Each client thread cycles through the mix from its own offset.

The client was `crates/valhalla/examples/perf_requests.rs`: its `http` mode, plus the
`httplat` mode added for this run. It ran natively on the macOS host and reached the VM through
OrbStack's port forwarding, the same path for both engines. The first response body of every
request is saved for the parity check.

Tables give the **median of the per-round p50**, the **[min–max] of the per-round p50**, and
the **median of the per-round p99**, all in ms.

**C. Search effort.** Each route was sent to `/expansion` with `dedupe: true` and
`expansion_properties: ["edge_id"]`, and the features were counted. This was done for all
4 engine/tile combinations.

**D. Parity.** The saved response bodies were compared for the same request on the same
tiles. A response is classified as one of:

- byte-identical;
- JSON-equal (key order or formatting only);
- equal within a relative 1e-6 (float formatting only);
- different.

### Request set

| Region | Requests |
|---|---|
| Liechtenstein | auto 3 km and 21 km; bicycle, pedestrian and truck; auto `depart_at` (`date_time` type 1, which selects the unidirectional time-dependent A*); auto matrix 5×5 and 25×25; isochrones auto 10/20 min (polygons) and pedestrian 15 min; `locate` of 5 points; `trace_route` and `trace_attributes` with 172 points (`map_snap`) |
| Netherlands | auto 5 km (Amsterdam), Amsterdam–Utrecht (53 km by road), Amsterdam–Eindhoven (130 km) and Groningen–Maastricht (337 km); bicycle Amsterdam–Utrecht; pedestrian Amsterdam–Haarlem; truck Amsterdam–Eindhoven; auto `depart_at` 125 km and 300 km; auto matrix 5×5 (Randstad) and 25×25 (25 cities across the country); isochrones auto 15/30 min (polygons) and pedestrian 15 min from Utrecht; `locate` of 5 points; `trace_route` and `trace_attributes` with 269 points (`map_snap`) |

The trace points were sampled every 100 m (Liechtenstein) or 150 m (Netherlands) from the shape
of a C++ auto route over the same roads.

## A. Tile builds (Docker, same VM)

Values are the median, with [min–max] across runs. "Peak RSS" is GNU `time`'s maximum resident
set size. It counts the resident pages of memory-mapped files, which both builders use heavily
for their `.bin` intermediates. On the Netherlands it therefore exceeds the C++ container's
anonymous memory: 10.8 GB of RSS in a 7.8 GiB VM. Read it as "how much was touched", not as
heap.

### Liechtenstein (5 runs each)

| Engine | Step | Wall s | User s | Sys s | Peak RSS MiB |
|---|---|---|---|---|---|
| C++ | `valhalla_build_tiles` | 1.34 [1.33–1.40] | 1.34 [1.27–1.40] | 0.77 [0.75–0.82] | 188 [179–194] |
| Rust | `valhalla_build_tiles` | **0.67** [0.65–0.70] | 0.89 [0.86–0.91] | 0.15 [0.15–0.17] | 193 [189–207] |
| C++ | `valhalla_build_extract` (Python) | 0.04 | 0.03 | 0.01 | 21 |
| Rust | `valhalla_build_extract` | 0.01 | 0.00 | 0.01 | 7 |

### Netherlands (3 runs each)

| Engine | Step | Wall s | User s | Sys s | Peak RSS MiB |
|---|---|---|---|---|---|
| C++ | `valhalla_build_tiles` | 123.7 [116.2–137.5] | 337.5 [333.4–363.6] | 53.2 [46.6–86.5] | 10,776 [10,689–10,785] |
| Rust | `valhalla_build_tiles` | **91.9** [86.5–97.4] | 349.8 [333.4–350.2] | 66.4 [55.2–67.8] | 7,126 [6,646–7,383] |
| C++ | `valhalla_build_extract` (Python) | 3.88 [3.07–4.33] | 0.35 | 3.52 | **22** |
| Rust | `valhalla_build_extract` | 3.37 [2.50–3.90] | 0.28 | 3.08 | 910 |

Both toolchains produced 228 tiles; the tar extracts were 951.8 MB (C++) and 951.6 MB (Rust).

**Reading.** Rust spends about the same CPU time as C++: user 350 s vs 338 s, with 6% more
system time. It finishes 26% sooner because more of that work runs in parallel. The
Netherlands wall/user ratio is 3.8 for Rust and 2.7 for C++.

The Rust extract builder measured here held the tiles in memory: its RSS was about the size of
the extract, 910 MB vs 22 MB for C++'s streaming Python script, at similar wall time. It now
streams one tile at a time (7 MB peak RSS on a 600 MB tile directory) with byte-identical output.

**Native Rust (secondary, macOS, no VM).**

| Extract | Wall s | User s | Sys s | Peak RSS |
|---|---|---|---|---|
| Liechtenstein (5 runs) | 0.61 [0.60–1.17] | 0.92 | 0.09 | 205 MiB |
| Netherlands (3 runs) | 55.1 [54.3–55.5] | 279.0 | 19.0 | 3.8 GiB |

The native Netherlands tile build was 92 s → 55 s. On this machine the Docker path (VM plus the
virtiofs bind mount) costs about 40% of the build's wall time. C++ pays the same cost, so the
Docker-vs-Docker comparison above is the fair one.

## B. Serving

Latency cells are p50 median [min–max of the per-round p50] / median of the per-round p99, in
ms. The last column is Rust p50 ÷ C++ p50, each engine on its own tiles.

### Liechtenstein, single-request latency

| Request | C++ on C++ tiles | Rust on Rust tiles | Rust on C++ tiles | C++ on Rust tiles | Rust/C++ |
|---|---|---|---|---|---|
| auto 3 km | 3.83 [3.80–3.92] / 4.56 | 2.46 [2.41–2.63] / 3.08 | 2.45 [2.41–2.57] / 3.08 | 3.93 [3.90–3.95] / 4.48 | 0.64 |
| auto 21 km | 6.13 [6.00–6.14] / 6.97 | 4.27 [4.24–4.32] / 5.32 | 4.44 [4.39–4.57] / 5.44 | 6.15 [6.03–6.19] / 6.92 | 0.70 |
| bicycle 21 km | 7.11 [6.96–7.13] / 8.44 | 5.13 [5.05–5.53] / 6.40 | 5.11 [5.10–6.20] / 6.38 | 7.07 [6.96–7.24] / 8.74 | 0.72 |
| pedestrian 3 km | 3.56 [3.52–3.61] / 4.46 | 2.53 [2.47–3.22] / 3.23 | 2.43 [2.39–2.45] / 2.83 | 3.60 [3.58–3.61] / 4.41 | 0.71 |
| truck 21 km | 6.15 [6.14–6.19] / 7.77 | 4.01 [3.99–4.09] / 4.90 | 4.01 [4.01–4.04] / 4.98 | 6.05 [5.98–6.42] / 6.81 | 0.65 |
| auto `depart_at` 21 km | 5.79 [5.73–5.81] / 7.27 | 4.33 [4.24–4.51] / 5.31 | 4.39 [4.33–4.69] / 5.17 | 5.74 [5.60–5.75] / 6.86 | 0.75 |
| matrix auto 5×5 | 26.4 [26.1–30.2] / 36.0 | 27.7 [27.0–34.0] / 41.9 | 27.9 [27.7–29.3] / 39.0 | 28.6 [25.7–29.3] / 40.1 | 1.05 |
| matrix auto 25×25 | **177.7** [172.7–209.2] / 230.3 | 230.3 [220.8–274.0] / 306.1 | 239.5 [228.4–258.9] / 281.6 | 190.5 [179.7–192.1] / 250.3 | **1.30** |
| isochrone auto 10/20 min | 12.15 [11.54–12.61] / 14.02 | 13.08 [11.59–13.94] / 15.70 | 11.68 [11.50–12.18] / 14.61 | 11.93 [11.59–12.31] / 14.04 | 1.08 |
| isochrone pedestrian 15 min | 3.22 [3.16–3.31] / 4.04 | 3.07 [2.62–3.32] / 3.71 | 2.61 [2.60–2.65] / 3.01 | 3.25 [3.18–3.26] / 4.16 | 0.95 |
| locate 5 points | 3.60 [3.51–3.67] / 4.00 | 2.27 [2.24–2.35] / 2.81 | 2.15 [2.13–2.19] / 2.63 | 3.50 [3.46–3.60] / 4.04 | 0.63 |
| trace_route 172 pts | 13.19 [13.13–14.01] / 19.34 | 12.41 [12.01–13.57] / 16.01 | 12.20 [12.19–12.21] / 15.50 | 13.44 [13.18–13.88] / 18.52 | 0.94 |
| trace_attributes 172 pts | 14.27 [13.79–14.49] / 16.11 | 14.81 [13.60–15.03] / 17.74 | 14.06 [13.53–15.18] / 17.07 | 13.79 [13.64–13.84] / 14.90 | 1.04 |

### Netherlands, single-request latency

| Request | C++ on C++ tiles | Rust on Rust tiles | Rust on C++ tiles | C++ on Rust tiles | Rust/C++ |
|---|---|---|---|---|---|
| auto 5 km | 17.18 [16.02–18.72] / 24.44 | **5.17** [5.14–5.35] / 5.60 | 5.18 [5.10–6.38] / 5.73 | 16.42 [16.36–17.47] / 20.81 | **0.30** |
| auto 53 km | 45.15 [38.30–45.66] / 54.79 | 21.46 [20.83–28.17] / 29.00 | 24.56 [20.76–28.19] / 30.66 | 42.39 [40.88–46.75] / 55.94 | 0.48 |
| auto 130 km | 45.86 [40.76–51.95] / 54.76 | 35.62 [34.13–37.20] / 42.19 | 39.65 [34.13–44.05] / 58.30 | 44.28 [44.24–47.42] / 53.06 | 0.78 |
| auto 337 km | 84.36 [77.01–90.42] / 100.53 | 74.93 [71.97–75.74] / 79.07 | 77.21 [71.81–82.56] / 92.57 | 80.54 [79.49–86.14] / 98.33 | 0.89 |
| bicycle 42 km | 131.5 [130.5–135.3] / 146.7 | 105.1 [101.9–108.0] / 115.7 | 110.1 [103.7–121.3] / 132.8 | 128.6 [127.8–143.0] / 146.5 | 0.80 |
| pedestrian 19 km | 21.98 [21.48–22.89] / 26.18 | 17.86 [17.44–17.93] / 19.24 | 18.02 [17.53–19.95] / 22.63 | 22.02 [21.54–22.48] / 24.50 | 0.81 |
| truck 130 km | 32.75 [31.77–33.62] / 37.34 | 24.74 [24.22–26.27] / 28.73 | 25.15 [24.26–31.44] / 32.08 | 33.64 [32.12–35.91] / 38.75 | 0.76 |
| auto `depart_at` 130 km | 55.30 [55.02–55.74] / 64.39 | 45.50 [44.06–46.82] / 49.81 | 46.92 [44.78–54.13] / 52.81 | 52.66 [48.06–56.04] / 59.37 | 0.82 |
| auto `depart_at` 337 km | 64.99 [62.47–66.03] / 71.70 | 64.91 [63.45–65.88] / 69.92 | 65.45 [63.47–71.52] / 73.95 | 60.51 [59.83–64.19] / 67.60 | 1.00 |
| matrix auto 5×5 | 350 [284–384] / 493 | 371 [346–376] / 452 | 374 [349–450] / 413 | 275 [256–324] / 421 | 1.06 |
| matrix auto 25×25 | 2734 [2490–3199] / 3071 | 2452 [2321–2504] / 2801 | 2441 [2323–3034] / 2665 | 2562 [2514–2723] / 2974 | 0.90 |
| isochrone auto 15/30 min | 540 [533–545] / 653 | 523 [510–525] / 562 | 525 [511–603] / 557 | 535 [521–607] / 668 | 0.97 |
| isochrone pedestrian 15 min | 17.65 [16.43–18.15] / 20.44 | **8.21** [7.71–8.39] / 8.47 | 8.22 [7.74–8.26] / 8.74 | 19.20 [18.71–21.81] / 23.63 | 0.47 |
| locate 5 points | 31.54 [29.73–34.18] / 35.11 | **7.52** [7.46–8.06] / 7.84 | 7.79 [7.55–7.88] / 9.24 | 29.57 [29.31–30.60] / 31.96 | **0.24** |
| trace_route 269 pts | 22.08 [21.12–22.24] / 71.27 | 20.15 [19.82–20.36] / 21.61 | 20.27 [19.79–23.88] / 23.83 | 22.72 [22.07–22.97] / 71.01 | 0.91 |
| trace_attributes 269 pts | **18.21** [17.94–18.86] / 19.80 | 21.41 [21.20–22.18] / 26.81 | 24.13 [21.06–31.26] / 29.52 | 18.05 [17.93–18.61] / 21.38 | 1.18 |

### HTTP throughput (closed loop, keep-alive)

Values are req/s, median [min–max] over 3 rounds.

| Region | Scenario | 1 thread | 4 threads | 8 threads | p50 / p99 ms at 8 |
|---|---|---|---|---|---|
| Liechtenstein | C++ on C++ tiles | 109 [105–110] | 392 [386–402] | 619 [475–620] | 9.7 / 38.1 |
| Liechtenstein | Rust on Rust tiles | 113 [107–116] | 432 [427–441] | 671 [645–681] | 6.7 / 47.9 |
| Liechtenstein | Rust on C++ tiles | 113 [111–115] | 436 [426–436] | 672 [609–677] | 6.8 / 48.0 |
| Liechtenstein | C++ on Rust tiles | 109 [107–110] | 399 [335–403] | 621 [524–621] | 9.7 / 37.6 |
| Netherlands | C++ on C++ tiles | 13 [12–14] | 50 [42–50] | 85 [76–86] | 56.8 / 442 |
| Netherlands | Rust on Rust tiles | 16 [13–16] | 60 [53–62] | 83 [36–91] | 47.1 / 583 |
| Netherlands | Rust on C++ tiles | 16 [14–16] | 61 [59–62] | 89 [76–94] | 43.2 / 533 |
| Netherlands | C++ on Rust tiles | 15 [13–15] | 50 [45–54] | 87 [81–88] | 56.2 / 424 |

### Service memory

The figures are `docker stats` after the throughput run, which excludes the page cache of the
mmap'd extract.

| Region | C++ | Rust |
|---|---|---|
| Liechtenstein | 733–735 MiB | 465–479 MiB |
| Netherlands | 4.2–4.3 GiB | 2.1–2.2 GiB |

### Native Rust service (secondary)

This is Rust on Rust tiles with no VM: the same client and requests, 3 rounds, host loopback.

| Request (Netherlands) | p50 ms | Request (Liechtenstein) | p50 ms |
|---|---|---|---|
| auto 5 km | 4.68 | auto 3 km | 2.20 |
| auto 53 km | 18.49 | auto 21 km | 3.97 |
| auto 337 km | 64.15 | bicycle 21 km | 4.80 |
| bicycle 42 km | 94.38 | matrix 25×25 | 161.0 |
| matrix 25×25 | 1553 | isochrone auto 10/20 | 10.66 |
| isochrone auto 15/30 | 435 | locate 5 points | 1.99 |
| locate 5 points | 7.13 | trace_route 172 pts | 10.56 |

Throughput was 141 / 520 / 856 req/s at 1 / 4 / 8 threads on Liechtenstein, and
21 / 77 / 117 req/s on the Netherlands. The third Netherlands round fell to 40 / 40 req/s at
4 / 8 threads, when the host's load average jumped to 17 from another job. The medians above
are the middle of three rounds, so that round does not move them. Native resident memory was about 370 MiB (Liechtenstein) and
about 2.0 GiB (Netherlands).

## C. Search effort (edges touched per route)

These are deduplicated `/expansion` edges. Each engine was run on each tileset.

| Route | C++ tiles: C++ | C++ tiles: Rust | Rust tiles: C++ | Rust tiles: Rust |
|---|---|---|---|---|
| NL auto 5 km | 11,168 | 11,168 | 11,168 | 11,168 |
| NL auto 53 km | 82,417 | 82,417 | 82,421 | 82,421 |
| NL auto 130 km | 151,159 | 151,159 | 151,159 | 151,159 |
| NL auto 337 km | 294,164 | 294,164 | 294,149 | 294,149 |
| NL bicycle 42 km | 500,668 | 500,668 | 500,653 | 500,653 |
| NL pedestrian 19 km | 84,598 | 84,598 | 84,598 | 84,598 |
| NL truck 130 km | 117,001 | 117,001 | 116,984 | 116,984 |
| NL auto `depart_at` 130 km | 193,349 | 193,349 | 193,354 | 193,354 |
| NL auto `depart_at` 337 km | 300,091 | 300,091 | 300,092 | 300,092 |
| LI auto 3 km | 5,807 | 5,807 | 5,807 | 5,807 |
| LI auto 21 km | 15,291 | 15,291 | 15,291 | 15,291 |
| LI bicycle 21 km | 26,925 | 26,925 | 26,965 | 26,965 |
| LI pedestrian 3 km | 8,371 | 8,371 | 8,374 | 8,374 |
| LI truck 21 km | 14,823 | 14,823 | 14,823 | 14,823 |
| LI auto `depart_at` 21 km | 12,820 | 12,820 | 12,820 | 12,820 |

On a given tileset, both engines expand exactly the same edges. The latency differences above
are therefore implementation speed, not algorithmic work. Between tilesets, the counts move by
at most 0.15% (40 of 26,925), because of the tile differences described under D.

## D. Parity

### Responses on the same tiles

The Netherlands has 16 requests and Liechtenstein 13. Each was compared on each tileset,
62 comparisons in total.

| Tiles | Byte-identical | Different |
|---|---|---|
| Liechtenstein, C++ tiles | 13 / 13 | 0 |
| Liechtenstein, Rust tiles | 13 / 13 | 0 |
| Netherlands, C++ tiles | 16 / 16 | 0 |
| Netherlands, Rust tiles | 15 / 16 | 1 |

That covers routes in all four costings, `depart_at` (both directions of the time-dependent
search), matrices (25×25), isochrones (polygons and lines), `locate`, `trace_route` and
`trace_attributes`. None of the comparisons fell into the key-order-only or float-format-only
classes.

**The one difference** is the isochrone auto 15/30 min from Utrecht on Rust-built Netherlands
tiles:

```json
{"locations":[{"lat":52.0907,"lon":5.1214}],"costing":"auto","contours":[{"time":15},{"time":30}],"polygons":true}
```

- Each contour's ring has 1–2 fewer points at its end: 3,441 vs 3,440 and 728 vs 726.
- The last vertex differs, for example 5.335546 vs 5.3354.
- The areas agree to 0.004 km² (1857.083 vs 1857.087 km²).
- Both engines are deterministic: 6 of 6 repeats gave identical bytes.
- The **amd64** C++ image (same tag, run under emulation) returns **exactly the Rust bytes**
  for this request.

So this is the arm64 C++ build's floating-point result, not a Rust deviation. See
"Floating-point contraction" below.

### Tiles built by each toolchain

The tilesets are not byte-identical (`cargo xtask tilediff`). The structure matches: the same
node, edge, name, sign and access-restriction counts per level, and the same road-class and use
histograms. There are three sources of byte differences.

1. **Floating-point contraction in the arm64 C++ build.**
   - **Observed.** The C++ build tool, run as the amd64 image under emulation, produced
     Liechtenstein level-2 tiles that are **byte-identical to Rust's** apart from the header
     build id. The arm64 C++ tiles differ from both: 1-unit differences in node lat/lon
     offsets, curvature, `speed` 50 vs 49, and bounding-circle offsets. Two amd64 C++ builds are
     byte-identical to each other.
   - **Likely cause.** GCC on aarch64 fuses `a*b+c` into FMA instructions by default
     (`-ffp-contract=fast`), x86-64 without FMA flags does not, and Rust never contracts. That
     changes last-bit rounding of coordinates and derived values.
   - **Effect.** It also explains the one isochrone difference above, the ±0.1% route time
     differences between the two tilesets, and the edges-touched deltas.
   - **Attribution.** It is not a Rust deviation: Rust matches the x86 C++ output.

2. **ComplexRestriction spare bits on levels 0 and 1.** In every complex restriction that the
   hierarchy builder copies up to levels 0 and 1, the third 64-bit word differs:
   - C++ writes `dow = 0x7c`, `begin_mins = 51` and `end_mins = 63`;
   - Rust writes 0;
   - `has_dt = 0` in both;
   - level 2 is identical, and the amd64 C++ build has the same values as arm64.

   Restrictions without a date/time ignore those fields, so routing does not change: every
   response above is identical on C++ tiles. The C++ values are uninitialized memory:
   `ComplexRestriction()` does not initialize the time bitfields and `CreateComplexRestriction`
   sets them only when there is a time domain. Rust writes zeros; see Known deviations in
   `PARITY.md`.

3. **Header checksum and build id** (bytes 88–95). They follow from 1 and 2.

On the Netherlands, the arm64 C++ tiles have 2 more level-1 shortcut edges than Rust's
(1,009,456 vs 1,009,454 edges).
Whether those two shortcuts also come from floating-point contraction was **not verified**.
The amd64 C++ Netherlands build under emulation was stopped after 12 minutes still in the
way-parsing stage. They are listed as an open item. The Netherlands edges-touched deltas between
the two tilesets (at most 17 edges per route) are consistent with either cause.

## Where each engine is faster, and why

- **Short and medium requests: Rust, by a large margin on the Netherlands.**
  - C++ has a per-request overhead that Rust does not.
    - On Liechtenstein it is about 1.3 ms (3.8 vs 2.5 ms for a 3 km route).
    - On the Netherlands it grows to about 10–25 ms: `locate` 31.5 vs 7.5 ms, a 5 km route
      17 vs 5 ms, a pedestrian isochrone 17.7 vs 8.2 ms.
  - The ~1.3 ms is consistent with prime_server's design: each request passes through a ZeroMQ
    proxy and separate loki → thor → odin worker processes. The Rust service runs the request
    in one task.
  - The larger Netherlands overhead has an unidentified cause, but it is not per-worker cache
    warm-up. With a single C++ worker (`valhalla_service CONFIG 1`), the minimum `locate`
    latency was still 34 ms, against Rust's 9 ms. That probe ran under a host load average of
    ~45, so only its minima are meaningful.
  - The expansion counts are identical, so this is engine overhead, not extra search work.
- **Long routes, auto isochrones, map matching: roughly equal.** When the search itself
  dominates, Rust is 0.8–1.0× C++. Both run the same algorithm over the same edges.
  `trace_attributes` is the one request where C++ is consistently faster (1.18× on the
  Netherlands, 1.04× on Liechtenstein). Its response is large (445 KB), which points at
  serialization, but that was not profiled.
- **Matrices: mixed.** C++ was faster on the Liechtenstein 25×25 (1.30×) and the Netherlands 5×5
  (1.06×). Rust was faster on the Netherlands 25×25 (0.90×). The matrix rows have the widest
  run-to-run spread in this benchmark: the Netherlands 25×25 ranged 2.3–3.2 s across rounds.
  Treat them as no clear winner, with C++ ahead on small dense matrices.
- **Throughput.** Rust's advantage holds at 1–4 client threads: +4–10% on Liechtenstein,
  +20–30% on the Netherlands. At 8 threads on the Netherlands both engines saturate the 10-CPU
  VM at about 85 req/s, and the difference falls within the noise.
- **Memory.** Rust needs about half the service memory. C++'s loki, thor and odin workers each
  keep their own tile caches and process state.
- **Tile builds.** Rust is 1.3–2× faster in wall time at equal CPU time, because its parsing
  stages are more parallel. Its extract tool uses more memory.

## Caveats

- **Virtualization.** Docker on macOS runs a Linux VM. The primary comparison (Docker vs
  Docker) puts both engines under identical conditions: the same VM, the same bind-mounted
  tiles, the same port forwarding. Absolute numbers are worse than bare-metal Linux. The native
  Rust build is about 40% faster than Rust in Docker, and the Rust native service is about
  10–35% faster.
- **Host noise.** This is a shared developer machine with other jobs running. Runs were
  interleaved, and no measurement started while `cargo test` or `rustc` was running. The load
  average was still 3–11, and one native round was disturbed (noted above). Spreads are
  reported for every figure. Differences under about 10% should not be read as real.
- **Memory figures** come from different tools and are not directly comparable across
  sections:
  - Peak RSS from GNU `time`, which includes mapped-file pages; on Linux this inflates
    mmap-heavy builds.
  - `docker stats`, which excludes the page cache.
  - Native `ps` RSS.
- **Version gap.** The C++ image is the 3.9.3 tag; Rust mirrors 3.9.3 plus 7 commits, none of
  which these requests exercise. The C++ image is upstream's release build for arm64. Rust was
  built with the repository's default release profile (no LTO).
- **The client runs on the host**, outside the VM, and adds the same port-forwarding latency to
  both engines.
- **Not covered:** admins, timezones (no timezone database for either engine), elevation,
  traffic and transit.

## Reproducing

The scripts live in `rust/scripts/bench_cpp_vs_rust/`; set `H2H_DIR` to an empty scratch
directory.

1. `gen_requests.py` writes the request sets.
2. `build_bench.sh REGION PBF RUNS` runs the interleaved builds.
3. `gen_traces.py` adds the traces from a saved route response.
4. `serve_bench.sh REGION ROUNDS ITERS SECS` runs the 4-scenario serving rounds.
5. `edges.py` counts expansion edges.
6. `parity.py` and `aggregate.py` compare responses and summarise results.

The images are `h2h-cpp:bench`, built `FROM ghcr.io/valhalla/valhalla:3.9.3`, and `h2h-rs:bench`,
built `FROM debian:bookworm-slim` with `COPY --from=valhalla-rs:dev /usr/local/bin/`. Both add
GNU `time` (see `Dockerfile.cpp` and `Dockerfile.rs` there). The client is
`cargo build --release -p valhalla-rs --example perf_requests`.
