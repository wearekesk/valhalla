//! The http mode of `valhalla_service config.json [concurrency]`: one actor per concurrent
//! request, each with its own graph reader as each C++ worker has (or one shared reader with
//! `httpd.service.shared_graph_reader`), a tokio runtime for the sockets and as many blocking
//! threads as actors, and a graceful shutdown on SIGTERM or ctrl-c.

use std::sync::Arc;

use config::Config;
use graph_reader::GraphReader;
use valhalla::Actor;

use crate::handler::Stats;
use crate::server::Service;
use crate::settings::ServiceConfig;

/// Resolves on SIGTERM or ctrl-c.
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
}

/// Runs the service until it is told to stop. `make_actor` builds each actor over its reader.
///
/// # Errors
/// Bad `httpd.service` settings, a reader or actor that cannot be built, or a listener that
/// cannot bind.
pub fn run_http(
    config: &Config,
    concurrency: Option<usize>,
    make_actor: impl Fn(&Config, Arc<GraphReader>) -> Result<Actor, String>,
) -> Result<(), String> {
    let settings = ServiceConfig::from_config(config, concurrency)?;
    // a reader shared by concurrent requests makes every tile lookup bump refcounts all threads
    // write to, which stops throughput from scaling past one request at a time
    let shared = settings
        .shared_graph_reader
        .then(|| valhalla::graph_reader_from_config(config).map(Arc::new))
        .transpose()?;
    let actors = (0..settings.concurrency)
        .map(|_| {
            let reader = match &shared {
                Some(r) => Arc::clone(r),
                None => Arc::new(valhalla::graph_reader_from_config(config)?),
            };
            make_actor(config, reader)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(settings.concurrency + 1)
        .build()
        .map_err(|e| e.to_string())?;
    let listen = settings.listen;
    let service = Service::new(settings, actors, Stats::new(config));
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind(listen)
            .await
            .map_err(|e| format!("Could not listen on {listen}: {e}"))?;
        tracing::info!("Listening on {listen}");
        service
            .serve(listener, shutdown_signal())
            .await
            .map_err(|e| e.to_string())
    })
}
