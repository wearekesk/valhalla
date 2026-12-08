FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends time && rm -rf /var/lib/apt/lists/*
COPY --from=valhalla-rs:dev /usr/local/bin/ /usr/local/bin/
