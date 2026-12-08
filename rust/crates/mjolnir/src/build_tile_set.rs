//! `build_tile_set` from `src/mjolnir/util.cc`: runs the tile build pipeline between two stages.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use baldr::{GraphId, TileHierarchy};
use config::Config;

use crate::error::{MjolnirError, Result};
use crate::osmdata::OSMData;
use crate::pbfgraphparser::PBFGraphParser;
use crate::util::{
    ACCESS_FILE, BSS_NODES_FILE, BuildStage, BuildStats, CR_FROM_FILE, CR_TO_FILE,
    EDGE_NODE_IDS_FILE, EDGE_SHAPES_FILE, EDGES_FILE, LINGUISTIC_NODE_FILE, NEW_TO_OLD_FILE,
    NODES_FILE, OLD_TO_NEW_FILE, TILE_MANIFEST_FILE, TileManifest, WAY_NODES_FILE, WAYS_FILE,
    set_tileset_build_id,
};
use crate::{
    areabuilder, bssbuilder, elevationbuilder, graphbuilder, graphenhancer, graphfilter,
    graphvalidator, hierarchybuilder, restrictionbuilder, shortcutbuilder, transitbuilder,
};

fn io(p: &Path, e: std::io::Error) -> MjolnirError {
    MjolnirError::io(p.display().to_string(), e)
}

fn remove_temp_file(p: &Path) {
    if p.exists() {
        let _ = std::fs::remove_file(p);
    }
}

fn remove_dir_if_non_empty(dir: &Path) -> Result<()> {
    if dir.exists()
        && std::fs::read_dir(dir)
            .map_err(|e| io(dir, e))?
            .next()
            .is_some()
    {
        tracing::warn!("Non-empty {} will be purged of tiles", dir.display());
        std::fs::remove_dir_all(dir).map_err(|e| io(dir, e))?;
    }
    Ok(())
}

/// The config with `mjolnir.tile_extract`, `tile_url` and `traffic_extract` removed: tiles are
/// only ever built into the tile dir.
fn tile_dir_only_config(original: &Config) -> Result<Config> {
    let mut root = original.as_value().clone();
    if let Some(m) = root
        .get_mut("mjolnir")
        .and_then(serde_json::Value::as_object_mut)
    {
        m.remove("tile_extract");
        m.remove("tile_url");
        m.remove("traffic_extract");
    }
    Ok(Config::from_value(root)?)
}

