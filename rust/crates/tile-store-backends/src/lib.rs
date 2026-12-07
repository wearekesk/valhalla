//! Pluggable tile storage backends (PLAN.md §2.4): tar extracts, HTTP (`tile_url`), object
//! stores (S3/R2/GCS/Azure), a layered memory → disk → remote source, tile caches with the C++
//! `GraphReader` semantics, `mjolnir.*` config resolution and tileset upload.
//!
//! Tile bytes are opaque here except for the few `GraphTileHeader` fields read in [`header`].

pub mod provisional;

pub mod blocking;
pub mod cache;
pub mod config;
pub mod failures;
pub mod header;
pub mod http;
pub mod integrity;
pub mod layered;
pub mod object;
pub mod remote_tar;
pub mod tar;
pub mod tilepath;
pub mod tileset;
pub mod tls;
pub mod upload;

pub use provisional::{
    AsyncTileSource, DirSource, GraphId, SourceInfo, SourceKind, StoreError, TileBytes, TileKey,
    TileSource,
};
