//! Port of `src/mjolnir/valhalla_build_tiles.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION, parse_common_args};
use mjolnir::util::{BuildStage, string_to_buildstage};

const PROGRAM: &str = "valhalla_build_tiles";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!(
        "{PROGRAM} {VERSION}\n\n\
         a program that creates the route graph\nfrom one or multiple osm.pbf extract(s)"
    )
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
    /// Starting stage of the build pipeline
    #[arg(short = 's', long = "start", default_value = "initialize")]
    start: String,
    /// End stage of the build pipeline
    #[arg(short = 'e', long = "end", default_value = "cleanup")]
    end: String,
    #[command(flatten)]
    concurrency: ConcurrencyArgs,
    /// OSM PBF file(s)
    #[arg(value_name = "OSM PBF file(s)")]
    input_files: Vec<String>,
}

fn list_stages() {
    println!("Valid stages are:");
    for stage in BuildStage::ALL {
        println!("    {stage}");
    }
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
    let start = string_to_buildstage(&args.start);
    if start == BuildStage::Invalid {
        list_stages();
        eprintln!("Invalid start stage, see above");
        return ExitCode::FAILURE;
    }
    let end = string_to_buildstage(&args.end);
    if end == BuildStage::Invalid {
        list_stages();
        eprintln!("Invalid end stage, see above");
        return ExitCode::FAILURE;
    }
    tracing::info!("Start stage = {start} End stage = {end}");
    if start > end {
        list_stages();
        eprintln!("Starting build stage is after ending build stage in pipeline, see above");
        return ExitCode::FAILURE;
    }
    if args.input_files.is_empty()
        && start <= BuildStage::ParseNodes
        && end >= BuildStage::ParseWays
    {
        eprintln!("Input file is required\n\n{help}\n\n");
        return ExitCode::FAILURE;
    }
    match mjolnir::build_tile_set::build_tile_set(&config, &args.input_files, start, end) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}
