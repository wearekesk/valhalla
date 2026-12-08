# Observability of `valhalla_service`

The service emits two kinds of telemetry:

- **statsd metrics**, the same as C++ (`statsd` config section, `crates/worker/src/statsd.rs`).
  They are unchanged.
- **`tracing` spans** across the request pipeline. They go to the stderr log and, if the binary
  is built with the `otel` feature, to an OpenTelemetry collector over OTLP.

## Spans

| Span | Level | Crate | Fields | Covers |
|---|---|---|---|---|
| `request` | info | service | `request_id`, `method`, `path`, `action`, `format`, `status` | From the HTTP request arriving to the response being built |
| `permit_wait` | debug | service | | Waiting for a free actor (the `concurrency` semaphore) |
| `spawn_blocking` | debug | service | | The hand-off from the async worker to a blocking thread |
| `parse_http_api` | debug | service | | `worker::parse_http_api`: the query/body JSON to `Api` |
| `loki` / `thor` / `odin` / `tyr` | debug | valhalla | `action` | Each actor stage: loki and thor actions, odin `narrate`, tyr serialization |
| `cleanup` | debug | valhalla | | Clearing the workers between requests |
| `response` | debug | service | | Building the axum response |
| `tile_cache_miss` | debug | graph_reader | `tile` | A tile that was not in the reader's cache: the load from the extract, directory or remote store |
| `tile_fetch` | debug | tile_store | `id`, `source` (`http` / `object_store`) | A remote tile fetch, including the local disk cache of `tile_url` |

`action` and `format` are set once the request is parsed; `status` is set once it is answered
(including 503, 504 and errors). Log lines written while a request is running carry the
`request{...}` context, so `RUST_LOG=info` output now shows the request id next to its warnings.

Tile cache hits have no span or event. A route makes hundreds of thousands of lookups, and even a
disabled `trace!` added ~1% instructions to the Liechtenstein route set.

## Logging

`RUST_LOG` sets the stderr log filter (default `info`), as for every tool. At `info` only the
`request` span is created; the pipeline spans are debug, so the plain log pays only a disabled
callsite check for them. `RUST_LOG=info,service=debug,valhalla=debug` shows them in the log.

At startup the service logs how the actors read tiles, before `Listening on ...`:
`N actors with a graph reader each` or `N actors share one graph reader`. A loaded
`mjolnir.tile_extract` gets a reader per actor; `tile_dir`, `tile_url` and `tile_store` get one
shared reader. `httpd.service.graph_reader_per_actor: true` or `false` forces the choice (see
PERFORMANCE.md, "The HTTP request path"). The `tile_cache_miss` span is per reader, so with a
reader per actor each actor reports its own first load of a tile.

## OpenTelemetry export

Build with the feature:

```sh
cargo build --release -p valhalla-cli --bin valhalla_service --features otel
```

`otel` implies `http`. OTLP/HTTP uses reqwest, and `https://` endpoints use the same rustls +
`ring` stack as the remote tile features (`cargo xtask no-sys` allows `ring` only behind those
features and `otel`). Plain `http://` endpoints work too. The transport is OTLP http/protobuf;
gRPC/tonic is not used.

Export is **off by default**. It is turned on by either:

- an `OTEL_EXPORTER_OTLP_ENDPOINT` or `OTEL_EXPORTER_OTLP_TRACES_ENDPOINT` environment variable,
  or
- `httpd.service.otel.enabled: true` in the config.

`OTEL_SDK_DISABLED=true` or `OTEL_TRACES_EXPORTER=none` turn it off again.

```json
"httpd": {
  "service": {
    "listen": "tcp://*:8002",
    "otel": {
      "enabled": true,
      "endpoint": "http://otel-collector:4318/v1/traces",
      "service_name": "valhalla",
      "filter": "info,service=debug,valhalla=debug"
    }
  }
}
```

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `false` | Export even when no endpoint variable is set |
| `endpoint` | unset | The full OTLP/HTTP traces URL. An endpoint variable overrides it; without either, the exporter uses `http://localhost:4318/v1/traces` |
| `service_name` | `valhalla` | `service.name`, unless `OTEL_SERVICE_NAME` is set |
| `filter` | `info,service=debug,valhalla=debug` | An `EnvFilter` directive for what is exported, independent of `RUST_LOG`. Add `graph_reader=debug,tile_store=debug` for tile misses and remote fetches |

The exporter also honours the standard variables it reads itself:

- `OTEL_EXPORTER_OTLP_HEADERS` / `_TRACES_HEADERS`
- `OTEL_EXPORTER_OTLP_TIMEOUT` / `_TRACES_TIMEOUT`
- `OTEL_EXPORTER_OTLP_COMPRESSION`
- `OTEL_RESOURCE_ATTRIBUTES`
- `OTEL_TRACES_SAMPLER` and `OTEL_TRACES_SAMPLER_ARG`
- the `OTEL_BSP_*` batch processor settings

Spans are batched on a background thread and flushed when the service stops. An incoming W3C
`traceparent` header makes the `request` span a child of the caller's trace.

Example with a local collector (Jaeger all-in-one accepts OTLP/HTTP on 4318):

```sh
docker run --rm -p 16686:16686 -p 4318:4318 jaegertracing/all-in-one
OTEL_EXPORTER_OTLP_ENDPOINT=http://localhost:4318 valhalla_service valhalla.json 8
```

## Overhead

Measured on Liechtenstein with `perf_requests` (see `PERFORMANCE.md`):

- **Without the `otel` feature, or with it built but not enabled**, the subscriber is the plain
  stderr log. The only span created per request is `request` at info level. The `/status` round
  trip (~50–100 µs) and the route set's instructions retired (11.2G either way, within the ±1% run
  noise) did not change measurably.
- **With export enabled**, each request creates about ten spans that are batched and sent off
  thread. That is microseconds per request against routes of 2–10 ms.
