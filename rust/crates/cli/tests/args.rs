//! `parse_common_args` behaviour (`src/argparse_utils.h`).

use cli::{CommonArgs, ConcurrencyArgs, parse_common_args};

#[test]
fn version_exits_successfully() {
    let common = CommonArgs {
        version: true,
        ..CommonArgs::default()
    };
    assert!(
        parse_common_args("t", "help", &common, None)
            .unwrap()
            .is_none()
    );
}

#[test]
fn config_is_required() {
    let err = parse_common_args("t", "HELP", &CommonArgs::default(), None).unwrap_err();
    assert!(err.starts_with("Configuration is required"));
    assert!(err.contains("HELP"));
    let missing = CommonArgs {
        config: Some("/does/not/exist.json".into()),
        ..CommonArgs::default()
    };
    assert!(parse_common_args("t", "HELP", &missing, None).is_err());
}

#[test]
fn inline_config_wins_and_j_sizes_the_global_pool() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("c.json");
    std::fs::write(&file, r#"{"mjolnir":{"concurrency":3,"tile_dir":"file"}}"#).unwrap();
    let common = CommonArgs {
        config: Some(file.display().to_string()),
        inline_config: Some(r#"{"mjolnir":{"tile_dir":"inline"}}"#.into()),
        ..CommonArgs::default()
    };
    let c = parse_common_args("t", "", &common, None).unwrap().unwrap();
    assert_eq!(c.get::<String>("mjolnir.tile_dir").unwrap(), "inline");

    let j = |n| ConcurrencyArgs {
        concurrency: Some(n),
    };
    parse_common_args("t", "", &common, Some(&j(0))).unwrap();
    assert_eq!(rayon::current_num_threads(), 1, "-j 0 becomes 1");
    // the global pool is built once; a second -j is ignored, not an error
    parse_common_args("t", "", &common, Some(&j(7))).unwrap();
    assert_eq!(rayon::current_num_threads(), 1);
}
