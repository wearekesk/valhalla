//! The http mode of `valhalla_service config.json [concurrency]`: one actor per concurrent
//! request, each over its own graph reader or all over a shared one (see [`actor_readers`]), a
//! tokio runtime for the sockets and as many blocking threads as actors, and a graceful shutdown
//! on SIGTERM or ctrl-c.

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

/// The graph reader of each of `settings.concurrency` actors.
///
/// A memory-mapped `mjolnir.tile_extract` gets a reader per actor, as each C++ worker has: the
/// page cache holds the tiles once, and the actors share no tile cache to contend on. Every other
/// source (`tile_dir`, `tile_url`, `tile_store`) gets one reader shared by all, so that its tile
/// cache and downloads are not multiplied by the actor count; it has
/// `max_concurrent_reader_users` transfer slots per actor ([`shared_reader_config`]).
/// `httpd.service.graph_reader_per_actor` forces either choice. Readers of one service share the
/// incident watcher and the shortcut recovery cache ([`GraphReader::sibling`]).
///
/// # Errors
/// A reader that cannot be built.
pub fn actor_readers(
    config: &Config,
    settings: &ServiceConfig,
) -> Result<Vec<Arc<GraphReader>>, String> {
    let has_extract = || {
        config
            .get_optional::<String>("mjolnir.tile_extract")
            .is_some_and(|e| !e.is_empty())
    };
    let first = match settings.graph_reader_per_actor {
        Some(true) => Some(valhalla::graph_reader_from_config(config)?),
        // an extract that does not load falls through to the next source, which is shared
        None if has_extract() => Some(valhalla::graph_reader_from_config(config)?)
            .filter(|r| !r.tile_extract().is_empty()),
        Some(false) | None => None,
    };
    let Some(first) = first else {
        let config = shared_reader_config(config, settings.concurrency)?;
        let reader = Arc::new(valhalla::graph_reader_from_config(&config)?);
        tracing::info!("{} actors share one graph reader", settings.concurrency);
        return Ok(vec![reader; settings.concurrency]);
    };
    let mjolnir = config.get_child("mjolnir").map_err(|e| e.to_string())?;
    let mut readers = Vec::with_capacity(settings.concurrency);
    for _ in 1..settings.concurrency {
        readers.push(Arc::new(
            first.sibling(&mjolnir).map_err(|e| e.to_string())?,
        ));
    }
    readers.push(Arc::new(first));
    tracing::info!("{} actors with a graph reader each", settings.concurrency);
    Ok(readers)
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
    let actors = actor_readers(config, &settings)?
        .into_iter()
        .map(|reader| make_actor(config, reader))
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
