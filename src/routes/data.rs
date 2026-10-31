//! `/data`: every table and document, exactly as read, with the query grammar on tables.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::Query;
use axum_extra::extract::QueryRejection;
use serde_json::{Value, json};

use super::AppState;
use crate::catalog::{self, ADDITIONAL_FILE, Class, METADATA_FILE, REPLAY_FILE, RUN_FILE};
use crate::error::{ApiError, ErrorBody};
use crate::query::{self, ApplyError, Tables, type_name};
use crate::render;

/// The documents of the catalogue, served as JSON under these names.
const DOCUMENTS: [(Class, &str, &str); 3] = [
    (Class::Output, "run", RUN_FILE),
    (Class::Additional, "additional", ADDITIONAL_FILE),
    (Class::InputDb, "metadata", METADATA_FILE),
];

/// Every table and document, with columns, types, row counts and source files.
#[utoipa::path(get, path = "/data", tag = "data", responses((status = 200, body = Object)))]
pub async fn index(State(state): State<AppState>) -> Json<Value> {
    let dataset = &state.dataset;
    let tables: Vec<Value> = dataset
        .tables
        .iter()
        .map(|((class, name), table)| {
            let columns: Vec<Value> = table
                .api
                .schema()
                .iter()
                .zip(table.frame.get_column_names())
                .map(|((name, dtype), header)| {
                    json!({
                        "name": name.as_str(),
                        "header": header.as_str(),
                        "type": type_name(dtype),
                    })
                })
                .collect();
            json!({
                "class": class.segment(),
                "name": name,
                "path": format!("/data/{}/{name}", class.segment()),
                "rows": table.frame.height(),
                "columns": columns,
                "source": table.location,
            })
        })
        .collect();
    let documents: Vec<Value> = DOCUMENTS
        .iter()
        .filter_map(|(class, name, _)| {
            document(dataset, *class, name).map(|d| {
                json!({
                    "class": class.segment(),
                    "name": name,
                    "path": format!("/data/{}/{name}", class.segment()),
                    "source": d.location,
                })
            })
        })
        .collect();
    Json(json!({ "tables": tables, "documents": documents }))
}

fn document<'a>(
    dataset: &'a crate::dataset::Dataset,
    class: Class,
    name: &str,
) -> Option<&'a crate::dataset::Document> {
    match (class, name) {
        (Class::Output, "run") => dataset.run_document.as_ref(),
        (Class::Additional, "additional") => dataset.additional_document.as_ref(),
        (Class::InputDb, "metadata") => Some(&dataset.metadata_document),
        _ => None,
    }
}

type Params = Result<Query<Vec<(String, String)>>, QueryRejection>;

/// The text of the `table` parameter of each class.
const TABLE: &str = "The file name without extension";
const SELECT: &str = "`[<alias>:]<column>` or `[<alias>:][<column>.]<fn>()`, comma-separated; \
                      `fn` is `sum`, `avg`, `min`, `max` or `count`, and the plain columns beside \
                      an aggregate are the groups";
const ORDER: &str = "`<column>[.asc|.desc][.nullsfirst|.nullslast]`, comma-separated";
const JOIN: &str = "`<class>/<table>:<left column>=<right column>`; repeatable";
const JOIN_HOW: &str = "`inner` (default) or `left`, for every `join`";
const FILTERS: &str = "Any other parameter is a filter on the column it names: \
                       `<column>=[not.]<op>.<value>`, `op` being `eq`, `neq`, `gt`, `gte`, `lt`, \
                       `lte`, `like`, `ilike`, `in` or `is`";

