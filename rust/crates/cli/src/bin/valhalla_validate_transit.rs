//! Port of `src/mjolnir/valhalla_validate_transit.cc`. As in C++, two trailing arguments select
//! the mode: `validate <test file>` checks one-stop tests against the transit tiles, `build <log
//! file>` turns route test results into a test file on stdout.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::{CommonArgs, ConcurrencyArgs, VERSION};
use mjolnir::validatetransit;

const PROGRAM: &str = "valhalla_validate_transit";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = format!("{PROGRAM} {VERSION}\n\nvalhalla_validate_transit is a program that validates the transit graph and schedule at a particular time. It will not use the route tiles at all. It will only the transit tiles.")
)]
struct Args {
    #[command(flatten)]
    common: CommonArgs,
    #[command(flatten)]
    concurrency: ConcurrencyArgs,
    /// `validate` or `build`, followed by the test or log file
    #[arg(num_args = 0..=2)]
    mode: Vec<String>,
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
            let [mode, file] = &args.mode[..] else {
                return Ok(());
            };
            match mode.as_str() {
                "validate" => {
                    let mut tests = validatetransit::parse_test_file(Path::new(file));
                    validatetransit::sort_tests(&mut tests);
                    if validatetransit::validate(&config, &BTreeSet::new(), &tests)
                        .map_err(|e| e.to_string())?
                    {
                        Ok(())
                    } else {
                        Err("transit validation failed".to_string())
                    }
                }
                "build" => {
                    for line in validatetransit::parse_log_file(Path::new(file)) {
                        println!("{line}");
                    }
                    Ok(())
                }
                _ => Ok(()),
            }
        },
    )
}
