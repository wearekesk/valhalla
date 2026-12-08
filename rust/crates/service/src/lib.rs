//! The Valhalla HTTP service: the port of `src/valhalla_service.cc` with axum in place of
//! prime_server and its loki/thor/odin worker chain.
//!
//! Each request runs on a blocking thread with an [`Actor`] checked out of a pool of
//! `concurrency` actors over one shared graph reader, as each C++ worker thread handles one
//! request at a time. A client that disconnects, or a request that times out, interrupts the
//! work through the thor/odin interrupt hooks.

#![allow(clippy::module_name_repetitions, clippy::doc_markdown)]

pub mod handler;
pub mod one_shot;
pub mod run;
pub mod server;
pub mod settings;
pub mod telemetry;

pub use handler::{HttpResponse, Request, Stats, handle};
pub use one_shot::one_shot;
pub use run::run_http;
pub use server::Service;
pub use settings::ServiceConfig;
pub use valhalla::Actor;
