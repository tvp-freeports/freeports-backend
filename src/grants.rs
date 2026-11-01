//! Grants: who vouches for which files of the parts behind the run, under which methodology
//! (`docs/api.md` § Grants, `docs/data-sources.md` § grants).
//!
//! The node does not establish any of it. Each `grants/<part>.json` of the additional source is
//! the output of `freeports-validate collect`, run by whoever deployed the node at that part's
//! root; its states and signatures are what that collect found, when `additional.json` says it
//! ran. What the node does establish is **which run they belong to**, the way it does for the
//! input database: a formats repository's grants are `verified` when the fingerprint of the files
//! they cover is the run's `validation_sha256`, `declared` when only the declared version is the
//! run's; anything else refuses to start.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use utoipa::ToSchema;

use crate::catalog::{RUN_FILE, RunRecord};

/// Where `run.json` holds its validation documents: its `validation`, in the part `documents`.
pub const DOCUMENTS_KEYS: [&str; 2] = ["validation", "documents"];

/// A part of a run that may carry grants.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    FormatsRepo,
    Engine,
    InputDb,
    /// The run record itself: the validation documents `run.json` carries.
    Output,
}

impl Part {
    pub const ALL: [Part; 4] = [Part::FormatsRepo, Part::Engine, Part::InputDb, Part::Output];

    pub fn name(self) -> &'static str {
        match self {
            Part::FormatsRepo => "formats_repo",
            Part::Engine => "engine",
            Part::InputDb => "input_db",
            Part::Output => "output",
        }
    }

    /// Where its grants are, in the additional source.
    pub fn file(self) -> String {
        format!("grants/{}.json", self.name())
    }

    pub fn parse(name: &str) -> Option<Part> {
        Part::ALL.into_iter().find(|p| p.name() == name)
    }

    fn words(self) -> &'static str {
        match self {
            Part::FormatsRepo => "formats repository",
            Part::Engine => "engine",
            Part::InputDb => "input database",
            Part::Output => "output",
        }
    }
}

impl fmt::Display for Part {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// `additional.json` `grants.<part>`: what the collect output does not say about itself.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration {
    /// The part's version the grants were collected at. The output has none: the record is what
    /// its grants are tied to.
    pub version: Option<String>,
    /// When `collect` ran (RFC 3339): the states and signatures are as of then.
    pub collected_at: String,
}

/// The output of `freeports-validate collect`, as far as the node serves it. Fields the node does
/// not serve (`repository`, `sources`: the deployer's paths) are ignored, and so are fields a
/// later CLI may add.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct Model {
    /// The general methodology every document states.
    pub general_methodology: Option<MethodologyPage>,
    pub contributors: Vec<Contributor>,
    pub methodologies: Vec<GrantMethodology>,
    pub grants: Vec<Grant>,
    pub coverage: GrantCoverage,
    /// `passing`, `failing` or `inconclusive`, as `collect` concluded.
    pub status: String,
}

/// A methodology page, by where it was read and the hash of its text.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct MethodologyPage {
    /// `resolved`, or why it is not.
    pub state: String,
    /// Where the text is published; `null` when it was read from the deployer's own files.
    pub uri: Option<String>,
    pub sha256: Option<String>,
    /// `network`, `cache` or `local`: where `collect` read it.
    pub origin: Option<String>,
}

/// Where a validation document lives: a file of the part, and — in a container — the keys inside.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct Location {
    pub file: String,
    /// The path inside the file, empty for a document that is a file of its own.
    #[serde(default)]
    pub keys: Vec<String>,
}

