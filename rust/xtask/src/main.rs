//! `cargo xtask <task>`.
//!
//! `gurka-inventory [--summary] [--check]` lists the C++ gurka tests without a Rust port.
//!
//! `unit-inventory [--summary] [--check]` does the same for the C++ unit tests.
//! `verify-tiles <dir|tar> [--keep <dir>]` checks the invariants of every tile of a tileset and
//! byte round-trips each tile through `GraphTileBuilder` (`--keep` writes the rebuilt tiles).
//! `tilediff <a> <b>` compares two tilesets tile by tile.
//!
//! `fixtures [name...]` reproduces the fixture targets of `test/CMakeLists.txt` with the Rust
//! tools. The output root plays the role of `CMAKE_BINARY_DIR` (default `rust/target/fixtures`,
//! override with `VALHALLA_FIXTURES_DIR`), so tiles land in `<root>/test/data/<name>_tiles`.
//!
//! The timezone database is built from the timezone-boundary-builder 2026f shapefile zip. It is
//! downloaded once into the cache dir (`VALHALLA_FIXTURES_CACHE`, default
//! `rust/target/fixtures-cache`); without network, download
//! `https://github.com/evansiroky/timezone-boundary-builder/releases/download/2026f/timezones-with-oceans.shapefile.zip`
//! by hand and put it there as `timezones-with-oceans-2026f.shapefile.zip`, or point
//! `VALHALLA_TZ_ZIP` at it.
//!
//! `determinism [--threads N]`: see `determinism.rs`. CI gates: `no-sys`, `stub-gate`,
//! `ignored-filter` (see `ci.rs`) and `upstream-drift`.

mod ci;
mod determinism;
mod gurka_inventory;
mod tilediff;
mod tiles;
mod unit_inventory;
mod upstream_drift;
mod verify_tiles;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

type Result<T> = std::result::Result<T, String>;

const TZ_URL: &str = "https://github.com/evansiroky/timezone-boundary-builder/releases/download/2026f/timezones-with-oceans.shapefile.zip";
const TZ_ZIP: &str = "timezones-with-oceans-2026f.shapefile.zip";

struct Ctx {
    source: PathBuf,
    root: PathBuf,
    cache: PathBuf,
    bin_dir: PathBuf,
    /// Replaces `mjolnir.concurrency` in every generated config.
    concurrency: u64,
}

impl Ctx {
    fn tool(&self, name: &str) -> PathBuf {
        self.bin_dir.join(name)
    }

    /// `valhalla_test_config`: writes `<root>/test/configs/<name>.json` with a null logger.
    fn config(&self, name: &str, json: &str) -> Result<PathBuf> {
        let json = json.replace(
            "${VALHALLA_SOURCE_DIR}",
            &format!("{}/", self.source.display()),
        );
        let mut v: serde_json::Value =
            serde_json::from_str(&json).map_err(|e| format!("{name}: {e}"))?;
        if let Some(c) = v.pointer_mut("/mjolnir/concurrency") {
            *c = self.concurrency.into();
        }
        if let Some(o) = v.as_object_mut() {
            let mut with_logging = serde_json::Map::new();
            with_logging.insert("logging".into(), serde_json::json!({"type": ""}));
            with_logging.extend(std::mem::take(o));
            *o = with_logging;
        }
        let dir = self.root.join("test/configs");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(format!("{name}.json"));
        std::fs::write(&path, serde_json::to_string(&v).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        Ok(path)
    }

    fn run(&self, tool: &str, args: &[&str]) -> Result<()> {
        let t = Instant::now();
        let status = Command::new(self.tool(tool))
            .args(args)
            .current_dir(&self.root)
            .env(
                "RUST_LOG",
                std::env::var("RUST_LOG").unwrap_or_else(|_| "warn".into()),
            )
            .status()
            .map_err(|e| format!("{tool}: {e}"))?;
        if !status.success() {
            return Err(format!("{tool} {} failed: {status}", args.join(" ")));
        }
        eprintln!(
            "    {tool} {} ({:.1}s)",
            args.join(" "),
            t.elapsed().as_secs_f64()
        );
        Ok(())
    }

    fn src(&self, rel: &str) -> String {
        self.source.join(rel).display().to_string()
    }
}

fn count_tiles(dir: &Path) -> usize {
    let mut n = 0;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                n += count_tiles(&p);
            } else if p.extension().is_some_and(|x| x == "gph") {
                n += 1;
            }
        }
    }
    n
}