/// A table of the freeports output, as read.
#[utoipa::path(get, path = "/data/output/{table}", tag = "data", description = FILTERS,
    params(("table" = String, Path, description = TABLE, example = "investments"),
        ("select" = Option<String>, Query, description = SELECT),
        ("order" = Option<String>, Query, description = ORDER),
        ("limit" = Option<u64>, Query), ("offset" = Option<u64>, Query),
        ("join" = Option<String>, Query, description = JOIN),
        ("join_how" = Option<String>, Query, description = JOIN_HOW)),
    responses(
        (status = 200, description = "The rows, or CSV with `Accept: text/csv`",
            headers(("Content-Range" = String, description = "`<first>-<last>/<total>`, or `*/<total>` when no row is returned; `total` counts the rows that matched before `offset` and `limit`")),
            content((Vec<Object> = "application/json"), (String = "text/csv"))),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn output_table(
    State(state): State<AppState>,
    Path(name): Path<String>,
    params: Params,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    table(state, Class::Output, name, params, headers).await
}

/// A table of the additional source, as read.
#[utoipa::path(get, path = "/data/additional/{table}", tag = "data", description = FILTERS,
    params(("table" = String, Path, description = TABLE, example = "adjusted_values"),
        ("select" = Option<String>, Query, description = SELECT),
        ("order" = Option<String>, Query, description = ORDER),
        ("limit" = Option<u64>, Query), ("offset" = Option<u64>, Query),
        ("join" = Option<String>, Query, description = JOIN),
        ("join_how" = Option<String>, Query, description = JOIN_HOW)),
    responses(
        (status = 200, description = "The rows, or CSV with `Accept: text/csv`",
            headers(("Content-Range" = String, description = "`<first>-<last>/<total>`, or `*/<total>` when no row is returned; `total` counts the rows that matched before `offset` and `limit`")),
            content((Vec<Object> = "application/json"), (String = "text/csv"))),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn additional_table(
    State(state): State<AppState>,
    Path(name): Path<String>,
    params: Params,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    table(state, Class::Additional, name, params, headers).await
}

/// A table of the input database, as read.
#[utoipa::path(get, path = "/data/input-db/{table}", tag = "data", description = FILTERS,
    params(("table" = String, Path, description = TABLE, example = "company_to_list"),
        ("select" = Option<String>, Query, description = SELECT),
        ("order" = Option<String>, Query, description = ORDER),
        ("limit" = Option<u64>, Query), ("offset" = Option<u64>, Query),
        ("join" = Option<String>, Query, description = JOIN),
        ("join_how" = Option<String>, Query, description = JOIN_HOW)),
    responses(
        (status = 200, description = "The rows, or CSV with `Accept: text/csv`",
            headers(("Content-Range" = String, description = "`<first>-<last>/<total>`, or `*/<total>` when no row is returned; `total` counts the rows that matched before `offset` and `limit`")),
            content((Vec<Object> = "application/json"), (String = "text/csv"))),
        (status = 400, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn input_db_table(
    State(state): State<AppState>,
    Path(name): Path<String>,
    params: Params,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    table(state, Class::InputDb, name, params, headers).await
}

/// `run.json` exactly as recorded, signatures included, as JSON.
#[utoipa::path(get, path = "/data/output/run", tag = "data",
    responses((status = 200, body = Object), (status = 400, body = ErrorBody),
        (status = 404, description = "`run.json` is not in the output source", body = ErrorBody)))]
pub async fn run_document(
    State(state): State<AppState>,
    params: Params,
) -> Result<Response, ApiError> {
    serve_document(&state, Class::Output, "run", params)
}

/// `replay.json`, the report of a replay of the run, byte for byte: a forced replication grants
/// it beside the record, by its hash. Not in the index, since the node reads nothing in it.
#[utoipa::path(get, path = "/data/output/replay", tag = "data",
    responses((status = 200, body = Object), (status = 400, body = ErrorBody),
        (status = 404, description = "`replay.json` is not in the output source", body = ErrorBody)))]
pub async fn replay_document(
    State(state): State<AppState>,
    params: Params,
) -> Result<Response, ApiError> {
    no_parameters(params, Class::Output, "replay")?;
    match &state.dataset.replay_document {
        Some(replay) => Ok((
            [(header::CONTENT_TYPE, "application/json")],
            replay.bytes.clone(),
        )
            .into_response()),
        None => Err(ApiError::not_found(format!(
            "`{REPLAY_FILE}` is not in the output source"
        ))),
    }
}

/// `additional.json` of the additional source, as JSON.
#[utoipa::path(get, path = "/data/additional/additional", tag = "data",
    responses((status = 200, body = Object), (status = 400, body = ErrorBody),
        (status = 404, description = "`additional.json` is not in the additional source", body = ErrorBody)))]
pub async fn additional_document(
    State(state): State<AppState>,
    params: Params,
) -> Result<Response, ApiError> {
    serve_document(&state, Class::Additional, "additional", params)
}

/// `metadata.yaml` of the input database, as JSON.
#[utoipa::path(get, path = "/data/input-db/metadata", tag = "data",
    responses((status = 200, body = Object), (status = 400, body = ErrorBody)))]
pub async fn metadata_document(
    State(state): State<AppState>,
    params: Params,
) -> Result<Response, ApiError> {
    serve_document(&state, Class::InputDb, "metadata", params)
}

/// `/data/{class}/{name}` for any other class: a `404` that names the classes.
pub async fn unknown_class(Path((class, _)): Path<(String, String)>) -> ApiError {
    ApiError::not_found(format!(
        "there is no class `{class}`: the classes are {}",
        query::class_names()
    ))
}

fn serve_document(
    state: &AppState,
    class: Class,
    name: &str,
    params: Params,
) -> Result<Response, ApiError> {
    no_parameters(params, class, name)?;
    let (_, _, file) = DOCUMENTS
        .iter()
        .find(|(c, n, _)| *c == class && *n == name)
        .expect("the routes name documents of the catalogue");
    match document(&state.dataset, class, name) {
        Some(d) => Ok(Json(d.value.clone()).into_response()),
        None => Err(ApiError::not_found(format!(
            "`{file}` is not in the {class} source"
        ))),
    }
}

