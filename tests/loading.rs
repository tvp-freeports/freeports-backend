//! Loading the fixtures: what starts, what refuses to start and why, and what is warned about.
//! The expected outcomes are those of `tests/fixtures/README.md`.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use freeports_backend::catalog::Class;
use freeports_backend::config::{SourceLocation, Sources};
use freeports_backend::dataset::{Consistency, Dataset, LoadError, load};
use tempfile::TempDir;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn local(path: impl AsRef<Path>) -> SourceLocation {
    SourceLocation::LocalDir(path.as_ref().to_owned())
}

fn sources(fixture: &str) -> Sources {
    let f = fixtures().join(fixture);
    Sources {
        output: local(f.join("output")),
        input_db: local(f.join("input-db")),
        additional: Some(local(f.join("additional"))),
    }
}

fn tiny_with(additional: Option<PathBuf>, output: Option<PathBuf>) -> Sources {
    let f = fixtures().join("tiny");
    Sources {
        output: local(output.unwrap_or_else(|| f.join("output"))),
        input_db: local(f.join("input-db")),
        additional: additional.map(local),
    }
}

/// A copy of `from` in a temporary directory, without the files named in `except` (directories
/// whole).
fn copy_without(from: &Path, except: &[&str]) -> TempDir {
    fn copy(from: &Path, to: &Path, except: &[&str]) {
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if except.contains(&name.as_str()) {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                fs::create_dir(to.join(&name)).unwrap();
                copy(&entry.path(), &to.join(&name), &[]);
            } else {
                fs::copy(entry.path(), to.join(&name)).unwrap();
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    copy(from, dir.path(), except);
    dir
}

/// A copy of `tiny`'s output whose `run.json` is `content`.
fn tiny_output_with_run(content: &str) -> TempDir {
    let dir = copy_without(&fixtures().join("tiny/output"), &["run.json"]);
    fs::write(dir.path().join("run.json"), content).unwrap();
    dir
}

/// A copy of `tiny`'s output whose `run.json` is the fixture's, edited.
fn tiny_output_with_edited_run(edit: impl FnOnce(&mut serde_json::Value)) -> TempDir {
    let text = fs::read_to_string(fixtures().join("tiny/output/run.json")).unwrap();
    let mut run: serde_json::Value = serde_json::from_str(&text).unwrap();
    edit(&mut run);
    tiny_output_with_run(&run.to_string())
}

/// A copy of `tiny`'s additional source without the grants of its output, which only make sense
/// beside the `run.json` they are the documents of.
fn tiny_additional_without_output_grants() -> TempDir {
    let dir = copy_without(&fixtures().join("tiny/additional"), &[]);
    fs::remove_file(dir.path().join("grants/output.json")).unwrap();
    let path = dir.path().join("additional.json");
    let mut value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    value["grants"].as_object_mut().unwrap().remove("output");
    fs::write(&path, value.to_string()).unwrap();
    dir
}

async fn loaded(sources: &Sources) -> Dataset {
    match load(sources).await {
        Ok(d) => d,
        Err(e) => panic!("expected to load, got: {e}"),
    }
}

async fn refused(sources: &Sources) -> LoadError {
    match load(sources).await {
        Ok(_) => panic!("expected the node to refuse to start"),
        Err(e) => e,
    }
}

fn rows(d: &Dataset, class: Class, name: &str) -> usize {
    d.table(class, name)
        .unwrap_or_else(|| panic!("{class}/{name} not loaded"))
        .height()
}

fn warned(d: &Dataset, needle: &str) -> bool {
    d.warnings.iter().any(|w| w.contains(needle))
}

mod tiny {
    use super::*;

    #[tokio::test]
    async fn loads_every_table_with_its_rows() {
        let d = loaded(&sources("tiny")).await;
        let expected = [
            (Class::Output, "investments", 10),
            (Class::Output, "investments_add_infos", 2),
            (Class::Output, "funds", 3),
            (Class::Output, "funds_assets", 4),
            (Class::Output, "funds_sfdr_classification", 2),
            (Class::Output, "funds_esg_indicators", 0),
            (Class::Output, "assets_managers", 3),
            (Class::Output, "investments_managers_to_funds", 3),
            (Class::Output, "funds_change_name", 1),
            (Class::Output, "log", 0),
            (Class::InputDb, "companies", 4),
            (Class::InputDb, "companies_additional_buds", 0),
            (Class::InputDb, "companies_additional_regexs", 0),
            (Class::InputDb, "markets", 1),
            (Class::InputDb, "tickers", 1),
            (Class::InputDb, "lists", 3),
            (Class::InputDb, "company_to_list", 5),
            (Class::Additional, "reports", 2),
            (Class::Additional, "fund_grouping", 3),
            (Class::Additional, "banking_groups", 2),
            (Class::Additional, "banking_groups_to_funds", 4),
            (Class::Additional, "adjusted_values", 9),
            (Class::Additional, "adjusted_fund_assets", 2),
        ];
        for (class, name, n) in expected {
            assert_eq!(rows(&d, class, name), n, "{class}/{name}");
        }
        assert_eq!(d.tables.len(), expected.len());
    }

    #[tokio::test]
    async fn the_warnings_are_the_declared_grants_and_the_uncovered_holding() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(d.warnings.len(), 2, "{:#?}", d.warnings);
        assert!(
            d.warnings[0].contains("taken as the run's on their declared version"),
            "{}",
            d.warnings[0]
        );
        assert!(
            d.warnings[1].contains("1 of 10 holdings has no adjusted value"),
            "{}",
            d.warnings[1]
        );
    }

    #[tokio::test]
    async fn target_lists_come_from_the_run() {
        assert_eq!(loaded(&sources("tiny")).await.target_lists, ["L1", "L2"]);
    }

    #[tokio::test]
    async fn every_additional_file_is_present() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(d.additional_files.len(), 7);
        assert!(d.additional_files.iter().all(|(_, present)| *present));
        assert_eq!(d.additional_files[0].0, "additional.json");
    }

    #[tokio::test]
    async fn documents_are_kept_as_written() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(d.metadata_document.value["info"]["version"], "v1.0.0");
        let run = d.run_document.unwrap();
        assert_eq!(run.value["formats_repo"]["version"], "v0.1.0");
        assert!(run.location.ends_with("tiny/output/run.json"));
        let additional = d.additional_document.unwrap();
        assert_eq!(additional.value["market_values"]["currency"], "EUR");
        assert!(
            additional
                .location
                .ends_with("tiny/additional/additional.json")
        );
    }

    #[tokio::test]
    async fn the_input_db_and_every_output_but_the_log_are_verified() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(d.consistency, Some(Consistency::Verified));
        assert_eq!(d.outputs_verified.len(), 9, "{:?}", d.outputs_verified);
        assert!(!d.outputs_verified.iter().any(|f| f == ".log.csv"));
    }

    #[tokio::test]
    async fn locations_name_the_files() {
        let d = loaded(&sources("tiny")).await;
        let funds = &d.tables[&(Class::Output, "funds")];
        assert!(
            funds.location.ends_with("tiny/output/funds.csv"),
            "{}",
            funds.location
        );
        assert!(d.sources.additional.unwrap().ends_with("tiny/additional"));
    }
}

