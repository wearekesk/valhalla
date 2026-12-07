//! Port of `src/mjolnir/valhalla_build_admins.cc`. The database is written as `FlatGeobuf` to
//! `mjolnir.admin` (whatever its extension); tile building reads either format.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, VERSION, parse_common_args};

const PROGRAM: &str = "valhalla_build_admins";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!(
        "{PROGRAM} {VERSION}\n\n\
         valhalla_build_admins is a program that creates a administrative database from \n\
         one or multiple osm.pbf files. The admin db is used during graph building to enrich \n\
         nodes and edges."
    )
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
    let config = match parse_common_args(PROGRAM, &help, &args.common, None) {
        Ok(Some(c)) => c,
        Ok(None) => return ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    if args.input_files.is_empty() {
        eprintln!("Input file is required\n\n{help}");
        return ExitCode::FAILURE;
    }
    let mjolnir = match config.get_child("mjolnir") {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match mjolnir::adminbuilder::build_admin_from_pbf(&mjolnir, &args.input_files) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
