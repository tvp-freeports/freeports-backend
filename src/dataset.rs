//! Everything a node serves, read once at startup, with the checks that decide whether it may be
//! served at all (`docs/data-sources.md`).
//!
//! Two kinds of finding: an **error** stops the node, because what it would serve is wrong or
//! ambiguous (a header that is not the engine's, an input database or an output file other than
//! the run's, two adjusted values for one holding); a **warning** says what is missing or ignored,
//! and the node serves the rest. Every warning ends up in the log and in `/traceability`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use polars::prelude::*;
use sha2::{Digest, Sha256};

use crate::catalog::{
    self, ADD_INFOS_FILE, ADDITIONAL_FILE, AdditionalInfo, CatalogError, Class, METADATA_FILE,
    Metadata, REPLAY_FILE, RUN_FILE, RunRecord, TABLES,
};
use crate::config::Sources;
use crate::grants::{self, Grants, Part};
use crate::source::{FetchError, Source};

/// A table as read, with where it was read from.
#[derive(Debug, Clone)]
pub struct LoadedTable {
    /// Columns named as in the file; what the model reads.
    pub frame: DataFrame,
    /// The same columns named as under `/data` (`catalog::api_name`).
    pub api: DataFrame,
    pub location: String,
}

impl LoadedTable {
    fn new(frame: DataFrame, location: String) -> Result<Self, CatalogError> {
        let api = catalog::api_frame(&frame, &location)?;
        Ok(Self {
            frame,
            api,
            location,
        })
    }
}

/// A document (`metadata.yaml`, `run.json`, `additional.json`) as served, with where it was read
/// from.
#[derive(Debug, Clone)]
pub struct Document {
    pub value: serde_json::Value,
    pub location: String,
}

/// A file served byte for byte (`replay.json`), with where it was read from.
#[derive(Debug, Clone)]
pub struct Verbatim {
    pub bytes: Vec<u8>,
    pub location: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceNames {
    pub output: String,
    pub input_db: String,
    pub additional: Option<String>,
}

/// How far the input database served is known to be the one the run used. A node whose input
/// database is known to differ refuses to start, so there is no third value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consistency {
    /// Its files hash to the fingerprints the run computed.
    Verified,
    /// Its `metadata.yaml` declares the run's version and fingerprints, but its files hash
    /// otherwise.
    Declared,
}

