//! Logging to stderr, at the level of the `verbosity` setting (`docs/configuration.md`).
//!
//! stderr is read live, so lines are short: no timestamp (the container runtime or journald adds
//! one) and no module path.

use std::io::IsTerminal;
use std::time::Instant;

use axum::extract::Request;
use axum::middleware::Next;
use axum::response::Response;
use tracing::level_filters::LevelFilter;

use crate::config::Verbosity;

pub fn level(verbosity: Verbosity) -> LevelFilter {
    match verbosity {
        Verbosity::Silent => LevelFilter::OFF,
        Verbosity::Error => LevelFilter::ERROR,
        Verbosity::Warn => LevelFilter::WARN,
        Verbosity::Info => LevelFilter::INFO,
        Verbosity::Debug => LevelFilter::DEBUG,
        Verbosity::Trace => LevelFilter::TRACE,
    }
}

/// Installs the subscriber for the whole process; call once, before anything logs.
pub fn init(verbosity: Verbosity) {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_max_level(level(verbosity))
        .without_time()
        .with_target(false)
        .init();
}

/// One `debug` line per request: what was asked, what was answered, how long it took. A server
/// error is logged where it is made, with its message ([`crate::error::ApiError`]).
pub async fn request(request: Request, next: Next) -> Response {
    let started = Instant::now();
    let method = request.method().clone();
    let uri = request.uri().clone();
    let response = next.run(request).await;
    tracing::debug!(
        "{method} {uri} → {} in {:.1} ms",
        response.status().as_u16(),
        started.elapsed().as_secs_f64() * 1000.0
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_verbosity_has_its_level() {
        assert_eq!(level(Verbosity::Silent), LevelFilter::OFF);
        assert_eq!(level(Verbosity::Error), LevelFilter::ERROR);
        assert_eq!(level(Verbosity::Warn), LevelFilter::WARN);
        assert_eq!(level(Verbosity::Info), LevelFilter::INFO);
        assert_eq!(level(Verbosity::Debug), LevelFilter::DEBUG);
        assert_eq!(level(Verbosity::Trace), LevelFilter::TRACE);
    }
}
