//! Port of `src/mjolnir/valhalla_add_landmarks.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION};

const PROGRAM: &str = "valhalla_add_landmarks";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nAdds landmarks from the landmark database to the tiles.")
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
            let pt = config.get_child("mjolnir").map_err(|e| e.to_string())?;
            mjolnir::landmarks::add_landmarks(&pt)
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    )
}
