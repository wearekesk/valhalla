//! Port of `test/mapmatch_config.cc`.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_lossless,
    clippy::float_cmp,
    clippy::excessive_precision,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::type_complexity,
    clippy::items_after_statements,
    clippy::default_trait_access,
    clippy::needless_pass_by_value,
    clippy::redundant_closure_for_method_calls,
    clippy::assert_is_empty,
    dead_code
)]

use meili::Config;

fn fake_config() -> config::Config {
    config::Config::from_value(serde_json::json!({
        "customizable": ["search_radius", "gps_accuracy"],
        "mode": "auto",
        "grid": {"cache_size": 100_500, "size": 100},
        "default": {
            "beta": 5,
            "breakage_distance": 5000,
            "gps_accuracy": 6,
            "interpolation_distance": 5,
            "max_route_distance_factor": 11,
            "max_route_time_factor": 10,
            "max_search_radius": 500,
            "search_radius": 10,
            "sigma_z": 5.1,
            "turn_penalty_factor": 100
        }
    }))
    .unwrap()
}

fn with(key: &str, value: f32) -> config::Config {
    let mut pt = fake_config();
    pt.put(key, &value).unwrap();
    pt
}

#[test]
fn mapmatch_config_check_read_all_params() {
    let mut config = Config::default();
    config.read(&fake_config()).unwrap();

    let candidate_search = &config.candidate_search;
    assert_eq!(candidate_search.search_radius_meters, 10.0);
    assert!(candidate_search.is_search_radius_customizable);
    assert_eq!(candidate_search.max_search_radius_meters, 500.0);
    assert_eq!(candidate_search.grid_size, 100);
    assert_eq!(candidate_search.cache_size, 100_500);

    let transition = &config.transition_cost;
    assert_eq!(transition.beta, 5.0);
    assert_eq!(transition.breakage_distance_meters, 5000.0);
    assert!(!transition.is_breakage_distance_customizable);
    assert_eq!(transition.turn_penalty_factor, 100.0);
    assert!(!transition.is_turn_penalty_factor_customizable);
    assert_eq!(transition.max_route_time_factor, 10.0);
    assert_eq!(transition.max_route_distance_factor, 11.0);

    let emission = &config.emission_cost;
    assert_eq!(emission.sigma_z, 5.1);
    assert_eq!(emission.gps_accuracy_meters, 6.0);
    assert!(emission.is_gps_accuracy_customizable);

    let routing = &config.routing;
    assert_eq!(routing.interpolation_distance_meters, 5.0);
    assert!(!routing.is_interpolation_distance_customizable);
}

#[test]
fn mapmatch_config_validate_candidate_search_params() {
    let mut config = Config::default();
    assert!(config.read(&with("default.search_radius", -1.0)).is_err());
    assert!(
        config
            .read(&with("default.max_search_radius", -1.0))
            .is_err()
    );
}

#[test]
fn mapmatch_config_validate_emission_params() {
    let mut config = Config::default();
    let mut pt = with("default.gps_accuracy", 0.0);
    assert!(config.read(&pt).is_ok());
    pt.put("default.gps_accuracy", &-1.0f32).unwrap();
    assert!(config.read(&pt).is_err());
    assert!(config.read(&with("default.sigma_z", -1.0)).is_err());
}

#[test]
fn mapmatch_config_validate_transition_params() {
    let mut config = Config::default();
    assert!(config.read(&with("default.beta", -1.0)).is_err());
    assert!(
        config
            .read(&with("default.breakage_distance", -1.0))
            .is_err()
    );
    assert!(
        config
            .read(&with("default.max_route_distance_factor", -1.0))
            .is_err()
    );
    assert!(
        config
            .read(&with("default.max_route_time_factor", -1.0))
            .is_err()
    );
    let mut pt = with("default.turn_penalty_factor", 0.0);
    assert!(config.read(&pt).is_ok());
    pt.put("default.turn_penalty_factor", &-1.0f32).unwrap();
    assert!(config.read(&pt).is_err());
}

#[test]
fn mapmatch_config_validate_routing_params() {
    let mut config = Config::default();
    assert!(
        config
            .read(&with("default.interpolation_distance", -1.0))
            .is_err()
    );
}
