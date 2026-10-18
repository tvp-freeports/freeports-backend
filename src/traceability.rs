//! `/traceability`: what produced the data a node serves (`docs/api.md` § Traceability).

use serde::Serialize;
use utoipa::ToSchema;

use crate::dataset::Dataset;
use crate::model::Model;

/// What produced the data: the run as `run.json` records it, the input database as its
/// `metadata.yaml` declares it, the sources, and every warning raised at load.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Traceability {
    /// Whether `run.json` is in the additional source; without it the run's fields are `null`.
    pub recorded: bool,
    /// The lists the run searched (every list of the input database when not recorded).
    pub target_lists: Vec<TargetList>,
    /// Date and currency of the adjusted amounts.
    pub market_values: Option<MarketValues>,
    /// The format repository, identified by the `info` of its `package.yaml`.
    pub formats_repo: Option<FormatsRepo>,
    pub input_db: InputDb,
    pub freeports_version: Option<String>,
    pub generated_at: Option<String>,
    pub sources: Sources,
    /// Every file of the additional source, and whether it is present.
    #[schema(value_type = std::collections::HashMap<String, bool>)]
    pub additional_files: serde_json::Map<String, serde_json::Value>,
    /// What the data as a whole lacks or contradicts (orphan rows, absent files, …).
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct TargetList {
    pub name: String,
    pub institution: Option<String>,
    pub date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct MarketValues {
    pub date: String,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct FormatsRepo {
    /// The `formats_repo_url` setting, or the URL `run.json` records.
    pub url: Option<String>,
    pub description: Option<String>,
    pub version: Option<String>,
    pub validation_sha256: Option<String>,
}

/// The input database served, as its `metadata.yaml` declares it.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct InputDb {
    pub description: Option<String>,
    pub version: String,
    pub sha256: Fingerprints,
    /// `true` when `run.json` records the same version and fingerprints (a node whose input
    /// database differs refuses to start); `null` when the run does not record them.
    pub consistent: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Fingerprints {
    pub companies: String,
    pub lists: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Sources {
    pub output: String,
    /// `null` when the node has no additional source.
    pub additional: Option<String>,
    pub input_db: String,
}

pub fn build(dataset: &Dataset, model: &Model, formats_repo_url: Option<&str>) -> Traceability {
    let run = dataset.run.as_ref();
    let target_lists = dataset
        .target_lists
        .iter()
        .map(|name| {
            let list = model.lists.iter().find(|l| &l.name == name);
            TargetList {
                name: name.clone(),
                institution: list.and_then(|l| l.institution.clone()),
                date: list.and_then(|l| l.date.clone()),
            }
        })
        .collect();
    let recorded_repo = run.and_then(|r| r.formats_repo.as_ref());
    let formats_repo = match (recorded_repo, formats_repo_url) {
        (None, None) => None,
        (repo, url) => Some(FormatsRepo {
            url: url
                .map(str::to_owned)
                .or_else(|| repo.and_then(|r| r.url.clone())),
            description: repo.and_then(|r| r.description.clone()),
            version: repo.and_then(|r| r.version.clone()),
            validation_sha256: repo.and_then(|r| r.validation_sha256.clone()),
        }),
    };
    let metadata = &dataset.metadata;
    Traceability {
        recorded: run.is_some(),
        target_lists,
        market_values: run
            .and_then(|r| r.market_values.as_ref())
            .map(|m| MarketValues {
                date: m.date.clone(),
                currency: m.currency.clone(),
            }),
        formats_repo,
        input_db: InputDb {
            description: metadata.info.description.clone(),
            version: metadata.info.version.clone(),
            sha256: Fingerprints {
                companies: metadata.sha256.companies.clone(),
                lists: metadata.sha256.lists.clone(),
            },
            consistent: run.and_then(|r| r.input_db.as_ref()).map(|recorded| {
                recorded.version == metadata.info.version && recorded.sha256 == metadata.sha256
            }),
        },
        freeports_version: run.and_then(|r| r.freeports_version.clone()),
        generated_at: run.and_then(|r| r.generated_at.clone()),
        sources: Sources {
            output: dataset.sources.output.clone(),
            additional: dataset.sources.additional.clone(),
            input_db: dataset.sources.input_db.clone(),
        },
        additional_files: dataset
            .additional_files
            .iter()
            .map(|(file, present)| ((*file).to_owned(), (*present).into()))
            .collect(),
        warnings: dataset.warnings.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{dataset, dataset_with, fixture};

    fn of(dataset: &Dataset, url: Option<&str>) -> Traceability {
        build(dataset, &Model::build(dataset), url)
    }

    mod recorded {
        use super::*;

        #[test]
        fn the_run_as_recorded() {
            let t = of(&dataset("tiny"), None);
            assert!(t.recorded);
            assert_eq!(
                t.market_values,
                Some(MarketValues {
                    date: "2026-01-31".into(),
                    currency: "EUR".into()
                })
            );
            assert_eq!(t.freeports_version.as_deref(), Some("0.0.0-fixture"));
            assert_eq!(t.generated_at.as_deref(), Some("2026-01-31T10:00:00Z"));
            let repo = t.formats_repo.unwrap();
            assert_eq!(
                repo.url.as_deref(),
                Some("https://github.com/example/formats")
            );
            assert_eq!(repo.description.as_deref(), Some("tiny fixture formats"));
            assert_eq!(repo.version.as_deref(), Some("v0.1.0"));
            assert_eq!(repo.validation_sha256.unwrap().len(), 64);
        }

        #[test]
        fn target_lists_with_their_institution_and_date() {
            let t = of(&dataset("tiny"), None);
            let names: Vec<_> = t.target_lists.iter().map(|l| l.name.as_str()).collect();
            assert_eq!(names, ["L1", "L2"]);
            let model = Model::build(&dataset("tiny"));
            let l1 = model.lists.iter().find(|l| l.name == "L1").unwrap();
            assert_eq!(t.target_lists[0].institution, l1.institution);
            assert_eq!(t.target_lists[0].date, l1.date);
        }

        #[test]
        fn the_input_db_served_is_consistent_with_the_run() {
            let t = of(&dataset("tiny"), None);
            assert_eq!(t.input_db.version, "v1.0.0");
            assert_eq!(
                t.input_db.description.as_deref(),
                Some("freeports-backend tiny fixture")
            );
            assert!(t.input_db.sha256.companies.starts_with("e9cc8539"));
            assert_eq!(t.input_db.consistent, Some(true));
        }

        #[test]
        fn the_setting_wins_over_the_recorded_url() {
            let t = of(&dataset("tiny"), Some("https://example.org/public"));
            let repo = t.formats_repo.unwrap();
            assert_eq!(repo.url.as_deref(), Some("https://example.org/public"));
            assert_eq!(repo.version.as_deref(), Some("v0.1.0"));
        }

        #[test]
        fn every_additional_file_in_catalogue_order_run_first() {
            let t = of(&dataset("tiny"), None);
            let files: Vec<_> = t.additional_files.keys().map(String::as_str).collect();
            assert_eq!(files[0], "run.json");
            assert!(files.contains(&"adjusted_values.csv"));
            assert!(t.additional_files.values().all(|v| v == true));
        }

        #[test]
        fn sources_and_warnings_of_the_load() {
            let d = dataset_with(
                "tiny",
                Some(&fixture("tiny-variants").join("orphans-additional")),
            );
            let t = of(&d, None);
            assert!(!t.warnings.is_empty());
            assert_eq!(t.warnings, d.warnings);
            assert!(t.sources.additional.unwrap().contains("orphans-additional"));
            assert!(t.sources.output.ends_with("output"));
            assert_eq!(t.additional_files["adjusted_fund_assets.csv"], false);
            assert_eq!(t.additional_files["adjusted_values.csv"], true);
        }
    }

    mod not_recorded {
        use super::*;

        #[test]
        fn the_run_fields_are_null() {
            let t = of(&dataset_with("tiny", None), None);
            assert!(!t.recorded);
            assert_eq!(t.market_values, None);
            assert_eq!(t.formats_repo, None);
            assert_eq!(t.freeports_version, None);
            assert_eq!(t.generated_at, None);
            assert_eq!(t.input_db.consistent, None);
            assert_eq!(t.input_db.version, "v1.0.0");
            assert_eq!(t.sources.additional, None);
        }

        #[test]
        fn every_list_is_a_target_and_every_file_absent() {
            let t = of(&dataset_with("tiny", None), None);
            let names: Vec<_> = t.target_lists.iter().map(|l| l.name.as_str()).collect();
            assert_eq!(names, ["L1", "L2", "L3"]);
            assert!(t.additional_files.values().all(|v| v == false));
            assert_eq!(t.additional_files["run.json"], false);
        }

        #[test]
        fn the_setting_alone_names_the_repo() {
            let t = of(&dataset_with("tiny", None), Some("https://example.org/f"));
            assert_eq!(
                t.formats_repo,
                Some(FormatsRepo {
                    url: Some("https://example.org/f".into()),
                    description: None,
                    version: None,
                    validation_sha256: None
                })
            );
        }
    }
}
