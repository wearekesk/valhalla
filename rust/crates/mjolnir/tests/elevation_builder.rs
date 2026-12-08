//! Port of `test/elevation_builder.cc`. The C++ target is disabled upstream (issue #3740: it
//! needs `prime_server`, a tile server and pre-built `test/data/elevationbuild` tiles), so these
//! tests are kept `#[ignore]` with that reason.

use std::collections::HashSet;
use std::path::Path;

use baldr::GraphId;
use baldr::graphconstants::Use;
use midgard::PointLL;
use mjolnir::graphtilebuilder::GraphTileBuilder;

const POSTING_INTERVAL: f64 = 60.0;
const TEST_TILE_DIR: &str = "test/data/elevationbuild";
const SRC_DIR: &str = "test/data/";
const ELEVATION_LOCAL_SRC: &str = "elevation_src/";
const PBF_DIR: &str = "test/data/elevationbuild/pbf_data/";
const ELEVATION_URL: &str =
    "127.0.0.1:38004/route-tile/v1/{tilePath}?version=%version&access_token=%token";

fn src_path() -> String {
    format!("{SRC_DIR}{ELEVATION_LOCAL_SRC}")
}

/// `std::filesystem::get_files`: every regular file below `dir`.
fn get_files(dir: &str) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(dir)];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                files.push(p.to_string_lossy().into_owned());
            }
        }
    }
    files
}

fn make_config(overrides: &[(&str, &str)]) -> config::Config {
    let mut conf = config::Config::from_value(serde_json::json!({
        "mjolnir": {"tile_dir": "test/data", "concurrency": 1},
        "additional_data": {"elevation": "test/data/elevation/"}
    }))
    .unwrap();
    for (k, v) in overrides {
        conf.put(k, *v).unwrap();
    }
    conf
}

/// `ElevationDownloadTestData`: the tile names below a tile directory.
fn test_tile_names(dir_dst: &str) -> Vec<String> {
    let mut names: Vec<String> = full_to_relative_path(dir_dst, get_files(dir_dst))
        .into_iter()
        .filter(|f| f.contains("gph"))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The hgt names of the elevation tiles touched by the edges of the tiles below `tile_dir`.
fn source_elevations(tile_dir: &str) -> Vec<String> {
    let mut coords_storage = HashSet::new();
    for tile in test_tile_names(tile_dir) {
        coords_storage.extend(get_coord(tile_dir, &tile));
    }
    let mut src_elevations = Vec::new();
    let mut seen = HashSet::new();
    for (lng, lat) in coords_storage {
        let coord = PointLL::new(f64::from_bits(lng), f64::from_bits(lat));
        let elev = skadi::get_hgt_file_name(skadi::get_tile_index(&coord));
        if seen.insert(elev.clone()) {
            src_elevations.push(elev);
        }
    }
    src_elevations
}

fn full_to_relative_path(root_dir: &str, paths: Vec<String>) -> Vec<String> {
    if root_dir.is_empty() || paths.is_empty() {
        return paths;
    }
    paths
        .into_iter()
        .map(|p| match p.rfind(root_dir) {
            Some(pos) => p[pos + root_dir.len()..].to_string(),
            None => p,
        })
        .collect()
}

fn clear(dir: &str) -> bool {
    let p = Path::new(dir);
    if !p.exists() {
        return false;
    }
    if !p.is_dir() {
        return std::fs::remove_file(p).is_ok();
    }
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    true
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_full_to_relative_path_valid_input() {
    let tests = [
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gp",
            "/valhalla-internal/build/test/data/utrecht_tiles",
            "/0/003/196.gp",
        ),
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/1/051/305.gph",
            "/valhalla-internal/build/test/data/utrecht_tiles",
            "/1/051/305.gph",
        ),
        (
            "/utrecht_tiles/build/test/data/utrecht_tiles/1/051/305.gph",
            "utrecht_tiles",
            "/1/051/305.gph",
        ),
        (
            "/utrecht_tiles/utrecht_tiles/utrecht_tiles/utrecht_tiles/utrecht_tiles/1/051/305.gph",
            "utrecht_tiles",
            "/1/051/305.gph",
        ),
        (
            "/utrecht_tiles/build/test/data/utrecht_tiles/1/051/305.gph",
            "data",
            "/utrecht_tiles/1/051/305.gph",
        ),
        (
            "/data/build/test/data/utrecht_tiles/1/051/305.gph",
            "data",
            "/utrecht_tiles/1/051/305.gph",
        ),
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/2/000/818/660.gph",
            "/valhalla-internal/build/test/data/utrecht_tiles",
            "/2/000/818/660.gph",
        ),
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gp",
            "",
            "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gp",
        ),
        ("", "/valhalla-internal/build/test/data/utrecht_tiles", ""),
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/2/000/818/660.gph",
            "/tmp",
            "/valhalla-internal/build/test/data/utrecht_tiles/2/000/818/660.gph",
        ),
    ];
    for (path, pattern, res) in tests {
        assert_eq!(
            full_to_relative_path(pattern, vec![path.to_string()])[0],
            res
        );
    }
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_full_to_relative_path_invalid_input() {
    let tests = [
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gph",
            "1",
            "96.gph",
        ),
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/1/051/3o5.gph",
            "/valhalla-internal/build/test/data/utrecht_tiles",
            "/1/051/3o5.gph",
        ),
        ("$", "/valhalla-internal/build/test/data/utrecht_tiles", "$"),
        (
            "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gph",
            "/valhalla-internal/build/test/data/utrecht_tiles/0/003/196.gph",
            "",
        ),
    ];
    for (path, pattern, res) in tests {
        assert_eq!(
            full_to_relative_path(pattern, vec![path.to_string()])[0],
            res
        );
    }
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_clear_valid_input() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("save_file_input");
    for t in [
        "utrecht_tiles/0/003/196.gph",
        "utrecht_tiles/1/051/305.gph",
        "utrecht_tiles/2/000/818/660.gph",
    ] {
        let p = root.join(t);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"").unwrap();
    }
    assert!(clear(
        &root
            .join("utrecht_tiles/2/000/818/660.gph")
            .to_string_lossy()
    ));
    assert!(clear(&root.to_string_lossy()));
    assert!(!root.join("utrecht_tiles").exists());
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn filesystem_clear_invalid_input() {
    assert!(!clear(".foobar"));
}

