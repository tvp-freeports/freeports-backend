//! The routes about the node itself — `/`, `/health`, `/openapi.json`, `/traceability` — and the
//! contract against what the node answers: every route of `docs/api.md` is in the contract, every
//! route of the contract has a live link on the root page that answers, and every answer of a
//! view fits its schema.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use freeports_backend::config::{SourceLocation, Sources};
use freeports_backend::{Options, app, dataset};
use reqwest::StatusCode;
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

async fn node_with(fixture: &str, additional: Option<PathBuf>, options: Options) -> String {
    let f = fixtures().join(fixture);
    node_on(f.join("output"), f.join("input-db"), additional, options).await
}

async fn node_on(
    output: PathBuf,
    input_db: PathBuf,
    additional: Option<PathBuf>,
    options: Options,
) -> String {
    let sources = Sources {
        output: SourceLocation::LocalDir(output),
        input_db: SourceLocation::LocalDir(input_db),
        additional: additional.map(SourceLocation::LocalDir),
    };
    let data = dataset::load(&sources).await.unwrap();
    let router = app(Arc::new(data), &options);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}")
}

async fn node(fixture: &str) -> String {
    let additional = fixtures().join(fixture).join("additional");
    node_with(fixture, Some(additional), Options::default()).await
}

/// `tiny` with nothing but what is required: no run record, no additional source.
async fn bare() -> String {
    let output = tempfile::tempdir().unwrap();
    for entry in std::fs::read_dir(fixtures().join("tiny/output")).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() != "run.json" {
            std::fs::copy(entry.path(), output.path().join(entry.file_name())).unwrap();
        }
    }
    // The node reads everything at startup: the copy may go once it serves.
    let input_db = fixtures().join("tiny/input-db");
    node_on(output.path().to_owned(), input_db, None, Options::default()).await
}

async fn orphans() -> String {
    let additional = fixtures().join("tiny-variants/orphans-additional");
    node_with("tiny", Some(additional), Options::default()).await
}

