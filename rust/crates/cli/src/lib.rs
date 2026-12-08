//! Shared argument handling for the `valhalla_*` tools: the port of `src/argparse_utils.h`.

use std::path::Path;

use config::Config;

/// `VALHALLA_PRINT_VERSION`.
pub const VERSION: &str = baldr::graph_tile_header::VALHALLA_VERSION;

/// The options every tool shares (`-h` comes from clap; `-v` replaces clap's `-V`, so tools set
/// `disable_version_flag = true`).
#[derive(clap::Args, Debug, Clone, Default)]
pub struct CommonArgs {
    /// Print the version of this software.
    #[arg(short = 'v', long = "version")]
    pub version: bool,
    /// Path to the json configuration file.
    #[arg(short = 'c', long = "config")]
    pub config: Option<String>,
    /// Inline JSON config
    #[arg(short = 'i', long = "inline-config")]
    pub inline_config: Option<String>,
}

/// `-j, --concurrency` for tools that multi-thread.
#[derive(clap::Args, Debug, Clone, Default)]
pub struct ConcurrencyArgs {
    /// Number of threads to use. Defaults to all threads.
    #[arg(short = 'j', long = "concurrency")]
    pub concurrency: Option<u32>,
}

/// Logs go to stderr so tools that write data to stdout stay pipeable; `RUST_LOG` overrides the
/// default `info` level.
pub fn init_logging() {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}

/// `parse_common_args`: `Ok(None)` when the tool should exit successfully (`--version`), the
/// loaded config otherwise. `-j` sizes the global rayon pool that every build stage runs on;
/// without it the pool uses `RAYON_NUM_THREADS`, else all cores.
///
/// # Errors
/// The message to print (with the help text) when no valid configuration was given.
pub fn parse_common_args(
    program: &str,
    help: &str,
    common: &CommonArgs,
    concurrency: Option<&ConcurrencyArgs>,
) -> Result<Option<Config>, String> {
    if common.version {
        println!("{VERSION}");
        return Ok(None);
    }
    let config = if let Some(inline) = &common.inline_config {
        let value: serde_json::Value =
            serde_json::from_str(inline).map_err(|e| format!("Invalid inline config: {e}"))?;
        Config::from_value(value).map_err(|e| e.to_string())?
    } else if let Some(path) = common.config.as_deref().filter(|p| Path::new(p).is_file()) {
        Config::from_path(path).map_err(|e| e.to_string())?
    } else {
        return Err(format!("Configuration is required\n\n{help}\n\n"));
    };
    init_logging();

    if config.contains("mjolnir.concurrency") {
        tracing::warn!("mjolnir.concurrency is ignored; use -j to limit the threads");
    }
    if let Some(c) = concurrency {
        if let Some(threads) = c.concurrency
            && let Err(e) = rayon::ThreadPoolBuilder::new()
                .num_threads(usize::try_from(threads.max(1)).unwrap_or(usize::MAX))
                .build_global()
        {
            tracing::warn!("-j {threads} not applied: {e}");
        }
        tracing::info!(
            "Running {program} with {} thread(s).",
            rayon::current_num_threads()
        );
    }
    Ok(Some(config))
}

/// Shared `main` body: parses the common arguments, runs `body` with the config and maps the
/// outcome to an exit code (errors are logged like the C++ `LOG_ERROR(e.what())`).
pub fn run(
    program: &str,
    help: &str,
    common: &CommonArgs,
    concurrency: Option<&ConcurrencyArgs>,
    body: impl FnOnce(Config) -> Result<(), String>,
) -> std::process::ExitCode {
    let config = match parse_common_args(program, help, common, concurrency) {
        Ok(Some(c)) => c,
        Ok(None) => return std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match body(config) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            std::process::ExitCode::FAILURE
        }
    }
}