fn get_coord(tile_dir: &str, tile: &str) -> HashSet<(u64, u64)> {
    if tile_dir.is_empty() || tile.is_empty() {
        return HashSet::new();
    }
    let id = GraphId::from_tile_path(&format!("{tile_dir}{tile}")).unwrap();
    let mut tb = GraphTileBuilder::new(tile_dir, id, true, true).unwrap();
    tb.header_builder_mut().set_has_elevation(true);
    let t = tb.tile().unwrap().clone();
    let mut cache = HashSet::new();
    let mut result = HashSet::new();
    for e in t.directed_edges() {
        if !cache.insert(e.edgeinfo_offset()) {
            continue;
        }
        let shape = t.edgeinfo(e).unwrap().shape().unwrap();
        if !e.tunnel() && e.use_type() != Use::Ferry {
            let resampled: Vec<PointLL> =
                if f64::from(e.length()) < POSTING_INTERVAL * 3.0 || e.bridge() {
                    vec![shape[0], shape[shape.len() - 1]]
                } else {
                    midgard::util::resample_spherical_polyline(&shape, POSTING_INTERVAL, false)
                };
            for p in resampled {
                result.insert((p.lng().to_bits(), p.lat().to_bits()));
            }
        }
    }
    result
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn elevation_builder_get_coord() {
    assert!(get_coord(&format!("{TEST_TILE_DIR}/tile_dir"), "").is_empty());
    assert!(get_coord("", "/0/003/196.gph").is_empty());
    assert!(!get_coord(&format!("{TEST_TILE_DIR}/tile_dir"), "/0/003/196.gph").is_empty());
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740)"]
fn elevation_builder_get_tile_ids() {
    let make = |tile_dir: Option<&str>| {
        let mut v = serde_json::json!({"mjolnir": {"concurrency": 1}, "additional_data": {"elevation": "test/data/elevation_dst/"}});
        if let Some(d) = tile_dir {
            v["mjolnir"]["tile_dir"] = serde_json::json!(d);
        }
        config::Config::from_value(v).unwrap()
    };
    let cfg = make(Some("test/data"));
    assert_eq!(
        mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &[]).unwrap(),
        vec![]
    );
    let cfg = make(None);
    assert_eq!(
        mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &["/0/003/196.gph".into()])
            .unwrap(),
        vec![]
    );
    let cfg = make(Some("test/data/parser_tiles"));
    assert_eq!(
        mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &["/0/003/196.gph".into()])
            .unwrap(),
        vec![]
    );
    let cfg = make(Some(&format!("{TEST_TILE_DIR}/tile_dir")));
    assert_ne!(
        mjolnir::elevationbuilder::add_elevation_tile_ids(&cfg, &["/0/003/196.gph".into()])
            .unwrap(),
        vec![]
    );
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740); needs the elevation_url tile server on 127.0.0.1:38004"]
fn elevation_builder_test_loaded_elevations() {
    let config = make_config(&[
        ("additional_data.elevation_url", ELEVATION_URL),
        ("mjolnir.tile_dir", "test/data/tile_src"),
        ("additional_data.elevation_dir", ELEVATION_LOCAL_SRC),
        ("additional_data.elevation", "test/data/elevation_dst/"),
        ("mjolnir.concurrency", "5"),
    ]);

    let tile_dir: String = config.get("mjolnir.tile_dir").unwrap();
    let test_tile_names = test_tile_names(&tile_dir);
    let src_elevations = source_elevations(&tile_dir);
    assert!(
        !src_elevations.is_empty(),
        "Fail to create any source elevations"
    );

    for elev in &src_elevations {
        assert!(midgard::filesystem_utils::save(
            Path::new(&format!("{}{elev}", src_path())),
            &String::new()
        ));
    }

    let dst_dir: String = config.get("additional_data.elevation").unwrap();
    mjolnir::elevationbuilder::build_tiles(
        &config,
        mjolnir::elevationbuilder::add_elevation_tile_ids(&config, &test_tile_names).unwrap(),
    )
    .unwrap();

    assert!(Path::new(&dst_dir).exists());

    let dst_elevations = get_files(&dst_dir);
    assert_ne!(dst_elevations, [] as [String; 0]);

    clear(&dst_dir);

    for elev in &src_elevations {
        assert!(
            dst_elevations
                .iter()
                .any(|file| file.contains(elev.as_str()))
        );
    }

    clear(&src_path());
}

