//! Port of `scripts/valhalla_build_extract`: tars the tiles of `mjolnir.tile_dir` (or of an
//! existing `mjolnir.tile_extract` with `-e`) with `index.bin` first, optionally restricted to a
//! bounding box, and with `-t` writes the `traffic.tar` skeleton.
//!
//! `--geojson-dir` and `--region` (polygon clipping, Geofabrik download) are not ported; they
//! fail with a clear message.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use baldr::{GraphId, TileHierarchy};
use clap::{ArgAction, Parser};
use tile_store::tar::{Member, TarArchive, build_traffic_extract, write_indexed_tar};

#[derive(Parser, Debug)]
#[command(
    name = "valhalla_build_extract",
    about = "Builds a tar extract from the tiles in mjolnir.tile_dir to the path specified in mjolnir.tile_extract."
)]
struct Args {
    /// Absolute or relative path to the Valhalla config JSON.
    #[arg(short = 'c', long = "config")]
    config: Option<PathBuf>,
    /// Inline JSON config, will override --config JSON if present
    #[arg(short = 'i', long = "inline-config", default_value = "{}")]
    inline_config: String,
    /// If specified, will build an extract from an existing tar file at `mjolnir.tile_extract` and save it to this specified path.
    #[arg(short = 'e', long = "extract-tar")]
    extract_tar: Option<PathBuf>,
    /// Overwrites an output tar file
    #[arg(short = 'O', long = "overwrite")]
    overwrite: bool,
    /// Flag to add a traffic.tar skeleton
    #[arg(short = 't', long = "with-traffic")]
    with_traffic: bool,
    /// If specified, will only archive tiles which are intersecting this bbox. In `minx,miny,maxx,maxy` format.
    #[arg(short = 'b', long = "bbox", conflicts_with_all = ["geojson_dir", "region"])]
    bbox: Option<String>,
    /// Directory with .geojson files used to cut the tile set (not supported by the Rust port)
    #[arg(short = 'g', long = "geojson-dir")]
    geojson_dir: Option<PathBuf>,
    /// Geofabrik region name or ID (not supported by the Rust port)
    #[arg(short = 'r', long = "region", num_args = 1..)]
    region: Option<Vec<String>>,
    /// Accumulative verbosity flags; -v: INFO, -vv: DEBUG
    #[arg(short = 'v', long = "verbosity", action = ArgAction::Count)]
    verbosity: u8,
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::FAILURE
}

/// Merges `patch` into `base` key by key at the top level (Python's `dict.update`).
fn update(base: &mut serde_json::Value, patch: serde_json::Value) {
    if let (Some(b), serde_json::Value::Object(p)) = (base.as_object_mut(), patch) {
        for (k, v) in p {
            b.insert(k, v);
        }
    }
}

fn tile_bbox(name: &str) -> Option<(f64, f64, f64, f64)> {
    let id = GraphId::from_tile_path(name).ok()?;
    let b = TileHierarchy::get_graph_id_bounding_box(&id)?;
    Some((b.minx(), b.miny(), b.maxx(), b.maxy()))
}

fn parse_bbox(s: &str) -> Result<(f64, f64, f64, f64), String> {
    let v: Vec<f64> = s
        .split(',')
        .map(|x| x.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| format!("BBOX {s} is not a comma-separated string of coordinates."))?;
    let [min_x, min_y, max_x, max_y] = v[..] else {
        return Err(format!(
            "BBOX {s} is not a comma-separated string of coordinates."
        ));
    };
    if min_x >= max_x
        || min_x < -180.0
        || max_x > 180.0
        || min_y >= max_y
        || min_y < -90.0
        || max_y > 90.0
    {
        return Err(format!(
            "Bbox invalid: [{min_x}, {min_y}, {max_x}, {max_y}]"
        ));
    }
    Ok((min_x, min_y, max_x, max_y))
}

fn outside(t: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
    (t.0 < b.0 && t.2 < b.0)
        || (t.1 < b.1 && t.3 < b.1)
        || (t.0 > b.2 && t.2 > b.2)
        || (t.1 > b.3 && t.3 > b.3)
}