#[derive(Debug)]
pub struct Dataset {
    pub tables: BTreeMap<(Class, &'static str), LoadedTable>,
    pub metadata: Metadata,
    pub metadata_document: Document,
    pub run: Option<RunRecord>,
    pub run_document: Option<Document>,
    /// The report of a replay of the run, which a forced replication grants beside the record.
    pub replay_document: Option<Verbatim>,
    pub additional_info: Option<AdditionalInfo>,
    pub additional_document: Option<Document>,
    /// The run's target lists, or every list of the input database when the run is not recorded.
    pub target_lists: Vec<String>,
    /// `None` when the run is not recorded or does not record its input database.
    pub consistency: Option<Consistency>,
    /// The output files found identical to the ones the run recorded, by name.
    pub outputs_verified: Vec<String>,
    /// Every additional file, in catalogue order, and whether it was found.
    pub additional_files: Vec<(&'static str, bool)>,
    /// The grants of the parts behind the run that the additional source holds, in `Part` order.
    pub grants: Vec<Grants>,
    pub sources: SourceNames,
    pub warnings: Vec<String>,
}

impl Dataset {
    pub fn table(&self, class: Class, name: &str) -> Option<&DataFrame> {
        self.tables
            .iter()
            .find(|((c, n), _)| *c == class && *n == name)
            .map(|(_, t)| &t.frame)
    }

    /// The table with its columns named as under `/data`.
    pub fn api_table(&self, class: Class, name: &str) -> Option<&DataFrame> {
        self.tables
            .iter()
            .find(|((c, n), _)| *c == class && *n == name)
            .map(|(_, t)| &t.api)
    }

    pub fn has_additional(&self, file: &str) -> bool {
        self.additional_files
            .iter()
            .any(|(name, present)| *name == file && *present)
    }
}

/// What `/data` queries: the tables with their columns named as under `/data`.
impl crate::query::Tables for Dataset {
    fn table(&self, class: Class, name: &str) -> Option<&DataFrame> {
        self.api_table(class, name)
    }

    fn names(&self, class: Class) -> Vec<&str> {
        self.tables
            .keys()
            .filter(|(c, _)| *c == class)
            .map(|(_, n)| *n)
            .collect()
    }
}

#[derive(Debug)]
pub enum LoadError {
    Fetch(FetchError),
    /// A required file that the source does not have.
    Missing {
        class: Class,
        location: String,
    },
    Catalog(CatalogError),
    /// A YAML or JSON document that does not parse or has the wrong shape.
    Document {
        location: String,
        reason: String,
    },
    /// Data that loads but cannot be served as it is.
    Inconsistent(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fetch(e) => write!(f, "{e}"),
            Self::Missing { class, location } => {
                write!(
                    f,
                    "the {class} source has no `{location}`, which is required"
                )
            }
            Self::Catalog(e) => write!(f, "{e}"),
            Self::Document { location, reason } => write!(f, "cannot read `{location}`: {reason}"),
            Self::Inconsistent(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<FetchError> for LoadError {
    fn from(e: FetchError) -> Self {
        Self::Fetch(e)
    }
}

impl From<CatalogError> for LoadError {
    fn from(e: CatalogError) -> Self {
        Self::Catalog(e)
    }
}

pub async fn load(sources: &Sources) -> Result<Dataset, LoadError> {
    let output = Source::new(sources.output.clone());
    let input_db = Source::new(sources.input_db.clone());
    let additional = sources.additional.clone().map(Source::new);
    output.check()?;
    input_db.check()?;
    if let Some(additional) = &additional {
        additional.check()?;
    }

    let mut warnings = Vec::new();
    let mut tables = BTreeMap::new();
    let mut additional_files = Vec::new();
    // The sha256 of every file of the output and the input database, to check them against the
    // run record.
    let mut hashes = Hashes::new();

    for spec in TABLES {
        let source = match spec.class {
            Class::Output => &output,
            Class::InputDb => &input_db,
            Class::Additional => match &additional {
                Some(source) => source,
                None => {
                    additional_files.push((spec.file, false));
                    continue;
                }
            },
        };
        let location = source.locate(spec.file);
        let found = source.fetch(spec.file).await?;
        if spec.class == Class::Additional {
            additional_files.push((spec.file, found.is_some()));
        }
        match (found, spec.when_absent) {
            (Some(bytes), _) => {
                if spec.class != Class::Additional {
                    hashes.insert((spec.class, spec.file), sha256(&bytes));
                }
                let frame = catalog::read_table(spec, &bytes, &location)?;
                tables.insert((spec.class, spec.name), LoadedTable::new(frame, location)?);
            }
            (None, None) => {
                return Err(LoadError::Missing {
                    class: spec.class,
                    location,
                });
            }
            (None, Some(effect)) => warnings.push(format!(
                "`{}` is not in the {} source: {effect}",
                spec.file, spec.class
            )),
        }
    }
    if additional.is_none() {
        warnings.push(
            "no additional source is configured: no market values, report dates, fund groups, \
             banking groups or adjusted amounts are available"
                .into(),
        );
    }

    // investments_add_infos.yaml — required, served as a table.
    let location = output.locate(ADD_INFOS_FILE);
    let bytes = required(&output, ADD_INFOS_FILE, Class::Output).await?;
    hashes.insert((Class::Output, ADD_INFOS_FILE), sha256(&bytes));
    let infos = catalog::parse_add_infos(&bytes).map_err(|reason| LoadError::Document {
        location: location.clone(),
        reason,
    })?;
    tables.insert(
        (Class::Output, "investments_add_infos"),
        LoadedTable::new(catalog::add_infos_frame(&infos), location)?,
    );

    // metadata.yaml — required.
    let location = input_db.locate(METADATA_FILE);
    let bytes = required(&input_db, METADATA_FILE, Class::InputDb).await?;
    let (metadata, value) =
        catalog::parse_metadata(&bytes).map_err(|reason| LoadError::Document {
            location: location.clone(),
            reason,
        })?;
    let metadata_document = Document { value, location };

    // run.json — optional: the engine writes it beside the outputs when `record` is on.
    let (run, run_document) =
        match optional_document(&output, RUN_FILE, catalog::parse_run_record).await? {
            Some((run, document)) => (Some(run), Some(document)),
            None => (None, None),
        };

    // replay.json — optional: whoever replayed the run copies it beside the record.
    let location = output.locate(REPLAY_FILE);
    let replay_document = match output.fetch(REPLAY_FILE).await? {
        Some(bytes) => {
            catalog::check_replay(&bytes).map_err(|reason| LoadError::Document {
                location: location.clone(),
                reason,
            })?;
            Some(Verbatim { bytes, location })
        }
        None => None,
    };
    if replay_document.is_none() && run.as_ref().is_some_and(grants_the_replay) {
        warnings.push(format!(
            "a validation document of `{RUN_FILE}` grants `{REPLAY_FILE}`, which is not in the \
             output source: whoever downloads the record cannot check that grant"
        ));
    }

    // additional.json — optional.
    let (additional_info, additional_document) = match &additional {
        Some(source) => {
            match optional_document(source, ADDITIONAL_FILE, catalog::parse_additional_info).await?
            {
                Some((info, document)) => (Some(info), Some(document)),
                None => (None, None),
            }
        }
        None => (None, None),
    };
    additional_files.insert(0, (ADDITIONAL_FILE, additional_info.is_some()));

    // grants/<part>.json — optional, each described in additional.json.
    let grants = match &additional {
        Some(source) => load_grants(source, additional_info.as_ref()).await?,
        None => Vec::new(),
    };

    let mut dataset = Dataset {
        tables,
        metadata,
        metadata_document,
        run,
        run_document,
        replay_document,
        additional_info,
        additional_document,
        target_lists: Vec::new(),
        consistency: None,
        outputs_verified: Vec::new(),
        additional_files,
        grants,
        sources: SourceNames {
            output: output.location().to_string(),
            input_db: input_db.location().to_string(),
            additional: additional.as_ref().map(|s| s.location().to_string()),
        },
        warnings,
    };
    check(&mut dataset, &hashes)?;
    Ok(dataset)
}

/// Whether a validation document of the record grants the replay's report, as a forced
/// replication does.
fn grants_the_replay(run: &RunRecord) -> bool {
    run.validation
        .documents
        .values()
        .flat_map(|d| &d.data)
        .flat_map(|vouched| &vouched.files)
        .any(|f| f.path == REPLAY_FILE)
}

type Hashes = BTreeMap<(Class, &'static str), String>;

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// The fingerprint of the input database's files under `group/`, with the recipe of
/// `metadata.yaml` (`printf '%s\n' <paths> | LC_ALL=C sort | xargs sha256sum | sha256sum`): one
/// `"<hash>  <path>"` line per file, paths in byte order, and the sha256 of those lines. Computed
/// over the files of the catalogue, which are every file of an input database as published.
fn fingerprint(hashes: &Hashes, group: &str) -> String {
    let prefix = format!("{group}/");
    let mut files: Vec<(&str, &str)> = hashes
        .iter()
        .filter(|((class, file), _)| *class == Class::InputDb && file.starts_with(&prefix))
        .map(|((_, file), hash)| (*file, hash.as_str()))
        .collect();
    files.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let listing: String = files
        .iter()
        .map(|(file, hash)| format!("{hash}  {file}\n"))
        .collect();
    sha256(listing.as_bytes())
}

/// A parser of the `catalog` that gives a document typed and as written.
type Parse<T> = fn(&[u8]) -> Result<(T, serde_json::Value), String>;

/// A JSON document of a source, typed and as written, or `None` when the source does not have it.
async fn optional_document<T>(
    source: &Source,
    file: &str,
    parse: Parse<T>,
) -> Result<Option<(T, Document)>, LoadError> {
    let location = source.locate(file);
    let Some(bytes) = source.fetch(file).await? else {
        return Ok(None);
    };
    let (typed, value) = parse(&bytes).map_err(|reason| LoadError::Document {
        location: location.clone(),
        reason,
    })?;
    Ok(Some((typed, Document { value, location })))
}

/// Every `grants/<part>.json` of the additional source, with its declaration in `additional.json`;
/// one without the other is an error. Bound to the run later, in `check`.
async fn load_grants(
    source: &Source,
    info: Option<&AdditionalInfo>,
) -> Result<Vec<Grants>, LoadError> {
    let mut found = Vec::new();
    for part in Part::ALL {
        let file = part.file();
        let location = source.locate(&file);
        let declaration = info.and_then(|i| i.grants.get(&part));
        match (source.fetch(&file).await?, declaration) {
            (None, None) => {}
            (Some(_), None) => {
                let describe = if part == Part::Output {
                    "`\"collected_at\": …`, when it was collected (the output has no version)"
                } else {
                    "`\"version\": …, \"collected_at\": …`, the version it was collected at and \
                     when"
                };
                return Err(LoadError::Inconsistent(format!(
                    "`{file}` is in the additional source but `additional.json` does not \
                     describe it: add `\"grants\": {{\"{part}\": {{…}}}}` with {describe}"
                )));
            }
            (None, Some(_)) => {
                return Err(LoadError::Inconsistent(format!(
                    "`additional.json` describes the grants of the {part} but the additional \
                     source has no `{location}`"
                )));
            }
            (Some(bytes), Some(declaration)) => {
                let model = grants::parse(&bytes)
                    .map_err(|reason| LoadError::Document { location, reason })?;
                found.push(Grants {
                    part,
                    declaration: declaration.clone(),
                    model,
                    binding: None,
                });
            }
        }
    }
    Ok(found)
}

async fn required(source: &Source, file: &str, class: Class) -> Result<Vec<u8>, LoadError> {
    source.fetch(file).await?.ok_or_else(|| LoadError::Missing {
        class,
        location: source.locate(file),
    })
}

/// The checks across files. Errors first, so that a node refusing to start says why before it
/// says anything else.
fn check(d: &mut Dataset, hashes: &Hashes) -> Result<(), LoadError> {
    let mut warnings = Vec::new();
    check_market_values(d, &mut warnings)?;
    check_run(d, hashes, &mut warnings)?;
    check_grants(d, &mut warnings)?;
    check_unique(d)?;
    check_references(d, &mut warnings);
    d.warnings.extend(warnings);
    Ok(())
}

/// The date and currency of the adjusted amounts, which only `additional.json` gives.
fn check_market_values(d: &Dataset, warnings: &mut Vec<String>) -> Result<(), LoadError> {
    let adjusted_present =
        d.has_additional("adjusted_values.csv") || d.has_additional("adjusted_fund_assets.csv");
    if !adjusted_present {
        return Ok(());
    }
    match &d.additional_info {
        None => warnings.push(
            "adjusted amounts are present but `additional.json` is not, so their currency and \
             date are unknown"
                .into(),
        ),
        Some(info) if info.market_values.is_none() => {
            return Err(LoadError::Inconsistent(
                "adjusted amounts are present but `additional.json` does not give \
                 `market_values` (their date and currency)"
                    .into(),
            ));
        }
        Some(_) => {}
    }
    Ok(())
}

fn check_run(
    d: &mut Dataset,
    hashes: &Hashes,
    warnings: &mut Vec<String>,
) -> Result<(), LoadError> {
    let list_names: BTreeSet<String> = cells(d.table(Class::InputDb, "lists").unwrap(), "Name")
        .into_iter()
        .flatten()
        .collect();

    let Some(run) = &d.run else {
        warnings.push(
            "`run.json` is not in the output source: the run's traceability is not recorded, the \
             input database and the outputs cannot be checked against the run's, and every list \
             of the input database counts as a target list"
                .into(),
        );
        d.target_lists = list_names.into_iter().collect();
        return Ok(());
    };

    let consistency = match &run.input_db {
        Some(recorded) => Some(check_input_db(recorded, &d.metadata, hashes, warnings)?),
        None => {
            warnings.push(
                "`run.json` does not record the input database, so whether the served one is the \
                 one the run used cannot be checked"
                    .into(),
            );
            None
        }
    };
    let outputs_verified = check_outputs(run, hashes)?;

    let mut target_lists: Vec<String> = Vec::new();
    for list in run.jobs.iter().flat_map(|job| &job.target_lists) {
        if !target_lists.contains(list) {
            target_lists.push(list.clone());
        }
    }
    let unknown: Vec<&str> = target_lists
        .iter()
        .filter(|l| !list_names.contains(*l))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        return Err(LoadError::Inconsistent(format!(
            "`run.json` names target lists the input database does not define: {}",
            unknown.join(", ")
        )));
    }

    d.consistency = consistency;
    d.outputs_verified = outputs_verified;
    d.target_lists = target_lists;
    Ok(())
}

/// Whether the input database served is the one the run used: by its files when they hash to the
/// run's fingerprints; by its declaration when they do not but `metadata.yaml` declares what the
/// run's declared, and the run's own tree was not modified (then the files beyond the catalogue,
/// or an edit made without updating the manifest, are what differs — said in a warning).
fn check_input_db(
    recorded: &catalog::Component,
    served: &Metadata,
    hashes: &Hashes,
    warnings: &mut Vec<String>,
) -> Result<Consistency, LoadError> {
    let computed = BTreeMap::from([
        ("companies".to_owned(), fingerprint(hashes, "companies")),
        ("lists".to_owned(), fingerprint(hashes, "lists")),
    ]);
    if computed == recorded.fingerprints.computed {
        return Ok(Consistency::Verified);
    }
    let declared = BTreeMap::from([
        ("companies".to_owned(), served.sha256.companies.clone()),
        ("lists".to_owned(), served.sha256.lists.clone()),
    ]);
    let same_declaration = recorded.version.as_deref() == Some(served.info.version.as_str())
        && recorded.fingerprints.declared == declared;
    if same_declaration && !recorded.modified {
        warnings.push(format!(
            "the input database served declares the version and fingerprints the run used ({}), \
             but its files hash otherwise (companies {}, lists {}): it holds files beyond the \
             catalogue, or was edited without updating its `metadata.yaml`. It is taken as the \
             run's on its declaration, not verified",
            served.info.version, computed["companies"], computed["lists"]
        ));
        return Ok(Consistency::Declared);
    }
    let groups = |map: &BTreeMap<String, String>| {
        map.iter()
            .map(|(group, hash)| format!("{group} {hash}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    Err(LoadError::Inconsistent(format!(
        "the input database served is not the one the run used, so list membership would be \
         wrong: `run.json` records version {} ({}), the served one is version {} and its files \
         hash to {}",
        recorded.version.as_deref().unwrap_or("unknown"),
        groups(&recorded.fingerprints.computed),
        served.info.version,
        groups(&computed)
    )))
}

/// Every output file served but the log against the hash the run recorded for it. Any
/// difference refuses: the node would serve data the record does not describe.
fn check_outputs(run: &RunRecord, hashes: &Hashes) -> Result<Vec<String>, LoadError> {
    let mut verified = Vec::new();
    let mut problems = Vec::new();
    for ((class, file), hash) in hashes {
        if *class != Class::Output || *file == ".log.csv" {
            continue;
        }
        match run.outputs.get(*file) {
            Some(recorded) if recorded == hash => verified.push((*file).to_owned()),
            Some(recorded) => problems.push(format!(
                "`{file}` hashes to {hash}, the run wrote {recorded}"
            )),
            None => problems.push(format!("`{file}` is not among the run's outputs")),
        }
    }
    if !problems.is_empty() {
        return Err(LoadError::Inconsistent(format!(
            "the output served is not the one `run.json` records: {}",
            problems.join("; ")
        )));
    }
    Ok(verified)
}

/// Ties each part's grants to the run (`grants::bind`).
fn check_grants(d: &mut Dataset, warnings: &mut Vec<String>) -> Result<(), LoadError> {
    for g in &mut d.grants {
        g.binding = grants::bind(g.part, &g.declaration, &g.model, d.run.as_ref(), warnings)
            .map_err(LoadError::Inconsistent)?;
    }
    Ok(())
}

/// Keys of the hand-made files that must be unique, or a value would be ambiguous.
fn check_unique(d: &Dataset) -> Result<(), LoadError> {
    let keys = [
        ("adjusted_values", "Investment ID"),
        ("adjusted_fund_assets", "Fund ID"),
        ("fund_grouping", "Fund ID"),
        ("reports", "Report"),
        ("banking_groups", "Name"),
    ];
    for (table, column) in keys {
        let Some(frame) = d.table(Class::Additional, table) else {
            continue;
        };
        let repeated = repeated(&cells(frame, column));
        if !repeated.is_empty() {
            return Err(LoadError::Inconsistent(format!(
                "`{table}.csv` gives {column} {} more than once: each may appear only once",
                sample(&repeated)
            )));
        }
    }
    Ok(())
}

/// References from the hand-made files to the output, and coverage. Never fatal: a row pointing
/// nowhere is ignored, and said.
fn check_references(d: &Dataset, warnings: &mut Vec<String>) {
    let fund_ids: HashSet<String> = cells(d.table(Class::Output, "funds").unwrap(), "ID")
        .into_iter()
        .flatten()
        .collect();
    let investment_ids: HashSet<String> =
        cells(d.table(Class::Output, "investments").unwrap(), "ID")
            .into_iter()
            .flatten()
            .collect();

    let references = [
        ("fund_grouping", "Fund ID", &fund_ids),
        ("banking_groups_to_funds", "Fund ID", &fund_ids),
        ("adjusted_values", "Investment ID", &investment_ids),
        ("adjusted_fund_assets", "Fund ID", &fund_ids),
    ];
    for (table, column, known) in references {
        let Some(frame) = d.table(Class::Additional, table) else {
            continue;
        };
        let values = cells(frame, column);
        let empty = values.iter().filter(|v| v.is_none()).count();
        let unknown: Vec<String> = values
            .into_iter()
            .flatten()
            .filter(|v| !known.contains(v))
            .collect();
        if !unknown.is_empty() {
            warnings.push(format!(
                "`{table}.csv` refers to {column} {}, not in the output: {} ignored",
                sample(&unknown),
                rows(unknown.len(), "is", "are")
            ));
        }
        if empty > 0 {
            warnings.push(format!(
                "`{table}.csv`: {} no {column} and {} ignored",
                rows(empty, "has", "have"),
                if empty == 1 { "is" } else { "are" }
            ));
        }
    }

    if let Some(adjusted) = d.table(Class::Additional, "adjusted_values") {
        let covered: HashSet<String> = cells(adjusted, "Investment ID")
            .into_iter()
            .flatten()
            .collect();
        let uncovered = investment_ids
            .iter()
            .filter(|id| !covered.contains(*id))
            .count();
        if uncovered > 0 {
            warnings.push(format!(
                "{uncovered} of {} holdings {} no adjusted value in `adjusted_values.csv`: left \
                 out of every adjusted amount, each view reports how many",
                investment_ids.len(),
                if uncovered == 1 { "has" } else { "have" }
            ));
        }
    }

    if let (Some(mapping), Some(groups)) = (
        d.table(Class::Additional, "banking_groups_to_funds"),
        d.table(Class::Additional, "banking_groups"),
    ) {
        let described: HashSet<String> = cells(groups, "Name").into_iter().flatten().collect();
        let undescribed: BTreeSet<String> = cells(mapping, "Banking group")
            .into_iter()
            .flatten()
            .filter(|g| !described.contains(g))
            .collect();
        if !undescribed.is_empty() {
            warnings.push(format!(
                "banking groups named in `banking_groups_to_funds.csv` but not described in \
                 `banking_groups.csv`: {}",
                undescribed.into_iter().collect::<Vec<_>>().join(", ")
            ));
        }
    }

    if let Some(reports) = d.table(Class::Additional, "reports") {
        let described: HashSet<String> = cells(reports, "Report").into_iter().flatten().collect();
        let in_output: BTreeSet<String> =
            cells(d.table(Class::Output, "investments").unwrap(), "Report")
                .into_iter()
                .chain(cells(d.table(Class::Output, "funds").unwrap(), "Report"))
                .flatten()
                .collect();
        let missing: Vec<&String> = in_output
            .iter()
            .filter(|r| !described.contains(*r))
            .collect();
        if !missing.is_empty() {
            warnings.push(format!(
                "reports of the output not described in `reports.csv`, so their date and format \
                 are not available: {}",
                missing
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let extra: BTreeSet<&String> = described
            .iter()
            .filter(|r| !in_output.contains(*r))
            .collect();
        if !extra.is_empty() {
            warnings.push(format!(
                "`reports.csv` describes reports that are not in the output; they are ignored: {}",
                extra
                    .into_iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
}

/// Every cell of a column as text (`None` for an empty cell), whatever its type.
fn cells(frame: &DataFrame, column: &str) -> Vec<Option<String>> {
    let series = frame
        .column(column)
        .expect("the catalogue guarantees the column")
        .cast(&DataType::String)
        .expect("every column casts to text");
    series
        .str()
        .expect("cast to text")
        .into_iter()
        .map(|v| v.map(str::to_owned))
        .collect()
}

fn repeated(values: &[Option<String>]) -> Vec<String> {
    let mut seen = HashMap::new();
    for value in values.iter().flatten() {
        *seen.entry(value.as_str()).or_insert(0) += 1;
    }
    let mut repeated: Vec<String> = seen
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(v, _)| v.to_owned())
        .collect();
    repeated.sort();
    repeated
}

/// At most five values, so that a message stays readable on a large file.
pub(crate) fn sample(values: &[String]) -> String {
    let mut shown = values
        .iter()
        .take(5)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if values.len() > 5 {
        shown.push_str(&format!(" and {} more", values.len() - 5));
    }
    shown
}

/// "1 row refers", "3 rows refer".
fn rows(n: usize, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("1 row {singular}")
    } else {
        format!("{n} rows {plural}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_shows_five_and_counts_the_rest() {
        let values: Vec<String> = (1..=7).map(|i| i.to_string()).collect();
        assert_eq!(sample(&values), "1, 2, 3, 4, 5 and 2 more");
        assert_eq!(sample(&values[..2]), "1, 2");
    }

    #[test]
    fn repeated_lists_each_duplicate_once_in_order() {
        let values = ["3", "1", "3", "2", "1", "3"].map(|s| Some(s.to_string()));
        assert_eq!(repeated(&values), ["1", "3"]);
    }

    #[test]
    fn repeated_ignores_empty_cells() {
        assert!(repeated(&[None, None]).is_empty());
    }

    #[test]
    fn rows_agrees_with_its_verb() {
        assert_eq!(rows(1, "has", "have"), "1 row has");
        assert_eq!(rows(2, "has", "have"), "2 rows have");
    }
}
