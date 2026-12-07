//! `valhalla/meili/map_matcher_factory.h`, `src/meili/map_matcher_factory.cc`: matchers sharing
//! one graph reader and one candidate grid cache.

use std::sync::Arc;

use baldr::{TileHierarchy, TzConditionalEvaluator};
use graph_reader::GraphReader;
use proto::Options;
use proto::costing::Type as CostingType;
use sif::{CostFactory, ModeCosting};

use crate::candidate_search::{CandidateGridQuery, CandidateQuery};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::map_matcher::MapMatcher;
use crate::pbf;

/// The size of a local (level 2) tile in degrees.
fn local_tile_size() -> f32 {
    TileHierarchy::levels()
        .last()
        .map_or(0.25, |l| l.tiles.tile_size())
}

/// `MapMatcherFactory`
pub struct MapMatcherFactory {
    config: Config,
    graphreader: Arc<GraphReader>,
    mode_costing: ModeCosting,
    cost_factory: CostFactory,
    candidatequery: Arc<CandidateGridQuery>,
}

impl std::fmt::Debug for MapMatcherFactory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapMatcherFactory")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl MapMatcherFactory {
    /// `MapMatcherFactory(root, graph_reader)`: `root` is the whole config; without a reader one
    /// is built from its `mjolnir` section.
    ///
    /// # Errors
    /// A bad `meili` section, or a reader that cannot be built.
    pub fn new(root: &::config::Config, graph_reader: Option<Arc<GraphReader>>) -> Result<Self> {
        let meili = root
            .get_child("meili")
            .map_err(|e| Error::Runtime(e.to_string()))?;
        let config = Config::from_params(&meili)?;
        let graphreader = match graph_reader {
            Some(r) => r,
            None => {
                let mjolnir = root
                    .get_child("mjolnir")
                    .map_err(|e| Error::Runtime(e.to_string()))?;
                Arc::new(GraphReader::new(&mjolnir).map_err(|e| Error::Runtime(e.to_string()))?)
            }
        };
        let cell = local_tile_size() / config.candidate_search.grid_size as f32;
        let candidatequery = Arc::new(CandidateGridQuery::new(
            Arc::clone(&graphreader),
            cell,
            cell,
        ));
        Ok(Self {
            config,
            graphreader,
            mode_costing: Default::default(),
            cost_factory: CostFactory::new(Arc::new(TzConditionalEvaluator)),
            candidatequery,
        })
    }

    pub fn graphreader(&self) -> &Arc<GraphReader> {
        &self.graphreader
    }

    pub fn candidatequery(&self) -> &Arc<CandidateGridQuery> {
        &self.candidatequery
    }

    /// `Create(options)`: a matcher for the request's costing and trace options.
    ///
    /// # Errors
    /// No costing options for the costing type, or invalid parameters.
    pub fn create(&mut self, options: &Options) -> Result<MapMatcher> {
        let config = self.merge_config(options);
        let cost = self
            .cost_factory
            .create_from_options(options)
            .map_err(|e| Error::InvalidArgument(e.to_string()))?;
        let mode = cost.travel_mode();
        self.mode_costing[mode.0 as usize] = Some(cost);
        let query: Arc<dyn CandidateQuery> = self.candidatequery.clone();
        MapMatcher::new(
            config,
            Arc::clone(&self.graphreader),
            query,
            self.mode_costing.clone(),
            mode,
        )
    }

    /// `Create(costing_type)`: default costing options of that type.
    pub fn create_type(&mut self, costing_type: CostingType) -> Result<MapMatcher> {
        let mut options = Options {
            costing_type: costing_type as i32,
            ..Default::default()
        };
        options.costings.insert(
            costing_type as i32,
            proto::Costing {
                r#type: costing_type as i32,
                ..Default::default()
            },
        );
        self.create(&options)
    }

    /// `MergeConfig`: the request's trace options where the config allows them.
    pub fn merge_config(&self, options: &Options) -> Config {
        let mut config = self.config.clone();
        if let Some(v) = pbf::search_radius(options)
            && config.candidate_search.is_search_radius_customizable
        {
            config.candidate_search.search_radius_meters = v;
        }
        if let Some(v) = pbf::turn_penalty_factor(options)
            && config.transition_cost.is_turn_penalty_factor_customizable
        {
            config.transition_cost.turn_penalty_factor = v;
        }
        if let Some(v) = pbf::gps_accuracy(options)
            && config.emission_cost.is_gps_accuracy_customizable
        {
            config.emission_cost.gps_accuracy_meters = v;
        }
        if let Some(v) = pbf::breakage_distance(options)
            && config.transition_cost.is_breakage_distance_customizable
        {
            config.transition_cost.breakage_distance_meters = v;
        }
        if let Some(v) = pbf::interpolation_distance(options)
            && config.routing.is_interpolation_distance_customizable
        {
            config.routing.interpolation_distance_meters = v;
        }
        config
    }

    /// `ClearFullCache`: trim the reader and drop the grids once over their budgets.
    pub fn clear_full_cache(&self) {
        if self.graphreader.over_committed() {
            self.graphreader.trim();
        }
        if self.candidatequery.size() > self.config.candidate_search.cache_size {
            self.candidatequery.clear();
        }
    }

    /// `ClearCache`
    pub fn clear_cache(&self) {
        self.graphreader.clear();
        self.candidatequery.clear();
    }
}