fn mkdir(p: &Path) -> Result<()> {
    std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// `build_timezones`: `test/data/tz.sqlite` (`FlatGeobuf` content; the readers sniff the format).
fn timezones(c: &Ctx) -> Result<()> {
    let out = c.root.join("test/data/tz.sqlite");
    if out.exists() {
        return Ok(());
    }
    mkdir(&c.root.join("test/data"))?;
    let zip = if let Some(z) = std::env::var_os("VALHALLA_TZ_ZIP") {
        PathBuf::from(z)
    } else {
        {
            mkdir(&c.cache)?;
            let z = c.cache.join(TZ_ZIP);
            if !z.exists() {
                eprintln!("    downloading {TZ_URL}");
                let tmp = c.cache.join(format!("{TZ_ZIP}.part"));
                let tmp_s = tmp.display().to_string();
                c.run("valhalla_build_timezones", &["--download-only", &tmp_s])
                    .map_err(|e| {
                        format!("{e}\nwithout network, place the zip at {}", z.display())
                    })?;
                std::fs::rename(&tmp, &z).map_err(|e| e.to_string())?;
            }
            z
        }
    };
    let tmp = c.root.join("test/data/tz.sqlite.tmp");
    let (zip_s, tmp_s) = (zip.display().to_string(), tmp.display().to_string());
    c.run("valhalla_build_timezones", &["-z", &zip_s, "-o", &tmp_s])?;
    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())
}

fn utrecht(c: &Ctx) -> Result<()> {
    let initial = c.config(
        "utrecht_tiles_initial",
        r#"{"mjolnir":{"id_table_size":1000,"tile_dir":"test/data/utrecht_tiles","timezone":"test/data/tz.sqlite","admin":"${VALHALLA_SOURCE_DIR}test/data/netherlands_admin.sqlite","include_construction":true,"hierarchy":true,"shortcuts":true,"concurrency":1,"data_processing":{"grid_divisions_within_tile":32}}}"#,
    )?;
    let main = c.config(
        "utrecht_tiles_main",
        r#"{"mjolnir":{"id_table_size":1000,"tile_dir":"test/data/utrecht_tiles","timezone":"test/data/tz.sqlite","admin":"${VALHALLA_SOURCE_DIR}test/data/netherlands_admin.sqlite","include_construction":true,"hierarchy":true,"shortcuts":true,"concurrency":1}}"#,
    )?;
    let traffic = c.config(
        "utrecht_tiles_traffic",
        r#"{"mjolnir":{"tile_dir":"test/data/utrecht_tiles","concurrency":1}}"#,
    )?;
    let extract = c.config(
        "utrecht_tiles_extract",
        r#"{"mjolnir":{"tile_dir":"test/data/utrecht_tiles","tile_extract":"test/data/utrecht_tiles/tiles.tar","traffic_extract":"test/data/utrecht_tiles/traffic.tar","concurrency":1}}"#,
    )?;
    mkdir(&c.root.join("test/data/utrecht_tiles"))?;
    let pbf = c.src("test/data/utrecht_netherlands.osm.pbf");
    let s = |p: &PathBuf| p.display().to_string();
    c.run(
        "valhalla_build_tiles",
        &[
            "--config",
            &s(&initial),
            "-s",
            "initialize",
            "-e",
            "parseways",
            &pbf,
        ],
    )?;
    c.run(
        "valhalla_build_tiles",
        &[
            "--config",
            &s(&main),
            "-s",
            "parserelations",
            "-e",
            "parserelations",
            &pbf,
        ],
    )?;
    c.run(
        "valhalla_build_tiles",
        &[
            "--config",
            &s(&main),
            "-s",
            "parsenodes",
            "-e",
            "parsenodes",
            &pbf,
        ],
    )?;
    c.run(
        "valhalla_build_tiles",
        &["--config", &s(&main), "-s", "build", "-e", "cleanup", &pbf],
    )?;
    c.run(
        "valhalla_add_predicted_traffic",
        &[
            "--config",
            &s(&traffic),
            "-t",
            &c.src("test/data/traffic_tiles/"),
        ],
    )?;
    c.run(
        "valhalla_build_extract",
        &["--config", &s(&extract), "--with-traffic", "--overwrite"],
    )
}