async fn ok_json(base: &str, path: &str) -> Value {
    let response = reqwest::get(format!("{base}{path}")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    response.json().await.unwrap()
}

async fn page(base: &str) -> String {
    let response = reqwest::get(format!("{base}/")).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    response.text().await.unwrap()
}

/// The relative links of the page (the external ones, to PostgREST or the format repository,
/// are not the node's).
fn links(html: &str) -> Vec<String> {
    html.split("href=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().replace("&amp;", "&"))
        .filter(|href| !href.starts_with("http"))
        .collect()
}

/// The page as text: tags removed, entities decoded.
fn text(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Whether the path of `href` (relative to the root) is an instance of `template`.
fn instance_of(href: &str, template: &str) -> bool {
    let path = href.split('?').next().unwrap();
    let path = if path == "./" { "" } else { path };
    let template = template.trim_start_matches('/');
    let (ps, ts): (Vec<_>, Vec<_>) = (path.split('/').collect(), template.split('/').collect());
    ps.len() == ts.len()
        && ps
            .iter()
            .zip(&ts)
            .all(|(p, t)| t.starts_with('{') || p == t)
}

fn templates(contract: &Value) -> Vec<String> {
    contract["paths"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

mod health {
    use super::*;

    #[tokio::test]
    async fn up_means_ready() {
        let base = node("tiny").await;
        let body = ok_json(&base, "/health").await;
        assert_eq!(body["status"], "ok");
        assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn head_answers_too() {
        let base = node("tiny").await;
        let response = reqwest::Client::new()
            .head(format!("{base}/health"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}

mod traceability {
    use super::*;

    #[tokio::test]
    async fn recorded() {
        let base = node("tiny").await;
        let t = ok_json(&base, "/traceability").await;
        assert_eq!(t["recorded"], true);
        assert_eq!(t["target_lists"][0]["name"], "L1");
        assert_eq!(t["market_values"]["currency"], "EUR");
        assert_eq!(
            t["formats_repo"]["url"],
            "https://github.com/example/formats"
        );
        assert_eq!(t["formats_repo"]["version"], "v0.1.0");
        assert_eq!(t["input_db"]["version"], "v1.0.0");
        assert_eq!(t["input_db"]["consistency"], "verified");
        assert_eq!(t["engine"]["version"], "0.0.0-fixture");
        assert_eq!(t["formats_repo"]["requires"]["freeports.plugin"], "1.0");
        assert_eq!(t["outputs_verified"].as_array().unwrap().len(), 9);
        assert_eq!(t["signatures"][0]["role"], "production");
        assert_eq!(t["signatures"][1]["role"], "replication");
        assert_eq!(t["signatures"][1]["verdict"], "identical");
        assert_eq!(t["signatures"][1]["signer"]["name"], "Fixture Replicator");
        assert_eq!(t["signatures"][1]["methodology"]["origin"], "internal");
        assert_eq!(t["additional_files"]["additional.json"], true);
        assert_eq!(t["grants"][0]["part"], "formats_repo");
        assert_eq!(t["grants"][0]["consistency"], "declared");
        assert_eq!(t["grants"][1]["part"], "output");
        assert_eq!(t["grants"][1]["consistency"], "verified");
        assert_eq!(t["grants"][1]["version"], Value::Null);
        // `tiny`'s grants have a changed file, and one holding has no adjusted value, on purpose.
        let warnings = t["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 2);
        assert!(
            warnings[0]
                .as_str()
                .unwrap()
                .contains("grants/formats_repo.json")
        );
        assert!(
            warnings[1]
                .as_str()
                .unwrap()
                .contains("adjusted_values.csv")
        );
        let keys: Vec<_> = t.as_object().unwrap().keys().cloned().collect();
        assert_eq!(
            keys,
            [
                "recorded",
                "target_lists",
                "market_values",
                "engine",
                "formats_repo",
                "input_db",
                "outputs_verified",
                "generated_at",
                "signatures",
                "grants",
                "sources",
                "additional_files",
                "warnings"
            ]
        );
    }

    #[tokio::test]
    async fn not_recorded() {
        let base = bare().await;
        let t = ok_json(&base, "/traceability").await;
        assert_eq!(t["recorded"], false);
        assert_eq!(t["market_values"], Value::Null);
        assert_eq!(t["formats_repo"], Value::Null);
        assert_eq!(t["engine"], Value::Null);
        assert_eq!(t["input_db"]["consistency"], Value::Null);
        assert_eq!(t["signatures"], serde_json::json!([]));
        assert_eq!(t["outputs_verified"], serde_json::json!([]));
        assert_eq!(t["sources"]["additional"], Value::Null);
        assert_eq!(t["target_lists"].as_array().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn the_setting_names_the_public_repository() {
        let options = Options {
            formats_repo_url: Some("https://example.org/formats".into()),
            ..Options::default()
        };
        let additional = fixtures().join("tiny/additional");
        let base = node_with("tiny", Some(additional), options).await;
        let t = ok_json(&base, "/traceability").await;
        assert_eq!(t["formats_repo"]["url"], "https://example.org/formats");
        assert_eq!(t["formats_repo"]["description"], "tiny fixture formats");
    }

    #[tokio::test]
    async fn the_warnings_of_the_load() {
        let base = orphans().await;
        let t = ok_json(&base, "/traceability").await;
        assert!(!t["warnings"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_signature_shows_the_hash_of_the_text_the_record_carries() {
        let base = node("tiny").await;
        let t = ok_json(&base, "/traceability").await;
        let methodology = &t["signatures"][0]["methodology"];
        assert_eq!(methodology["carried_sha256"].as_str().unwrap().len(), 64);
        assert_eq!(methodology["carried_sha256"], methodology["sha256"]);
    }
}

mod grants {
    use super::*;

    #[tokio::test]
    async fn the_index_and_each_part() {
        let base = node("real").await;
        let index = ok_json(&base, "/grants").await;
        assert_eq!(index["data"][0]["part"], "formats_repo");
        assert_eq!(index["data"][0]["consistency"], "verified");
        assert_eq!(index["data"][0]["totals"]["grants"], 519);
        let view = ok_json(&base, "/grants/formats_repo").await;
        assert_eq!(view["summary"], index["data"][0]);
        assert_eq!(view["grants"].as_array().unwrap().len(), 519);
        assert!(view.get("repository").is_none() && view.get("sources").is_none());
    }

    #[tokio::test]
    async fn the_output_has_the_documents_of_the_record() {
        let base = node("tiny").await;
        let view = ok_json(&base, "/grants/output").await;
        assert_eq!(view["summary"]["part"], "output");
        assert_eq!(view["summary"]["version"], Value::Null);
        assert_eq!(view["summary"]["consistency"], "verified");
        assert_eq!(view["summary"]["totals"]["grants"], 2);
        let producer = &view["contributors"][0];
        assert_eq!(producer["location"]["keys"][2], "fixture_producer");
        assert!(producer["signed_at"].is_string());
        let production = &view["methodologies"][0];
        assert_eq!(production["name"], "run production");
        assert_eq!(production["origin"], "internal");
        assert_eq!(
            production["uri"],
            "run.json › methodologies › run_production"
        );
        assert_eq!(view["grants"][0]["path"], "run.json");
    }

    #[tokio::test]
    async fn no_local_path_is_served() {
        let base = node("tiny").await;
        let body = reqwest::get(format!("{base}/grants/formats_repo"))
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(!body.contains("/home/"), "{body}");
    }

    #[tokio::test]
    async fn a_part_not_served_is_404() {
        let base = node("tiny").await;
        for part in ["engine", "website"] {
            let response = reqwest::get(format!("{base}/grants/{part}")).await.unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{part}");
            let body: Value = response.json().await.unwrap();
            assert!(body["error"].as_str().unwrap().contains("formats_repo"));
        }
    }

    #[tokio::test]
    async fn a_node_without_grants_says_so() {
        let base = bare().await;
        assert_eq!(
            ok_json(&base, "/grants").await["data"],
            serde_json::json!([])
        );
        assert!(
            text(&page(&base).await)
                .contains("not on this node: the additional source has no grants")
        );
    }
}

mod contract {
    use super::*;

    /// The routes of the tree in `docs/api.md` § Tree.
    fn documented_routes() -> Vec<String> {
        let api =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/api.md"))
                .unwrap();
        let tree = api.split("## Tree").nth(1).unwrap();
        let block = tree.split("```").nth(1).unwrap();
        block
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .filter(|token| token.starts_with('/'))
            .map(str::to_owned)
            .collect()
    }

    #[tokio::test]
    async fn every_documented_route_and_no_other() {
        let base = node("tiny").await;
        let contract = ok_json(&base, "/openapi.json").await;
        let mut documented = documented_routes();
        let mut declared = templates(&contract);
        // The tree writes `{table}`, the contract the same: compare as sets.
        documented.sort();
        declared.sort();
        assert_eq!(declared, documented);
    }

    #[tokio::test]
    async fn it_is_openapi_3_1_with_the_node_version() {
        let base = node("tiny").await;
        let contract = ok_json(&base, "/openapi.json").await;
        assert!(contract["openapi"].as_str().unwrap().starts_with("3.1"));
        assert_eq!(contract["info"]["version"], env!("CARGO_PKG_VERSION"));
        for (template, item) in contract["paths"].as_object().unwrap() {
            assert!(
                !item["get"]["summary"]
                    .as_str()
                    .unwrap_or_default()
                    .is_empty(),
                "{template} has no summary"
            );
        }
    }

    #[tokio::test]
    async fn a_field_that_may_be_null_is_still_required() {
        let base = node("tiny").await;
        let contract = ok_json(&base, "/openapi.json").await;
        let fund = &contract["components"]["schemas"]["FundView"];
        let required: Vec<_> = fund["required"].as_array().unwrap().iter().collect();
        assert!(required.contains(&&Value::from("exposure_eur")));
        assert!(required.contains(&&Value::from("name")));
        let group = &contract["components"]["schemas"]["GroupView"];
        let required: Vec<_> = group["required"].as_array().unwrap().iter().collect();
        assert!(!required.contains(&&Value::from("details")));
    }
}

/// `value` against `schema` of `contract`: the required fields are there, no other field is,
/// and each value has a type the schema allows.
fn fits(contract: &Value, schema: &Value, value: &Value, at: &str) {
    let schema = match schema["$ref"].as_str() {
        Some(r) => &contract["components"]["schemas"][r.rsplit('/').next().unwrap()],
        None => schema,
    };
    if let Some([null, other]) = schema["oneOf"].as_array().map(Vec::as_slice) {
        assert_eq!(null["type"], "null", "{at}: an unexpected oneOf");
        if !value.is_null() {
            fits(contract, other, value, at);
        }
        return;
    }
    if let Some(parts) = schema["allOf"].as_array() {
        let mut properties = serde_json::Map::new();
        let mut required = Vec::new();
        for part in parts {
            let part = match part["$ref"].as_str() {
                Some(r) => &contract["components"]["schemas"][r.rsplit('/').next().unwrap()],
                None => part,
            };
            properties.extend(part["properties"].as_object().unwrap().clone());
            required.extend(part["required"].as_array().unwrap().clone());
        }
        let merged = serde_json::json!({
            "type": "object", "properties": properties, "required": required
        });
        return fits(contract, &merged, value, at);
    }
    let types: Vec<&str> = match &schema["type"] {
        Value::String(t) => vec![t.as_str()],
        Value::Array(ts) => ts.iter().map(|t| t.as_str().unwrap()).collect(),
        // No type: any value (`Object` bodies are typed `object`, so this is only `{}`).
        _ => return,
    };
    let actual = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    let allowed = types.contains(&actual) || (actual == "integer" && types.contains(&"number"));
    assert!(allowed, "{at}: {actual} where {types:?}");
    match value {
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                fits(contract, &schema["items"], item, &format!("{at}[{i}]"));
            }
        }
        Value::Object(object) => {
            let properties = schema["properties"].as_object();
            for name in schema["required"].as_array().into_iter().flatten() {
                let name = name.as_str().unwrap();
                assert!(object.contains_key(name), "{at}: `{name}` is missing");
            }
            for (name, item) in object {
                let at = format!("{at}.{name}");
                match properties.and_then(|p| p.get(name)) {
                    Some(property) => fits(contract, property, item, &at),
                    None if schema["additionalProperties"].is_object() => {
                        fits(contract, &schema["additionalProperties"], item, &at)
                    }
                    None => assert!(
                        properties.is_none() && !schema["additionalProperties"].is_boolean(),
                        "{at}: not in the contract"
                    ),
                }
            }
        }
        _ => {}
    }
}

mod root_page {
    use super::*;

    async fn every_link_answers(base: &str) -> Vec<String> {
        let hrefs = links(&page(base).await);
        for href in &hrefs {
            let response = reqwest::get(format!("{base}/{href}")).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{href}");
        }
        hrefs
    }

    #[tokio::test]
    async fn every_route_of_the_contract_has_a_live_link() {
        for base in [node("tiny").await, node("real").await] {
            let contract = ok_json(&base, "/openapi.json").await;
            let hrefs = every_link_answers(&base).await;
            for template in templates(&contract) {
                assert!(
                    hrefs.iter().any(|h| instance_of(h, &template)),
                    "no link for {template} in {hrefs:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn without_additional_source_the_page_says_what_is_missing() {
        let base = bare().await;
        let html = page(&base).await;
        let hrefs = every_link_answers(&base).await;
        assert!(!hrefs.iter().any(|h| h.starts_with("banking-groups")));
        let text = text(&html);
        assert!(
            text.contains(
                "not on this node: banking_groups_to_funds.csv is not in the additional source"
            ),
            "{text}"
        );
        assert!(text.contains("not on this node: run.json is not in the output source"));
        assert!(text.contains("not on this node: additional.json is not in the additional source"));
        assert!(text.contains("No run.json in the output"));
    }

    #[tokio::test]
    async fn every_warning_of_the_load() {
        let base = orphans().await;
        let t = ok_json(&base, "/traceability").await;
        let text = text(&page(&base).await);
        let warnings = t["warnings"].as_array().unwrap();
        assert!(!warnings.is_empty());
        for warning in warnings {
            let warning = warning.as_str().unwrap().replace('`', "");
            assert!(text.contains(&warning), "missing: {warning}");
        }
        assert!(text.contains(&format!("Warnings ({})", warnings.len())));
    }

    #[tokio::test]
    async fn status_sources_and_tables() {
        let base = node("tiny").await;
        let html = page(&base).await;
        let text = text(&html);
        assert!(text.contains(&format!("freeports-backend {}", env!("CARGO_PKG_VERSION"))));
        assert!(text.contains("Up for "));
        assert!(text.contains("tiny fixture formats v0.1.0"));
        assert!(text.contains(
            "freeports-backend tiny fixture v1.0.0 — the one the run used, verified by its files"
        ));
        assert!(text.contains("freeports 0.0.0-fixture, plugin 1.0"));
        assert!(text.contains("9 files identical to the ones the run wrote"));
        assert!(
            text.contains("replication by Fixture Replicator <replicator@example.org> (identical)")
        );
        assert!(html.contains("href=\"openapi.json\""));
        let index = ok_json(&base, "/data").await;
        for table in index["tables"].as_array().unwrap() {
            let name = format!(
                "{}/{}",
                table["class"].as_str().unwrap(),
                table["name"].as_str().unwrap()
            );
            assert!(text.contains(&name), "{name}");
        }
    }

    #[tokio::test]
    async fn the_fields_of_the_views_come_from_the_contract() {
        let base = node("tiny").await;
        let text = text(&page(&base).await);
        for field in [
            "exposure_pct",
            "without_adjusted_value",
            "assets_history",
            "held_by",
            "top_companies",
            "validation_sha256",
        ] {
            assert!(text.contains(field), "{field}");
        }
        assert!(text.contains("every field of FundView, as above"));
    }

    #[tokio::test]
    async fn the_query_examples_use_this_nodes_data() {
        let base = node("tiny").await;
        let text = text(&page(&base).await);
        assert!(
            text.contains("/data/input-db/company_to_list?list_name=eq.L1&select=company_name")
        );
        assert!(text.contains("/data/output/investments?fund_id=eq.1&order=market_value.desc"));
    }

    #[tokio::test]
    async fn every_view_answer_fits_the_contract() {
        for base in [
            node("tiny").await,
            node("real").await,
            bare().await,
            orphans().await,
        ] {
            let contract = ok_json(&base, "/openapi.json").await;
            for href in links(&page(&base).await) {
                let path = href.split('?').next().unwrap();
                let Some(template) = templates(&contract)
                    .into_iter()
                    .find(|t| instance_of(&href, t))
                else {
                    continue;
                };
                let schema = &contract["paths"][&template]["get"]["responses"]["200"]["content"]["application/json"]
                    ["schema"];
                if schema.is_null() || path.starts_with("data") {
                    continue;
                }
                let body = ok_json(&base, &format!("/{href}")).await;
                fits(&contract, schema, &body, &href);
            }
        }
    }
}
