//! `/data` over HTTP: status codes, bodies, headers and the examples of `docs/api.md`, against the
//! `tiny` and `real` fixtures served by a node on a free port.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use freeports_backend::config::{CorsOrigins, SourceLocation, Sources};
use freeports_backend::{Options, app, dataset};
use reqwest::StatusCode;
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn local(path: PathBuf) -> SourceLocation {
    SourceLocation::LocalDir(path)
}

async fn node_with(fixture: &str, with_additional: bool, cors: CorsOrigins) -> String {
    let f = fixtures().join(fixture);
    let sources = Sources {
        output: local(f.join("output")),
        input_db: local(f.join("input-db")),
        additional: with_additional.then(|| local(f.join("additional"))),
    };
    let data = dataset::load(&sources).await.unwrap();
    let options = Options {
        cors_origins: cors,
        ..Options::default()
    };
    let router = app(Arc::new(data), &options);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}")
}

async fn node(fixture: &str) -> String {
    node_with(fixture, true, CorsOrigins::Any).await
}

/// GETs `path` (already percent-encoded where needed) and returns status, headers and body.
async fn get(base: &str, path: &str) -> (StatusCode, reqwest::header::HeaderMap, String) {
    let response = reqwest::get(format!("{base}{path}")).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    (status, headers, response.text().await.unwrap())
}

async fn json(base: &str, path: &str) -> Value {
    let (status, _, body) = get(base, path).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    serde_json::from_str(&body).unwrap()
}

async fn error(base: &str, path: &str, expected: StatusCode) -> String {
    let (status, headers, body) = get(base, path).await;
    assert_eq!(status, expected, "{path}: {body}");
    assert_eq!(headers["content-type"], "application/json", "{path}");
    let value: Value = serde_json::from_str(&body).unwrap();
    value["error"].as_str().unwrap().to_owned()
}

fn column(rows: &Value, name: &str) -> Vec<Value> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| r[name].clone())
        .collect()
}

fn ints(values: &[i64]) -> Vec<Value> {
    values.iter().map(|v| json!(v)).collect()
}

mod index {
    use super::*;

    #[tokio::test]
    async fn lists_every_table_with_columns_rows_and_source() {
        let base = node("tiny").await;
        let index = json(&base, "/data").await;
        let tables = index["tables"].as_array().unwrap();
        let investments = tables
            .iter()
            .find(|t| t["class"] == "output" && t["name"] == "investments")
            .unwrap();
        assert_eq!(investments["rows"], 10);
        assert_eq!(investments["path"], "/data/output/investments");
        assert_eq!(
            investments["columns"][0],
            json!({"name": "ID", "type": "integer"})
        );
        assert_eq!(
            investments["columns"][7],
            json!({"name": "Market value", "type": "number"})
        );
        assert!(
            investments["source"]
                .as_str()
                .unwrap()
                .ends_with("tiny/output/investments.csv")
        );
        for (class, name) in [
            ("output", "investments_add_infos"),
            ("additional", "adjusted_values"),
            ("input-db", "company_to_list"),
        ] {
            assert!(
                tables
                    .iter()
                    .any(|t| t["class"] == class && t["name"] == name),
                "{class}/{name}"
            );
        }
    }

    #[tokio::test]
    async fn lists_the_documents() {
        let base = node("tiny").await;
        let index = json(&base, "/data").await;
        let names: Vec<_> = index["documents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["path"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["/data/additional/run", "/data/input-db/metadata"]);
    }

    #[tokio::test]
    async fn without_an_additional_source_its_tables_and_run_are_absent() {
        let base = node_with("tiny", false, CorsOrigins::Any).await;
        let index = json(&base, "/data").await;
        assert!(
            index["tables"]
                .as_array()
                .unwrap()
                .iter()
                .all(|t| t["class"] != "additional")
        );
        assert_eq!(index["documents"].as_array().unwrap().len(), 1);
    }
}

mod tables {
    use super::*;