/// A single `valhalla_build_tiles` over one `PBF`, like most `CMake` fixture targets.
fn simple(c: &Ctx, name: &str, pbf: &str, extra: &str) -> Result<()> {
    let tile_dir = format!("test/data/{name}");
    let json = format!(
        r#"{{"mjolnir":{{"id_table_size":1000,"tile_dir":"{tile_dir}",{extra}"hierarchy":true,"shortcuts":true,"concurrency":1}}}}"#
    );
    let cfg = c.config(name, &json)?;
    mkdir(&c.root.join(&tile_dir))?;
    c.run(
        "valhalla_build_tiles",
        &["--config", &cfg.display().to_string(), &c.src(pbf)],
    )
}

const TZ: &str = r#""timezone":"test/data/tz.sqlite","#;

fn fixture(c: &Ctx, name: &str) -> Result<()> {
    match name {
        "build_timezones" => timezones(c),
        "utrecht_tiles" => timezones(c).and_then(|()| utrecht(c)),
        "whitelion_tiles" => simple(
            c,
            "whitelion_tiles",
            "test/data/whitelion_bristol_uk.osm.pbf",
            "",
        ),
        "reversed_whitelion_tiles" => simple(
            c,
            "whitelion_tiles_reverse",
            "test/data/whitelion_bristol_uk_reversed_oneway.osm.pbf",
            "",
        ),
        "bayfront_singapore_tiles" => simple(
            c,
            "bayfront_singapore_tiles",
            "test/data/bayfront_singapore.osm.pbf",
            "",
        ),
        "roma_tiles" => timezones(c).and_then(|()| {
            simple(
                c,
                "roma_tiles",
                "test/data/via_montebello_roma_italy.osm.pbf",
                TZ,
            )
        }),
        "paris_bss_tiles" => timezones(c).and_then(|()| {
            simple(
                c,
                "paris_bss_tiles",
                "test/data/paris_bss.osm.pbf",
                r#""timezone":"test/data/tz.sqlite","import_bike_share_stations":true,"#,
            )
        }),
        "melborne_tiles" => timezones(c)
            .and_then(|()| simple(c, "melborne_tiles", "test/data/melborne.osm.pbf", TZ)),
        "ny_ar_tiles" => timezones(c).and_then(|()| {
            simple(
                c,
                "ny_ar_tiles",
                "test/data/ny-access-restriction.osm.pbf",
                TZ,
            )
        }),
        "pa_ar_tiles" => timezones(c).and_then(|()| {
            simple(
                c,
                "pa_ar_tiles",
                "test/data/pa-access-restriction.osm.pbf",
                TZ,
            )
        }),
        "nh_ar_tiles" => timezones(c).and_then(|()| {
            simple(
                c,
                "nh_ar_tiles",
                "test/data/nh-access-restriction.osm.pbf",
                TZ,
            )
        }),
        _ => Err(format!("unknown fixture {name}")),
    }
}

const ALL: [&str; 11] = [
    "build_timezones",
    "utrecht_tiles",
    "whitelion_tiles",
    "reversed_whitelion_tiles",
    "bayfront_singapore_tiles",
    "roma_tiles",
    "paris_bss_tiles",
    "melborne_tiles",
    "ny_ar_tiles",
    "pa_ar_tiles",
    "nh_ar_tiles",
];