/// One validation document: one person's grants, signed with their key.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct Contributor {
    pub name: String,
    pub email: String,
    /// The full fingerprint of the key the document names.
    pub pubkey_id: String,
    /// The document, relative to the part's root; inside a container, `<file> › <key>`.
    pub document: String,
    pub location: Location,
    /// `valid` when the document has the protocol's shape, else `invalid`.
    pub schema: String,
    /// `valid`, `invalid` or `missing` — as the deployer's keyring found it.
    pub signature: String,
    /// What the deployer's keyring said of the signing key: `valid`, `expired`, `revoked`, `null`
    /// when it did not have it.
    #[serde(default)]
    pub signer_key: Option<String>,
    /// The fingerprint of the key that actually made the signature, when it could be told.
    #[serde(default)]
    pub signed_by: Option<String>,
    /// When the signature was made (RFC 3339), when it could be told.
    #[serde(default)]
    pub signed_at: Option<String>,
    /// `current`; `stale` when the document states another general methodology than the one read;
    /// `unknown` when that text could not be reached.
    pub version: String,
    /// Whether its grants count: a valid schema, a valid signature and a version not `stale`.
    pub counted: bool,
    /// The names of the methodologies it adopts.
    pub methodologies: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct GrantMethodology {
    pub name: String,
    pub state: String,
    /// Where the text is published, or where the part carries it
    /// (`run.json › methodologies › run_production`); `null` when it was read from the deployer's
    /// own files.
    pub uri: Option<String>,
    pub sha256: Option<String>,
    /// `internal` (a text the part carries itself, read before any source), `network`, `cache`
    /// or `local`: where `collect` read it.
    pub origin: Option<String>,
    /// The paths it declares, each with its author's gloss.
    #[serde(default)]
    pub patterns: Vec<Pattern>,
    /// Who adopted which version of the text.
    #[serde(default)]
    pub adoptions: Vec<Adoption>,
    /// Of the files its declared paths cover, how many are granted under it.
    #[serde(default)]
    pub coverage: Option<GrantCoverage>,
    /// The files its declared paths cover; `null` when it declares none.
    #[serde(default)]
    pub candidates: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct Pattern {
    pub pattern: String,
    #[serde(default)]
    pub prose: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct Adoption {
    pub contributor: String,
    pub document: String,
    /// The hash of the text the contributor adopted.
    pub sha256: Option<String>,
    /// `current`; `changed` when the published text is no longer the one adopted; `unknown` when
    /// it could not be read.
    pub state: String,
}

/// One grant: a contributor vouches for these bytes of a file, under a methodology.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct Grant {
    /// The file, relative to the part's root.
    pub path: String,
    /// The hash of the file as granted.
    pub sha256: String,
    pub methodology: String,
    pub contributor: String,
    pub document: String,
    /// `current` (holds), `changed` (the file is no longer the granted bytes), `missing`.
    pub state: String,
    /// Whether the file is among the paths the methodology declares; `null` when that could not
    /// be looked at.
    pub in_scope: Option<bool>,
    /// `holds`, `fails` or `unknown`: whether the grant stands, as `collect` concluded.
    pub verdict: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, ToSchema)]
pub struct GrantCoverage {
    pub candidates: u64,
    /// How many of them have a grant that holds.
    pub granted: u64,
}

/// What a summary counts of the model, so that it can be read without the model.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct GrantTotals {
    pub contributors: u64,
    pub methodologies: u64,
    pub grants: u64,
    pub files: u64,
}

/// How far a part's grants are known to be the ones of the version the run used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// The files they cover hash to the run's `validation_sha256`.
    Verified,
    /// Only the declared version is the run's.
    Declared,
}

impl Binding {
    pub fn name(self) -> &'static str {
        match self {
            Binding::Verified => "verified",
            Binding::Declared => "declared",
        }
    }
}

/// A part's grants as loaded.
#[derive(Debug, Clone, PartialEq)]
pub struct Grants {
    pub part: Part,
    pub declaration: Declaration,
    pub model: Model,
    /// `None` when there is no run to tie them to.
    pub binding: Option<Binding>,
}

