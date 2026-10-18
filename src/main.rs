use std::process::ExitCode;
use std::sync::Arc;

use clap::Parser;
use freeports_backend::catalog::Class;
use freeports_backend::config::{self, Cli, Settings};
use freeports_backend::dataset::{self, Dataset};
use freeports_backend::{Options, StopSignals, app, logging, runtime, serve};

fn main() -> ExitCode {
    let cli = Cli::parse();
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => {
            eprintln!("freeports-backend: cannot read the working directory: {e}");
            return ExitCode::from(2);
        }
    };
    let resolved = match config::resolve(&cli, &|name| std::env::var_os(name), &cwd) {
        Ok(resolved) => resolved,
        Err(e) => {
            eprintln!("freeports-backend: {e}");
            return ExitCode::from(2);
        }
    };
    // Before this point the verbosity is not known, so errors go straight to stderr.
    logging::init(resolved.settings.verbosity);
    for warning in &resolved.warnings {
        tracing::warn!("{warning}");
    }
    let threads = resolved.settings.threads.count();
    if std::env::var_os(POLARS_THREADS).is_none() {
        // SAFETY: no other thread exists yet, so none can read the environment meanwhile.
        unsafe { std::env::set_var(POLARS_THREADS, threads.to_string()) };
    }
    let runtime = match runtime(resolved.settings.threads) {
        Ok(runtime) => runtime,
        Err(e) => {
            tracing::error!("cannot start {threads} worker threads: {e}");
            return ExitCode::from(2);
        }
    };
    runtime.block_on(run(&resolved.settings, threads))
}

/// Polars' own thread pool, which evaluates the queries, is sized by this variable when it is
/// first used; without it, Polars takes one thread per CPU whatever the `threads` setting says.
const POLARS_THREADS: &str = "POLARS_MAX_THREADS";

async fn run(settings: &Settings, threads: usize) -> ExitCode {
    let data = match dataset::load(&settings.sources).await {
        Ok(data) => data,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::from(2);
        }
    };
    summary(&data);
    tracing::info!("worker threads: {threads}");
    let signals = match StopSignals::install() {
        Ok(signals) => signals,
        Err(e) => {
            tracing::error!("cannot listen for the stop signals: {e}");
            return ExitCode::from(2);
        }
    };
    let address = settings.bind_address();
    let router = app(Arc::new(data), &Options::from_settings(settings));
    let listener = match tokio::net::TcpListener::bind(address).await {
        Ok(listener) => listener,
        Err(e) => {
            tracing::error!("cannot listen on {address}: {e}");
            return ExitCode::from(2);
        }
    };
    match listener.local_addr() {
        Ok(bound) => tracing::info!("listening on http://{bound}/"),
        Err(_) => tracing::info!("listening on http://{address}/"),
    }
    let shutdown = async {
        let signal = signals.received().await;
        tracing::info!("{signal} received: answering the open requests, accepting no new ones");
    };
    match serve(listener, router, shutdown).await {
        Ok(()) => {
            tracing::info!("stopped");
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!("stopped serving on {address}: {e}");
            ExitCode::from(2)
        }
    }
}

/// What was loaded, then every warning: the first thing an operator reads.
fn summary(data: &Dataset) {
    let rows = |class, name| data.table(class, name).map_or(0, |t| t.height());
    tracing::info!(
        "output: {} ({} funds, {} holdings)",
        data.sources.output,
        rows(Class::Output, "funds"),
        rows(Class::Output, "investments")
    );
    let lists = rows(Class::InputDb, "lists");
    tracing::info!(
        "input database: {} (version {}, {lists} list{})",
        data.sources.input_db,
        data.metadata.info.version,
        if lists == 1 { "" } else { "s" }
    );
    match &data.sources.additional {
        Some(location) => {
            let present: Vec<&str> = data
                .additional_files
                .iter()
                .filter(|(_, present)| *present)
                .map(|(file, _)| *file)
                .collect();
            let present = if present.is_empty() {
                "no file of the catalogue".to_owned()
            } else {
                present.join(", ")
            };
            tracing::info!("additional: {location} ({present})");
        }
        None => tracing::info!("additional: none"),
    }
    tracing::info!("target lists: {}", data.target_lists.join(", "));
    for warning in &data.warnings {
        tracing::warn!("{warning}");
    }
}
