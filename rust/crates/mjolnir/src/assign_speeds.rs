//! Library side of `src/mjolnir/valhalla_assign_speeds.cc`: re-assigns default edge speeds of an
//! existing tileset from `mjolnir.default_speeds_config`.

use std::path::Path;

use graph_reader::GraphReader;
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::graphtilebuilder::GraphTileBuilder;
use crate::speed_assigner::SpeedAssigner;

/// Removes `mjolnir.tile_extract`, `tile_url` and `traffic_extract` so tiles come from `tile_dir`.
pub fn tile_dir_only(config: &config::Config) -> Result<config::Config> {
    let mut v = config.as_value().clone();
    if let Some(m) = v
        .get_mut("mjolnir")
        .and_then(serde_json::Value::as_object_mut)
    {
        m.remove("tile_extract");
        m.remove("tile_url");
        m.remove("traffic_extract");
    }
    Ok(config::Config::from_value(v)?)
}

/// Runs the tool: returns `(assigned, total)` edge counts and refreshes the tileset build id.
pub fn run(config: &config::Config) -> Result<(usize, usize)> {
    let config = tile_dir_only(config)?;
    let mjolnir = config.get_child("mjolnir")?;
    let reader = GraphReader::new(&mjolnir).map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    let assigner = SpeedAssigner::new(
        config
            .get_optional::<String>("mjolnir.default_speeds_config")
            .as_deref(),
    );
    let infer_turn_channels: bool = config.get("mjolnir.data_processing.infer_turn_channels")?;
    let tile_dir = config.get::<String>("mjolnir.tile_dir")?;
    let mut tileset = reader.get_tile_set();
    tileset.sort();

    let threads = config
        .get_optional::<u32>("mjolnir.concurrency")
        .map_or_else(
            || std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
            |c| c as usize,
        )
        .max(1);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;

    // only end node density and admin are read from other tiles and those never change here, so
    // each tile is rewritten as soon as it is done
    let updates: Vec<Result<(usize, usize)>> = pool.install(|| {
        tileset
            .par_iter()
            .map(|&tile_id| {
                let Some(tile) = reader.get_graph_tile(tile_id) else {
                    return Ok((0, 0));
                };
                if tile.header().directededgecount() == 0 {
                    return Ok((0, 0));
                }
                let mut edges = tile.directed_edges().to_vec();
                let (mut assigned, mut total) = (0usize, 0usize);
                for edge in &mut edges {
                    let end_tile = reader.get_graph_tile(edge.endnode()).ok_or_else(|| {
                        MjolnirError::Runtime(format!(
                            "Failed to get tile {}",
                            edge.endnode().tile_base()
                        ))
                    })?;
                    let node = end_tile.node(edge.endnode().id() as usize)?;
                    let admin = end_tile.admin(node.admin_index() as usize)?;
                    assigned += usize::from(assigner.update_speed(
                        edge,
                        node.density(),
                        infer_turn_channels,
                        &admin.country_iso(),
                        &admin.state_iso(),
                    ));
                    total += 1;
                }
                let mut b = GraphTileBuilder::new(&tile_dir, tile_id, false, true)?;
                b.update(tile.nodes(), &edges)?;
                Ok((assigned, total))
            })
            .collect()
    });

    let (mut assigned, mut total) = (0usize, 0usize);
    for u in updates {
        let (a, t) = u?;
        assigned += a;
        total += t;
    }
    tracing::info!("Assigned speeds to {assigned} edges in total out of {total}");
    crate::util::set_tileset_build_id(Path::new(&tile_dir))?;
    Ok((assigned, total))
}
