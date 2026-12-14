//! The files of the catalogue that are not tables: `metadata.yaml` (input-db), `run.json`
//! (output), `additional.json` (additional), `investments_add_infos.yaml` (output) and
//! `replay.json` (output).
//!
//! The first three are parsed twice: into typed structs the node reasons with, and into a JSON value
//! that `/data` serves exactly as written.

use std::collections::BTreeMap;

use polars::prelude::*;
use serde::Deserialize;
use sha2::Digest;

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

/// `run.json`, the record `freeports` writes beside the outputs (schema `v5`, its reference being
/// the engine's `run-record.schema.json`). Only what the node reasons with is typed; the rest is
/// served as written.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunRecord {
    pub schema: String,
    pub generated_at: String,
    pub engine: Engine,
    pub formats_repo: Option<Component>,
    pub input_db: Option<Component>,
    pub jobs: Vec<Job>,
    /// Every output file the run wrote, relative to the output directory, to its sha256.
    pub outputs: BTreeMap<String, String>,
    /// What is said about the record: the methodologies it carries and the validation documents
    /// of the people who vouch for it.
    pub validation: RecordValidation,
}

/// The record's `validation`, in the two parts `freeports-validate` reads in any tree.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RecordValidation {
    /// The methodology texts the record carries, by key (the name with `_` for spaces): the
    /// engine writes the ones a grant of the record is made under.
    pub methodologies: BTreeMap<String, CarriedMethodology>,
    /// The validation documents, by document key: ordinary documents of `freeports-validate`,
    /// added to the record after the run.
    pub documents: BTreeMap<String, ValidationDocument>,
}

impl RecordValidation {
    /// The text the record carries for this methodology name, if any.
    pub fn carried(&self, methodology: &str) -> Option<&CarriedMethodology> {
        self.methodologies
            .get(&methodology.to_lowercase().replace(' ', "_"))
    }

    /// Whether the record carries a text for this methodology name.
    pub fn carries(&self, methodology: &str) -> bool {
        self.carried(methodology).is_some()
    }
}

/// A methodology text the record carries. The node does not check grants: it only shows the
/// text's hash, so that a text other than the engine's is visible.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CarriedMethodology {
    pub format: Option<String>,
    pub content: String,
}

