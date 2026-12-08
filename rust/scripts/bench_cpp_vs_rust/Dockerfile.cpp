FROM ghcr.io/valhalla/valhalla:3.9.3
RUN apt-get update && apt-get install -y --no-install-recommends time && rm -rf /var/lib/apt/lists/*
