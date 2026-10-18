//! The files of the catalogue that are not tables: `metadata.yaml` (input-db), `run.json`
//! (additional) and `investments_add_infos.yaml` (output).
//!
//! The first two are parsed twice: into typed structs the node reasons with, and into a JSON value
//! that `/data` serves exactly as written.

use std::collections::BTreeMap;

use polars::prelude::*;
use serde::Deserialize;

/// `metadata.yaml` of an input database.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Metadata {
    pub schema: String,
    pub info: MetadataInfo,
    pub sha256: Fingerprints,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MetadataInfo {
    pub description: Option<String>,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fingerprints {
    pub companies: String,
    pub lists: String,
}

/// `run.json`: how the output was produced (`docs/data-sources.md`).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunInfo {
    pub schema: String,
    pub target_lists: Vec<String>,
    pub market_values: Option<MarketValues>,
    pub formats_repo: Option<FormatsRepo>,
    pub input_db: Option<InputDbRecord>,
    pub generated_at: Option<String>,
    pub freeports_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketValues {
    pub date: String,
    pub currency: String,
}

/// The format repository, identified by the `info` of its `package.yaml` — never by a commit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormatsRepo {
    pub url: Option<String>,
    pub description: Option<String>,
    pub version: Option<String>,
    pub validation_sha256: Option<String>,
}

/// The input database the run used, copied from its `metadata.yaml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputDbRecord {
    pub version: String,
    pub sha256: Fingerprints,
}

/// One entry of `investments_add_infos.yaml`: the details that belong only to bonds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AddInfo {
    pub maturity: Option<String>,
    pub interest_rate: Option<f64>,
}

pub const RUN_SCHEMA: &str = "v1";

pub fn parse_metadata(bytes: &[u8]) -> Result<(Metadata, serde_json::Value), String> {
    let typed = serde_yaml::from_slice(bytes).map_err(|e| e.to_string())?;
    let raw = serde_yaml::from_slice(bytes).map_err(|e| e.to_string())?;
    Ok((typed, raw))
}

pub fn parse_run_info(bytes: &[u8]) -> Result<(RunInfo, serde_json::Value), String> {
    let typed: RunInfo = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if typed.schema != RUN_SCHEMA {
        return Err(format!(
            "`schema` is \"{}\", but this node reads \"{RUN_SCHEMA}\"",
            typed.schema
        ));
    }
    let raw = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    Ok((typed, raw))
}

/// An empty file says there are no bonds, the same as `{}`.
pub fn parse_add_infos(bytes: &[u8]) -> Result<BTreeMap<i64, AddInfo>, String> {
    let parsed: Option<BTreeMap<i64, AddInfo>> =
        serde_yaml::from_slice(bytes).map_err(|e| e.to_string())?;
    Ok(parsed.unwrap_or_default())
}

/// The add-infos as a table: `Investment ID`, `maturity`, `interest_rate`.
pub fn add_infos_frame(infos: &BTreeMap<i64, AddInfo>) -> DataFrame {
    let ids: Vec<i64> = infos.keys().copied().collect();
    let maturities: Vec<Option<&str>> = infos.values().map(|i| i.maturity.as_deref()).collect();
    let rates: Vec<Option<f64>> = infos.values().map(|i| i.interest_rate).collect();
    DataFrame::new_infer_height(vec![
        Column::new("Investment ID".into(), ids),
        Column::new("maturity".into(), maturities),
        Column::new("interest_rate".into(), rates),
    ])
    .expect("three columns of the same length")
}

#[cfg(test)]
mod tests {
    use super::*;

    mod metadata {
        use super::*;

        const TEXT: &str = "schema: v0.0.0\ninfo:\n  description: \"DB\"\n  version: v1.2.0\n\
                            sha256:\n  companies: aaa\n  lists: bbb\n";

        #[test]
        fn typed_and_raw() {
            let (typed, raw) = parse_metadata(TEXT.as_bytes()).unwrap();
            assert_eq!(typed.info.version, "v1.2.0");
            assert_eq!(typed.sha256.companies, "aaa");
            assert_eq!(raw["info"]["description"], "DB");
        }

        #[test]
        fn a_missing_fingerprint_is_refused() {
            let text = "schema: v0\ninfo:\n  version: v1\nsha256:\n  companies: a\n";
            assert!(parse_metadata(text.as_bytes()).is_err());
        }
    }

    mod run_info {
        use super::*;

        const MINIMAL: &str = r#"{"schema": "v1", "target_lists": ["L1"]}"#;

        #[test]
        fn only_schema_and_target_lists_are_required() {
            let (typed, raw) = parse_run_info(MINIMAL.as_bytes()).unwrap();
            assert_eq!(typed.target_lists, ["L1"]);
            assert_eq!(typed.market_values, None);
            assert_eq!(raw["schema"], "v1");
        }

        #[test]
        fn the_tiny_fixture_reads_completely() {
            let bytes = std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/tiny/additional/run.json"
            ))
            .unwrap();
            let (typed, _) = parse_run_info(&bytes).unwrap();
            let formats = typed.formats_repo.unwrap();
            assert_eq!(formats.version.as_deref(), Some("v0.1.0"));
            assert_eq!(typed.input_db.unwrap().version, "v1.0.0");
            assert_eq!(typed.market_values.unwrap().currency, "EUR");
        }

        #[test]
        fn another_schema_is_refused() {
            let err = parse_run_info(br#"{"schema": "v2", "target_lists": []}"#).unwrap_err();
            assert!(err.contains("v2"), "{err}");
        }

        #[test]
        fn an_unknown_field_is_refused() {
            let err =
                parse_run_info(br#"{"schema": "v1", "target_lists": [], "taget": 1}"#).unwrap_err();
            assert!(err.contains("taget"), "{err}");
        }

        #[test]
        fn a_commit_is_not_how_the_formats_repo_is_identified() {
            let text = r#"{"schema": "v1", "target_lists": [], "formats_repo": {"commit": "abc"}}"#;
            assert!(parse_run_info(text.as_bytes()).is_err());
        }

        #[test]
        fn missing_target_lists_is_refused() {
            assert!(parse_run_info(br#"{"schema": "v1"}"#).is_err());
        }
    }

    mod add_infos {
        use super::*;

        #[test]
        fn entries_become_rows_in_id_order() {
            let text = "8:\n  maturity: '2029-06-30'\n  interest_rate: 0.02\n\
                        4:\n  maturity: '2030-01-01'\n  interest_rate: 0.01\n";
            let infos = parse_add_infos(text.as_bytes()).unwrap();
            let df = add_infos_frame(&infos);
            let ids: Vec<_> = df
                .column("Investment ID")
                .unwrap()
                .i64()
                .unwrap()
                .into_no_null_iter()
                .collect();
            assert_eq!(ids, [4, 8]);
            assert_eq!(
                df.column("interest_rate").unwrap().f64().unwrap().get(1),
                Some(0.02)
            );
        }

        #[test]
        fn a_missing_detail_is_null() {
            let infos = parse_add_infos(b"3:\n  maturity: '2030-01-01'\n").unwrap();
            assert_eq!(infos[&3].interest_rate, None);
        }

        #[test]
        fn empty_and_braces_mean_no_bonds() {
            assert!(parse_add_infos(b"").unwrap().is_empty());
            assert!(parse_add_infos(b"{}\n").unwrap().is_empty());
            assert_eq!(add_infos_frame(&BTreeMap::new()).height(), 0);
        }

        #[test]
        fn a_key_that_is_not_an_id_is_refused() {
            assert!(parse_add_infos(b"abc:\n  maturity: x\n").is_err());
        }
    }
}
