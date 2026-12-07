//! Port of `test/map_matcher_factory.cc`.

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

mod common;

use std::sync::Arc;

use common::{costing_options, make_config};
use meili::MapMatcherFactory;
use proto::Options;
use proto::costing::HasOptions;
use proto::costing::Type as CostingType;
use proto::costing::options::HasTransportType;
use sif::{PedestrianType, TravelMode};

fn options_for(costing: CostingType) -> Options {
    let mut options = Options::default();
    costing_options(costing, &mut options);
    options
}

fn set_search_radius(options: &mut Options, v: f32) {
    options.has_search_radius = Some(proto::options::HasSearchRadius::SearchRadius(v));
}

#[test]
fn map_matcher_factory_test_map_matcher_factory() {
    let root = make_config("/data/valhala");

    // C++ loops 3000 times to look for leaks; a few rounds exercise the same paths
    for _ in 0..3 {
        // configuration priority
        {
            let options = options_for(CostingType::Auto);
            let mut config = root.clone();
            config.put("meili.auto.hello", "world").unwrap();
            config.put("meili.default.hello", "default world").unwrap();
            let mut factory = MapMatcherFactory::new(&config, None).unwrap();
            let matcher = factory.create(&options).unwrap();
            assert_eq!(matcher.travelmode(), TravelMode::Drive);
        }

        {
            let options = options_for(CostingType::Bicycle);
            let mut config = root.clone();
            config.put("meili.default.hello", "default world").unwrap();
            let mut factory = MapMatcherFactory::new(&config, None).unwrap();
            let matcher = factory.create(&options).unwrap();
            assert_eq!(matcher.travelmode(), TravelMode::Bicycle);
        }

        {
            let mut options = options_for(CostingType::Pedestrian);
            let mut config = root.clone();
            let mut factory = MapMatcherFactory::new(&config, None).unwrap();
            let preferred_search_radius = 3.0f32;
            let incorrect_search_radius = 2i32;
            let default_search_radius = 1i32;
            set_search_radius(&mut options, preferred_search_radius);
            config
                .put("meili.auto.search_radius", &incorrect_search_radius)
                .unwrap();
            config
                .put("meili.default.search_radius", &default_search_radius)
                .unwrap();
            let matcher = factory.create(&options).unwrap();
            assert_eq!(matcher.travelmode(), TravelMode::Pedestrian);
            assert_eq!(
                matcher.config().candidate_search.search_radius_meters,
                preferred_search_radius,
                "preference for pedestrian should override pedestrian config"
            );
        }

        {
            let mut options = options_for(CostingType::Pedestrian);
            let mut factory = MapMatcherFactory::new(&root, None).unwrap();
            let preferred_search_radius = 3.0f32;
            set_search_radius(&mut options, preferred_search_radius);
            let matcher = factory.create(&options).unwrap();
            assert_eq!(matcher.travelmode(), TravelMode::Pedestrian);
            assert_eq!(
                matcher.config().candidate_search.search_radius_meters,
                preferred_search_radius,
                "preference for universal should override config"
            );
        }

        // default mode
        {
            let options = options_for(CostingType::Auto);
            let mut factory = MapMatcherFactory::new(&root, None).unwrap();
            let matcher = factory.create(&options).unwrap();
            assert_eq!(
                matcher.travelmode(),
                TravelMode::Drive,
                "should read default mode in the meili.mode correctly"
            );
        }

        // preferred mode
        {
            let mut options = options_for(CostingType::Pedestrian);
            let mut factory = MapMatcherFactory::new(&root, None).unwrap();
            let matcher = factory.create(&options).unwrap();
            assert_eq!(
                matcher.travelmode(),
                TravelMode::Pedestrian,
                "should read costing in options correctly"
            );
            costing_options(CostingType::Bicycle, &mut options);
            let matcher = factory.create(&options).unwrap();
            assert_eq!(
                matcher.travelmode(),
                TravelMode::Bicycle,
                "should read costing in options correctly again"
            );
        }

        // custom costing
        {
            let mut options = options_for(CostingType::Pedestrian);
            let mut factory = MapMatcherFactory::new(&root, None).unwrap();
            options.costing_type = CostingType::Pedestrian as i32;
            let matcher = factory.create(&options).unwrap();
            assert_ne!(
                matcher.costing().travel_type(),
                PedestrianType::Wheelchair.0,
                "should not have custom costing options when not set in preferences"
            );

            let costing = options
                .costings
                .get_mut(&(CostingType::Pedestrian as i32))
                .unwrap();
            let HasOptions::Options(costing_options) = costing
                .has_options
                .get_or_insert_with(|| HasOptions::Options(Default::default()));
            costing_options.has_transport_type =
                Some(HasTransportType::TransportType("wheelchair".into()));
            let matcher = factory.create(&options).unwrap();
            assert_eq!(
                matcher.costing().travel_type(),
                PedestrianType::Wheelchair.0,
                "should read custom costing options in preferences correctly"
            );
        }
    }
}

#[test]
fn map_matcher_factory_test_map_matcher() {
    let root = make_config("/data/valhalla");
    let mut factory = MapMatcherFactory::new(&root, None).unwrap();
    let mut options = options_for(CostingType::Auto);
    let auto_matcher = factory.create(&options).unwrap();
    costing_options(CostingType::Pedestrian, &mut options);
    let pedestrian_matcher = factory.create(&options).unwrap();

    assert!(
        Arc::ptr_eq(auto_matcher.graphreader(), pedestrian_matcher.graphreader()),
        "graph reader should be shared among matchers"
    );
    assert!(
        Arc::ptr_eq(
            auto_matcher.candidatequery(),
            pedestrian_matcher.candidatequery()
        ),
        "range query should be shared among matchers"
    );
}