/// `download`: fetches `url` (up to 3 tries) into `path`; the full path of the file, or empty.
fn download(url: &str, path: &str) -> String {
    use tile_store::http::{HttpClient, HttpConfig, HttpRequest};
    let client = std::sync::Arc::new(HttpClient::new(HttpConfig::default()).unwrap());
    let rt = tile_store::blocking::IoRuntime::shared();
    let get = || {
        let client = client.clone();
        let url = url.to_string();
        rt.run(async move {
            client
                .get(&HttpRequest {
                    url: &url,
                    range: None,
                    accept_gzip: false,
                    if_match: None,
                })
                .await
                .ok()
                .filter(|r| r.status == 200)
        })
    };
    let mut result = get();
    let mut repeat = 3;
    loop {
        repeat -= 1;
        if repeat <= 0 || result.is_some() {
            break;
        }
        result = get();
    }
    let Some(response) = result else {
        return String::new();
    };
    let full_path = format!("{path}{}", url.rfind('/').map_or("", |i| &url[i..]));
    if !midgard::filesystem_utils::save(Path::new(&full_path), &response.body.to_vec()) {
        return String::new();
    }
    full_path
}

fn generate_tiles(dst_dir: &str) {
    let full_path = download(
        "https://download.geofabrik.de/europe/cyprus-latest.osm.pbf",
        PBF_DIR,
    );
    assert!(Path::new(&full_path).is_file());

    let config = make_config(&[("mjolnir.tile_dir", dst_dir)]);
    assert!(
        mjolnir::build_tile_set::build_tile_set(
            &config,
            &[full_path],
            mjolnir::util::BuildStage::Initialize,
            mjolnir::util::BuildStage::Cleanup,
        )
        .unwrap()
    );

    assert!(Path::new(dst_dir).exists());
    assert!(std::fs::read_dir(dst_dir).unwrap().next().is_some());
}

