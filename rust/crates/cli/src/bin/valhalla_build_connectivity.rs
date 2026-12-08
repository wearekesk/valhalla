//! Port of `src/mjolnir/valhalla_build_connectivity.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, VERSION};

const PROGRAM: &str = "valhalla_build_connectivity";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nGenerates a connectivity map of the routing graph.")
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let help = Args::command().render_help().to_string();
    cli::run(PROGRAM, &help, &args.common, None, |config| {
        mjolnir::connectivity::build_connectivity(&config, std::path::Path::new("."))
            .map_err(|e| e.to_string())
    })
}
