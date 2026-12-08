//! Port of `src/mjolnir/valhalla_add_predicted_traffic.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION};

const PROGRAM: &str = "valhalla_add_predicted_traffic";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nAdds predicted traffic to valhalla tiles.")
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
    #[command(flatten)]
    concurrency: ConcurrencyArgs,
    /// Output summary information about traffic coverage for the tile set
    #[arg(short = 's', long = "summary")]
    summary: bool,
    /// Traffic tile dir
    #[arg(
        short = 't',
        long = "traffic-tile-dir",
        value_name = "Traffic tile dir"
    )]
    traffic_tile_dir_opt: Option<String>,
    /// Traffic tile dir
    #[arg(value_name = "Traffic tile dir")]
    traffic_tile_dir: Option<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let help = Args::command().render_help().to_string();
    let Some(traffic_tile_dir) = args
        .traffic_tile_dir
        .clone()
        .or_else(|| args.traffic_tile_dir_opt.clone())
    else {
        println!("You must provide a tile directory to read the csv tiles from.");
        return ExitCode::SUCCESS;
    };
    cli::run(
        PROGRAM,
        &help,
        &args.common,
        Some(&args.concurrency),
        |config| {
            let tile_dir: String = config.get("mjolnir.tile_dir").map_err(|e| e.to_string())?;
            mjolnir::add_predicted_speeds::process_traffic_tiles(
                std::path::Path::new(&tile_dir),
                std::path::Path::new(&traffic_tile_dir),
                args.summary,
                &config,
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
        },
    )
}
