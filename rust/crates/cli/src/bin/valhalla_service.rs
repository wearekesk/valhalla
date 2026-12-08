//! Port of `src/valhalla_service.cc`: `CONFIG_JSON [CONCURRENCY]` runs the HTTP service,
//! `CONFIG_JSON ACTION JSON_REQUEST` answers one request on stdout.

use std::io::Write as _;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{CommandFactory, Parser};
use cli::VERSION;
use valhalla::Actor;

const PROGRAM: &str = "valhalla_service";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    override_usage = format!("{PROGRAM} CONFIG_JSON [CONCURRENCY] or CONFIG_JSON ACTION JSON_REQUEST"),
    about = format!("{PROGRAM} {VERSION}\n\na program to run a multi-threaded Valhalla HTTP service")
)]
#[allow(clippy::struct_field_names)] // `pos_args` names the positional in clap's help
struct Args {
    /// Print the version of this software.
    #[arg(short = 'v', long = "version")]
    version: bool,
    /// Accepted for compatibility: workers always share memory in this service.
    #[arg(long = "inproc-sockets", default_value_t = true, action = clap::ArgAction::Set)]
    inproc_sockets: bool,
    /// positional arguments
    pos_args: Vec<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let help = Args::command().render_help().to_string();
    if args.version {
        println!("{VERSION}");
        return ExitCode::SUCCESS;
    }
    if args.pos_args.is_empty() || args.pos_args.len() > 3 {
        eprintln!("[FATAL] Too many or few arguments, see --help:\n");
        println!("{help}");
        return ExitCode::FAILURE;
    }
    let config = match config::Config::from_path(&args.pos_args[0]) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{e}");
            println!("{help}");
            return ExitCode::FAILURE;
        }
    };
    // program output goes to stdout only, so logs go to stderr; spans are exported until
    // `_telemetry` drops
    let _telemetry = service::telemetry::init(Some(&config));

    // one shot direct request mode
    if args.pos_args.len() == 3 {
        let mut actor = match Actor::new(&config, None) {
            Ok(a) => a,
            Err(e) => {
                tracing::error!("{e}");
                return ExitCode::FAILURE;
            }
        };
        let out = service::one_shot(&mut actor, &args.pos_args[1], &args.pos_args[2]);
        if !out.stderr.is_empty() {
            eprintln!("{}", out.stderr);
        }
        if !out.stdout.is_empty() || out.stderr.is_empty() {
            let mut stdout = std::io::stdout().lock();
            let _ = stdout.write_all(&out.stdout);
            let _ = stdout.write_all(b"\n");
        }
        return if out.exit_code == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }

    let concurrency = match args.pos_args.get(1).map(|c| c.parse::<usize>()) {
        None => None,
        Some(Ok(c)) => Some(c),
        Some(Err(e)) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match service::run_http(&config, concurrency, |config, reader| {
        Actor::new(config, Some(Arc::clone(&reader)))
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}
