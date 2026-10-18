//! The routes about the node itself: `/`, `/health`, `/openapi.json`, `/traceability`.

use axum::Json;
use axum::extract::State;
use axum::response::Html;
use serde::Serialize;
use utoipa::ToSchema;

use super::AppState;
use crate::traceability::{self, Traceability};
use crate::{openapi, page};

/// A node answers only once its data is loaded, so being up is being ready.
#[derive(Debug, Serialize, ToSchema)]
pub struct Health {
    /// Always `ok`.
    pub status: &'static str,
    /// The version of freeports-backend.
    pub version: &'static str,
}

/// Liveness and readiness: a node answers only once its data is loaded.
#[utoipa::path(get, path = "/health", tag = "node", responses((status = 200, body = Health)))]
pub async fn health() -> Json<Health> {
    Json(Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

/// This contract.
#[utoipa::path(get, path = "/openapi.json", tag = "node",
    responses((status = 200, description = "OpenAPI 3.1", body = Object)))]
pub async fn openapi() -> Json<&'static utoipa::openapi::OpenApi> {
    Json(openapi::document())
}

/// What produced the data: run, format repository, input database, sources, load warnings.
#[utoipa::path(get, path = "/traceability", tag = "views",
    responses((status = 200, body = Traceability)))]
pub async fn traceability(State(state): State<AppState>) -> Json<Traceability> {
    Json(trace(&state))
}

/// Server status and the API documentation, as a page.
#[utoipa::path(get, path = "/", tag = "node",
    responses((status = 200, description = "A self-contained HTML page", content_type = "text/html", body = String)))]
pub async fn root(State(state): State<AppState>) -> Html<String> {
    Html(page::render(&state, &trace(&state)))
}

fn trace(state: &AppState) -> Traceability {
    traceability::build(
        &state.dataset,
        &state.model,
        state.formats_repo_url.as_deref(),
    )
}