/// `build_tile_set(config, input_files, start_stage, end_stage)`.
pub fn build_tile_set(
    original_config: &Config,
    input_files: &[String],
    start_stage: BuildStage,
    end_stage: BuildStage,
) -> Result<bool> {
    let _timer = crate::util::ScopedTimer::new("src/mjolnir/util.cc", "build_tile_set");
    if input_files.len() > 1 {
        tracing::warn!(
            "Tile building using more than one osm.pbf extract is discouraged. Consider merging the extracts into one file. See this issue for more info: https://github.com/valhalla/valhalla/issues/3925 "
        );
    }
    let config = tile_dir_only_config(original_config)?;
    let mjolnir = config.get_child("mjolnir")?;
    let mut tile_dir: String = config.get("mjolnir.tile_dir")?;
    if !tile_dir.ends_with(std::path::MAIN_SEPARATOR) {
        tile_dir.push(std::path::MAIN_SEPARATOR);
    }
    let dir = PathBuf::from(&tile_dir);

    if start_stage == BuildStage::Initialize {
        for level in TileHierarchy::levels() {
            remove_dir_if_non_empty(&dir.join(level.level.to_string()))?;
        }
        remove_dir_if_non_empty(&dir.join(TileHierarchy::get_transit_level().level.to_string()))?;
        std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
    }

    let log_stage = |stage: BuildStage| {
        BuildStats::get().log_stage(stage, &config);
    };
    log_stage(BuildStage::Initialize);

    let f = |name: &str| format!("{tile_dir}{name}");
    let ways_bin = f(WAYS_FILE);
    let way_nodes_bin = f(WAY_NODES_FILE);
    let edge_shapes_bin = f(EDGE_SHAPES_FILE);
    let edge_node_ids_bin = f(EDGE_NODE_IDS_FILE);
    let nodes_bin = f(NODES_FILE);
    let edges_bin = f(EDGES_FILE);
    let tile_manifest = f(TILE_MANIFEST_FILE);
    let access_bin = f(ACCESS_FILE);
    let bss_nodes_bin = f(BSS_NODES_FILE);
    let linguistic_node_bin = f(LINGUISTIC_NODE_FILE);
    let cr_from_bin = f(CR_FROM_FILE);
    let cr_to_bin = f(CR_TO_FILE);
    let new_to_old_bin = f(NEW_TO_OLD_FILE);
    let old_to_new_bin = f(OLD_TO_NEW_FILE);

    let runs = |stage: BuildStage| start_stage <= stage && stage <= end_stage;
    let mut osm_data = OSMData::default();

    if runs(BuildStage::ParseWays) {
        osm_data = PBFGraphParser::parse_ways(
            &mjolnir,
            input_files,
            &ways_bin,
            &way_nodes_bin,
            &access_bin,
        )?;
        if end_stage <= BuildStage::Enhance {
            osm_data.write_to_temp_files(&tile_dir)?;
        }
        log_stage(BuildStage::ParseWays);
    }

    if runs(BuildStage::ParseRelations) {
        PBFGraphParser::parse_relations(
            &mjolnir,
            input_files,
            &cr_from_bin,
            &cr_to_bin,
            &mut osm_data,
        )?;
        if end_stage <= BuildStage::Enhance {
            osm_data.write_to_temp_files(&tile_dir)?;
        }
        log_stage(BuildStage::ParseRelations);
    }

    let pedestrian_areas = config.get_or("mjolnir.pedestrian_areas", false)
        && config.get_or("mjolnir.include_pedestrian", true);
    if runs(BuildStage::ParseAreaWays) {
        if pedestrian_areas {
            PBFGraphParser::parse_area_ways(
                &mjolnir,
                input_files,
                &ways_bin,
                &way_nodes_bin,
                &mut osm_data,
            )?;
            if end_stage <= BuildStage::Enhance {
                osm_data.write_to_temp_files(&tile_dir)?;
            }
        }
        log_stage(BuildStage::ParseAreaWays);
    }

    if runs(BuildStage::ParseNodes) {
        PBFGraphParser::parse_nodes(
            &mjolnir,
            input_files,
            &way_nodes_bin,
            &bss_nodes_bin,
            &linguistic_node_bin,
            &mut osm_data,
        )?;
        if end_stage <= BuildStage::Enhance {
            osm_data.write_to_temp_files(&tile_dir)?;
        }
        log_stage(BuildStage::ParseNodes);
    }

    if runs(BuildStage::BuildAreas) {
        if pedestrian_areas {
            areabuilder::build_areas(
                &mjolnir,
                Path::new(&ways_bin),
                Path::new(&way_nodes_bin),
                &mut osm_data,
            )?;
            if end_stage <= BuildStage::Enhance {
                osm_data.write_to_temp_files(&tile_dir)?;
            }
        }
        log_stage(BuildStage::BuildAreas);
    }

    let p = |s: &String| PathBuf::from(s);
    let mut tiles: BTreeMap<GraphId, usize> = BTreeMap::new();
    if runs(BuildStage::ConstructEdges) {
        if start_stage == BuildStage::ConstructEdges {
            osm_data.read_from_temp_files(&tile_dir)?;
        }
        tiles = graphbuilder::build_edges(
            &config,
            &p(&ways_bin),
            &p(&way_nodes_bin),
            &p(&nodes_bin),
            &p(&edges_bin),
        )?;
        TileManifest {
            tileset: tiles.clone(),
        }
        .log_to_file(&tile_manifest)?;
        log_stage(BuildStage::ConstructEdges);
    }

    if runs(BuildStage::Build) {
        if start_stage == BuildStage::Build {
            osm_data.read_from_temp_files(&tile_dir)?;
            if Path::new(&tile_manifest).exists() {
                tiles = TileManifest::read_from_file(&tile_manifest)?.tileset;
            } else {
                tracing::warn!("Tile manifest not found, rebuilding edges and manifest");
                tiles = graphbuilder::build_edges(
                    &config,
                    &p(&ways_bin),
                    &p(&way_nodes_bin),
                    &p(&nodes_bin),
                    &p(&edges_bin),
                )?;
            }
        }
        graphbuilder::build(
            &config,
            &osm_data,
            &p(&ways_bin),
            &p(&way_nodes_bin),
            &p(&nodes_bin),
            &p(&edges_bin),
            &p(&edge_shapes_bin),
            &p(&edge_node_ids_bin),
            &p(&cr_from_bin),
            &p(&cr_to_bin),
            &p(&linguistic_node_bin),
            &tiles,
        )?;
        log_stage(BuildStage::Build);
    }

    if runs(BuildStage::Enhance) {
        if start_stage == BuildStage::Enhance {
            osm_data.read_from_unique_names_file(&tile_dir)?;
        }
        graphenhancer::enhance(&config, &osm_data, &p(&access_bin))?;
        log_stage(BuildStage::Enhance);
    }

    if runs(BuildStage::Filter) {
        graphfilter::filter(&config)?;
        log_stage(BuildStage::Filter);
    }

    if runs(BuildStage::Transit) {
        transitbuilder::build(&config)?;
        log_stage(BuildStage::Transit);
    }

    if runs(BuildStage::Bss) {
        if start_stage == BuildStage::Bss {
            osm_data.read_from_unique_names_file(&tile_dir)?;
        }
        bssbuilder::build(&config, &osm_data, &p(&bss_nodes_bin))?;
        log_stage(BuildStage::Bss);
    }

    if config.get_or("mjolnir.hierarchy", true) {
        if runs(BuildStage::Hierarchy) {
            hierarchybuilder::build(&config, &p(&new_to_old_bin), &p(&old_to_new_bin))?;
            log_stage(BuildStage::Hierarchy);
        }
        if config.get_or("mjolnir.shortcuts", true) {
            if runs(BuildStage::Shortcuts) {
                shortcutbuilder::build(&config)?;
                log_stage(BuildStage::Shortcuts);
            }
        } else {
            tracing::info!("Skipping shortcut builder");
        }
    } else {
        tracing::info!("Skipping hierarchy builder and shortcut builder");
    }

    if runs(BuildStage::Elevation) {
        elevationbuilder::build(&config)?;
        log_stage(BuildStage::Elevation);
    }

    // complex restrictions must come after elevation: the elevation builder reserializes tiles
    // and complex restrictions cannot be deserialized into builders
    if runs(BuildStage::Restrictions) {
        restrictionbuilder::build(&config, &p(&cr_from_bin), &p(&cr_to_bin))?;
        log_stage(BuildStage::Restrictions);
    }

    if runs(BuildStage::Validate) {
        graphvalidator::validate(&config)?;
        log_stage(BuildStage::Validate);
        set_tileset_build_id(&dir)?;
    }

    if runs(BuildStage::Cleanup) {
        tracing::info!("Cleaning up temporary *.bin files within {tile_dir}");
        for fname in [
            &ways_bin,
            &way_nodes_bin,
            &edge_shapes_bin,
            &edge_node_ids_bin,
            &nodes_bin,
            &edges_bin,
            &access_bin,
            &bss_nodes_bin,
            &cr_from_bin,
            &cr_to_bin,
            &linguistic_node_bin,
            &new_to_old_bin,
            &old_to_new_bin,
            &tile_manifest,
        ] {
            remove_temp_file(Path::new(fname));
        }
        OSMData::cleanup_temp_files(&tile_dir);
        log_stage(BuildStage::Cleanup);
    }
    Ok(true)
}