    #[tokio::test]
    async fn a_whole_table_as_row_objects_in_file_order() {
        let base = node("tiny").await;
        let (status, headers, body) = get(&base, "/data/output/investments").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-range"], "0-9/10");
        let rows: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 10);
        // columns keep the file's order and names; an empty cell is null
        assert!(body.starts_with(
            r#"[{"ID":1,"Report":"R1","Report page":11,"Triggering text":"ALPHA INC","#
        ));
        assert_eq!(rows[1]["Triggering text"], "BETA CORP, CLASS A");
        assert_eq!(rows[1]["Acquisition cost"], Value::Null);
        assert_eq!(rows[0]["% net assets"], 0.005);
    }

    #[tokio::test]
    async fn every_class_answers() {
        let base = node("tiny").await;
        let lists = json(&base, "/data/input-db/lists").await;
        assert_eq!(
            column(&lists, "Name"),
            [json!("L1"), json!("L2"), json!("L3")]
        );
        let reports = json(&base, "/data/additional/reports").await;
        assert_eq!(reports.as_array().unwrap().len(), 2);
        let infos = json(&base, "/data/output/investments_add_infos").await;
        assert_eq!(column(&infos, "Investment ID"), ints(&[4, 8]));
    }

    #[tokio::test]
    async fn a_filter_with_a_percent_encoded_column_name() {
        let base = node("tiny").await;
        let rows = json(&base, "/data/output/investments?Fund%20ID=eq.3").await;
        assert_eq!(column(&rows, "ID"), ints(&[7, 8, 9, 10]));
        // `+` is a space too, as in any form-encoded query
        let rows = json(&base, "/data/output/investments?Fund+ID=eq.3").await;
        assert_eq!(column(&rows, "ID"), ints(&[7, 8, 9, 10]));
    }

    #[tokio::test]
    async fn paging_reports_the_range_and_the_total() {
        let base = node("tiny").await;
        let (_, headers, body) = get(&base, "/data/output/investments?limit=3&offset=2").await;
        assert_eq!(headers["content-range"], "2-4/10");
        let rows: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(column(&rows, "ID"), ints(&[3, 4, 5]));
        let (_, headers, body) = get(&base, "/data/output/investments?offset=20").await;
        assert_eq!(headers["content-range"], "*/10");
        assert_eq!(body, "[]");
        let (_, headers, _) = get(&base, "/data/output/investments?Currency=eq.USD").await;
        assert_eq!(headers["content-range"], "0-4/5");
    }