fn no_parameters(params: Params, class: Class, name: &str) -> Result<(), ApiError> {
    let Query(params) = params.map_err(|e| ApiError::bad_request(e.body_text()))?;
    if params.is_empty() {
        Ok(())
    } else {
        Err(ApiError::bad_request(format!(
            "`/data/{class}/{name}` is a document, not a table: it takes no parameters"
        )))
    }
}

async fn table(
    state: AppState,
    class: Class,
    name: String,
    params: Params,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let dataset = state.dataset;
    let Query(params) = params.map_err(|e| ApiError::bad_request(e.body_text()))?;

    if dataset.table(class, &name).is_none() {
        return Err(match catalog::table(class, &name) {
            Some(spec) => {
                ApiError::not_found(format!("`{}` is not in the {class} source", spec.file))
            }
            None => ApiError::not_found(format!(
                "there is no table `{name}` in {class}: its tables are {}",
                dataset.names(class).join(", ")
            )),
        });
    }

    let plan = query::parse(&params).map_err(|e| ApiError::bad_request(e.0))?;
    let csv = wants_csv(&headers);
    let file_headers = csv.then(|| {
        let joined = plan.joins.iter().map(|j| (j.class, j.table.as_str()));
        file_headers(&dataset, (class, &name), joined)
    });
    let offset = plan.offset;
    let worker = dataset.clone();
    let answer = tokio::task::spawn_blocking(move || {
        let base = worker.api_table(class, &name).expect("checked above");
        plan.apply(base, worker.as_ref())
    })
    .await
    .map_err(|e| ApiError::internal(format!("the query stopped: {e}")))?
    .map_err(|e| match e {
        ApplyError::Query(e) => ApiError::bad_request(e.0),
        e @ ApplyError::Engine(_) => ApiError::internal(e.to_string()),
    })?;

    let range = content_range(offset, answer.frame.height(), answer.total);
    let mut frame = answer.frame;
    let mut response = if let Some(file_headers) = file_headers {
        // The CSV carries the files' own headers: an unfiltered table is the source file again.
        let names: Vec<String> = frame
            .get_column_names()
            .iter()
            .map(|n| {
                file_headers
                    .get(n.as_str())
                    .cloned()
                    .unwrap_or_else(|| n.to_string())
            })
            .collect();
        frame
            .set_column_names(&names)
            .map_err(|e| ApiError::internal(format!("cannot write CSV: {e}")))?;
        let bytes = render::frame_to_csv(&mut frame)
            .map_err(|e| ApiError::internal(format!("cannot write CSV: {e}")))?;
        ([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], bytes).into_response()
    } else {
        Json(render::frame_to_json(&frame)).into_response()
    };
    response.headers_mut().insert(
        header::CONTENT_RANGE,
        HeaderValue::from_str(&range).expect("digits, `-`, `*` and `/`"),
    );
    Ok(response)
}

/// The file header of every column a query on `base` and the `joined` tables can return, by its
/// name under `/data`; a joined column renamed `<table>.<name>` maps to `<table>.<header>`.
/// Aliases and aggregates are not in it and keep their names.
fn file_headers<'a>(
    dataset: &crate::dataset::Dataset,
    base: (Class, &'a str),
    joined: impl Iterator<Item = (Class, &'a str)>,
) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let pairs = |class, name| {
        dataset
            .tables
            .get(&(class, name))
            .into_iter()
            .flat_map(|t| {
                t.api
                    .get_column_names()
                    .into_iter()
                    .zip(t.frame.get_column_names())
            })
            .map(|(api, header)| (api.to_string(), header.to_string()))
            .collect::<Vec<_>>()
    };
    for (class, name) in joined {
        for (api, header) in pairs(class, name) {
            map.insert(format!("{name}.{api}"), format!("{name}.{header}"));
            map.entry(api).or_insert(header);
        }
    }
    // The base table's own columns win over a joined column of the same name.
    map.extend(pairs(base.0, base.1));
    map
}

/// CSV when the client asks for `text/csv`, as in PostgREST; JSON otherwise.
fn wants_csv(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .any(|media| media.split(';').next().unwrap_or_default().trim() == "text/csv")
}

/// `<first>-<last>/<total>`, or `*/<total>` when no row is returned (PostgREST's form).
fn content_range(offset: usize, returned: usize, total: usize) -> String {
    if returned == 0 {
        format!("*/{total}")
    } else {
        format!("{offset}-{}/{total}", offset + returned - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_forms() {
        assert_eq!(content_range(0, 50, 7396), "0-49/7396");
        assert_eq!(content_range(100, 1, 101), "100-100/101");
        assert_eq!(content_range(10, 0, 6), "*/6");
    }

    #[test]
    fn csv_only_when_asked() {
        let accept = |v: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::ACCEPT, HeaderValue::from_str(v).unwrap());
            wants_csv(&h)
        };
        assert!(accept("text/csv"));
        assert!(accept("application/json;q=0.5, text/csv; charset=utf-8"));
        assert!(!accept("application/json"));
        assert!(!accept("*/*"));
        assert!(!wants_csv(&HeaderMap::new()));
    }
}
