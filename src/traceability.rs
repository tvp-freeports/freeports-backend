//! `/traceability`: what produced the data a node serves (`docs/api.md` § Traceability).

use std::collections::BTreeMap;

use serde::Serialize;
use utoipa::ToSchema;

use crate::catalog::{RUN_FILE, RunRecord};
use crate::dataset::{Consistency, Dataset};
use crate::model::Model;

/// What produced the data: the run as `run.json` records it, the input database as its
/// `metadata.yaml` declares it, who signed the record, the sources, and every warning raised at
/// load.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Traceability {
    /// Whether `run.json` is in the output source; without it the run's fields are `null`.
    pub recorded: bool,
    /// The lists the run searched (every list of the input database when not recorded).
    pub target_lists: Vec<TargetList>,
    /// Date and currency of the adjusted amounts, from `additional.json`.
    pub market_values: Option<MarketValues>,
    pub engine: Option<Engine>,
    /// The format repository, identified by the `info` of its `package.yaml`.
    pub formats_repo: Option<FormatsRepo>,
    pub input_db: InputDb,
    /// The output files found identical to the ones the run wrote (every one served but the log:
    /// a node whose output differs refuses to start).
    pub outputs_verified: Vec<String>,
    pub generated_at: Option<String>,
    /// Who vouches for the record itself, from the validation documents it carries: who produced
    /// the run and who replicated it. The node does not verify them: the record with its documents
    /// is at `/data/output/run`, and `freeports-validate check-grants` checks it.
    pub signatures: Vec<Signature>,
    /// Who vouches for the files of the parts behind the run, one summary per part whose grants
    /// the node serves (`/grants`): as collected by the deployer, not verified by the node.
    pub grants: Vec<crate::grants::GrantsSummary>,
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

/// The `freeports` engine that ran.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Engine {
    pub version: String,
    /// The version of each area that identifies it and has one, by area: `plugin`, the area
    /// formats repositories require.
    pub versions: BTreeMap<String, String>,
    /// Built from sources other than the ones its version declares.
    pub modified: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct FormatsRepo {
    /// The `formats_repo_url` setting, or the URL `run.json` records.
    pub url: Option<String>,
    pub description: Option<String>,
    pub version: Option<String>,
    /// The areas of the tools the repository needs (`info.requires`): `component.area` to
    /// `MAJOR.MINOR`, such as `freeports.plugin`.
    pub requires: Option<BTreeMap<String, String>>,
    pub validation_sha256: Option<String>,
    /// The run used a tree whose files are not the ones its version declares.
    pub modified: Option<bool>,
}

/// The input database served, as its `metadata.yaml` declares it.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct InputDb {
    pub description: Option<String>,
    pub version: String,
    pub sha256: Fingerprints,
    /// `verified` when its files hash to the fingerprints the run computed; `declared` when only
    /// its `metadata.yaml` says it is the run's (a warning says why); `null` when the run does not
    /// record its input database. A node whose input database differs refuses to start.
    #[schema(value_type = Option<String>, example = "verified")]
    pub consistency: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Fingerprints {
    pub companies: String,
    pub lists: String,
}