#[allow(clippy::too_many_lines)]
fn main() -> ExitCode {
    let args = Args::parse();
    cli::init_logging();
    if args.geojson_dir.is_some() || args.region.is_some() {
        return fail(
            "--geojson-dir and --region are not supported by the Rust valhalla_build_extract",
        );
    }
    if args.config.is_none() && args.inline_config == "{}" {
        return fail("No valid config file or inline config used.");
    }
    let mut config = serde_json::json!({});
    if let Some(path) = &args.config {
        match std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        {
            Ok(v) => config = v,
            Err(e) => return fail(format!("Failed to read {}: {e}", path.display())),
        }
    }
    match serde_json::from_str(&args.inline_config) {
        Ok(v) => update(&mut config, v),
        Err(e) => return fail(format!("Invalid inline config: {e}")),
    }
    let mjolnir = &config["mjolnir"];
    let out = args
        .extract_tar
        .clone()
        .or_else(|| mjolnir["tile_extract"].as_str().map(PathBuf::from));
    let Some(out) = out else {
        return fail("No output file path specified in 'mjolnir.tile_extract' or --extract-tar.");
    };
    if out.is_file() && !args.overwrite {
        return fail(format!(
            "File exists. Specify --overwrite to overwrite {}",
            out.display()
        ));
    }
    let tile_dir = PathBuf::from(mjolnir["tile_dir"].as_str().unwrap_or("/dev/null"));
    let extract_in = mjolnir["tile_extract"].as_str().map(PathBuf::from);

    // (name, bytes) of every tile, sorted by path
    let mut tiles: Vec<(String, Vec<u8>)> = Vec::new();
    if let (Some(_), Some(src)) = (
        &args.extract_tar,
        extract_in.as_ref().filter(|p| p.is_file()),
    ) {
        let tar = match TarArchive::open(src) {
            Ok(t) => t,
            Err(e) => return fail(e),
        };
        let bytes = tar.bytes().clone();
        tar.for_each(|name, off, size| {
            if Path::new(name).extension().is_some_and(|e| e == "gph") {
                tiles.push((name.to_string(), bytes[off..off + size].to_vec()));
            }
            true
        });
        tiles.sort_by(|a, b| a.0.cmp(&b.0));
    } else if tile_dir.is_dir() {
        let names = match tile_store::tar::writer::list_dir_tiles(&tile_dir) {
            Ok(n) => n,
            Err(e) => return fail(e),
        };
        for name in names {
            match std::fs::read(tile_dir.join(&name)) {
                Ok(d) => tiles.push((name, d)),
                Err(e) => return fail(format!("{name}: {e}")),
            }
        }
    } else {
        return fail("Can't find valid paths for 'mjolnir.tile_dir' or 'mjolnir.tile_extract'");
    }

    if let Some(b) = &args.bbox {
        let bbox = match parse_bbox(b) {
            Ok(b) => b,
            Err(e) => return fail(e),
        };
        tiles.retain(|(name, _)| tile_bbox(name).is_some_and(|t| !outside(t, bbox)));
    }
    if tiles.is_empty() {
        return fail("Couldn't find usable tiles");
    }
    let members: Vec<Member<'_>> = tiles
        .iter()
        .map(|(name, data)| Member {
            name: name.clone(),
            data: data.as_slice().into(),
        })
        .collect();
    let mtime = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Err(e) = write_indexed_tar(&members, &out, mtime) {
        return fail(e);
    }
    tracing::info!(
        "Finished tarring {} tiles to {}",
        members.len(),
        out.display()
    );
    if args.with_traffic {
        let traffic = mjolnir["traffic_extract"].as_str().map_or_else(
            || out.parent().unwrap_or(Path::new(".")).join("traffic.tar"),
            PathBuf::from,
        );
        if let Err(e) = build_traffic_extract(&out, &traffic) {
            return fail(e);
        }
        tracing::info!(
            "Finished creating the traffic extract at {}",
            traffic.display()
        );
    }
    let _ = args.verbosity;
    ExitCode::SUCCESS
}