mod real {
    use super::*;

    #[tokio::test]
    async fn loads_with_the_deliberate_gaps_warned_about() {
        let d = loaded(&sources("real")).await;
        assert_eq!(rows(&d, Class::Output, "investments"), 189);
        assert_eq!(rows(&d, Class::Output, "funds"), 23);
        assert_eq!(d.target_lists, ["TEST"]);
        assert_eq!(d.consistency, Some(Consistency::Verified));
        assert!(warned(&d, "1 of 189 holdings"), "{:#?}", d.warnings);
        assert!(warned(&d, "Fund ID 999"), "{:#?}", d.warnings);
        assert!(warned(&d, "Investment ID 9999"), "{:#?}", d.warnings);
        assert_eq!(d.warnings.len(), 3, "{:#?}", d.warnings);
    }
}

mod variants {
    use super::*;

    fn variant(name: &str) -> Option<PathBuf> {
        Some(fixtures().join("tiny-variants").join(name))
    }

    #[tokio::test]
    async fn empty_additional_starts_with_one_warning_per_file() {
        let d = loaded(&tiny_with(variant("empty-additional"), None)).await;
        assert!(d.additional_files.iter().all(|(_, present)| !*present));
        // `additional.json` is not missed: no adjusted amount needs its market values.
        for file in [
            "reports.csv",
            "fund_grouping.csv",
            "banking_groups.csv",
            "banking_groups_to_funds.csv",
            "adjusted_values.csv",
            "adjusted_fund_assets.csv",
        ] {
            assert!(
                warned(&d, &format!("`{file}`")),
                "{file}: {:#?}",
                d.warnings
            );
        }
        assert_eq!(d.warnings.len(), 6, "{:#?}", d.warnings);
        assert_eq!(d.target_lists, ["L1", "L2"]);
    }