impl CarriedMethodology {
    /// The hash `freeports-validate` gives the text: the sha256 of its UTF-8 bytes.
    pub fn sha256(&self) -> String {
        format!("{:x}", sha2::Sha256::digest(self.content.as_bytes()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Engine {
    pub version: String,
    /// The version of each area that identifies the engine and has one: `plugin`, the area
    /// formats repositories require.
    pub versions: BTreeMap<String, String>,
    pub modified: bool,
}

/// A formats repository or an input database, as the run found it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Component {
    pub url: Option<String>,
    pub description: Option<String>,
    pub version: Option<String>,
    /// A formats repository's `info.requires`: `component.area` to `MAJOR.MINOR`.
    pub requires: Option<BTreeMap<String, String>>,
    pub validation_sha256: Option<String>,
    pub modified: bool,
    pub fingerprints: ComponentFingerprints,
}

/// Fingerprint groups by name: what the manifest declares, and what the tree was.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ComponentFingerprints {
    pub declared: BTreeMap<String, String>,
    pub computed: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Job {
    pub target_lists: Vec<String>,
}

/// One validation document of the record, as far as the node reads it: who signed it and what
/// they vouch for. The signature itself and the document's version stay in the record.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ValidationDocument {
    pub who: Signer,
    /// The methodologies the document adopts, by name and hash.
    pub methodologies: Vec<AdoptedMethodology>,
    /// The files vouched for, grouped by the methodology they are vouched for under.
    pub data: Vec<Vouched>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AdoptedMethodology {
    pub name: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Vouched {
    pub methodology: String,
    pub files: Vec<VouchedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct VouchedFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Signer {
    pub name: String,
    pub email: String,
    /// The full fingerprint of the signing key.
    pub pubkey_id: String,
}

/// `additional.json`: what the node knows about its additional files that no file says itself.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdditionalInfo {
    /// Date and currency of the adjusted amounts.
    pub market_values: Option<MarketValues>,
    /// For each `grants/<part>.json`, the version it was collected at and when.
    #[serde(default)]
    pub grants: BTreeMap<crate::grants::Part, crate::grants::Declaration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketValues {
    pub date: String,
    pub currency: String,
}

/// One entry of `investments_add_infos.yaml`: the details that belong only to bonds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct AddInfo {
    pub maturity: Option<String>,
    pub interest_rate: Option<f64>,
}

pub const RUN_SCHEMA: &str = "v5";

pub fn parse_metadata(bytes: &[u8]) -> Result<(Metadata, serde_json::Value), String> {
    let typed = serde_yaml::from_slice(bytes).map_err(|e| e.to_string())?;
    let raw = serde_yaml::from_slice(bytes).map_err(|e| e.to_string())?;
    Ok((typed, raw))
}

/// The schema is checked before the shape, so that a record of another version says so rather
/// than which of its fields does not fit.
pub fn parse_run_record(bytes: &[u8]) -> Result<(RunRecord, serde_json::Value), String> {
    let raw: serde_json::Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    match raw.get("schema").and_then(serde_json::Value::as_str) {
        Some(RUN_SCHEMA) => {}
        Some(other) => {
            return Err(format!(
                "`schema` is \"{other}\", but this node reads \"{RUN_SCHEMA}\""
            ));
        }
        None => return Err(format!("no `schema`, this node reads \"{RUN_SCHEMA}\"")),
    }
    let typed = serde_json::from_value(raw.clone()).map_err(|e| e.to_string())?;
    Ok((typed, raw))
}

/// `replay.json` is served as written, byte for byte, since a forced replication's grant covers
/// its bytes; the node reads nothing in it, but refuses a file that is not JSON.
pub fn check_replay(bytes: &[u8]) -> Result<(), String> {
    serde_json::from_slice::<serde::de::IgnoredAny>(bytes)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn parse_additional_info(bytes: &[u8]) -> Result<(AdditionalInfo, serde_json::Value), String> {
    let typed = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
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

    mod run_record {
        use super::*;

        fn tiny() -> Vec<u8> {
            std::fs::read(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/tiny/output/run.json"
            ))
            .unwrap()
        }

        fn edited(edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
            let mut value: serde_json::Value = serde_json::from_slice(&tiny()).unwrap();
            edit(&mut value);
            serde_json::to_vec(&value).unwrap()
        }

        #[test]
        fn the_tiny_fixture_reads_completely() {
            let (typed, raw) = parse_run_record(&tiny()).unwrap();
            assert_eq!(typed.engine.version, "0.0.0-fixture");
            let formats = typed.formats_repo.unwrap();
            assert_eq!(formats.version.as_deref(), Some("v0.1.0"));
            assert_eq!(
                formats.requires,
                Some(BTreeMap::from([(
                    "freeports.plugin".to_string(),
                    "1.0".to_string()
                )]))
            );
            let db = typed.input_db.unwrap();
            assert_eq!(db.version.as_deref(), Some("v1.0.0"));
            assert_eq!(db.fingerprints.computed.len(), 2);
            assert_eq!(typed.jobs.len(), 2);
            assert!(typed.outputs.contains_key("investments.csv"));
            assert_eq!(typed.validation.documents.len(), 2);
            assert!(typed.validation.carries("run replication"));
            assert!(typed.validation.carries("Run Production"));
            assert!(!typed.validation.carries("audit"));
            let replicator = &typed.validation.documents["fixture_replicator"];
            assert_eq!(replicator.who.email, "replicator@example.org");
            assert_eq!(replicator.methodologies[0].name, "run replication");
            assert_eq!(replicator.data[0].files[0].path, "run.json");
            assert_eq!(raw["configuration"]["out_profile"], "regular");
        }

        #[test]
        fn an_empty_validation_is_a_record_nobody_vouched_for() {
            let bytes = edited(|v| {
                v["validation"] = serde_json::json!({"methodologies": {}, "documents": {}})
            });
            assert!(
                parse_run_record(&bytes)
                    .unwrap()
                    .0
                    .validation
                    .documents
                    .is_empty()
            );
        }

        #[test]
        fn a_validation_of_documents_alone_is_refused() {
            let bytes = edited(|v| {
                let documents = v["validation"]["documents"].take();
                v["validation"] = documents;
            });
            assert!(parse_run_record(&bytes).is_err());
        }

        #[test]
        fn a_record_without_validation_is_refused() {
            let bytes = edited(|v| {
                v.as_object_mut().unwrap().remove("validation");
            });
            let err = parse_run_record(&bytes).unwrap_err();
            assert!(err.contains("validation"), "{err}");
        }

        #[test]
        fn a_component_may_be_null() {
            let bytes = edited(|v| v["formats_repo"] = serde_json::Value::Null);
            assert_eq!(parse_run_record(&bytes).unwrap().0.formats_repo, None);
        }

        #[test]
        fn a_v1_record_is_refused_naming_both_schemas() {
            let err = parse_run_record(br#"{"schema": "v1", "target_lists": []}"#).unwrap_err();
            assert!(err.contains("\"v1\"") && err.contains("\"v5\""), "{err}");
        }

        #[test]
        fn a_v2_record_is_refused() {
            let bytes = edited(|v| v["schema"] = "v2".into());
            let err = parse_run_record(&bytes).unwrap_err();
            assert!(err.contains("\"v2\"") && err.contains("\"v5\""), "{err}");
        }

        #[test]
        fn a_v4_record_is_refused() {
            let bytes = edited(|v| v["schema"] = "v4".into());
            let err = parse_run_record(&bytes).unwrap_err();
            assert!(err.contains("\"v4\"") && err.contains("\"v5\""), "{err}");
        }

        #[test]
        fn a_record_without_schema_is_refused() {
            let err = parse_run_record(br#"{"outputs": {}}"#).unwrap_err();
            assert!(err.contains("no `schema`"), "{err}");
        }

        #[test]
        fn a_missing_field_is_named() {
            let bytes = edited(|v| {
                v.as_object_mut().unwrap().remove("outputs");
            });
            let err = parse_run_record(&bytes).unwrap_err();
            assert!(err.contains("outputs"), "{err}");
        }

        #[test]
        fn what_the_node_does_not_read_is_kept_as_written() {
            let (_, raw) = parse_run_record(&tiny()).unwrap();
            assert!(
                raw["validation"]["documents"]["fixture_producer"]["sign"]
                    .as_str()
                    .unwrap()
                    .starts_with("-----BEGIN")
            );
            assert_eq!(raw["configuration"]["out_profile"], "regular");
        }
    }

    mod additional_info {
        use super::*;

        #[test]
        fn market_values() {
            let text = r#"{"market_values": {"date": "2026-01-31", "currency": "EUR"}}"#;
            let (typed, raw) = parse_additional_info(text.as_bytes()).unwrap();
            assert_eq!(typed.market_values.unwrap().currency, "EUR");
            assert_eq!(raw["market_values"]["date"], "2026-01-31");
        }

        #[test]
        fn an_empty_object_gives_nothing() {
            assert_eq!(
                parse_additional_info(b"{}").unwrap().0,
                AdditionalInfo::default()
            );
        }

        #[test]
        fn an_unknown_key_is_refused() {
            let err = parse_additional_info(br#"{"market_value": {}}"#).unwrap_err();
            assert!(err.contains("market_value"), "{err}");
        }

        #[test]
        fn an_incomplete_market_values_is_refused() {
            assert!(parse_additional_info(br#"{"market_values": {"date": "x"}}"#).is_err());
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