    #[tokio::test]
    async fn csv_when_asked_through_accept() {
        let base = node("tiny").await;
        let response = reqwest::Client::new()
            .get(format!("{base}/data/output/funds"))
            .header("Accept", "text/csv")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()["content-type"],
            "text/csv; charset=utf-8"
        );
        assert_eq!(response.headers()["content-range"], "0-2/3");
        let body = response.text().await.unwrap();
        let file = std::fs::read_to_string(fixtures().join("tiny/output/funds.csv")).unwrap();
        assert_eq!(body, file);
    }

    #[tokio::test]
    async fn csv_keeps_quoting_and_empty_cells() {
        let base = node("tiny").await;
        let body = reqwest::Client::new()
            .get(format!("{base}/data/output/investments?ID=eq.2"))
            .header("Accept", "text/csv")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let line = body.lines().nth(1).unwrap();
        assert!(line.contains(r#""BETA CORP, CLASS A""#), "{line}");
        assert!(line.ends_with(",1,,"), "{line}");
    }
}

/// The examples of `docs/api.md`, on `tiny` where the answer is known by hand.
mod examples {
    use super::*;

    #[tokio::test]
    async fn holdings_of_one_fund_largest_first() {
        let base = node("tiny").await;
        let rows = json(
            &base,
            "/data/output/investments?Fund%20ID=eq.1&order=Market%20value.desc",
        )
        .await;
        assert_eq!(column(&rows, "ID"), ints(&[2, 1, 3, 4]));
    }

    #[tokio::test]
    async fn total_market_value_per_fund_and_currency() {
        let base = node("tiny").await;
        let rows = json(
            &base,
            "/data/output/investments?select=Fund%20ID,Currency,total:Market%20value.sum(),count()",
        )
        .await;
        assert_eq!(
            rows,
            json!([
                {"Fund ID": 1, "Currency": "EUR", "total": 34000.0, "count": 3},
                {"Fund ID": 1, "Currency": "USD", "total": 5000.0, "count": 1},
                {"Fund ID": 2, "Currency": "EUR", "total": 10000.0, "count": 2},
                {"Fund ID": 3, "Currency": "USD", "total": 11250.0, "count": 4},
            ])
        );
    }

    #[tokio::test]
    async fn companies_of_a_list() {
        let base = node("tiny").await;
        let rows = json(
            &base,
            "/data/input-db/company_to_list?List%20name=eq.L2&select=Company%20name",
        )
        .await;
        assert_eq!(
            rows,
            json!([{"Company name": "Beta"}, {"Company name": "Gamma"}])
        );
    }

    #[tokio::test]
    async fn holdings_with_their_fund_name() {
        let base = node("tiny").await;
        let rows = json(
            &base,
            "/data/output/investments?join=output/funds:Fund%20ID=ID\
             &select=Investee,fund:Name,Market%20value&ID=in.(1,7)",
        )
        .await;
        assert_eq!(
            rows,
            json!([
                {"Investee": "Alpha", "fund": "FUND ONE", "Market value": 10000.0},
                {"Investee": "Alpha", "fund": "FUND THREE", "Market value": 3000.0},
            ])
        );
    }

    #[tokio::test]
    async fn holdings_of_companies_in_a_list() {
        let base = node("tiny").await;
        let rows = json(
            &base,
            "/data/output/investments?join=input-db/company_to_list:Investee=Company%20name\
             &List%20name=eq.L1&select=ID&order=ID",
        )
        .await;
        assert_eq!(column(&rows, "ID"), ints(&[1, 2, 5, 7, 8, 10]));
    }

    #[tokio::test]
    async fn the_examples_answer_on_the_real_fixture() {
        let base = node("real").await;
        for path in [
            "/data/output/investments?Fund%20ID=eq.4&order=Market%20value.desc",
            "/data/output/investments?select=Fund%20ID,Currency,Market%20value.sum(),count()",
            "/data/input-db/company_to_list?List%20name=eq.TEST&select=Company%20name",
            "/data/output/investments?join=output/funds:Fund%20ID=ID&select=Investee,Name,Market%20value",
            "/data/output/investments?Investee=ilike.*semicond*&limit=5",
        ] {
            let rows = json(&base, path).await;
            assert!(!rows.as_array().unwrap().is_empty(), "{path}");
        }
    }
}

mod documents {
    use super::*;

    #[tokio::test]
    async fn run_is_served_as_recorded() {
        let base = node("tiny").await;
        let served = json(&base, "/data/additional/run").await;
        let file: Value = serde_json::from_slice(
            &std::fs::read(fixtures().join("tiny/additional/run.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(served, file);
    }

    #[tokio::test]
    async fn metadata_is_served_as_json() {
        let base = node("tiny").await;
        let served = json(&base, "/data/input-db/metadata").await;
        assert_eq!(served["info"]["version"], "v1.0.0");
        assert!(served["sha256"]["companies"].is_string());
    }

    #[tokio::test]
    async fn a_document_takes_no_parameters() {
        let base = node("tiny").await;
        let e = error(
            &base,
            "/data/additional/run?limit=1",
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert!(e.contains("is a document"), "{e}");
    }

    #[tokio::test]
    async fn run_without_an_additional_source_is_404() {
        let base = node_with("tiny", false, CorsOrigins::Any).await;
        let e = error(&base, "/data/additional/run", StatusCode::NOT_FOUND).await;
        assert_eq!(e, "`run.json` is not in the additional source");
    }
}

mod errors {
    use super::*;

    #[tokio::test]
    async fn an_unknown_class_lists_the_classes() {
        let base = node("tiny").await;
        let e = error(&base, "/data/inputdb/lists", StatusCode::NOT_FOUND).await;
        assert!(e.contains("output, additional, input-db"), "{e}");
    }

    #[tokio::test]
    async fn an_unknown_table_lists_the_tables_of_its_class() {
        let base = node("tiny").await;
        let e = error(&base, "/data/output/fund", StatusCode::NOT_FOUND).await;
        assert!(e.contains("there is no table `fund` in output"), "{e}");
        assert!(e.contains("funds"), "{e}");
    }

    #[tokio::test]
    async fn a_catalogue_table_whose_file_is_absent_says_so() {
        let base = node_with("tiny", false, CorsOrigins::Any).await;
        let e = error(
            &base,
            "/data/additional/fund_grouping",
            StatusCode::NOT_FOUND,
        )
        .await;
        assert_eq!(e, "`fund_grouping.csv` is not in the additional source");
    }

    #[tokio::test]
    async fn a_malformed_query_is_400_with_its_reason() {
        let base = node("tiny").await;
        let e = error(
            &base,
            "/data/output/funds?Name=FUND",
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert!(e.contains("`Name=<op>.<value>`"), "{e}");
    }

    #[tokio::test]
    async fn an_unknown_column_is_400_listing_the_columns() {
        let base = node("tiny").await;
        let e = error(
            &base,
            "/data/output/funds?Nome=eq.x",
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert!(e.contains("`Nome`"), "{e}");
        assert!(e.contains("`Managment company ID`"), "{e}");
    }

    #[tokio::test]
    async fn an_unknown_route_is_404() {
        let base = node("tiny").await;
        let (status, _, _) = get(&base, "/data/output").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}

mod cors {
    use super::*;

    async fn with_origin(base: &str, origin: &str) -> reqwest::header::HeaderMap {
        reqwest::Client::new()
            .get(format!("{base}/data/output/funds"))
            .header("Origin", origin)
            .send()
            .await
            .unwrap()
            .headers()
            .clone()
    }

    #[tokio::test]
    async fn any_origin_by_default_and_the_range_is_readable() {
        let base = node("tiny").await;
        let headers = with_origin(&base, "https://example.org").await;
        assert_eq!(headers["access-control-allow-origin"], "*");
        assert_eq!(headers["access-control-expose-headers"], "content-range");
    }

    #[tokio::test]
    async fn a_list_allows_only_its_origins() {
        let cors = CorsOrigins::List(vec!["https://front.example".into()]);
        let base = node_with("tiny", true, cors).await;
        let headers = with_origin(&base, "https://front.example").await;
        assert_eq!(
            headers["access-control-allow-origin"],
            "https://front.example"
        );
        let headers = with_origin(&base, "https://other.example").await;
        assert!(headers.get("access-control-allow-origin").is_none());
    }

    #[tokio::test]
    async fn a_preflight_is_answered_for_get_from_an_allowed_origin_only() {
        let cors = CorsOrigins::List(vec!["https://front.example".into()]);
        let base = node_with("tiny", true, cors).await;
        let preflight = |origin: &'static str| {
            reqwest::Client::new()
                .request(reqwest::Method::OPTIONS, format!("{base}/funds"))
                .header("Origin", origin)
                .header("Access-Control-Request-Method", "GET")
                .send()
        };
        let allowed = preflight("https://front.example").await.unwrap();
        let headers = allowed.headers();
        assert_eq!(
            headers["access-control-allow-origin"],
            "https://front.example"
        );
        let methods = headers["access-control-allow-methods"].to_str().unwrap();
        assert!(methods.contains("GET"), "{methods}");
        assert!(!methods.contains("POST"), "{methods}");
        let denied = preflight("https://other.example").await.unwrap();
        assert!(
            denied
                .headers()
                .get("access-control-allow-origin")
                .is_none()
        );
    }

    #[tokio::test]
    async fn views_and_node_routes_carry_the_headers_too() {
        let base = node("tiny").await;
        for path in ["/funds", "/traceability", "/health", "/openapi.json"] {
            let response = reqwest::Client::new()
                .get(format!("{base}{path}"))
                .header("Origin", "https://example.org")
                .send()
                .await
                .unwrap();
            assert_eq!(
                response.headers()["access-control-allow-origin"],
                "*",
                "{path}"
            );
        }
    }
}
