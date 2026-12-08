//! Port of `tyr::actor_t` (`valhalla/tyr/actor.h`, `src/tyr/actor.cc`): one object that answers
//! every action from a json request (or an already parsed [`Api`]) with loki, thor and odin
//! workers over one graph reader, cleaning them up between calls.
//!
//! The narrative (odin) and the serializers (tyr) are reached through [`Backend`];
//! [`Actor::new`] wires odin's `OdinWorker` and tyr's serializers.

use std::sync::Arc;

use baldr::AttributesController;
use config::Config;
use errors::ValhallaError;
use graph_reader::GraphReader;
use loki::worker::{LokiDeps, LokiWorker};
use midgard::GriddedData;
use midgard::gridded_data::ContourInterval;
use proto::Api;
use proto::options::Action;
use thor::dijkstras::DijkstrasReach;
use thor::pathalgorithm::InterruptFn;
use thor::route_matcher::ThorRouteMatcher;
use thor::trace_route_action::MapMatchResult;
use thor::worker::ThorWorker;
use tracing::debug_span;
use worker::pbf::OptionsExt;

/// odin's narrative and tyr's serializers, as the actor calls them.
pub trait Backend: Send {
    /// `odin_worker_t::narrate` up to serialization (directions into `api.directions`).
    ///
    /// # Errors
    /// `202` when the directions cannot be built.
    fn narrate(&self, api: &mut Api) -> Result<(), ValhallaError>;
    /// `odin_worker_t::cleanup`
    fn cleanup(&mut self) {}
    /// `odin_worker_t::set_interrupt`
    fn set_interrupt(&mut self, _interrupt: Option<InterruptFn>) {}
    fn serialize_directions(&self, api: &mut Api) -> Vec<u8>;
    fn serialize_matrix(&self, api: &mut Api) -> Vec<u8>;
    /// # Errors
    /// The geotiff cannot be written.
    fn serialize_isochrones(
        &self,
        api: &mut Api,
        intervals: &mut [ContourInterval],
        grid: &GriddedData<2>,
    ) -> Result<Vec<u8>, ValhallaError>;
    fn serialize_expansion(&self, api: &mut Api, algo: &str) -> Vec<u8>;
    fn serialize_status(&self, api: &mut Api) -> Vec<u8>;
    fn serialize_trace_attributes(
        &self,
        api: &mut Api,
        controller: &AttributesController,
        results: &mut [MapMatchResult],
    ) -> Vec<u8>;
    fn serialize_locate(&self, api: &Api, reader: &GraphReader) -> String;
    fn serialize_height(&self, api: &Api, heights: &[f64], ranges: &[f64]) -> String;
    fn serialize_transit_available(&self, api: &Api) -> String;
    /// `serialize_error`: also records the error and its statistic in `api.info`.
    fn serialize_error(&self, error: &ValhallaError, api: &mut Api) -> Vec<u8>;
}

/// An error of an actor call: a `valhalla_exception_t`, or the C++ standard exception request
/// parsing can raise (the one-shot service reports it as 599, the http service as 199).
pub type Error = worker::Error;

/// `tyr::actor_t`
pub struct Actor {
    reader: Arc<GraphReader>,
    loki: LokiWorker,
    thor: ThorWorker,
    backend: Box<dyn Backend>,
    auto_cleanup: bool,
}

impl std::fmt::Debug for Actor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Actor")
            .field("auto_cleanup", &self.auto_cleanup)
            .finish_non_exhaustive()
    }
}

/// The `GraphReader` of `config.mjolnir`, through the configured tile store.
///
/// # Errors
/// A missing `mjolnir` section or a store that cannot be opened.
pub fn graph_reader_from_config(config: &Config) -> Result<GraphReader, String> {
    let mjolnir = config.get_child("mjolnir").map_err(|e| e.to_string())?;
    GraphReader::new(&mjolnir).map_err(|e| e.to_string())
}

impl Actor {
    /// `actor_t(config, reader, auto_cleanup)` with odin and tyr from `backend`. Without a
    /// reader one is built from `config.mjolnir`.
    ///
    /// # Errors
    /// The reader or a worker cannot be built from `config`.
    pub fn with_backend(
        config: &Config,
        reader: Option<Arc<GraphReader>>,
        backend: Box<dyn Backend>,
        auto_cleanup: bool,
    ) -> Result<Self, String> {
        let reader = match reader {
            Some(r) => r,
            None => Arc::new(graph_reader_from_config(config)?),
        };
        let deps = LokiDeps::from_config(config, &reader, Some(Arc::new(ThorRouteMatcher)));
        let mut loki = LokiWorker::new(config, Arc::clone(&reader), deps)?;
        // loki::Reach is a thor::Dijkstras
        loki.search_mut()
            .reach_mut()
            .set_exact_expansion(Some(Box::new(DijkstrasReach::new(config))));
        let thor = ThorWorker::new(config, Some(Arc::clone(&reader)))?;
        Ok(Self {
            reader,
            loki,
            thor,
            backend,
            auto_cleanup,
        })
    }

