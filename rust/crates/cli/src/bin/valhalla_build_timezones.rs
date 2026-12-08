//! Port of `scripts/valhalla_build_timezones`.
//!
//! Like the script, with no arguments it downloads timezone-boundary-builder's
//! `timezones-with-oceans-1970.shapefile.zip` (release 2026f), builds the timezone database and
//! writes it to stdout (progress goes to stderr). The database is `FlatGeobuf` instead of
//! `SpatiaLite`; tile building reads either. `--zip` uses an already downloaded archive and
//! `--output` writes to a file instead of stdout. Downloading needs the `http` feature.

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use mjolnir::timezonebuilder::{build_timezones, timezone_zip_url};

const PROGRAM: &str = "valhalla_build_timezones";

#[derive(Parser, Debug)]
#[command(
    name = PROGRAM,
    disable_version_flag = true,
    about = "Builds the timezone database (FlatGeobuf) from the timezone-boundary-builder \
             shapefile and writes it to stdout."
)]
struct Args {
    /// Print the version of this software.
    #[arg(short = 'v', long = "version")]
    version: bool,
    /// Use this timezones-with-oceans-1970.shapefile.zip instead of downloading it.
    #[arg(short = 'z', long = "zip")]
    zip: Option<PathBuf>,
    /// Write the database here instead of to stdout.
    #[arg(short = 'o', long = "output")]
    output: Option<PathBuf>,
    /// Only download the shapefile zip to this path (for caching), build nothing.
    #[arg(long = "download-only", value_name = "ZIP", conflicts_with_all = ["zip", "output"])]
    download_only: Option<PathBuf>,
}

#[cfg(not(feature = "http"))]
fn download(_dest: &std::path::Path) -> Result<(), String> {
    Err(format!(
        "error: built without the `http` feature; download {} and pass it with --zip",
        timezone_zip_url()
    ))
}

#[cfg(feature = "http")]
fn download(dest: &std::path::Path) -> Result<(), String> {
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        // ring is the one C crypto dependency the port allows
        #[allow(deprecated)]
        let _ = rustls::crypto::CryptoProvider::install_default(
            rustls::crypto::ring::default_provider(),
        );
    }
    let url = timezone_zip_url();
    eprintln!("downloading timezone polygon file.");
    let mut resp = reqwest::blocking::Client::builder()
        .timeout(None)
        .build()
        .and_then(|c| c.get(&url).send())
        .and_then(reqwest::blocking::Response::error_for_status)
        .map_err(|e| format!("error: curl failed for {url}: {e}"))?;
    let mut file = std::fs::File::create(dest).map_err(|e| e.to_string())?;
    resp.copy_to(&mut file)
        .map_err(|e| format!("error: curl failed for {url}: {e}"))?;
    Ok(())
}

fn run(args: &Args) -> Result<(), String> {
    if let Some(dest) = &args.download_only {
        return download(dest);
    }
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let zip = if let Some(z) = &args.zip {
        z.clone()
    } else {
        let z = tmp.path().join(mjolnir::timezonebuilder::TIMEZONE_ZIP_NAME);
        download(&z)?;
        z
    };
    let out = args
        .output
        .clone()
        .unwrap_or_else(|| tmp.path().join("tz.fgb"));
    build_timezones(&zip, &out).map_err(|e| format!("error: {e}"))?;
    if args.output.is_none() {
        let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
        let mut stdout = std::io::stdout().lock();
        stdout.write_all(&bytes).map_err(|e| e.to_string())?;
        stdout.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let args = Args::parse();
    if args.version {
        println!("{}", cli::VERSION);
        return ExitCode::SUCCESS;
    }
    cli::init_logging();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