/// Parses a collect output, dropping what the node does not serve: every URI that is not
/// published over HTTP is one of the deployer's paths.
pub fn parse(bytes: &[u8]) -> Result<Model, String> {
    let mut model: Model = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let published = |uri: &mut Option<String>| {
        if !uri
            .as_deref()
            .is_some_and(|u| u.starts_with("https://") || u.starts_with("http://"))
        {
            *uri = None;
        }
    };
    if let Some(page) = &mut model.general_methodology {
        published(&mut page.uri);
    }
    for methodology in &mut model.methodologies {
        // A text the part carries is named by its place in the part, which is no deployer's path.
        if methodology.origin.as_deref() != Some("internal") {
            published(&mut methodology.uri);
        }
    }
    Ok(model)
}

/// The fingerprint of the files the grants cover, with the recipe of `validation_sha256`
/// (`"<hash>  <path>"` lines in byte order of path, hashed): every granted file that exists, by
/// the hash its grants recorded. `None` when a file changed since it was granted — its current
/// bytes are not in the model — or two grants recorded different bytes for one file.
pub fn granted_fingerprint(model: &Model) -> Option<String> {
    let mut files: BTreeMap<&str, &str> = BTreeMap::new();
    for grant in &model.grants {
        match grant.state.as_str() {
            "missing" => continue,
            "current" => {}
            _ => return None,
        }
        if let Some(seen) = files.insert(&grant.path, &grant.sha256)
            && seen != grant.sha256
        {
            return None;
        }
    }
    // A `BTreeMap<&str, _>` orders by bytes, as `LC_ALL=C sort` does.
    let listing: String = files
        .iter()
        .map(|(path, hash)| format!("{hash}  {path}\n"))
        .collect();
    Some(format!("{:x}", Sha256::digest(listing.as_bytes())))
}

/// What the run recorded of a part: its version, whether its files were the version's, and — for
/// a formats repository — the fingerprint its granted files declare.
struct Recorded<'a> {
    version: Option<&'a str>,
    modified: bool,
    validation_sha256: Option<&'a str>,
}

fn recorded(run: &RunRecord, part: Part) -> Option<Recorded<'_>> {
    match part {
        // The record is not a part it records; its grants are tied by `bind_output`.
        Part::Output => None,
        Part::Engine => Some(Recorded {
            version: Some(&run.engine.version),
            modified: run.engine.modified,
            validation_sha256: None,
        }),
        Part::FormatsRepo | Part::InputDb => {
            let component = if part == Part::FormatsRepo {
                run.formats_repo.as_ref()
            } else {
                run.input_db.as_ref()
            }?;
            Some(Recorded {
                version: component.version.as_deref(),
                modified: component.modified,
                validation_sha256: component
                    .validation_sha256
                    .as_deref()
                    .filter(|_| part == Part::FormatsRepo),
            })
        }
    }
}