    /// The graph reader every worker shares.
    #[must_use]
    pub fn reader(&self) -> &Arc<GraphReader> {
        &self.reader
    }

    /// `loki_worker_t::actions`: whether the service enables `action`.
    #[must_use]
    pub fn action_allowed(&self, action: i32) -> bool {
        self.loki.action_allowed(action)
    }

    /// The `106` error listing the enabled actions.
    #[must_use]
    pub fn action_error(&self) -> ValhallaError {
        ValhallaError::new(106, self.loki.action_str())
    }

    /// The `Cache-Control` headers of `/tile` responses.
    #[must_use]
    pub fn mvt_headers(&self) -> &[(String, String)] {
        self.loki.mvt_headers()
    }

    #[must_use]
    pub fn backend(&self) -> &dyn Backend {
        self.backend.as_ref()
    }

    /// `cleanup`: of loki, thor and odin.
    pub fn cleanup(&mut self) {
        let _span = debug_span!("cleanup").entered();
        self.loki.cleanup();
        self.thor.cleanup();
        self.backend.cleanup();
    }

    /// `set_interrupts`: thor's algorithms (and through thor the graph reader) and odin.
    pub fn set_interrupts(&mut self, interrupt: Option<InterruptFn>) {
        self.thor.set_interrupt(interrupt.clone());
        self.backend.set_interrupt(interrupt);
    }

    /// The body of every action: interrupts, parsing, the work, and the cleanup.
    fn call(
        &mut self,
        request: &str,
        action: Action,
        interrupt: Option<InterruptFn>,
        api: Option<&mut Api>,
    ) -> Result<Vec<u8>, Error> {
        self.set_interrupts(interrupt);
        let mut dummy = Api::default();
        let api = api.unwrap_or(&mut dummy);
        let result = worker::parse_api(request, action, api)
            .and_then(|()| self.run(api).map_err(Error::Valhalla));
        if self.auto_cleanup {
            self.cleanup();
        }
        result
    }

    /// Runs the action of an already parsed request and serializes the response; the http
    /// service calls this after `ParseApi(http_request)`.
    ///
    /// # Errors
    /// The workers' and serializers' errors; `106` when the request has no valid action; a
    /// `valhalla_exception_t` the reader raised while loading a tile (446 when the remote
    /// tileset changed), which C++ throws out of the request.
    pub fn run(&mut self, api: &mut Api) -> Result<Vec<u8>, ValhallaError> {
        let _ = graph_reader::take_last_error();
        let result = self.run_action(api);
        match graph_reader::take_last_error() {
            Some(graph_reader::ReaderError::Valhalla(e)) => Err(e),
            _ => result,
        }
    }

