//! Port of `src/mjolnir/valhalla_ways_to_edges.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, VERSION};

const PROGRAM: &str = "valhalla_ways_to_edges";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nCreates a file of OSM way ids to edge ids.")
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let help = Args::command().render_help().to_string();
    cli::run(PROGRAM, &help, &args.common, None, |config| {
        mjolnir::way_edges_processor::ways_to_edges(&config)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })
}