fn tile_dir_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "utrecht_tiles" => "utrecht_tiles",
        "whitelion_tiles" => "whitelion_tiles",
        "reversed_whitelion_tiles" => "whitelion_tiles_reverse",
        "bayfront_singapore_tiles" => "bayfront_singapore_tiles",
        "roma_tiles" => "roma_tiles",
        "paris_bss_tiles" => "paris_bss_tiles",
        "melborne_tiles" => "melborne_tiles",
        "ny_ar_tiles" => "ny_ar_tiles",
        "pa_ar_tiles" => "pa_ar_tiles",
        "nh_ar_tiles" => "nh_ar_tiles",
        _ => return None,
    })
}

fn rust_dir() -> Result<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .map_err(|e| e.to_string())
}

/// Builds the release tools (`http` for the timezone download) and returns the context for an
/// output root.
fn build_tools(root: PathBuf, concurrency: u64) -> Result<Ctx> {
    let rust = rust_dir()?;
    let target = rust.join("target");
    let cache = std::env::var_os("VALHALLA_FIXTURES_CACHE")
        .map_or_else(|| target.join("fixtures-cache"), PathBuf::from);
    mkdir(&root)?;
    eprintln!("building the Rust tools (release)");
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args([
            "build",
            "--release",
            "-p",
            "valhalla-cli",
            "--features",
            "http",
        ])
        .current_dir(&rust)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("cargo build --release -p valhalla-cli --features http failed".into());
    }
    Ok(Ctx {
        source: rust.join("..").canonicalize().map_err(|e| e.to_string())?,
        root,
        cache,
        bin_dir: target.join("release"),
        concurrency,
    })
}

fn fixtures(names: &[String]) -> Result<()> {
    let root = match std::env::var_os("VALHALLA_FIXTURES_DIR") {
        Some(d) => PathBuf::from(d),
        None => rust_dir()?.join("target/fixtures"),
    };
    let c = build_tools(root, 1)?;
    let list: Vec<&str> = if names.is_empty() {
        ALL.to_vec()
    } else {
        names.iter().map(String::as_str).collect()
    };
    build_fixtures(&c, &list)
}

fn build_fixtures(c: &Ctx, list: &[&str]) -> Result<()> {
    for &name in list {
        eprintln!("{name}");
        let t = Instant::now();
        fixture(c, name)?;
        let tiles = tile_dir_of(name).map(|d| count_tiles(&c.root.join("test/data").join(d)));
        match tiles {
            Some(n) => eprintln!("  done in {:.1}s, {n} tiles", t.elapsed().as_secs_f64()),
            None => eprintln!("  done in {:.1}s", t.elapsed().as_secs_f64()),
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("fixtures") => fixtures(&args[1..]),
        Some("gurka-inventory") => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .map_err(|e| e.to_string())
            .and_then(|source| gurka_inventory::run(&source, &args[1..])),
        Some("unit-inventory") => Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .canonicalize()
            .map_err(|e| e.to_string())
            .and_then(|source| unit_inventory::run(&source, &args[1..])),
        Some("determinism") => determinism::run(&args[1..]),
        Some("no-sys") => rust_dir().and_then(|r| ci::no_sys(&r)),
        Some("stub-gate") => rust_dir().and_then(|r| ci::stub_gate(&r)),
        Some("ignored-filter") => rust_dir().and_then(|r| ci::ignored_filter(&r)),
        Some("upstream-drift") => rust_dir().and_then(|r| upstream_drift::run(&r.join(".."), &args[1..])),
        Some("verify-tiles") => verify_tiles::run(&args[1..]),
        Some("tilediff") => tilediff::run(&args[1..]),
        _ => Err("usage: cargo xtask fixtures [fixture...] | gurka-inventory | unit-inventory [--summary] [--check] \
                  | determinism [--threads N] | no-sys | stub-gate | ignored-filter \
                  | upstream-drift [--against <ref>] [--base <rev>] \
                  | verify-tiles <dir|tar> [--keep <dir>] | tilediff <a> <b> [--edges]"
            .into()),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