    fn run_action(&mut self, api: &mut Api) -> Result<Vec<u8>, ValhallaError> {
        let action = api.options.as_ref().map_or(0, |o| o.action);
        match Action::try_from(action) {
            Ok(Action::Route) => {
                debug_span!("loki", action = "route").in_scope(|| self.loki.route(api))?;
                debug_span!("thor", action = "route").in_scope(|| self.thor.route(api))?;
                self.narrate(api)
            }
            Ok(Action::Locate) => {
                debug_span!("loki", action = "locate").in_scope(|| self.loki.locate(api))?;
                Ok(debug_span!("tyr", action = "locate")
                    .in_scope(|| self.backend.serialize_locate(api, &self.reader))
                    .into_bytes())
            }
            Ok(Action::SourcesToTargets) => {
                debug_span!("loki", action = "matrix").in_scope(|| self.loki.matrix(api))?;
                debug_span!("thor", action = "matrix").in_scope(|| self.thor.matrix(api))?;
                Ok(debug_span!("tyr", action = "matrix")
                    .in_scope(|| self.backend.serialize_matrix(api)))
            }
            Ok(Action::OptimizedRoute) => {
                debug_span!("loki", action = "matrix").in_scope(|| self.loki.matrix(api))?;
                debug_span!("thor", action = "optimized_route")
                    .in_scope(|| self.thor.optimized_route(api))?;
                self.narrate(api)
            }
            Ok(Action::Isochrone) => {
                debug_span!("loki", action = "isochrones")
                    .in_scope(|| self.loki.isochrones(api))?;
                match debug_span!("thor", action = "isochrones")
                    .in_scope(|| self.thor.isochrones(api))?
                {
                    Some(mut iso) => debug_span!("tyr", action = "isochrones").in_scope(|| {
                        self.backend
                            .serialize_isochrones(api, &mut iso.intervals, &iso.grid)
                    }),
                    None => Ok(Vec::new()),
                }
            }
            Ok(Action::TraceRoute) => {
                debug_span!("loki", action = "trace").in_scope(|| self.loki.trace(api))?;
                debug_span!("thor", action = "trace_route")
                    .in_scope(|| self.thor.trace_route(api))?;
                self.narrate(api)
            }
            Ok(Action::TraceAttributes) => {
                debug_span!("loki", action = "trace").in_scope(|| self.loki.trace(api))?;
                let mut results = debug_span!("thor", action = "trace_attributes")
                    .in_scope(|| self.thor.trace_attributes(api))?;
                Ok(
                    debug_span!("tyr", action = "trace_attributes").in_scope(|| {
                        self.backend.serialize_trace_attributes(
                            api,
                            &self.thor.controller,
                            &mut results,
                        )
                    }),
                )
            }
            Ok(Action::Height) => {
                let (heights, ranges) =
                    debug_span!("loki", action = "height").in_scope(|| self.loki.height(api))?;
                Ok(debug_span!("tyr", action = "height")
                    .in_scope(|| self.backend.serialize_height(api, &heights, &ranges))
                    .into_bytes())
            }
            Ok(Action::TransitAvailable) => {
                debug_span!("loki", action = "transit_available")
                    .in_scope(|| self.loki.transit_available(api))?;
                Ok(debug_span!("tyr", action = "transit_available")
                    .in_scope(|| self.backend.serialize_transit_available(api))
                    .into_bytes())
            }
            Ok(Action::Expansion) => self.run_expansion(api),
            Ok(Action::Centroid) => {
                debug_span!("loki", action = "route").in_scope(|| self.loki.route(api))?;
                debug_span!("thor", action = "centroid").in_scope(|| self.thor.centroid(api))?;
                self.narrate(api)
            }
            Ok(Action::Status) => {
                debug_span!("loki", action = "status").in_scope(|| self.loki.status(api))?;
                Ok(debug_span!("tyr", action = "status")
                    .in_scope(|| self.backend.serialize_status(api)))
            }
            Ok(Action::Tile) => {
                debug_span!("loki", action = "render_tile").in_scope(|| self.loki.render_tile(api))
            }
            Ok(Action::NoAction) | Err(_) => Err(ValhallaError::from_code(106)),
        }
    }

    /// The search of the request's `expansion_action`, then its expansion.
    fn run_expansion(&mut self, api: &mut Api) -> Result<Vec<u8>, ValhallaError> {
        let exp_action = api.options.as_ref().map_or(0, OptionsExt::expansion_action);
        if exp_action == Action::Route as i32 {
            debug_span!("loki", action = "route").in_scope(|| self.loki.route(api))?;
        } else if exp_action == Action::Isochrone as i32 {
            debug_span!("loki", action = "isochrones").in_scope(|| self.loki.isochrones(api))?;
        } else {
            debug_span!("loki", action = "matrix").in_scope(|| self.loki.matrix(api))?;
        }
        let algo = debug_span!("thor", action = "expansion").in_scope(|| self.thor.expansion(api));
        Ok(debug_span!("tyr", action = "expansion")
            .in_scope(|| self.backend.serialize_expansion(api, &algo)))
    }

    /// odin's narrative, then the directions in the request's format.
    fn narrate(&mut self, api: &mut Api) -> Result<Vec<u8>, ValhallaError> {
        debug_span!("odin", action = "narrate").in_scope(|| self.backend.narrate(api))?;
        Ok(debug_span!("tyr", action = "directions")
            .in_scope(|| self.backend.serialize_directions(api)))
    }

    /// `act`: runs the action already set in `api.options` (whose options are validated again).
    ///
    /// # Errors
    /// `106` without an action, then those of the action.
    pub fn act(&mut self, api: &mut Api, interrupt: Option<InterruptFn>) -> Result<Vec<u8>, Error> {
        let action = api.options.as_ref().map_or(0, |o| o.action);
        let action = match Action::try_from(action) {
            Ok(Action::NoAction) | Err(_) => {
                return Err(Error::Valhalla(ValhallaError::from_code(106)));
            }
            Ok(a) => a,
        };
        self.call("", action, interrupt, Some(api))
    }

