//! Everything a node serves, read once at startup, with the checks that decide whether it may be
//! served at all (`docs/data-sources.md`).
//!
//! Two kinds of finding: an **error** stops the node, because what it would serve is wrong or
//! ambiguous (a header that is not the engine's, an input database other than the run's, two
//! adjusted values for one holding); a **warning** says what is missing or ignored, and the node
//! serves the rest. Every warning ends up in the log and in `/traceability`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;

use polars::prelude::*;

use crate::catalog::{
    self, ADD_INFOS_FILE, CatalogError, Class, METADATA_FILE, Metadata, RUN_FILE, RunInfo, TABLES,
};
use crate::config::Sources;
use crate::source::{FetchError, Source};

/// A table as served, with where it was read from.
#[derive(Debug, Clone)]
pub struct LoadedTable {
    pub frame: DataFrame,
    pub location: String,
}

/// A document (`metadata.yaml`, `run.json`) as served, with where it was read from.
#[derive(Debug, Clone)]
pub struct Document {
    pub value: serde_json::Value,
    pub location: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceNames {
    pub output: String,
    pub input_db: String,
    pub additional: Option<String>,
}

#[derive(Debug)]
pub struct Dataset {
    pub tables: BTreeMap<(Class, &'static str), LoadedTable>,
    pub metadata: Metadata,
    pub metadata_document: Document,
    pub run: Option<RunInfo>,
    pub run_document: Option<Document>,
    /// The run's target lists, or every list of the input database when the run is not recorded.
    pub target_lists: Vec<String>,
    /// Every additional file, in catalogue order, and whether it was found.
    pub additional_files: Vec<(&'static str, bool)>,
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

    pub fn has_additional(&self, file: &str) -> bool {
        self.additional_files
            .iter()
            .any(|(name, present)| *name == file && *present)
    }
}

impl crate::query::Tables for Dataset {
    fn table(&self, class: Class, name: &str) -> Option<&DataFrame> {
        Dataset::table(self, class, name)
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
                let frame = catalog::read_table(spec, &bytes, &location)?;
                tables.insert((spec.class, spec.name), LoadedTable { frame, location });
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
            "no additional source is configured: no run record, report dates, fund groups, \
             banking groups or adjusted amounts are available"
                .into(),
        );
    }

    // investments_add_infos.yaml — required, served as a table.
    let location = output.locate(ADD_INFOS_FILE);
    let bytes = required(&output, ADD_INFOS_FILE, Class::Output).await?;
    let infos = catalog::parse_add_infos(&bytes).map_err(|reason| LoadError::Document {
        location: location.clone(),
        reason,
    })?;
    tables.insert(
        (Class::Output, "investments_add_infos"),
        LoadedTable {
            frame: catalog::add_infos_frame(&infos),
            location,
        },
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

    // run.json — optional.
    let (run, run_document) = match &additional {
        Some(source) => {
            let location = source.locate(RUN_FILE);
            match source.fetch(RUN_FILE).await? {
                Some(bytes) => {
                    let (run, value) =
                        catalog::parse_run_info(&bytes).map_err(|reason| LoadError::Document {
                            location: location.clone(),
                            reason,
                        })?;
                    (Some(run), Some(Document { value, location }))
                }
                None => (None, None),
            }
        }
        None => (None, None),
    };
    additional_files.insert(0, (RUN_FILE, run.is_some()));

    let mut dataset = Dataset {
        tables,
        metadata,
        metadata_document,
        run,
        run_document,
        target_lists: Vec::new(),
        additional_files,
        sources: SourceNames {
            output: output.location().to_string(),
            input_db: input_db.location().to_string(),
            additional: additional.as_ref().map(|s| s.location().to_string()),
        },
        warnings,
    };
    check(&mut dataset)?;
    Ok(dataset)
}

async fn required(source: &Source, file: &str, class: Class) -> Result<Vec<u8>, LoadError> {
    source.fetch(file).await?.ok_or_else(|| LoadError::Missing {
        class,
        location: source.locate(file),
    })
}

/// The checks across files. Errors first, so that a node refusing to start says why before it
/// says anything else.
fn check(d: &mut Dataset) -> Result<(), LoadError> {
    let mut warnings = Vec::new();
    check_run(d, &mut warnings)?;
    check_unique(d)?;
    check_references(d, &mut warnings);
    d.warnings.extend(warnings);
    Ok(())
}

fn check_run(d: &mut Dataset, warnings: &mut Vec<String>) -> Result<(), LoadError> {
    let list_names: BTreeSet<String> = cells(d.table(Class::InputDb, "lists").unwrap(), "Name")
        .into_iter()
        .flatten()
        .collect();
    let adjusted_present =
        d.has_additional("adjusted_values.csv") || d.has_additional("adjusted_fund_assets.csv");

    let Some(run) = &d.run else {
        if d.sources.additional.is_some() {
            warnings.push(
                "`run.json` is not in the additional source: the run's traceability is not \
                 recorded, the input database cannot be checked against the run's, and every list \
                 of the input database counts as a target list"
                    .into(),
            );
        }
        if adjusted_present {
            warnings.push(
                "adjusted amounts are present but `run.json` is not, so their currency and date \
                 are unknown"
                    .into(),
            );
        }
        d.target_lists = list_names.into_iter().collect();
        return Ok(());
    };

    match &run.input_db {
        Some(recorded) => {
            let served = &d.metadata;
            if recorded.version != served.info.version || recorded.sha256 != served.sha256 {
                return Err(LoadError::Inconsistent(format!(
                    "the input database served is not the one the run used, so list membership \
                     would be wrong: `run.json` records version {} (companies {}, lists {}), the \
                     served `metadata.yaml` declares version {} (companies {}, lists {})",
                    recorded.version,
                    recorded.sha256.companies,
                    recorded.sha256.lists,
                    served.info.version,
                    served.sha256.companies,
                    served.sha256.lists
                )));
            }
        }
        None => warnings.push(
            "`run.json` does not record the input database, so whether the served one is the one \
             the run used cannot be checked"
                .into(),
        ),
    }

    let unknown: Vec<&str> = run
        .target_lists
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

    if adjusted_present && run.market_values.is_none() {
        return Err(LoadError::Inconsistent(
            "adjusted amounts are present but `run.json` does not record `market_values` (their \
             date and currency)"
                .into(),
        ));
    }
    d.target_lists = run.target_lists.clone();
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
