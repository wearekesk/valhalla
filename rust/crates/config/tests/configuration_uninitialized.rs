//! `Configuration.UseBeforeConfiguration` from test/configuration.cc, in its own process so the
//! singleton is guaranteed to be uninitialized.

#[test]
fn configuration_use_before_configuration() {
    assert_eq!(config::global(""), Err(config::ConfigError::Uninitialized));
}