/// Ties a part's grants to the run, or says why they cannot be served as the run's.
pub fn bind(
    part: Part,
    declaration: &Declaration,
    model: &Model,
    run: Option<&RunRecord>,
    warnings: &mut Vec<String>,
) -> Result<Option<Binding>, String> {
    let file = part.file();
    if part == Part::Output {
        if declaration.version.is_some() {
            return Err(format!(
                "`additional.json` gives a `version` for `{file}`, but the output has none: the \
                 grants are those of the `run.json` served"
            ));
        }
        return bind_output(model, run).map(Some);
    }
    let Some(version) = declaration.version.as_deref() else {
        return Err(format!(
            "`additional.json` does not say which version of the {} `{file}` was collected at: \
             add `\"version\"` to its description",
            part.words()
        ));
    };
    let Some(run) = run else {
        warnings.push(format!(
            "`{file}` is served, but without `run.json` nothing ties those grants to the data: \
             they are the {}'s at version {}, as the deployer declares",
            part.words(),
            version
        ));
        return Ok(None);
    };
    let Some(recorded) = recorded(run, part) else {
        warnings.push(format!(
            "`{file}` is served, but `run.json` does not record the {}, so those grants cannot \
             be tied to the run",
            part.words()
        ));
        return Ok(None);
    };
    if recorded.version != Some(version) {
        return Err(format!(
            "`additional.json` declares `{file}` collected at {} version {}, but the run used \
             version {}: collect the grants again at the run's version",
            part.words(),
            version,
            recorded.version.unwrap_or("unknown")
        ));
    }
    let rebuilt = granted_fingerprint(model);
    if let (Some(rebuilt), Some(expected)) = (&rebuilt, recorded.validation_sha256) {
        if rebuilt == expected {
            return Ok(Some(Binding::Verified));
        }
        return Err(format!(
            "the grants of `{file}` cover files whose fingerprint is {rebuilt}, but the {} \
             version {} the run used declares {expected} (`validation_sha256`): they are not \
             that version's grants",
            part.words(),
            version
        ));
    }
    if recorded.modified {
        return Err(format!(
            "`{file}` holds the grants of {} version {}, but the run used a modified tree, \
             whose files are not that version's: no version's grants describe it",
            part.words(),
            version
        ));
    }
    let why = if part != Part::FormatsRepo {
        format!(
            "nothing in `run.json` fingerprints the {}'s granted files",
            part.words()
        )
    } else if recorded.validation_sha256.is_none() {
        "`run.json` records no `validation_sha256`".to_owned()
    } else {
        "some granted files had changed when they were collected, so their fingerprint cannot be \
         rebuilt"
            .to_owned()
    };
    warnings.push(format!(
        "the grants of `{file}` are taken as the run's on their declared version ({}), not \
         verified: {why}",
        version
    ));
    Ok(Some(Binding::Declared))
}

/// The output's grants are those of the validation documents `run.json` carries, which the deployer
/// collected with `freeports-validate --repo run.json collect`. The node cannot rebuild the hash
/// they cover (the record without its documents), so it ties them to the record it serves by what
/// both state: the same documents, each vouching for the same hash of `run.json` under the same
/// methodologies. Collected from another record, or from this one before a document was added or
/// changed, they are refused.
fn bind_output(model: &Model, run: Option<&RunRecord>) -> Result<Binding, String> {
    let file = Part::Output.file();
    let Some(run) = run else {
        return Err(format!(
            "`{file}` is served, but the output has no `run.json`, whose documents those grants are"
        ));
    };
    let mut collected: BTreeMap<&str, BTreeSet<(&str, &str)>> = BTreeMap::new();
    for contributor in &model.contributors {
        let [validation, documents, key] = contributor.location.keys.as_slice() else {
            return Err(format!(
                "`{file}` has the document `{}`, which is not one of the documents of `run.json`",
                contributor.document
            ));
        };
        if contributor.location.file != RUN_FILE || [validation, documents] != DOCUMENTS_KEYS {
            return Err(format!(
                "`{file}` has the document `{}`, which is not one of the documents of `run.json`",
                contributor.document
            ));
        }
        let grants = model
            .grants
            .iter()
            .filter(|g| g.document == contributor.document && g.path == RUN_FILE)
            .map(|g| (g.methodology.as_str(), g.sha256.as_str()))
            .collect();
        collected.insert(key, grants);
    }
    let carried: BTreeMap<&str, BTreeSet<(&str, &str)>> = run
        .validation
        .documents
        .iter()
        .map(|(key, document)| {
            let grants = document
                .data
                .iter()
                .flat_map(|vouched| {
                    vouched
                        .files
                        .iter()
                        .filter(|f| f.path == RUN_FILE)
                        .map(|f| (vouched.methodology.as_str(), f.sha256.as_str()))
                })
                .collect();
            (key.as_str(), grants)
        })
        .collect();
    if collected == carried {
        return Ok(Binding::Verified);
    }
    let documents = |m: &BTreeMap<&str, BTreeSet<(&str, &str)>>| {
        m.keys().copied().collect::<Vec<_>>().join(", ")
    };
    Err(format!(
        "the grants of `{file}` are not those of the `run.json` served: it carries the documents \
         [{}] and they were collected for [{}], or with other grants: collect them again from \
         the record served (`freeports-validate --repo run.json collect`)",
        documents(&carried),
        documents(&collected)
    ))
}

