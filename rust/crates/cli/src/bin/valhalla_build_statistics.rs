//! Port of `src/mjolnir/valhalla_build_statistics.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION};

const PROGRAM: &str = "valhalla_build_statistics";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nGenerates statistics about the graph.")
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
    #[command(flatten)]
    concurrency: ConcurrencyArgs,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let help = Args::command().render_help().to_string();
    cli::run(
        PROGRAM,
        &help,
        &args.common,
        Some(&args.concurrency),
        |config| {
            mjolnir::statistics::build_statistics(&config, std::path::Path::new("."))
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    )
}
