//! The http mode of `valhalla_service config.json [concurrency]`: one actor per concurrent
//! request over one shared graph reader (or a reader each with
//! `httpd.service.graph_reader_per_actor`), a tokio runtime for the sockets and as many blocking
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

/// The config of a reader shared by `concurrency` actors. C++ gives each worker a reader with
/// its own pool of `mjolnir.max_concurrent_reader_users` transfers, so the shared reader gets
/// that many per actor. An unset value is left to the tile store's default.
///
/// # Errors
/// A `max_concurrent_reader_users` that is not a count.
pub fn shared_reader_config(config: &Config, concurrency: usize) -> Result<Config, String> {
    const KEY: &str = "mjolnir.max_concurrent_reader_users";
    let mut config = config.clone();
    if config.get_optional::<String>(KEY).is_some() {
        let users = config.get::<usize>(KEY).map_err(|e| e.to_string())?;
        config
            .put(KEY, &users.saturating_mul(concurrency.max(1)))
            .map_err(|e| e.to_string())?;
    }
    Ok(config)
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
    let shared = if settings.graph_reader_per_actor {
        None
    } else {
        let config = shared_reader_config(config, settings.concurrency)?;
        Some(Arc::new(valhalla::graph_reader_from_config(&config)?))
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn users(config: &Config) -> Option<usize> {
        config.get_optional::<usize>("mjolnir.max_concurrent_reader_users")
    }

    #[test]
    fn shared_reader_users_scale_with_concurrency() {
        let c: Config = r#"{"mjolnir":{"max_concurrent_reader_users":2}}"#.parse().unwrap();
        assert_eq!(users(&shared_reader_config(&c, 8).unwrap()), Some(16));
        assert_eq!(users(&shared_reader_config(&c, 1).unwrap()), Some(2));
        assert_eq!(users(&c), Some(2));
        let reader =
            valhalla::graph_reader_from_config(&shared_reader_config(&c, 8).unwrap()).unwrap();
        assert_eq!(reader.max_concurrent_users(), 16);

        let unset: Config = r#"{"mjolnir":{}}"#.parse().unwrap();
        assert_eq!(users(&shared_reader_config(&unset, 8).unwrap()), None);

        let bad: Config = r#"{"mjolnir":{"max_concurrent_reader_users":"x"}}"#
            .parse()
            .unwrap();
        assert!(shared_reader_config(&bad, 8).is_err());
    }
}
