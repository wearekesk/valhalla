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
fn inline_config_wins_and_concurrency_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("c.json");
    std::fs::write(&file, r#"{"mjolnir":{"concurrency":3,"tile_dir":"file"}}"#).unwrap();
    let common = CommonArgs {
        config: Some(file.display().to_string()),
        inline_config: Some(r#"{"mjolnir":{"concurrency":5,"tile_dir":"inline"}}"#.into()),
        ..CommonArgs::default()
    };
    let c = parse_common_args("t", "", &common, None).unwrap().unwrap();
    assert_eq!(c.get::<String>("mjolnir.tile_dir").unwrap(), "inline");

    // the config value is the default
    let c = parse_common_args("t", "", &common, Some(&ConcurrencyArgs::default()))
        .unwrap()
        .unwrap();
    assert_eq!(c.get::<u32>("mjolnir.concurrency").unwrap(), 5);
    // the argument overrides it, and 0 becomes 1
    let c = parse_common_args(
        "t",
        "",
        &common,
        Some(&ConcurrencyArgs {
            concurrency: Some(7),
        }),
    )
    .unwrap()
    .unwrap();
    assert_eq!(c.get::<u32>("mjolnir.concurrency").unwrap(), 7);
    let c = parse_common_args(
        "t",
        "",
        &common,
        Some(&ConcurrencyArgs {
            concurrency: Some(0),
        }),
    )
    .unwrap()
    .unwrap();
    assert_eq!(c.get::<u32>("mjolnir.concurrency").unwrap(), 1);
    // the file is used without an inline config
    let from_file = CommonArgs {
        inline_config: None,
        ..common
    };
    let c = parse_common_args("t", "", &from_file, None)
        .unwrap()
        .unwrap();
    assert_eq!(c.get::<String>("mjolnir.tile_dir").unwrap(), "file");
}