    /// Answers `request` for `action`: what the per-action methods share.
    ///
    /// # Errors
    /// Those of parsing and of the action.
    pub fn action(
        &mut self,
        action: Action,
        request: &str,
        interrupt: Option<InterruptFn>,
        api: Option<&mut Api>,
    ) -> Result<Vec<u8>, Error> {
        if action == Action::NoAction {
            return Err(Error::Valhalla(ValhallaError::from_code(106)));
        }
        self.call(request, action, interrupt, api)
    }
}

macro_rules! actions {
    ($( $(#[$m:meta])* $name:ident => $action:ident; )*) => {
        impl Actor {
            $(
                $(#[$m])*
                ///
                /// # Errors
                /// Those of parsing and of the action.
                pub fn $name(
                    &mut self,
                    request: &str,
                    interrupt: Option<InterruptFn>,
                    api: Option<&mut Api>,
                ) -> Result<Vec<u8>, Error> {
                    self.call(request, Action::$action, interrupt, api)
                }
            )*
        }
    };
}

actions! {
    /// `route`: loki route, thor route, odin narrate.
    route => Route;
    /// `locate`
    locate => Locate;
    /// `matrix`: `/sources_to_targets`.
    matrix => SourcesToTargets;
    /// `optimized_route`: loki matrix, thor optimized route, odin narrate.
    optimized_route => OptimizedRoute;
    /// `isochrone`
    isochrone => Isochrone;
    /// `trace_route`: loki trace, thor trace route, odin narrate.
    trace_route => TraceRoute;
    /// `trace_attributes`
    trace_attributes => TraceAttributes;
    /// `height`
    height => Height;
    /// `transit_available`
    transit_available => TransitAvailable;
    /// `expansion`
    expansion => Expansion;
    /// `centroid`: loki route, thor centroid, odin narrate.
    centroid => Centroid;
    /// `status`
    status => Status;
    /// `tile`: the MVT of `/tile`.
    tile => Tile;
}

mod full {
    use super::{
        Api, AttributesController, Backend, ContourInterval, GraphReader, GriddedData,
        MapMatchResult, ValhallaError,
    };

    /// odin's `OdinWorker` and tyr's serializers.
    pub struct OdinTyr {
        odin: odin::OdinWorker,
    }

    impl OdinTyr {
        #[must_use]
        pub fn new(config: &config::Config) -> Self {
            Self {
                odin: odin::OdinWorker::new(config),
            }
        }
    }

    impl Backend for OdinTyr {
        fn narrate(&self, api: &mut Api) -> Result<(), ValhallaError> {
            self.odin.narrate(api)
        }
        fn serialize_directions(&self, api: &mut Api) -> Vec<u8> {
            tyr::serialize_directions(api)
        }
        fn serialize_matrix(&self, api: &mut Api) -> Vec<u8> {
            tyr::serialize_matrix(api)
        }
        fn serialize_isochrones(
            &self,
            api: &mut Api,
            intervals: &mut [ContourInterval],
            grid: &GriddedData<2>,
        ) -> Result<Vec<u8>, ValhallaError> {
            tyr::serialize_isochrones(api, intervals, grid)
        }
        fn serialize_expansion(&self, api: &mut Api, algo: &str) -> Vec<u8> {
            tyr::serialize_expansion(api, algo)
        }
        fn serialize_status(&self, api: &mut Api) -> Vec<u8> {
            tyr::serialize_status(api)
        }
        fn serialize_trace_attributes(
            &self,
            api: &mut Api,
            controller: &AttributesController,
            results: &mut [MapMatchResult],
        ) -> Vec<u8> {
            tyr::serialize_trace_attributes(api, controller, results)
        }
        fn serialize_locate(&self, api: &Api, reader: &GraphReader) -> String {
            tyr::serialize_locate(api, reader)
        }
        fn serialize_height(&self, api: &Api, heights: &[f64], ranges: &[f64]) -> String {
            tyr::serialize_height(api, heights, ranges)
        }
        fn serialize_transit_available(&self, api: &Api) -> String {
            tyr::serialize_transit_available(api)
        }
        fn serialize_error(&self, error: &ValhallaError, api: &mut Api) -> Vec<u8> {
            tyr::serialize_error(error, api)
        }
    }

    impl super::Actor {
        /// `actor_t(config, reader, auto_cleanup)` with odin and tyr.
        ///
        /// # Errors
        /// The reader or a worker cannot be built from `config`.
        pub fn new(
            config: &config::Config,
            reader: Option<std::sync::Arc<GraphReader>>,
        ) -> Result<Self, String> {
            Self::with_backend(config, reader, Box::new(OdinTyr::new(config)), true)
        }
    }
}

pub use full::OdinTyr;