fn are_files_equal(file1: &str, file2: &str) -> bool {
    match (std::fs::read(file1), std::fs::read(file2)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn are_dirs_equal(dir1: &str, dir2: &str) -> bool {
    full_to_relative_path(dir1, get_files(dir1))
        .iter()
        .all(|file| are_files_equal(&format!("{dir1}{file}"), &format!("{dir2}{file}")))
}

/// `copy`: the files of `src` into `dst`.
fn copy(src: &str, dst: &str) -> bool {
    if !Path::new(src).exists() || !Path::new(dst).exists() {
        return false;
    }
    let files = get_files(src);
    if files.is_empty() {
        return false;
    }
    for file in &files {
        let rel = full_to_relative_path(src, vec![file.clone()]).remove(0);
        let _ = midgard::filesystem_utils::save(
            Path::new(&format!("{dst}{rel}")),
            &std::fs::read(file).unwrap(),
        );
    }
    std::fs::read_dir(dst).unwrap().next().is_some()
}

/// `store_elevation`: the first two rows hold 1 and 2 (big endian), the rest no data.
fn store_elevation(elev: &str) {
    assert!(midgard::filesystem_utils::save(
        Path::new(elev),
        &String::new()
    ));
    let mut s = midgard::sequence::Sequence::<i16>::open(elev, true).unwrap();
    for i in 0..3601 * 2 {
        #[allow(clippy::cast_possible_truncation)]
        s.push_back((((i / 3601 + 1) & 0xFF) << 8) as i16).unwrap();
    }
    for _ in 0..3601 * (3601 - 2) {
        #[allow(clippy::cast_possible_truncation, clippy::identity_op)]
        s.push_back((((-32768i32 & 0xFF) << 8) | ((-32768i32 >> 8) & 0xFF)) as i16)
            .unwrap();
    }
}

fn build_elevations(offline_dir: &str, src_path: &str) -> bool {
    for elev in source_elevations(offline_dir) {
        store_elevation(&format!("{src_path}{elev}"));
    }
    true
}

fn apply_elevations(tile_dir: &str, elevation_path: &str, url: &str, remote_path: &str) {
    let test_tile_names = test_tile_names(tile_dir);
    let mut config = make_config(&[
        ("mjolnir.tile_dir", tile_dir),
        ("additional_data.elevation", elevation_path),
        ("mjolnir.concurrency", "5"),
    ]);
    if !url.is_empty() {
        config.put("additional_data.elevation_url", url).unwrap();
        config
            .put("additional_data.elevation_dir", remote_path)
            .unwrap();
    }
    mjolnir::elevationbuilder::build_tiles(
        &config,
        mjolnir::elevationbuilder::add_elevation_tile_ids(&config, &test_tile_names).unwrap(),
    )
    .unwrap();
}

#[test]
#[ignore = "test/elevation_builder.cc is disabled upstream (#3740); downloads cyprus-latest.osm.pbf and needs the elevation_url tile server on 127.0.0.1:38004"]
fn elevation_builder_compare_applied_elevations() {
    let tile_dst = format!("{TEST_TILE_DIR}/tiles_from_pbf");
    std::fs::create_dir_all(&tile_dst).unwrap();
    generate_tiles(&tile_dst);

    for tile_path in get_files(&tile_dst) {
        assert!(Path::new(&tile_path).is_file());
    }

    let offline_dir = format!("{TEST_TILE_DIR}/offline_test_dir");
    std::fs::create_dir_all(&offline_dir)
        .unwrap_or_else(|_| panic!("Failed to create {offline_dir}"));

    let online_dir = format!("{TEST_TILE_DIR}/online_test_dir");
    std::fs::create_dir_all(&online_dir)
        .unwrap_or_else(|_| panic!("Failed to create {online_dir}"));

    assert!(
        copy(&tile_dst, &offline_dir),
        "Failed to copy files to {offline_dir}"
    );
    for tile_path in get_files(&offline_dir) {
        assert!(Path::new(&tile_path).is_file());
    }
    assert!(are_dirs_equal(&tile_dst, &offline_dir));

    assert!(
        copy(&tile_dst, &online_dir),
        "Failed to copy files to {online_dir}"
    );
    for tile_path in get_files(&online_dir) {
        assert!(Path::new(&tile_path).is_file());
    }
    assert!(are_dirs_equal(&tile_dst, &online_dir));

    let src_path = src_path();
    std::fs::create_dir_all(&src_path).unwrap_or_else(|_| panic!("Failed to create {src_path}"));

    build_elevations(&offline_dir, &src_path);
    for elev_path in get_files(&src_path) {
        assert!(Path::new(&elev_path).is_file());
    }

    apply_elevations(&offline_dir, &src_path, "", "");
    assert!(!are_dirs_equal(&tile_dst, &offline_dir));

    let elev_storage_dir = "test/data/elevation_dst/";
    std::fs::create_dir_all(elev_storage_dir)
        .unwrap_or_else(|_| panic!("Failed to create {src_path}"));

    apply_elevations(
        &online_dir,
        elev_storage_dir,
        ELEVATION_URL,
        ELEVATION_LOCAL_SRC,
    );
    assert!(!are_dirs_equal(&tile_dst, &online_dir));

    assert!(are_dirs_equal(&offline_dir, &online_dir));

    clear(&src_path);
    clear(elev_storage_dir);
    clear(&online_dir);
    clear(&offline_dir);
    clear(&tile_dst);
    clear(PBF_DIR);
}