    #[tokio::test]
    async fn no_additional_source_is_one_warning() {
        let d = loaded(&tiny_with(None, None)).await;
        assert_eq!(d.warnings.len(), 1, "{:#?}", d.warnings);
        assert!(d.warnings[0].contains("no additional source"));
        assert_eq!(d.target_lists, ["L1", "L2"]);
        assert_eq!(d.sources.additional, None);
    }

    #[tokio::test]
    async fn orphans_are_counted_and_ignored() {
        let d = loaded(&tiny_with(variant("orphans-additional"), None)).await;
        assert!(
            warned(
                &d,
                "refers to Fund ID 77, not in the output: 1 row is ignored"
            ),
            "{:#?}",
            d.warnings
        );
        assert!(
            warned(&d, "refers to Investment ID 88"),
            "{:#?}",
            d.warnings
        );
        assert!(
            warned(&d, "9 of 10 holdings have no adjusted value"),
            "{:#?}",
            d.warnings
        );
    }

    /// A copy of `tiny`'s input database whose `tickers.csv` has its columns in another order,
    /// as `bocc25-input-db` writes them.
    fn tiny_input_db_with_reordered_tickers() -> TempDir {
        fn copy_tree(from: &Path, to: &Path) {
            fs::create_dir_all(to).unwrap();
            for entry in fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let target = to.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    copy_tree(&entry.path(), &target);
                } else {
                    fs::copy(entry.path(), target).unwrap();
                }
            }
        }
        let dir = tempfile::tempdir().unwrap();
        copy_tree(&fixtures().join("tiny/input-db"), dir.path());
        let tickers = dir.path().join("companies/tickers.csv");
        let text = fs::read_to_string(&tickers).unwrap();
        let reordered: String = text
            .lines()
            .map(|line| {
                let cells: Vec<&str> = line.split(',').collect();
                format!("{},{},{}\n", cells[2], cells[0], cells[1])
            })
            .collect();
        assert!(reordered.starts_with("Market name,Company name,Symbol\n"));
        fs::write(&tickers, reordered).unwrap();
        dir
    }

    #[tokio::test]
    async fn columns_are_read_by_name_in_any_order() {
        let input_db = tiny_input_db_with_reordered_tickers();
        let mut sources = sources("tiny");
        sources.input_db = local(input_db.path());
        let d = loaded(&sources).await;
        let names: Vec<&str> = d
            .table(Class::InputDb, "tickers")
            .unwrap()
            .get_column_names()
            .into_iter()
            .map(|n| n.as_str())
            .collect();
        assert_eq!(names, ["Company name", "Symbol", "Market name"]);
        // Other bytes than the run's: served on the strength of the manifest, and said so.
        assert_eq!(d.consistency, Some(Consistency::Declared));
    }

    #[tokio::test]
    async fn a_wrong_output_header_refuses_naming_file_and_headers() {
        let additional = Some(fixtures().join("tiny/additional"));
        let err = refused(&tiny_with(additional, variant("bad-header-output"))).await;
        let text = err.to_string();
        assert!(text.contains("investments.csv"), "{text}");
        assert!(
            text.contains("Market Value") && text.contains("Market value"),
            "{text}"
        );
    }
}

mod run_record {
    use super::*;

    fn recorded(output: &TempDir) -> Sources {
        tiny_with(
            Some(fixtures().join("tiny/additional")),
            Some(output.path().to_owned()),
        )
    }

    const OTHER: &str = "00cc85392fbdcb554e9f412326ef21a20d9fccb1199273615be6788097dfbcd9";

