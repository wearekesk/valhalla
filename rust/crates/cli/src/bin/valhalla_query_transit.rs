//! Port of `src/mjolnir/valhalla_query_transit.cc`.

use std::process::ExitCode;

use clap::{CommandFactory, Parser};
use cli::VERSION;
use mjolnir::query_transit::{QueryTransitOptions, query_transit};

const PROGRAM: &str = "valhalla_query_transit";

#[derive(Parser, Debug)]
#[command(name = PROGRAM, disable_version_flag = true, about = format!("{PROGRAM} {VERSION}"))]
struct Args {
    /// Print the version of this software.
    #[arg(short = 'v', long = "version")]
    version: bool,
    /// Origin latitude
    #[arg(long = "o_lat", allow_negative_numbers = true)]
    o_lat: Option<f64>,
    /// Origin longitude
    #[arg(long = "o_lng", allow_negative_numbers = true)]
    o_lng: Option<f64>,
    /// Destination latitude
    #[arg(long = "d_lat", allow_negative_numbers = true, default_value_t = 0.0)]
    d_lat: f64,
    /// Destination longitude
    #[arg(long = "d_lng", allow_negative_numbers = true, default_value_t = 0.0)]
    d_lng: f64,
    /// Origin `OneStop` ID
    #[arg(short = 'o', long = "o_onestop_id")]
    o_onestop_id: Option<String>,
    /// Destination `OneStop` ID
    #[arg(short = 'd', long = "d_onestop_id", default_value = "")]
    d_onestop_id: String,
    /// Trip ID
    #[arg(short = 'i', long = "tripid", default_value_t = 0)]
    tripid: i32,
    /// Time
    #[arg(short = 't', long = "time", default_value = "")]
    time: String,
    /// Config path
    #[arg(short = 'c', long = "config")]
    config: Option<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    if args.version {
        println!("{VERSION}");
        return ExitCode::SUCCESS;
    }
    let help = Args::command().render_help().to_string();
    let Some(config) = args
        .config
        .as_deref()
        .and_then(|p| config::Config::from_path(p).ok())
    else {
        eprintln!("Configuration is required\n\n{help}\n\n");
        return ExitCode::FAILURE;
    };
    cli::init_logging();
    let (Some(o_onestop_id), Some(o_lat), Some(o_lng)) =
        (args.o_onestop_id.clone(), args.o_lat, args.o_lng)
    else {
        let missing = if args.o_onestop_id.is_none() {
            "o_onestop_id"
        } else if args.o_lat.is_none() {
            "o_lat"
        } else {
            "o_lng"
        };
        eprintln!("The <{missing}> argument was not provided, but is mandatory\n\n{help}");
        return ExitCode::FAILURE;
    };
    let opts = QueryTransitOptions {
        o_lat,
        o_lng,
        d_lat: args.d_lat,
        d_lng: args.d_lng,
        o_onestop_id,
        d_onestop_id: args.d_onestop_id,
        tripid: args.tripid,
        time: args.time,
    };
    let transit_dir = config.get_optional::<String>("mjolnir.transit_dir");
    match query_transit(transit_dir.as_deref(), &opts) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}