/// What `/traceability` and `/grants` say of a part's grants.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct GrantsSummary {
    #[schema(value_type = String, example = "formats_repo")]
    pub part: Part,
    /// The part's version they were collected at, as `additional.json` declares; `null` for the
    /// output, which has none.
    pub version: Option<String>,
    /// When they were collected: the states and signatures are as of then.
    pub collected_at: String,
    /// `verified` when the files they cover hash to the run's `validation_sha256` (for the output:
    /// when they are the documents and grants `run.json` carries); `declared` when only the
    /// declared version is the run's; `null` when no run records the part.
    #[schema(value_type = Option<String>, example = "verified")]
    pub consistency: Option<&'static str>,
    /// `passing` or `failing`, as `collect` concluded.
    pub status: String,
    pub totals: GrantTotals,
    pub coverage: GrantCoverage,
    /// Every contributor, in the order of the documents.
    pub contributors: Vec<String>,
    /// Every methodology adopted.
    pub methodologies: Vec<String>,
    /// How many grants did not hold when collected (`changed` or `missing`).
    pub not_holding: u64,
}

/// `/grants/{part}`: the summary and the whole model.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct GrantsView {
    pub summary: GrantsSummary,
    pub general_methodology: Option<MethodologyPage>,
    pub contributors: Vec<Contributor>,
    pub methodologies: Vec<GrantMethodology>,
    pub grants: Vec<Grant>,
}

/// `/grants`: one summary per part served.
#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct GrantsIndex {
    pub data: Vec<GrantsSummary>,
}

impl Grants {
    pub fn summary(&self) -> GrantsSummary {
        let mut methodologies = BTreeSet::new();
        for contributor in &self.model.contributors {
            methodologies.extend(contributor.methodologies.iter().cloned());
        }
        methodologies.extend(self.model.methodologies.iter().map(|m| m.name.clone()));
        GrantsSummary {
            part: self.part,
            version: self.declaration.version.clone(),
            collected_at: self.declaration.collected_at.clone(),
            consistency: self.binding.map(Binding::name),
            status: self.model.status.clone(),
            totals: GrantTotals {
                contributors: self.model.contributors.len() as u64,
                methodologies: self.model.methodologies.len() as u64,
                grants: self.model.grants.len() as u64,
                files: self
                    .model
                    .grants
                    .iter()
                    .map(|g| g.path.as_str())
                    .collect::<BTreeSet<_>>()
                    .len() as u64,
            },
            coverage: self.model.coverage.clone(),
            contributors: self
                .model
                .contributors
                .iter()
                .map(|c| c.name.clone())
                .collect(),
            methodologies: methodologies.into_iter().collect(),
            not_holding: self
                .model
                .grants
                .iter()
                .filter(|g| g.state != "current")
                .count() as u64,
        }
    }

