//! Port of test/configuration.cc. The singleton is process-wide, so every test that touches it
//! initializes it with the same document first; the use-before-init case lives in its own binary.

const INLINE_CONFIG: &str = r#"
    {
      "obj1": {
        "val": "example"
      },
      "obj2": {
        "inner": {
          "val": 4
        }
      }
    }
    "#;

#[test]
fn configuration_read_inline_config() {
    let conf = config::global(INLINE_CONFIG).unwrap();
    assert_eq!(conf.get::<String>("obj1.val").unwrap(), "example");
    assert_eq!(conf.get::<u32>("obj2.inner.val").unwrap(), 4);
}

#[test]
fn configuration_one_instance_existing() {
    config::global(INLINE_CONFIG).unwrap();
    let inline_config_1 = "{'key1': 'val1'}";
    let inline_config_2 = "{'key2': 'val2'}";
    let conf1 = config::global(inline_config_1).unwrap();
    let conf2 = config::global(inline_config_2).unwrap();
    assert!(std::ptr::eq(conf1, conf2));
}

#[test]
fn configuration_read_from_file() {
    let dir = std::env::temp_dir().join(format!("valhalla-config-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("valhalla.json");
    std::fs::write(&path, INLINE_CONFIG).unwrap();
    let conf = config::Config::from_file_or_inline(path.to_str().unwrap()).unwrap();
    assert_eq!(conf.get::<u32>("obj2.inner.val").unwrap(), 4);
    std::fs::remove_dir_all(&dir).unwrap();
}
