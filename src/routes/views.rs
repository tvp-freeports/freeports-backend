//! The view routes: each reads the `lists` parameter, then asks [`crate::views`].

use axum::Json;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::{Query, QueryRejection};
use serde::Serialize;

use super::AppState;
use crate::error::{ApiError, ErrorBody};
use crate::metrics::check_lists;
use crate::model::Model;
use crate::views::{
    self, CompanyDetail, CompanyView, Envelope, FundDetail, FundView, GroupDetail, GroupView,
    HoldingView, ListView, ReportView,
};

type Params = Result<Query<Vec<(String, String)>>, QueryRejection>;

const LISTS: &str = "Comma-separated target lists to restrict \"listed\" to; default: every \
                     target list of the run";
const BANKING_FILE: &str = "`banking_groups_to_funds.csv` is not in the additional source";
const FUND_GROUP_FILE: &str = "`fund_grouping.csv` is not in the additional source";

/// The selection of the request: `lists` is the one parameter a view takes.
fn selection(model: &Model, params: Params) -> Result<Vec<String>, ApiError> {
    let Query(params) = params.map_err(|e| ApiError::bad_request(e.body_text()))?;
    let mut lists = None;
    for (key, value) in &params {
        match key.as_str() {
            "lists" if lists.is_none() => lists = Some(value.as_str()),
            "lists" => return Err(ApiError::bad_request("`lists` may be given only once")),
            _ => {
                return Err(ApiError::bad_request(format!(
                    "unknown parameter `{key}`: a view takes only `lists`, e.g. `lists=OHCHR25,DBIO25`; \
                     to filter or sort, query the tables under `/data`"
                )));
            }
        }
    }
    check_lists(model, lists).map_err(ApiError::bad_request)
}

fn fund_id(raw: &str) -> Result<i64, ApiError> {
    raw.parse().map_err(|_| {
        ApiError::bad_request(format!("`{raw}` is not a fund ID: fund IDs are integers"))
    })
}

fn json<T: Serialize>(value: T) -> Response {
    Json(value).into_response()
}

/// The lists of the input database, and which of them the run searched.
#[utoipa::path(get, path = "/lists", tag = "views",
    params(("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<Vec<ListView>>), (status = 400, body = ErrorBody)))]
pub async fn lists(State(s): State<AppState>, params: Params) -> Result<Response, ApiError> {
    Ok(json(views::lists(&s.model, selection(&s.model, params)?)))
}

/// The reports read, with their funds and listed holdings.
#[utoipa::path(get, path = "/reports", tag = "views",
    params(("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<Vec<ReportView>>), (status = 400, body = ErrorBody)))]
pub async fn reports(State(s): State<AppState>, params: Params) -> Result<Response, ApiError> {
    Ok(json(views::reports(&s.model, selection(&s.model, params)?)))
}

/// Every fund, with its exposure to the selected lists.
#[utoipa::path(get, path = "/funds", tag = "views",
    params(("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<Vec<FundView>>), (status = 400, body = ErrorBody)))]
pub async fn funds(State(s): State<AppState>, params: Params) -> Result<Response, ApiError> {
    Ok(json(views::funds(&s.model, selection(&s.model, params)?)))
}

/// One fund, with its net-assets history and former names.
#[utoipa::path(get, path = "/funds/{fund_id}", tag = "views",
    params(("fund_id" = i64, Path, description = "The fund ID of the output"), ("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<FundDetail>), (status = 400, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn fund(
    State(s): State<AppState>,
    Path(id): Path<String>,
    params: Params,
) -> Result<Response, ApiError> {
    let id = fund_id(&id)?;
    Ok(json(views::fund(
        &s.model,
        selection(&s.model, params)?,
        id,
    )?))
}

/// The listed holdings of one fund.
#[utoipa::path(get, path = "/funds/{fund_id}/holdings", tag = "views",
    params(("fund_id" = i64, Path, description = "The fund ID of the output"), ("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<Vec<HoldingView>>), (status = 400, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn fund_holdings(
    State(s): State<AppState>,
    Path(id): Path<String>,
    params: Params,
) -> Result<Response, ApiError> {
    let id = fund_id(&id)?;
    Ok(json(views::fund_holdings(
        &s.model,
        selection(&s.model, params)?,
        id,
    )?))
}

/// Every banking group, with the exposure of its funds.
#[utoipa::path(get, path = "/banking-groups", tag = "views",
    params(("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<Vec<GroupView>>), (status = 400, body = ErrorBody), (status = 503, description = BANKING_FILE, body = ErrorBody)))]
pub async fn banking_groups(
    State(s): State<AppState>,
    params: Params,
) -> Result<Response, ApiError> {
    Ok(json(views::groups(
        &s.model,
        selection(&s.model, params)?,
        true,
    )?))
}

/// One banking group, with its funds and the companies they hold.
#[utoipa::path(get, path = "/banking-groups/{name}", tag = "views",
    params(("name" = String, Path, description = "The banking group, percent-encoded"), ("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<GroupDetail>), (status = 400, body = ErrorBody), (status = 404, body = ErrorBody), (status = 503, description = BANKING_FILE, body = ErrorBody)))]
pub async fn banking_group(
    State(s): State<AppState>,
    Path(name): Path<String>,
    params: Params,
) -> Result<Response, ApiError> {
    Ok(json(views::group(
        &s.model,
        selection(&s.model, params)?,
        true,
        &name,
    )?))
}

/// Every fund group, with the exposure of its funds.
#[utoipa::path(get, path = "/fund-groups", tag = "views",
    params(("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<Vec<GroupView>>), (status = 400, body = ErrorBody), (status = 503, description = FUND_GROUP_FILE, body = ErrorBody)))]
pub async fn fund_groups(State(s): State<AppState>, params: Params) -> Result<Response, ApiError> {
    Ok(json(views::groups(
        &s.model,
        selection(&s.model, params)?,
        false,
    )?))
}

/// One fund group, with its funds and the companies they hold.
#[utoipa::path(get, path = "/fund-groups/{name}", tag = "views",
    params(("name" = String, Path, description = "The fund group, percent-encoded"), ("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<GroupDetail>), (status = 400, body = ErrorBody), (status = 404, body = ErrorBody), (status = 503, description = FUND_GROUP_FILE, body = ErrorBody)))]
pub async fn fund_group(
    State(s): State<AppState>,
    Path(name): Path<String>,
    params: Params,
) -> Result<Response, ApiError> {
    Ok(json(views::group(
        &s.model,
        selection(&s.model, params)?,
        false,
        &name,
    )?))
}

/// Every listed company that some fund holds.
#[utoipa::path(get, path = "/companies", tag = "views",
    params(("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<Vec<CompanyView>>), (status = 400, body = ErrorBody)))]
pub async fn companies(State(s): State<AppState>, params: Params) -> Result<Response, ApiError> {
    Ok(json(views::companies(
        &s.model,
        selection(&s.model, params)?,
    )))
}

/// One listed company, with every holding of it.
#[utoipa::path(get, path = "/companies/{name}", tag = "views",
    params(("name" = String, Path, description = "The company as the input database names it, percent-encoded"), ("lists" = Option<String>, Query, description = LISTS, example = "OHCHR25,DBIO25")),
    responses((status = 200, body = Envelope<CompanyDetail>), (status = 400, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn company(
    State(s): State<AppState>,
    Path(name): Path<String>,
    params: Params,
) -> Result<Response, ApiError> {
    Ok(json(views::company(
        &s.model,
        selection(&s.model, params)?,
        &name,
    )?))
}
