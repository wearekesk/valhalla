//! Port of `src/mjolnir/valhalla_build_landmarks.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, VERSION};

const PROGRAM: &str = "valhalla_build_landmarks";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nBuilds a landmark database from one or more OSM PBF files.")
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
    /// OSM PBF file(s)
    #[arg(value_name = "OSM PBF file(s)")]
    input_files: Vec<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let help = Args::command().render_help().to_string();
    cli::run(PROGRAM, &help, &args.common, None, |config| {
        if args.input_files.is_empty() {
            return Err("Input file is required".to_string());
        }
        let pt = config.get_child("mjolnir").map_err(|e| e.to_string())?;
        match mjolnir::landmarks::build_landmark_from_pbf(&pt, &args.input_files) {
            Ok(true) => Ok(()),
            Ok(false) => Err("Failed to build landmark database".to_string()),
            Err(e) => Err(e.to_string()),
        }
    })
}
