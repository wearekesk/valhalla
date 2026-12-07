//! Shared test support: `test::make_config` and a [`Backend`] that stands in for odin and tyr
//! until they are ported. It narrates nothing and "serializes" the request's protobuf, so the
//! tests can check what loki and thor produced.
#![allow(dead_code, clippy::manual_unwrap_or_default, clippy::map_unwrap_or)]

use std::path::{Path, PathBuf};

use baldr::AttributesController;
use errors::ValhallaError;
use graph_reader::GraphReader;
use midgard::GriddedData;
use midgard::gridded_data::ContourInterval;
use proto::Api;
use thor::trace_route_action::MapMatchResult;
use valhalla::Backend;

/// The repository root (`rust/..`).
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// `test::make_config(path_prefix, overrides)`
pub fn make_config(path_prefix: &str, overrides: &[(&str, &str)]) -> config::Config {
    let defaults = include_str!("../data/make_config.json").replace("%%", path_prefix);
    let mut config: config::Config = defaults.parse().expect("make_config json");
    for (k, v) in overrides {
        config.put(k, *v).expect("override");
    }
    config
}

/// The `test/traffic_matcher_tiles` (pine grove) config of `test/actor.cc`.
pub fn pine_grove_config() -> config::Config {
    let dir = repo_root().join("test/traffic_matcher_tiles");
    make_config(dir.to_str().unwrap(), &[])
}

/// A built fixture tileset (`xtask fixtures`), if present.
pub fn fixture_dir(name: &str) -> Option<PathBuf> {
    let dir = std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            PathBuf::from,
        )
        .join("test/data")
        .join(name);
    dir.is_dir().then_some(dir)
}

/// The protobuf of the request as the response body.
fn pbf(api: &Api) -> Vec<u8> {
    prost::Message::encode_to_vec(api)
}

#[derive(Debug, Default)]
pub struct ProtoBackend;

impl Backend for ProtoBackend {
    fn narrate(&self, _api: &mut Api) -> Result<(), ValhallaError> {
        Ok(())
    }
    fn serialize_directions(&self, api: &mut Api) -> Vec<u8> {
        pbf(api)
    }
    fn serialize_matrix(&self, api: &mut Api) -> Vec<u8> {
        pbf(api)
    }
    fn serialize_isochrones(
        &self,
        api: &mut Api,
        _intervals: &mut [ContourInterval],
        _grid: &GriddedData<2>,
    ) -> Result<Vec<u8>, ValhallaError> {
        Ok(pbf(api))
    }
    fn serialize_expansion(&self, api: &mut Api, _algo: &str) -> Vec<u8> {
        pbf(api)
    }
    fn serialize_status(&self, api: &mut Api) -> Vec<u8> {
        pbf(api)
    }
    fn serialize_trace_attributes(
        &self,
        api: &mut Api,
        _controller: &AttributesController,
        _results: &[MapMatchResult],
    ) -> Vec<u8> {
        pbf(api)
    }
    fn serialize_locate(&self, api: &Api, _reader: &GraphReader) -> String {
        format!(
            "{} locations",
            api.options.as_ref().map_or(0, |o| o.locations.len())
        )
    }
    fn serialize_height(&self, _api: &Api, heights: &[f64], _ranges: &[f64]) -> String {
        format!("{heights:?}")
    }
    fn serialize_transit_available(&self, api: &Api) -> String {
        let flags: Vec<bool> = api
            .options
            .as_ref()
            .map(|o| o.locations.iter().map(|l| l.transit_available).collect())
            .unwrap_or_default();
        format!("{flags:?}")
    }
    fn serialize_error(&self, error: &ValhallaError, api: &mut Api) -> Vec<u8> {
        worker::service::record_error(error, api);
        format!(
            r#"{{"error_code":{},"error":"{}","status_code":{}}}"#,
            error.code, error.message, error.http_code
        )
        .into_bytes()
    }
}
