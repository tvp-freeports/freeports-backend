//! The views over HTTP: routes, the `lists` parameter, status codes. The values themselves are
//! tested in `src/views/tests.rs`.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use freeports_backend::config::{SourceLocation, Sources};
use freeports_backend::{Options, app, dataset};
use reqwest::StatusCode;
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

async fn node_with(fixture: &str, additional: Option<PathBuf>) -> String {
    let f = fixtures().join(fixture);
    let sources = Sources {
        output: SourceLocation::LocalDir(f.join("output")),
        input_db: SourceLocation::LocalDir(f.join("input-db")),
        additional: additional.map(SourceLocation::LocalDir),
    };
    let data = dataset::load(&sources).await.unwrap();
    let router = app(Arc::new(data), &Options::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}")
}

async fn node(fixture: &str) -> String {
    node_with(fixture, Some(fixtures().join(fixture).join("additional"))).await
}

async fn get(base: &str, path: &str) -> (StatusCode, Value) {
    let response = reqwest::get(format!("{base}{path}")).await.unwrap();
    let status = response.status();
    (status, response.json().await.unwrap())
}

async fn ok(base: &str, path: &str) -> Value {
    let (status, body) = get(base, path).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}

#[tokio::test]
async fn every_view_answers_with_the_envelope() {
    let base = node("tiny").await;
    for path in [
        "/lists",
        "/reports",
        "/funds",
        "/funds/1",
        "/funds/1/holdings",
        "/banking-groups",
        "/banking-groups/Bank%20X",
        "/fund-groups",
        "/fund-groups/G-EQUITY",
        "/companies",
        "/companies/Beta",
    ] {
        let body = ok(&base, path).await;
        for key in ["lists", "data", "coverage", "warnings"] {
            assert!(body.get(key).is_some(), "{path}: no {key}");
        }
    }
}

#[tokio::test]
async fn the_lists_parameter_changes_the_figures() {
    let base = node("tiny").await;
    let body = ok(&base, "/funds/1?lists=L2").await;
    assert_eq!(body["lists"], json!(["L2"]));
    assert_eq!(body["data"]["exposure"], 20000.0);
    let body = ok(&base, "/banking-groups/Bank%20Y?lists=L1").await;
    assert_eq!(body["data"]["exposure_pct"], 0.016);
}

#[tokio::test]
async fn a_list_outside_the_targets_is_400() {
    let base = node("tiny").await;
    let (status, body) = get(&base, "/funds?lists=L1,L3").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("`L3` is not a target list"),
        "{body}"
    );
}

#[tokio::test]
async fn other_parameters_are_400_pointing_at_data() {
    let base = node("tiny").await;
    let (status, body) = get(&base, "/funds?order=name").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"].as_str().unwrap().contains("`/data`"),
        "{body}"
    );
    let (status, _) = get(&base, "/funds?lists=L1&lists=L2").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn unknown_things_are_404() {
    let base = node("tiny").await;
    for path in [
        "/funds/99",
        "/funds/99/holdings",
        "/banking-groups/Nope",
        "/companies/Delta",
    ] {
        let (status, body) = get(&base, path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
        assert!(body["error"].is_string());
    }
}

#[tokio::test]
async fn a_fund_id_that_is_not_an_integer_is_400() {
    let base = node("tiny").await;
    let (status, body) = get(&base, "/funds/one").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"].as_str().unwrap().contains("not a fund ID"),
        "{body}"
    );
}

#[tokio::test]
async fn group_views_without_their_file_are_503() {
    let base = node_with("tiny", None).await;
    for (path, file) in [
        ("/banking-groups", "banking_groups_to_funds.csv"),
        ("/banking-groups/Bank%20X", "banking_groups_to_funds.csv"),
        ("/fund-groups", "fund_grouping.csv"),
    ] {
        let (status, body) = get(&base, path).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        assert!(body["error"].as_str().unwrap().contains(file), "{body}");
    }
    // the other views still answer
    ok(&base, "/funds").await;
    ok(&base, "/companies").await;
}

#[tokio::test]
async fn the_real_fixture_answers_every_view() {
    let base = node("real").await;
    let funds = ok(&base, "/funds").await;
    assert_eq!(funds["data"].as_array().unwrap().len(), 23);
    assert!(
        funds["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("investment 1"))
    );
    let groups = ok(&base, "/banking-groups").await;
    let name = groups["data"][0]["name"]
        .as_str()
        .unwrap()
        .replace(' ', "%20");
    ok(&base, &format!("/banking-groups/{name}")).await;
    ok(&base, "/fund-groups").await;
    let companies = ok(&base, "/companies").await;
    let company = companies["data"][0]["name"]
        .as_str()
        .unwrap()
        .replace(' ', "%20");
    ok(&base, &format!("/companies/{company}")).await;
}
