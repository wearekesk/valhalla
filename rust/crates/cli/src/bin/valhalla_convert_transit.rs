//! Port of `src/mjolnir/valhalla_convert_transit.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION};

const PROGRAM: &str = "valhalla_convert_transit";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nReads transit data protobuf tiles and converts them into Valhalla transit graph tiles.")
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
            let tiles =
                mjolnir::convert_transit::convert_transit(&config).map_err(|e| e.to_string())?;
            tracing::info!("Converted {} transit tiles", tiles.len());
            Ok(())
        },
    )
}
