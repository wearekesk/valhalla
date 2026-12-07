//! Port of `src/mjolnir/valhalla_ingest_transit.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION, parse_common_args};

const PROGRAM: &str = "valhalla_ingest_transit";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!(
        "{PROGRAM} {VERSION}\n\n\
         a program that reads GTFS data. It converts a directory of transit feeds into protobuf tiles."
    )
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
    let config = match parse_common_args(PROGRAM, &help, &args.common, Some(&args.concurrency)) {
        Ok(Some(c)) => c,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let result = mjolnir::ingest_transit::ingest_transit(&config)
        .and_then(|dangling| mjolnir::ingest_transit::stitch_transit(&config, &dangling));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}
