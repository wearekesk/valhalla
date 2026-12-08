//! Port of `src/mjolnir/valhalla_add_elevation.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION};

const PROGRAM: &str = "valhalla_add_elevation";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nAdds elevation to the edges of the given tiles.")
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
    #[command(flatten)]
    concurrency: ConcurrencyArgs,
    /// Tiles to add elevations to
    #[arg(short = 't', long = "tiles", num_args = 1..)]
    tiles: Vec<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let help = Args::command().render_help().to_string();
    if args.tiles.is_empty() {
        eprintln!("No tile file is provided\n\n{help}\n\n");
        return ExitCode::FAILURE;
    }
    let mut any_valid = false;
    for tile in &args.tiles {
        if std::path::Path::new(tile).is_file() {
            any_valid = true;
        } else {
            eprintln!("Invalid tile file: {tile}");
        }
    }
    if !any_valid {
        eprintln!("All tile files are invalid\n\n{help}\n\n");
        return ExitCode::FAILURE;
    }
    cli::run(
        PROGRAM,
        &help,
        &args.common,
        Some(&args.concurrency),
        |config| {
            let mut tiles = args.tiles.clone();
            tiles.sort();
            tiles.dedup();
            let ids = mjolnir::elevationbuilder::add_elevation_tile_ids(&config, &tiles)
                .map_err(|e| e.to_string())?;
            if ids.is_empty() {
                return Err("Failed to load tiles".to_string());
            }
            let mut root = config.as_value().clone();
            if let Some(o) = root.as_object_mut() {
                o.remove("statsd");
            }
            let config = config::Config::from_value(root).map_err(|e| e.to_string())?;
            mjolnir::elevationbuilder::build_tiles(&config, ids).map_err(|e| e.to_string())?;
            mjolnir::util::BuildStats::get()
                .log_stage(mjolnir::util::BuildStage::Elevation, &config);
            let tile_dir: String = config.get("mjolnir.tile_dir").map_err(|e| e.to_string())?;
            mjolnir::util::set_tileset_build_id(std::path::Path::new(&tile_dir))
                .map_err(|e| e.to_string())
        },
    )
}
