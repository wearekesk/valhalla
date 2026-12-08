# syntax=docker/dockerfile:1.7
#
# Pure-Rust Valhalla: valhalla_service plus every valhalla_build_* tool.
# Build from the repository root (the build reads ../proto/descriptors and ../locales):
#
#   docker build -f rust/Dockerfile -t valhalla-rs .
#   docker build -f rust/Dockerfile --build-arg FEATURES=http -t valhalla-rs:local-http .
#
# FEATURES: "http" = tile_url / remote tar over HTTP(S) and the timezone download,
#           "s3"   = S3 / Cloudflare R2 tile stores. Empty = local tiles only, no TLS stack.

ARG RUST_VERSION=1.100

FROM rust:${RUST_VERSION}-slim-bookworm AS builder
ARG FEATURES=http,s3
WORKDIR /src
COPY rust rust
COPY proto/descriptors proto/descriptors
COPY locales locales
WORKDIR /src/rust
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/rust/target \
    cargo build --release --locked -p valhalla-cli --bins --features "${FEATURES}" \
 && mkdir -p /out \
 && find target/release -maxdepth 1 -type f -name 'valhalla_*' -perm -u+x -exec cp {} /out/ \;

# glibc + libgcc + CA certificates + tzdata, no shell; runs as uid 65532
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /out/ /usr/local/bin/
WORKDIR /data
EXPOSE 8002
# Mount a directory holding valhalla.json (httpd.service.listen must be tcp://0.0.0.0:8002)
# and the tiles it points at, e.g.  docker run -v "$PWD/data:/data" -p 8002:8002 valhalla-rs
ENTRYPOINT ["/usr/local/bin/valhalla_service"]
CMD ["/data/valhalla.json"]
