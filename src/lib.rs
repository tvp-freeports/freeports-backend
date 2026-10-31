//! A freeports node: serves one run's output, the hand-made additional files and the input
//! database it used (`docs/README.md`).

pub mod catalog;
pub mod config;
pub mod dataset;
pub mod error;
pub mod grants;
pub mod logging;
pub mod metrics;
pub mod model;
pub mod openapi;
mod page;
pub mod query;
pub mod render;
pub mod routes;
pub mod source;
#[cfg(test)]
mod testing;
pub mod traceability;
pub mod views;

pub use routes::{Options, app};

/// The Tokio runtime the node serves on, with `threads` worker threads.
pub fn runtime(threads: config::Threads) -> std::io::Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(threads.count())
        .enable_all()
        .build()
}

/// Serves `router` on `listener` until `shutdown` completes, then stops accepting connections and
/// returns once the open requests are answered.
pub async fn serve(
    listener: tokio::net::TcpListener,
    router: axum::Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await
}

/// The signals that stop the node: SIGINT and SIGTERM (only Ctrl-C off Unix). Installed before
/// the node listens, so that a signal never finds the default action, which kills the process.
pub struct StopSignals {
    #[cfg(unix)]
    interrupt: tokio::signal::unix::Signal,
    #[cfg(unix)]
    terminate: tokio::signal::unix::Signal,
}

impl StopSignals {
    /// Needs a Tokio runtime.
    pub fn install() -> std::io::Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                interrupt: signal(SignalKind::interrupt())?,
                terminate: signal(SignalKind::terminate())?,
            })
        }
        #[cfg(not(unix))]
        Ok(Self {})
    }

    /// Completes on the first of the signals; returns its name.
    pub async fn received(mut self) -> &'static str {
        #[cfg(unix)]
        {
            tokio::select! {
                _ = self.interrupt.recv() => "SIGINT",
                _ = self.terminate.recv() => "SIGTERM",
            }
        }
        #[cfg(not(unix))]
        {
            match tokio::signal::ctrl_c().await {
                Ok(()) => "SIGINT",
                // Without Ctrl-C the node cannot stop cleanly: it serves until it is killed.
                Err(_) => std::future::pending().await,
            }
        }
    }
}