    pub fn view(&self) -> GrantsView {
        GrantsView {
            summary: self.summary(),
            general_methodology: self.model.general_methodology.clone(),
            contributors: self.model.contributors.clone(),
            methodologies: self.model.methodologies.clone(),
            grants: self.model.grants.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::fixture;

    fn model(fixture_name: &str) -> Model {
        let path = fixture(fixture_name).join("additional/grants/formats_repo.json");
        parse(&std::fs::read(path).unwrap()).unwrap()
    }

    fn run(fixture_name: &str) -> RunRecord {
        let path = fixture(fixture_name).join("output/run.json");
        crate::catalog::parse_run_record(&std::fs::read(path).unwrap())
            .unwrap()
            .0
    }

    fn declared(version: &str) -> Declaration {
        Declaration {
            version: Some(version.into()),
            collected_at: "2026-10-20T07:04:00Z".into(),
        }
    }

    fn output_model() -> Model {
        let path = fixture("tiny").join("additional/grants/output.json");
        parse(&std::fs::read(path).unwrap()).unwrap()
    }

    mod parsing {
        use super::*;

        #[test]
        fn the_deployers_paths_are_not_kept() {
            let m = model("tiny");
            assert_eq!(m.general_methodology.unwrap().uri, None);
            assert!(m.methodologies.iter().all(|m| m.uri.is_none()));
            let served = serde_json::to_string(&model("tiny")).unwrap();
            assert!(!served.contains("/home/"), "a local path is served");
        }

        #[test]
        fn published_pages_keep_their_uri() {
            let m = model("real");
            assert!(
                m.methodologies[0]
                    .uri
                    .as_deref()
                    .unwrap()
                    .starts_with("https://")
            );
        }

        #[test]
        fn the_origin_the_location_and_the_signature_time_are_read() {
            let m = output_model();
            let production = &m.methodologies[0];
            assert_eq!(production.name, "run production");
            assert_eq!(production.origin.as_deref(), Some("internal"));
            assert_eq!(
                production.uri.as_deref(),
                Some("run.json › methodologies › run_production")
            );
            assert_eq!(
                m.contributors[0].location.keys,
                ["validation", "documents", "fixture_producer"]
            );
            assert!(m.contributors[0].signed_at.is_some());
        }

        #[test]
        fn a_grant_says_whether_it_holds() {
            let m = model("tiny");
            assert!(m.grants.iter().any(|g| g.verdict == "holds"));
            assert!(m.grants.iter().any(|g| g.verdict == "fails"));
        }

        #[test]
        fn a_summary_counts_the_model() {
            let m = output_model();
            let grants = Grants {
                part: Part::Output,
                declaration: Declaration {
                    version: None,
                    collected_at: "2026-10-20T07:04:00Z".into(),
                },
                model: m,
                binding: None,
            };
            let totals = grants.summary().totals;
            assert_eq!(
                (
                    totals.contributors,
                    totals.methodologies,
                    totals.grants,
                    totals.files
                ),
                (2, 3, 2, 1)
            );
        }

        #[test]
        fn a_model_without_candidates_or_signer_key_is_read() {
            let path = fixture("real").join("additional/grants/formats_repo.json");
            let mut value: serde_json::Value =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            value["methodologies"][0]
                .as_object_mut()
                .unwrap()
                .remove("candidates");
            value["contributors"][0]
                .as_object_mut()
                .unwrap()
                .remove("signer_key");
            let m = parse(&serde_json::to_vec(&value).unwrap()).unwrap();
            assert_eq!(m.methodologies[0].candidates, None);
            assert_eq!(m.contributors[0].signer_key, None);
        }

        #[test]
        fn unknown_fields_are_ignored_and_missing_ones_refused() {
            let text = r#"{"contributors": [], "methodologies": [], "grants": [], "status": "passing",
                "coverage": {"candidates": 0, "granted": 0},
                "general_methodology": null, "later": 1}"#;
            assert!(parse(text.as_bytes()).is_ok());
            assert!(parse(br#"{"contributors": []}"#).is_err());
        }
    }

    mod fingerprint {
        use super::*;

        #[test]
        fn the_real_formats_repository_gives_its_declared_validation_sha256() {
            // The value of `analysis_finance_reports_formats/package.yaml` `info.validation_sha256`
            // when its model was collected.
            assert_eq!(
                granted_fingerprint(&model("real")).as_deref(),
                Some("2f1543dd5c86b7806daed51e61a3b310960819d2b94bf8e4d16b8b3495d7f762")
            );
        }

        #[test]
        fn a_changed_file_cannot_be_fingerprinted() {
            assert_eq!(granted_fingerprint(&model("tiny")), None);
        }

        #[test]
        fn missing_files_are_left_out_and_a_file_granted_twice_counts_once() {
            let mut m = model("tiny");
            m.grants.retain(|g| g.state != "changed");
            let once = granted_fingerprint(&m).unwrap();
            m.grants.retain(|g| g.state != "missing");
            m.grants.dedup_by(|a, b| a.path == b.path);
            assert_eq!(granted_fingerprint(&m).unwrap(), once);
        }

        #[test]
        fn two_hashes_for_one_file_cannot_be_fingerprinted() {
            let mut m = model("real");
            let mut twin = m.grants[0].clone();
            twin.sha256 = "0".repeat(64);
            m.grants.push(twin);
            assert_eq!(granted_fingerprint(&m), None);
        }
    }

    mod binding {
        use super::*;

        fn bind_real(
            edit: impl FnOnce(&mut RunRecord),
        ) -> (Result<Option<Binding>, String>, Vec<String>) {
            let mut r = run("real");
            edit(&mut r);
            let mut warnings = Vec::new();
            let result = bind(
                Part::FormatsRepo,
                &declared("v0.1.0"),
                &model("real"),
                Some(&r),
                &mut warnings,
            );
            (result, warnings)
        }

        #[test]
        fn verified_by_the_fingerprint() {
            let (result, warnings) = bind_real(|_| {});
            assert_eq!(result, Ok(Some(Binding::Verified)));
            assert!(warnings.is_empty());
        }

        #[test]
        fn verified_even_from_a_modified_tree() {
            let (result, _) = bind_real(|r| r.formats_repo.as_mut().unwrap().modified = true);
            assert_eq!(result, Ok(Some(Binding::Verified)));
        }

        #[test]
        fn another_fingerprint_refuses() {
            let (result, _) = bind_real(|r| {
                r.formats_repo.as_mut().unwrap().validation_sha256 = Some("1".repeat(64))
            });
            let message = result.unwrap_err();
            assert!(
                message.contains("2f1543dd") && message.contains(&"1".repeat(64)),
                "{message}"
            );
        }

        #[test]
        fn another_version_refuses() {
            let (result, _) =
                bind_real(|r| r.formats_repo.as_mut().unwrap().version = Some("v0.2.0".into()));
            let message = result.unwrap_err();
            assert!(
                message.contains("v0.1.0") && message.contains("v0.2.0"),
                "{message}"
            );
        }

        #[test]
        fn declared_when_the_run_records_no_fingerprint() {
            let (result, warnings) =
                bind_real(|r| r.formats_repo.as_mut().unwrap().validation_sha256 = None);
            assert_eq!(result, Ok(Some(Binding::Declared)));
            assert!(
                warnings[0].contains("no `validation_sha256`"),
                "{warnings:?}"
            );
        }

        #[test]
        fn declared_when_a_granted_file_had_changed() {
            let mut warnings = Vec::new();
            let result = bind(
                Part::FormatsRepo,
                &declared("v0.1.0"),
                &model("tiny"),
                Some(&run("tiny")),
                &mut warnings,
            );
            assert_eq!(result, Ok(Some(Binding::Declared)));
            assert!(warnings[0].contains("had changed"), "{warnings:?}");
        }

        #[test]
        fn a_modified_tree_without_fingerprint_refuses() {
            let mut r = run("tiny");
            r.formats_repo.as_mut().unwrap().modified = true;
            let result = bind(
                Part::FormatsRepo,
                &declared("v0.1.0"),
                &model("tiny"),
                Some(&r),
                &mut Vec::new(),
            );
            assert!(result.unwrap_err().contains("modified"));
        }

        #[test]
        fn the_engine_by_its_version() {
            let mut warnings = Vec::new();
            let result = bind(
                Part::Engine,
                &declared("0.0.0-fixture"),
                &model("real"),
                Some(&run("real")),
                &mut warnings,
            );
            assert_eq!(result, Ok(Some(Binding::Declared)));
            assert!(warnings[0].contains("engine"), "{warnings:?}");
            let wrong = bind(
                Part::Engine,
                &declared("0.2.0"),
                &model("real"),
                Some(&run("real")),
                &mut Vec::new(),
            );
            assert!(wrong.is_err());
        }

        #[test]
        fn without_a_run_nothing_ties_them() {
            let mut warnings = Vec::new();
            let result = bind(
                Part::FormatsRepo,
                &declared("v0.1.0"),
                &model("real"),
                None,
                &mut warnings,
            );
            assert_eq!(result, Ok(None));
            assert!(warnings[0].contains("without `run.json`"), "{warnings:?}");
        }
    }

    mod binding_of_the_output {
        use super::*;

        fn no_version() -> Declaration {
            Declaration {
                version: None,
                collected_at: "2026-10-26T15:10:00Z".into(),
            }
        }

        fn bind_output(
            model: &Model,
            edit: impl FnOnce(&mut RunRecord),
        ) -> Result<Option<Binding>, String> {
            let mut r = run("tiny");
            edit(&mut r);
            bind(
                Part::Output,
                &no_version(),
                model,
                Some(&r),
                &mut Vec::new(),
            )
        }

        #[test]
        fn verified_by_the_documents_the_record_carries() {
            assert_eq!(
                bind_output(&output_model(), |_| {}),
                Ok(Some(Binding::Verified))
            );
        }

        #[test]
        fn a_document_added_to_the_record_since_refuses() {
            let model = output_model();
            let mut other = run("tiny");
            let document = other.validation.documents["fixture_producer"].clone();
            other
                .validation
                .documents
                .insert("late_comer".into(), document);
            let message = bind(
                Part::Output,
                &no_version(),
                &model,
                Some(&other),
                &mut Vec::new(),
            )
            .unwrap_err();
            assert!(message.contains("late_comer"), "{message}");
        }

        #[test]
        fn a_grant_of_another_hash_refuses() {
            let result = bind_output(&output_model(), |r| {
                let document = r.validation.documents.get_mut("fixture_producer").unwrap();
                document.data[0].files[0].sha256 = "0".repeat(64);
            });
            assert!(result.unwrap_err().contains("not those of the `run.json`"));
        }

        #[test]
        fn a_document_that_is_not_inside_run_json_refuses() {
            let mut model = output_model();
            model.contributors[0].location = Location {
                file: "validation/x.yaml".into(),
                keys: vec![],
            };
            let result = bind_output(&model, |_| {});
            assert!(result.unwrap_err().contains("not one of the documents"));
        }

        #[test]
        fn a_document_beside_the_documents_of_run_json_refuses() {
            let mut model = output_model();
            model.contributors[0].location.keys =
                vec!["validation".into(), "fixture_producer".into()];
            let result = bind_output(&model, |_| {});
            assert!(result.unwrap_err().contains("not one of the documents"));
        }

        #[test]
        fn a_version_is_refused_since_the_output_has_none() {
            let result = bind(
                Part::Output,
                &declared("v1"),
                &output_model(),
                Some(&run("tiny")),
                &mut Vec::new(),
            );
            assert!(result.unwrap_err().contains("has none"));
        }

        #[test]
        fn without_a_record_there_is_nothing_to_be_the_grants_of() {
            let result = bind(
                Part::Output,
                &no_version(),
                &output_model(),
                None,
                &mut Vec::new(),
            );
            assert!(result.unwrap_err().contains("no `run.json`"));
        }

        #[test]
        fn another_part_needs_its_version() {
            let result = bind(
                Part::FormatsRepo,
                &no_version(),
                &model("real"),
                Some(&run("real")),
                &mut Vec::new(),
            );
            assert!(result.unwrap_err().contains("which version"));
        }
    }

    mod summary {
        use super::*;

        #[test]
        fn counts_what_did_not_hold() {
            let grants = Grants {
                part: Part::FormatsRepo,
                declaration: declared("v0.1.0"),
                model: model("tiny"),
                binding: Some(Binding::Declared),
            };
            let s = grants.summary();
            assert_eq!(s.not_holding, 2);
            assert_eq!(s.consistency, Some("declared"));
            assert_eq!(s.contributors.len(), 8);
            assert_eq!(
                s.methodologies,
                [
                    "agreement and good faith",
                    "basic check",
                    "golden standard",
                    "remote review"
                ]
            );
        }
    }
}