/// One grant of `run.json` in a validation document of the record, without the signature itself.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Signature {
    /// `production` (the signer ran the run) or `replication` (the signer reran it), from the
    /// methodology the signer vouches under; any other methodology gives its own name.
    pub role: String,
    pub signer: Signer,
    /// For a replication, whether the replay was `identical` or `forced` (it differed, and the
    /// signer vouched for it all the same); `null` otherwise.
    pub verdict: Option<String>,
    /// The methodology the signer vouched under, by name and hash.
    pub methodology: Methodology,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Signer {
    pub name: String,
    pub email: String,
    /// The full fingerprint of the signing key.
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct Methodology {
    pub name: String,
    pub sha256: String,
    /// `internal` when the record carries a text of that name, which is the one a check reads
    /// before any source; `null` when the text is to be read from the checker's sources. The node
    /// does not compare the hashes: `freeports-validate check-grants` does.
    #[schema(value_type = Option<String>, example = "internal")]
    pub origin: Option<String>,
    /// The sha256 of the text the record carries under that name, so that a text other than the
    /// engine's is visible; `null` when the record carries none.
    pub carried_sha256: Option<String>,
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
            requires: repo.and_then(|r| r.requires.clone()),
            validation_sha256: repo.and_then(|r| r.validation_sha256.clone()),
            modified: repo.map(|r| r.modified),
        }),
    };
    let metadata = &dataset.metadata;
    Traceability {
        recorded: run.is_some(),
        target_lists,
        market_values: dataset
            .additional_info
            .as_ref()
            .and_then(|a| a.market_values.as_ref())
            .map(|m| MarketValues {
                date: m.date.clone(),
                currency: m.currency.clone(),
            }),
        engine: run.map(|r| Engine {
            version: r.engine.version.clone(),
            versions: r.engine.versions.clone(),
            modified: r.engine.modified,
        }),
        formats_repo,
        input_db: InputDb {
            description: metadata.info.description.clone(),
            version: metadata.info.version.clone(),
            sha256: Fingerprints {
                companies: metadata.sha256.companies.clone(),
                lists: metadata.sha256.lists.clone(),
            },
            consistency: dataset.consistency.map(|c| match c {
                Consistency::Verified => "verified",
                Consistency::Declared => "declared",
            }),
        },
        outputs_verified: dataset.outputs_verified.clone(),
        generated_at: run.map(|r| r.generated_at.clone()),
        signatures: run.map(signatures).unwrap_or_default(),
        grants: dataset.grants.iter().map(|g| g.summary()).collect(),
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

/// The grants of `run.json` itself in the validation documents of the record, producers first.
fn signatures(run: &RunRecord) -> Vec<Signature> {
    let mut found: Vec<Signature> = run
        .validation
        .documents
        .values()
        .flat_map(|document| {
            document
                .data
                .iter()
                .filter(|vouched| vouched.files.iter().any(|f| f.path == RUN_FILE))
                .filter_map(|vouched| {
                    let page = document
                        .methodologies
                        .iter()
                        .find(|m| m.name == vouched.methodology)?;
                    let (role, verdict) = role_of(&page.name);
                    let carried = run.validation.carried(&page.name);
                    Some(Signature {
                        role,
                        signer: Signer {
                            name: document.who.name.clone(),
                            email: document.who.email.clone(),
                            key: document.who.pubkey_id.clone(),
                        },
                        verdict,
                        methodology: Methodology {
                            name: page.name.clone(),
                            sha256: page.sha256.clone(),
                            origin: carried.map(|_| "internal".to_owned()),
                            carried_sha256: carried.map(|c| c.sha256()),
                        },
                    })
                })
        })
        .collect();
    // Stable, so that documents of one role stay in the order of their keys.
    found.sort_by_key(|s| match s.role.as_str() {
        "production" => 0,
        "replication" => 1,
        _ => 2,
    });
    found
}

/// The role a methodology page gives its signer, and for a replication the replay's verdict: the
/// engine's pages are named `run production`, `run replication` and `run replication forced`.
fn role_of(methodology: &str) -> (String, Option<String>) {
    match methodology {
        "run production" => ("production".into(), None),
        "run replication" => ("replication".into(), Some("identical".into())),
        "run replication forced" => ("replication".into(), Some("forced".into())),
        other => (other.into(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{dataset, dataset_with, fixture, tiny_unrecorded};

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
            assert_eq!(
                t.engine,
                Some(Engine {
                    version: "0.0.0-fixture".into(),
                    versions: BTreeMap::from([("plugin".into(), "1.0".into())]),
                    modified: false
                })
            );
            assert_eq!(t.generated_at.as_deref(), Some("2026-01-31T10:00:00Z"));
            let repo = t.formats_repo.unwrap();
            assert_eq!(
                repo.url.as_deref(),
                Some("https://github.com/example/formats")
            );
            assert_eq!(repo.description.as_deref(), Some("tiny fixture formats"));
            assert_eq!(repo.version.as_deref(), Some("v0.1.0"));
            assert_eq!(
                repo.requires,
                Some(BTreeMap::from([("freeports.plugin".into(), "1.0".into())]))
            );
            assert_eq!(repo.modified, Some(false));
            assert_eq!(repo.validation_sha256.unwrap().len(), 64);
        }

        #[test]
        fn the_signatures_without_their_armour() {
            let t = of(&dataset("tiny"), None);
            let roles: Vec<_> = t.signatures.iter().map(|s| s.role.as_str()).collect();
            assert_eq!(roles, ["production", "replication"]);
            let replication = &t.signatures[1];
            assert_eq!(replication.signer.email, "replicator@example.org");
            assert_eq!(replication.signer.key.len(), 40);
            assert_eq!(replication.verdict.as_deref(), Some("identical"));
            assert_eq!(replication.methodology.name, "run replication");
            assert_eq!(replication.methodology.origin.as_deref(), Some("internal"));
            assert_eq!(t.signatures[0].verdict, None);
            let served = serde_json::to_value(&t).unwrap();
            assert!(served["signatures"][0].get("sign").is_none());
        }

        #[test]
        fn a_forced_replication_says_so() {
            let mut run = (*dataset("tiny").run.as_ref().unwrap()).clone();
            let document = run
                .validation
                .documents
                .get_mut("fixture_replicator")
                .unwrap();
            document.methodologies[0].name = "run replication forced".into();
            document.data[0].methodology = "run replication forced".into();
            let found = signatures(&run);
            assert_eq!(found[1].role, "replication");
            assert_eq!(found[1].verdict.as_deref(), Some("forced"));
        }

        fn sha256_of(text: &str) -> String {
            use sha2::{Digest, Sha256};
            format!("{:x}", Sha256::digest(text.as_bytes()))
        }

        #[test]
        fn the_carried_text_is_shown_by_the_hash_freeports_validate_gives_it() {
            let t = of(&dataset("tiny"), None);
            // The signers adopted the texts the record carries, hashed by freeports-validate.
            for signature in &t.signatures {
                assert_eq!(
                    signature.methodology.carried_sha256.as_deref(),
                    Some(signature.methodology.sha256.as_str()),
                    "{}",
                    signature.methodology.name
                );
            }
        }

        #[test]
        fn a_substituted_text_shows_its_own_hash() {
            let mut run = (*dataset("tiny").run.as_ref().unwrap()).clone();
            run.validation
                .methodologies
                .get_mut("run_production")
                .unwrap()
                .content = "Anything goes.\n".into();
            let found = signatures(&run);
            assert_eq!(
                found[0].methodology.carried_sha256,
                Some(sha256_of("Anything goes.\n"))
            );
            assert_ne!(
                found[0].methodology.carried_sha256.as_deref(),
                Some(found[0].methodology.sha256.as_str())
            );
        }

        #[test]
        fn a_text_the_record_does_not_carry_has_no_carried_hash() {
            let mut run = (*dataset("tiny").run.as_ref().unwrap()).clone();
            let document = run
                .validation
                .documents
                .get_mut("fixture_producer")
                .unwrap();
            document.methodologies[0].name = "audit".into();
            document.data[0].methodology = "audit".into();
            let audit = signatures(&run)
                .into_iter()
                .find(|s| s.role == "audit")
                .unwrap();
            assert_eq!(audit.methodology.origin, None);
            assert_eq!(audit.methodology.carried_sha256, None);
        }

        #[test]
        fn only_the_grants_of_run_json_are_signatures() {
            let mut run = (*dataset("tiny").run.as_ref().unwrap()).clone();
            let document = run
                .validation
                .documents
                .get_mut("fixture_producer")
                .unwrap();
            document.data[0].files[0].path = "other.csv".into();
            let found = signatures(&run);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].role, "replication");
        }

        #[test]
        fn another_methodology_is_its_own_role() {
            let mut run = (*dataset("tiny").run.as_ref().unwrap()).clone();
            let document = run
                .validation
                .documents
                .get_mut("fixture_producer")
                .unwrap();
            document.methodologies[0].name = "audit".into();
            document.data[0].methodology = "audit".into();
            let found = signatures(&run);
            let audit = found.last().unwrap();
            assert_eq!(audit.role, "audit");
            assert_eq!(
                audit.methodology.origin, None,
                "the record carries no `audit`"
            );
        }

        #[test]
        fn every_output_but_the_log_is_verified() {
            let t = of(&dataset("tiny"), None);
            assert_eq!(t.outputs_verified.len(), 9);
            assert!(
                t.outputs_verified
                    .contains(&"investments_add_infos.yaml".to_owned())
            );
            assert!(!t.outputs_verified.contains(&".log.csv".to_owned()));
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
            assert_eq!(t.input_db.consistency, Some("verified"));
        }

        #[test]
        fn the_setting_wins_over_the_recorded_url() {
            let t = of(&dataset("tiny"), Some("https://example.org/public"));
            let repo = t.formats_repo.unwrap();
            assert_eq!(repo.url.as_deref(), Some("https://example.org/public"));
            assert_eq!(repo.version.as_deref(), Some("v0.1.0"));
        }

        #[test]
        fn every_additional_file_in_catalogue_order_additional_json_first() {
            let t = of(&dataset("tiny"), None);
            let files: Vec<_> = t.additional_files.keys().map(String::as_str).collect();
            assert_eq!(files[0], "additional.json");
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
            let t = of(&tiny_unrecorded(None), None);
            assert!(!t.recorded);
            assert_eq!(t.market_values, None);
            assert_eq!(t.formats_repo, None);
            assert_eq!(t.engine, None);
            assert_eq!(t.generated_at, None);
            assert_eq!(t.input_db.consistency, None);
            assert!(t.outputs_verified.is_empty());
            assert!(t.signatures.is_empty());
            assert_eq!(t.input_db.version, "v1.0.0");
            assert_eq!(t.sources.additional, None);
        }

        #[test]
        fn every_list_is_a_target_and_every_file_absent() {
            let t = of(&tiny_unrecorded(None), None);
            let names: Vec<_> = t.target_lists.iter().map(|l| l.name.as_str()).collect();
            assert_eq!(names, ["L1", "L2", "L3"]);
            assert!(t.additional_files.values().all(|v| v == false));
            assert_eq!(t.additional_files["additional.json"], false);
        }

        #[test]
        fn the_setting_alone_names_the_repo() {
            let t = of(&tiny_unrecorded(None), Some("https://example.org/f"));
            assert_eq!(
                t.formats_repo,
                Some(FormatsRepo {
                    url: Some("https://example.org/f".into()),
                    description: None,
                    version: None,
                    requires: None,
                    validation_sha256: None,
                    modified: None
                })
            );
        }
    }
}
