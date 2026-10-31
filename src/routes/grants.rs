//! `/grants`: who vouches for the files of the parts behind the run (`docs/api.md` § Grants).

use axum::Json;
use axum::extract::{Path, State};

use super::AppState;
use crate::error::{ApiError, ErrorBody};
use crate::grants::{GrantsIndex, GrantsView, Part};

/// Who vouches for the parts behind the run: one summary per part whose grants the node serves,
/// as collected by the deployer — not verified by the node.
#[utoipa::path(get, path = "/grants", tag = "views",
    responses((status = 200, body = GrantsIndex)))]
pub async fn index(State(state): State<AppState>) -> Json<GrantsIndex> {
    Json(GrantsIndex {
        data: state.dataset.grants.iter().map(|g| g.summary()).collect(),
    })
}

/// One part's grants whole: contributors, methodologies, every grant — as collected.
#[utoipa::path(get, path = "/grants/{part}", tag = "views",
    params(("part" = String, Path, description = "`formats_repo`, `engine`, `input_db` or `output`")),
    responses(
        (status = 200, body = GrantsView),
        (status = 404, description = "A part this node serves no grants of", body = ErrorBody),
    ))]
pub async fn part(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<GrantsView>, ApiError> {
    let served: Vec<&str> = state.dataset.grants.iter().map(|g| g.part.name()).collect();
    let not_served = || {
        ApiError::not_found(format!(
            "this node serves no grants of `{name}`; it serves: {}",
            if served.is_empty() {
                "none".to_owned()
            } else {
                served.join(", ")
            }
        ))
    };
    let part = Part::parse(&name).ok_or_else(not_served)?;
    state
        .dataset
        .grants
        .iter()
        .find(|g| g.part == part)
        .map(|g| Json(g.view()))
        .ok_or_else(not_served)
}
