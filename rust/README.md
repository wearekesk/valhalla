# valhalla-rs

A pure-Rust port of [Valhalla](https://github.com/valhalla/valhalla), the open-source routing
engine for OpenStreetMap data: turn-by-turn routing, time-distance matrices, isochrones, map
matching, elevation, optimized routes and the tile builder.

It reads and writes Valhalla's binary tile format byte for byte, so tilesets built by C++
Valhalla work here and the other way round, and it serves the same HTTP API.

## Credits

Valhalla was created at Mapzen and Mapillary by Duane Gearhart, Greg Knisely, Kevin Kreiser,
Kristen DiLuca and Dave Nesbitt ([AUTHORS](../AUTHORS)), and is maintained by the
[Valhalla contributors](https://github.com/valhalla/valhalla/graphs/contributors). This port
follows their design, algorithms, module structure, tests and data (`proto/`, `locales/`)
closely; the credit for the engine is theirs. It is not an official Valhalla project.

The port mirrors upstream commit [`UPSTREAM_SHA`](UPSTREAM_SHA) (3.9.3 plus later master).

## Why

- **No C or C++ toolchain.** No FFI and no `-sys` crates: Lua, SQLite, SpatiaLite, GEOS, zlib,
  protoc, libcurl and OpenSSL are all replaced by Rust code. The single exception is `ring`, the
  TLS crypto provider, and only when an HTTP or object-store feature is enabled. CI enforces
  this (`cargo xtask no-sys`).
- **Tiles from anywhere.** Local directory, tar extract (mmap), HTTP(S) or one tar object on
  S3 / Cloudflare R2 / GCS / Azure read with range requests, with an optional bounded local
  disk cache.
- **Faster in most cases.** On the Netherlands, in the same Docker VM as the official 3.9.3
  image: tile build 92 s vs 124 s, a 5 km route 5.2 vs 17.2 ms, about half the service memory.
  C++ is faster on `trace_attributes` and a 25×25 matrix on small extracts. See
  [docs/BENCHMARK_CPP_VS_RUST.md](docs/BENCHMARK_CPP_VS_RUST.md).

## Parity

- All 1,001 gurka integration tests and 1,137 unit tests from upstream are ported 1:1 and pass;
  `cargo xtask gurka-inventory` / `unit-inventory` fail CI if one goes missing.
- On the same tiles, C++ and Rust responses were byte-identical for 61 of 62 benchmark requests;
  the remaining one comes from floating-point contraction in the arm64 C++ build.
- Tile builds are deterministic across thread counts (`cargo xtask determinism`).
- Intentional differences are listed under Known deviations in [docs/PARITY.md](docs/PARITY.md).
  The most visible: tag transforms are Rust (`mjolnir/data/tags.toml`) instead of
  `lua/graph.lua`, and `valhalla_build_admins` / `valhalla_build_timezones` write FlatGeobuf
  (existing `.sqlite` databases are still read).

## Crates

Package names on the left, the library name used in `use` paths in parentheses.

| Crate | Upstream module |
|---|---|
| `valhalla-midgard` (`midgard`) | geometry, tiling, polylines |
| `valhalla-baldr` (`baldr`) | graph structures, tile format |
| `valhalla-tile-store` (`tile_store`) | tile sources and caches (dir, tar, HTTP, S3/R2/GCS/Azure) |
| `valhalla-graph-reader` (`graph_reader`) | `GraphReader` over `tile-store` |
| `valhalla-skadi` (`skadi`) | elevation |
| `valhalla-sif` (`sif`) | costing models |
| `valhalla-loki` (`loki`) | location correlation |
| `valhalla-thor` (`thor`) | path, matrix, isochrone algorithms |
| `valhalla-meili` (`meili`) | map matching |
| `valhalla-mjolnir` (`mjolnir`) | tile builder |
| `valhalla-odin` (`odin`) | maneuvers and narrative |
| `valhalla-tyr` (`tyr`) | serializers |
| `valhalla-worker` (`worker`) | request parsing and validation |
| `valhalla-service` (`service`) | HTTP service |
| `valhalla-rs` (`valhalla`) | the `Actor` facade (`tyr::actor_t`) |
| `valhalla-cli` (`cli`) | all `valhalla_*` executables |
| `valhalla-proto`, `-json`, `-config`, `-errors` | protobuf types, rapidjson-compatible writer, ptree-style config, error codes |

## Build

Rust 1.98 or later. The build reads `../proto` and `../locales`, so it runs inside a Valhalla
checkout.

```bash
cd rust
cargo build --release -p valhalla-cli --bins                    # local tiles only
cargo build --release -p valhalla-cli --bins --features http,s3 # plus HTTP and S3/R2 tile stores
```

Docker, from the repository root:

```bash
docker build -f rust/Dockerfile -t valhalla-rs .
docker run -v "$PWD/data:/data" -p 8002:8002 valhalla-rs   # serves /data/valhalla.json
```

## Run

The executables and config are the same as upstream's (see the
[Valhalla docs](https://valhalla.github.io/valhalla/)):

```bash
valhalla_build_tiles -c valhalla.json liechtenstein-latest.osm.pbf
valhalla_build_extract -c valhalla.json -v
valhalla_service valhalla.json route '{"locations":[{"lat":47.141,"lon":9.521},{"lat":47.165,"lon":9.510}],"costing":"auto"}'
valhalla_service valhalla.json 8   # HTTP on httpd.service.listen
```

Tiles from a tar extract on Cloudflare R2 (any S3-compatible store works the same way):

```json
{"mjolnir": {"tile_store": {
  "type": "r2",
  "bucket": "tiles",
  "key": "planet/tiles.tar",
  "endpoint": "https://<account>.r2.cloudflarestorage.com",
  "credentials": "env",
  "local_cache_dir": "/var/cache/valhalla"
}}}
```

`credentials` is `env` (the `AWS_*` variables), `profile`, `anonymous`, or an object with
`access_key_id` / `secret_access_key`.

## Test

```bash
cd rust
cargo xtask fixtures   # builds the test tilesets with the Rust tools
cargo test --workspace
```

## Documentation

- [docs/PARITY.md](docs/PARITY.md): every upstream file, its Rust counterpart and status
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md), [docs/BENCHMARK_CPP_VS_RUST.md](docs/BENCHMARK_CPP_VS_RUST.md)
- [docs/OBSERVABILITY.md](docs/OBSERVABILITY.md): tracing and OpenTelemetry
- [docs/PLAN.md](docs/PLAN.md): the port's design

## License

MIT, like Valhalla. See [LICENSE](LICENSE), which keeps the original Valhalla copyright and
the notice for the RapidJSON-derived number formatting.
