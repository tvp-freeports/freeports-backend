//! Loading the fixtures: what starts, what refuses to start and why, and what is warned about.
//! The expected outcomes are those of `tests/fixtures/README.md`.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use freeports_backend::catalog::Class;
use freeports_backend::config::{SourceLocation, Sources};
use freeports_backend::dataset::{Dataset, LoadError, load};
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

/// A copy of `from` in a temporary directory, without the files named in `except`.
fn copy_without(from: &Path, except: &[&str]) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if !except.contains(&name.as_str()) {
            fs::copy(entry.path(), dir.path().join(&name)).unwrap();
        }
    }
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
    async fn the_only_warning_is_the_uncovered_holding() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(d.warnings.len(), 1, "{:#?}", d.warnings);
        assert!(
            d.warnings[0].contains("1 of 10 holdings has no adjusted value"),
            "{}",
            d.warnings[0]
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
        assert_eq!(d.additional_files[0].0, "run.json");
    }

    #[tokio::test]
    async fn documents_are_kept_as_written() {
        let d = loaded(&sources("tiny")).await;
        assert_eq!(d.metadata_document.value["info"]["version"], "v1.0.0");
        let run = d.run_document.unwrap();
        assert_eq!(run.value["formats_repo"]["version"], "v0.1.0");
        assert!(run.location.ends_with("tiny/additional/run.json"));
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
        for file in [
            "run.json",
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
        assert_eq!(d.warnings.len(), 7, "{:#?}", d.warnings);
    }

    #[tokio::test]
    async fn without_a_run_every_list_is_a_target() {
        let d = loaded(&tiny_with(variant("empty-additional"), None)).await;
        assert_eq!(d.target_lists, ["L1", "L2", "L3"]);
        assert!(d.run.is_none());
    }

    #[tokio::test]
    async fn no_additional_source_is_one_warning() {
        let d = loaded(&tiny_with(None, None)).await;
        assert_eq!(d.warnings.len(), 1, "{:#?}", d.warnings);
        assert!(d.warnings[0].contains("no additional source"));
        assert_eq!(d.target_lists, ["L1", "L2", "L3"]);
        assert_eq!(d.sources.additional, None);
    }

    #[tokio::test]
    async fn another_input_db_refuses_naming_both_versions() {
        let err = refused(&tiny_with(variant("mismatch-additional"), None)).await;
        let text = err.to_string();
        assert!(matches!(err, LoadError::Inconsistent(_)), "{text}");
        assert!(text.contains("v0.9.0") && text.contains("v1.0.0"), "{text}");
        assert!(
            text.contains("00cc8539") && text.contains("e9cc8539"),
            "{text}"
        );
    }

    #[tokio::test]
    async fn an_unknown_target_list_refuses_naming_it() {
        let err = refused(&tiny_with(variant("unknown-list-additional"), None)).await;
        assert!(err.to_string().contains("L9"), "{err}");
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
            "run.json",
        ] {
            let dir = copy_without(&tiny_additional, &[file]);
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
    async fn without_run_json_adjusted_amounts_have_no_known_currency() {
        let dir = copy_without(&fixtures().join("tiny/additional"), &["run.json"]);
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

    fn tiny_additional_with(file: &str, content: &str) -> TempDir {
        let dir = copy_without(&fixtures().join("tiny/additional"), &[file]);
        fs::write(dir.path().join(file), content).unwrap();
        dir
    }

    #[tokio::test]
    async fn adjusted_amounts_without_market_values_refuse() {
        let run = fs::read_to_string(fixtures().join("tiny/additional/run.json")).unwrap();
        let without: serde_json::Value = {
            let mut v: serde_json::Value = serde_json::from_str(&run).unwrap();
            v.as_object_mut().unwrap().remove("market_values");
            v
        };
        let dir = tiny_additional_with("run.json", &without.to_string());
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
    async fn a_broken_run_json_refuses_naming_it() {
        let dir = tiny_additional_with("run.json", "{ not json");
        let err = refused(&tiny_with(Some(dir.path().to_owned()), None)).await;
        assert!(matches!(err, LoadError::Document { .. }), "{err}");
        assert!(err.to_string().contains("run.json"), "{err}");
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