    #[tokio::test]
    async fn without_a_run_every_list_is_a_target_and_nothing_is_checked() {
        let output = copy_without(&fixtures().join("tiny/output"), &["run.json"]);
        let additional = tiny_additional_without_output_grants();
        let d = loaded(&tiny_with(
            Some(additional.path().to_owned()),
            Some(output.path().to_owned()),
        ))
        .await;
        assert_eq!(d.target_lists, ["L1", "L2", "L3"]);
        assert!(d.run.is_none());
        assert_eq!(d.consistency, None);
        assert!(d.outputs_verified.is_empty());
        assert!(
            warned(&d, "`run.json` is not in the output source"),
            "{:#?}",
            d.warnings
        );
    }

    #[tokio::test]
    async fn target_lists_are_the_union_of_the_jobs_in_order() {
        let output = tiny_output_with_edited_run(|run| {
            run["jobs"][0]["target_lists"] = serde_json::json!(["L2"]);
            run["jobs"][1]["target_lists"] = serde_json::json!(["L3", "L2"]);
        });
        let d = loaded(&recorded(&output)).await;
        assert_eq!(d.target_lists, ["L2", "L3"]);
    }

    #[tokio::test]
    async fn an_unknown_target_list_refuses_naming_it() {
        let output = tiny_output_with_edited_run(|run| {
            run["jobs"][1]["target_lists"] = serde_json::json!(["L9"]);
        });
        let err = refused(&recorded(&output)).await;
        assert!(err.to_string().contains("L9"), "{err}");
    }

    #[tokio::test]
    async fn another_input_db_refuses_naming_both_versions_and_hashes() {
        let output = tiny_output_with_edited_run(|run| {
            run["input_db"]["version"] = "v0.9.0".into();
            run["input_db"]["fingerprints"]["declared"]["companies"] = OTHER.into();
            run["input_db"]["fingerprints"]["computed"]["companies"] = OTHER.into();
        });
        let err = refused(&recorded(&output)).await;
        let text = err.to_string();
        assert!(matches!(err, LoadError::Inconsistent(_)), "{text}");
        assert!(text.contains("v0.9.0") && text.contains("v1.0.0"), "{text}");
        assert!(
            text.contains("00cc8539") && text.contains("e9cc8539"),
            "{text}"
        );
    }

    /// The served files hash otherwise, but `metadata.yaml` declares what the run's declared.
    #[tokio::test]
    async fn the_same_declaration_is_served_not_verified() {
        let output = tiny_output_with_edited_run(|run| {
            run["input_db"]["fingerprints"]["computed"]["lists"] = OTHER.into();
        });
        let d = loaded(&recorded(&output)).await;
        assert_eq!(d.consistency, Some(Consistency::Declared));
        assert!(warned(&d, "not verified"), "{:#?}", d.warnings);
    }

    #[tokio::test]
    async fn a_modified_tree_is_not_taken_on_its_declaration() {
        let output = tiny_output_with_edited_run(|run| {
            run["input_db"]["modified"] = true.into();
            run["input_db"]["fingerprints"]["computed"]["lists"] = OTHER.into();
        });
        let err = refused(&recorded(&output)).await;
        assert!(
            err.to_string().contains("not the one the run used"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn an_unrecorded_input_db_is_a_warning() {
        let output = tiny_output_with_edited_run(|run| {
            run["input_db"] = serde_json::Value::Null;
        });
        let d = loaded(&recorded(&output)).await;
        assert_eq!(d.consistency, None);
        assert!(
            warned(&d, "does not record the input database"),
            "{:#?}",
            d.warnings
        );
    }

    #[tokio::test]
    async fn an_output_file_the_run_did_not_write_refuses_naming_it() {
        let output = tiny_output_with_edited_run(|run| {
            run["outputs"]["funds.csv"] = OTHER.into();
        });
        let text = refused(&recorded(&output)).await.to_string();
        assert!(
            text.contains("`funds.csv` hashes to") && text.contains(OTHER),
            "{text}"
        );
    }

    #[tokio::test]
    async fn an_output_file_the_record_does_not_list_refuses() {
        let output = tiny_output_with_edited_run(|run| {
            run["outputs"]
                .as_object_mut()
                .unwrap()
                .remove("investments_add_infos.yaml");
        });
        let text = refused(&recorded(&output)).await.to_string();
        assert!(
            text.contains("`investments_add_infos.yaml` is not among the run's outputs"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn an_output_the_node_does_not_serve_is_not_its_concern() {
        let output = tiny_output_with_edited_run(|run| {
            run["outputs"]["structured/extra.csv"] = OTHER.into();
        });
        assert_eq!(loaded(&recorded(&output)).await.outputs_verified.len(), 9);
    }

    #[tokio::test]
    async fn the_log_is_not_checked() {
        let output = copy_without(&fixtures().join("tiny/output"), &[]);
        let log = output.path().join(".log.csv");
        let mut text = fs::read_to_string(&log).unwrap();
        text.push_str("R1,1,a,,,,,warning,a message\n");
        fs::write(&log, text).unwrap();
        loaded(&recorded(&output)).await;
    }

    #[tokio::test]
    async fn a_v1_record_refuses_naming_both_schemas() {
        let output = tiny_output_with_run(r#"{"schema": "v1", "target_lists": ["L1"]}"#);
        let err = refused(&recorded(&output)).await;
        let text = err.to_string();
        assert!(matches!(err, LoadError::Document { .. }), "{text}");
        assert!(
            text.contains("run.json") && text.contains("\"v1\"") && text.contains("\"v3\""),
            "{text}"
        );
    }

    #[tokio::test]
    async fn a_broken_run_json_refuses_naming_it() {
        let output = tiny_output_with_run("{ not json");
        let err = refused(&recorded(&output)).await;
        assert!(matches!(err, LoadError::Document { .. }), "{err}");
        assert!(err.to_string().contains("run.json"), "{err}");
    }

    /// A copy of `tiny`'s output whose replicator also grants `replay.json`, as after a forced
    /// replication, with or without the report beside the record.
    fn granting_the_replay(with_replay: bool) -> TempDir {
        let mut except = vec!["run.json"];
        if !with_replay {
            except.push("replay.json");
        }
        let output = copy_without(&fixtures().join("tiny/output"), &except);
        let text = fs::read_to_string(fixtures().join("tiny/output/run.json")).unwrap();
        let mut run: serde_json::Value = serde_json::from_str(&text).unwrap();
        run["validation"]["documents"]["fixture_replicator"]["data"][0]["files"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"path": "replay.json", "sha256": OTHER}));
        fs::write(output.path().join("run.json"), run.to_string()).unwrap();
        output
    }

    #[tokio::test]
    async fn a_granted_replay_the_output_lacks_is_a_warning() {
        let output = granting_the_replay(false);
        let d = loaded(&recorded(&output)).await;
        assert!(d.replay_document.is_none());
        assert!(
            warned(
                &d,
                "grants `replay.json`, which is not in the output source"
            ),
            "{:#?}",
            d.warnings
        );
    }

    #[tokio::test]
    async fn a_granted_replay_beside_the_record_is_served_without_warning() {
        let output = granting_the_replay(true);
        let d = loaded(&recorded(&output)).await;
        assert!(d.replay_document.is_some());
        assert!(!warned(&d, "replay.json"), "{:#?}", d.warnings);
    }

    #[tokio::test]
    async fn a_broken_replay_json_refuses_naming_it() {
        let output = copy_without(&fixtures().join("tiny/output"), &["replay.json"]);
        fs::write(output.path().join("replay.json"), "{ not json").unwrap();
        let err = refused(&recorded(&output)).await;
        assert!(matches!(err, LoadError::Document { .. }), "{err}");
        assert!(err.to_string().contains("replay.json"), "{err}");
    }
}

mod missing {
    use super::*;

    #[tokio::test]
    async fn a_missing_output_directory_refuses() {
        let err = refused(&tiny_with(None, Some("/nonexistent/out".into()))).await;
        assert!(matches!(err, LoadError::Fetch(_)), "{err}");
        assert!(err.to_string().contains("/nonexistent/out"), "{err}");
    }

    #[tokio::test]
    async fn a_missing_required_table_refuses() {
        let output = copy_without(&fixtures().join("tiny/output"), &["funds.csv"]);
        let err = refused(&tiny_with(None, Some(output.path().to_owned()))).await;
        assert!(
            matches!(
                err,
                LoadError::Missing {
                    class: Class::Output,
                    ..
                }
            ),
            "{err}"
        );
        assert!(err.to_string().contains("funds.csv"), "{err}");
    }

    #[tokio::test]
    async fn missing_add_infos_refuses() {
        let output = copy_without(
            &fixtures().join("tiny/output"),
            &["investments_add_infos.yaml"],
        );
        let err = refused(&tiny_with(None, Some(output.path().to_owned()))).await;
        assert!(
            err.to_string().contains("investments_add_infos.yaml"),
            "{err}"
        );
    }

    #[tokio::test]
    async fn a_missing_log_is_only_a_warning() {
        let output = copy_without(&fixtures().join("tiny/output"), &[".log.csv"]);
        let d = loaded(&tiny_with(None, Some(output.path().to_owned()))).await;
        assert!(warned(&d, "`.log.csv`"), "{:#?}", d.warnings);
        assert!(d.table(Class::Output, "log").is_none());
    }

    #[tokio::test]
    async fn each_additional_file_alone_may_be_missing() {
        let tiny_additional = fixtures().join("tiny/additional");
        for file in [
            "reports.csv",
            "fund_grouping.csv",
            "banking_groups.csv",
            "banking_groups_to_funds.csv",
            "adjusted_values.csv",
            "adjusted_fund_assets.csv",
            "additional.json",
        ] {
            // Without `additional.json` nothing describes the grants, which would refuse.
            let except: &[&str] = if file == "additional.json" {
                &[file, "grants"]
            } else {
                &[file]
            };
            let dir = copy_without(&tiny_additional, except);
            let d = loaded(&tiny_with(Some(dir.path().to_owned()), None)).await;
            assert!(!d.has_additional(file), "{file}");
            assert!(
                warned(&d, &format!("`{file}`")),
                "{file}: {:#?}",
                d.warnings
            );
        }
    }

    #[tokio::test]
    async fn without_additional_json_adjusted_amounts_have_no_known_currency() {
        let dir = copy_without(
            &fixtures().join("tiny/additional"),
            &["additional.json", "grants"],
        );
        let d = loaded(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(
            warned(&d, "currency and date are unknown"),
            "{:#?}",
            d.warnings
        );
    }
}

mod malformed_additional {
    use super::*;

    /// A rewritten `additional.json` comes without the grants it described.
    fn tiny_additional_with(file: &str, content: &str) -> TempDir {
        let except: &[&str] = if file == "additional.json" {
            &[file, "grants"]
        } else {
            &[file]
        };
        let dir = copy_without(&fixtures().join("tiny/additional"), except);
        fs::write(dir.path().join(file), content).unwrap();
        dir
    }

    #[tokio::test]
    async fn adjusted_amounts_without_market_values_refuse() {
        let dir = tiny_additional_with("additional.json", "{}");
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(err.to_string().contains("market_values"), "{err}");
    }

    #[tokio::test]
    async fn two_adjusted_values_for_one_holding_refuse() {
        let dir = tiny_additional_with(
            "adjusted_values.csv",
            "Investment ID,Market value\n1,10.0\n1,11.0\n",
        );
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        let text = err.to_string();
        assert!(
            text.contains("adjusted_values.csv") && text.contains("Investment ID 1"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn a_fund_in_two_fund_groups_refuses() {
        let dir = tiny_additional_with("fund_grouping.csv", "Fund group,Fund ID\nA,1\nB,1\n");
        assert!(
            refused(&tiny_with(Some(dir.path().to_owned()), None))
                .await
                .to_string()
                .contains("fund_grouping.csv")
        );
    }

    #[tokio::test]
    async fn a_fund_in_two_banking_groups_is_fine() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(rows(&d, Class::Additional, "banking_groups_to_funds"), 4);
    }

    #[tokio::test]
    async fn an_undescribed_banking_group_is_warned_about() {
        let dir = tiny_additional_with(
            "banking_groups_to_funds.csv",
            "Banking group,Fund ID\nBank X,1\nBank Z,2\n",
        );
        let d = loaded(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(warned(&d, "Bank Z"), "{:#?}", d.warnings);
    }

    #[tokio::test]
    async fn an_empty_key_is_warned_about() {
        let dir = tiny_additional_with("fund_grouping.csv", "Fund group,Fund ID\nA,1\nB,\n");
        let d = loaded(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(
            warned(&d, "1 row has no Fund ID and is ignored"),
            "{:#?}",
            d.warnings
        );
    }

    #[tokio::test]
    async fn reports_out_of_step_with_the_output_are_warned_about() {
        let dir = tiny_additional_with(
            "reports.csv",
            "Report,Date,Format\nR1,2025-12-31,F\nR9,2025-01-01,F\n",
        );
        let d = loaded(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(
            warned(&d, "not described in `reports.csv`") && warned(&d, "R2"),
            "{:#?}",
            d.warnings
        );
        assert!(warned(&d, "R9"), "{:#?}", d.warnings);
    }

    #[tokio::test]
    async fn an_unknown_key_of_additional_json_refuses_naming_it() {
        let dir = tiny_additional_with("additional.json", r#"{"market_value": {}}"#);
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(matches!(err, LoadError::Document { .. }), "{err}");
        let text = err.to_string();
        assert!(
            text.contains("additional.json") && text.contains("market_value"),
            "{text}"
        );
    }
}

mod over_http {
    use super::*;

    async fn serve(dir: PathBuf) -> SocketAddr {
        let app = axum::Router::new().fallback_service(tower_http::services::ServeDir::new(dir));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        address
    }

    fn http(address: SocketAddr, path: &str) -> SourceLocation {
        SourceLocation::parse(&format!("http://{address}/{path}")).unwrap()
    }

    #[tokio::test]
    async fn the_tiny_fixture_reads_the_same_as_from_disk() {
        let address = serve(fixtures()).await;
        let remote = Sources {
            output: http(address, "tiny/output"),
            input_db: http(address, "tiny/input-db"),
            additional: Some(http(address, "tiny/additional")),
        };
        let over_http = loaded(&remote).await;
        let on_disk = loaded(&sources("tiny")).await;
        assert_eq!(over_http.tables.len(), on_disk.tables.len());
        for (key, table) in &on_disk.tables {
            assert!(
                table.frame.equals_missing(&over_http.tables[key].frame),
                "{key:?} differs"
            );
        }
        assert_eq!(over_http.warnings, on_disk.warnings);
        assert_eq!(over_http.target_lists, on_disk.target_lists);
        assert_eq!(over_http.consistency, Some(Consistency::Verified));
        assert_eq!(over_http.outputs_verified, on_disk.outputs_verified);
        assert!(over_http.sources.output.starts_with("http://"));
    }

    #[tokio::test]
    async fn a_missing_optional_file_over_http_is_a_warning_too() {
        let address = serve(fixtures()).await;
        let remote = Sources {
            output: http(address, "tiny/output"),
            input_db: http(address, "tiny/input-db"),
            additional: Some(http(address, "tiny-variants/orphans-additional")),
        };
        let d = loaded(&remote).await;
        assert!(warned(&d, "`reports.csv`"), "{:#?}", d.warnings);
    }

    #[tokio::test]
    async fn a_missing_required_file_over_http_refuses() {
        let address = serve(fixtures()).await;
        let remote = Sources {
            output: http(address, "tiny/input-db"),
            input_db: http(address, "tiny/input-db"),
            additional: None,
        };
        let err = refused(&remote).await;
        assert!(
            matches!(
                err,
                LoadError::Missing {
                    class: Class::Output,
                    ..
                }
            ),
            "{err}"
        );
    }
}

mod grants {
    use super::*;
    use freeports_backend::grants::{Binding, Part};

    /// A copy of `tiny`'s additional source whose `additional.json` is edited.
    fn tiny_additional_edited(edit: impl FnOnce(&mut serde_json::Value)) -> TempDir {
        let dir = copy_without(&fixtures().join("tiny/additional"), &[]);
        let path = dir.path().join("additional.json");
        let mut value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        edit(&mut value);
        fs::write(&path, value.to_string()).unwrap();
        dir
    }

    #[tokio::test]
    async fn the_real_formats_repository_is_verified() {
        let d = loaded(&sources("real")).await;
        assert_eq!(d.grants.len(), 1);
        assert_eq!(d.grants[0].part, Part::FormatsRepo);
        assert_eq!(d.grants[0].binding, Some(Binding::Verified));
        assert_eq!(d.grants[0].model.grants.len(), 519);
    }

    #[tokio::test]
    async fn tiny_is_declared() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(d.grants[0].binding, Some(Binding::Declared));
    }

    #[tokio::test]
    async fn the_output_grants_are_those_of_the_record_served() {
        let d = loaded(&sources("tiny")).await;
        let output = d.grants.iter().find(|g| g.part == Part::Output).unwrap();
        assert_eq!(output.binding, Some(Binding::Verified));
        assert_eq!(output.declaration.version, None);
        assert_eq!(output.model.grants.len(), 2);
    }

    #[tokio::test]
    async fn the_output_grants_of_another_record_refuse() {
        let output = tiny_output_with_edited_run(|run| {
            run["validation"]["documents"]
                .as_object_mut()
                .unwrap()
                .remove("fixture_replicator");
        });
        let err = refused(&tiny_with(
            Some(fixtures().join("tiny/additional")),
            Some(output.path().to_owned()),
        ))
        .await;
        let text = err.to_string();
        assert!(
            text.contains("fixture_replicator") && text.contains("grants/output.json"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn the_output_grants_without_a_record_refuse() {
        let output = copy_without(&fixtures().join("tiny/output"), &["run.json"]);
        let err = refused(&tiny_with(
            Some(fixtures().join("tiny/additional")),
            Some(output.path().to_owned()),
        ))
        .await;
        assert!(err.to_string().contains("no `run.json`"), "{err}");
    }

    #[tokio::test]
    async fn a_version_for_the_output_refuses() {
        let dir = tiny_additional_edited(|v| v["grants"]["output"]["version"] = "v1".into());
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(err.to_string().contains("has none"), "{err}");
    }

    #[tokio::test]
    async fn no_grants_no_warning() {
        let dir = tiny_additional_edited(|v| {
            v.as_object_mut().unwrap().remove("grants");
        });
        fs::remove_dir_all(dir.path().join("grants")).unwrap();
        let d = loaded(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(d.grants.is_empty());
        assert!(!warned(&d, "grants"), "{:#?}", d.warnings);
    }

    #[tokio::test]
    async fn a_file_not_described_refuses() {
        let dir = tiny_additional_edited(|v| {
            v.as_object_mut().unwrap().remove("grants");
        });
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(err.to_string().contains("does not describe it"), "{err}");
    }

    #[tokio::test]
    async fn a_description_without_its_file_refuses() {
        let dir = tiny_additional_edited(|v| {
            v["grants"]["engine"] = serde_json::json!({"version": "0.0.0-fixture", "collected_at": "2026-10-20T00:00:00Z"});
        });
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(err.to_string().contains("grants/engine.json"), "{err}");
    }

    #[tokio::test]
    async fn an_unknown_part_refuses() {
        let dir = tiny_additional_edited(|v| {
            v["grants"]["website"] =
                serde_json::json!({"version": "1", "collected_at": "2026-10-20T00:00:00Z"});
        });
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(err.to_string().contains("website"), "{err}");
    }

    #[tokio::test]
    async fn another_version_refuses() {
        let dir =
            tiny_additional_edited(|v| v["grants"]["formats_repo"]["version"] = "v9.9.9".into());
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(err.to_string().contains("v9.9.9"), "{err}");
    }

    #[tokio::test]
    async fn a_malformed_file_refuses() {
        let dir = copy_without(&fixtures().join("tiny/additional"), &[]);
        fs::write(dir.path().join("grants/formats_repo.json"), "{}").unwrap();
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(err.to_string().contains("formats_repo.json"), "{err}");
    }

    #[tokio::test]
    async fn without_a_run_they_are_served_unbound() {
        let output = copy_without(&fixtures().join("tiny/output"), &["run.json"]);
        let additional = tiny_additional_without_output_grants();
        let d = loaded(&tiny_with(
            Some(additional.path().to_owned()),
            Some(output.path().to_owned()),
        ))
        .await;
        assert_eq!(d.grants[0].binding, None);
        assert!(warned(&d, "nothing ties those grants"), "{:#?}", d.warnings);
    }
}
