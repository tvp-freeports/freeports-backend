//! The fixed catalogue of files each class of data holds, and how a CSV of the catalogue becomes a
//! typed table.
//!
//! The headers are checked before anything else, by name as the engine reads them: every column
//! of the catalogue must be there, spelt exactly, in any order. A hand-made file with a misspelt
//! column would otherwise load as nulls and quietly change every number computed from it.

mod documents;
mod specs;

use std::fmt;
use std::io::Cursor;
use std::sync::Arc;

use polars::prelude::*;

pub use documents::{
    AddInfo, AdditionalInfo, Component, ComponentFingerprints, Engine, Fingerprints, Job,
    MarketValues, Metadata, MetadataInfo, RecordValidation, RunRecord, Signer, ValidationDocument,
    add_infos_frame, check_replay, parse_add_infos, parse_additional_info, parse_metadata,
    parse_run_record,
};
pub use specs::{
    ADD_INFOS_FILE, ADDITIONAL_FILE, METADATA_FILE, REPLAY_FILE, RUN_FILE, TABLES,
    additional_files, table, tables_of,
};

/// The three classes of data a node serves, by their path segment under `/data`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    Output,
    Additional,
    InputDb,
}

impl Class {
    pub const ALL: [Self; 3] = [Self::Output, Self::Additional, Self::InputDb];

    pub fn segment(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::Additional => "additional",
            Self::InputDb => "input-db",
        }
    }

    pub fn from_segment(segment: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.segment() == segment)
    }
}

impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.segment())
    }
}

/// The name a column has under `/data`, from the one its file gives it: `snake_case`, as the
/// fields of the views, so it can be written in a URL and read as an identifier
/// (`Market value` → `market_value`, `% net assets` → `pct_net_assets`, `ID` → `id`). The files
/// keep their own headers; the CSV a table is served as carries those.
pub fn api_name(header: &str) -> String {
    let words = header.replace('%', " pct ").to_lowercase();
    words
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// `frame` with its columns named as under `/data` ([`api_name`]). The columns are shared, not
/// copied.
pub fn api_frame(frame: &DataFrame, location: &str) -> Result<DataFrame, CatalogError> {
    let headers: Vec<&str> = frame
        .get_column_names()
        .iter()
        .map(|n| n.as_str())
        .collect();
    let names: Vec<String> = headers.iter().map(|h| api_name(h)).collect();
    for (i, name) in names.iter().enumerate() {
        if let Some(j) = names[..i].iter().position(|n| n == name) {
            return Err(CatalogError::NameClash {
                location: location.to_owned(),
                first: headers[j].to_owned(),
                second: headers[i].to_owned(),
                name: name.clone(),
            });
        }
    }
    let mut renamed = frame.clone();
    renamed
        .set_column_names(&names)
        .expect("as many names as columns, all distinct");
    Ok(renamed)
}

/// The type a column is read as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Integer,
    Number,
}

impl Kind {
    fn dtype(self) -> DataType {
        match self {
            Self::Text => DataType::String,
            Self::Integer => DataType::Int64,
            Self::Number => DataType::Float64,
        }
    }
}

/// One CSV of the catalogue.
#[derive(Debug)]
pub struct TableSpec {
    pub class: Class,
    /// The name under `/data/<class>/`.
    pub name: &'static str,
    /// The path relative to the source.
    pub file: &'static str,
    pub columns: &'static [(&'static str, Kind)],
    /// Whether columns after the expected ones are allowed (read as text and passed through).
    pub extra_columns: bool,
    /// `None` when the file is required; otherwise what is lost without it, for the warning.
    pub when_absent: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogError {
    Empty {
        location: String,
    },
    Header {
        location: String,
        expected: Vec<String>,
        found: Vec<String>,
        extra_allowed: bool,
    },
    /// Two columns of one file with the same name.
    Duplicate {
        location: String,
        column: String,
    },
    /// Two columns of one file whose names under `/data` would be the same.
    NameClash {
        location: String,
        first: String,
        second: String,
        name: String,
    },
    Parse {
        location: String,
        reason: String,
    },
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty { location } => write!(
                f,
                "`{location}` is empty: every table has at least its header line"
            ),
            Self::Header {
                location,
                expected,
                found,
                extra_allowed,
            } => write!(
                f,
                "`{location}` does not have the expected columns: {} (found `{}`, the columns \
                 must be `{}`{}, in any order)",
                differences(expected, found, *extra_allowed),
                found.join(","),
                expected.join(","),
                if *extra_allowed {
                    " plus any others"
                } else {
                    ""
                },
            ),
            Self::Duplicate { location, column } => write!(
                f,
                "`{location}` has two columns called `{column}`: `{column}` appears twice"
            ),
            Self::NameClash {
                location,
                first,
                second,
                name,
            } => write!(
                f,
                "`{location}` has the columns `{first}` and `{second}`, which would both be \
                 called `{name}` under /data: rename one of them"
            ),
            Self::Parse { location, reason } => write!(f, "cannot read `{location}`: {reason}"),
        }
    }
}

impl std::error::Error for CatalogError {}

/// Which columns are missing and which are not expected, in words, so a long header need not be
/// compared by eye.
fn differences(expected: &[String], found: &[String], extra_allowed: bool) -> String {
    let missing = expected
        .iter()
        .filter(|e| !found.contains(e))
        .map(|e| format!("`{e}` is missing"));
    let unexpected = found
        .iter()
        .filter(|f| !extra_allowed && !expected.contains(f))
        .map(|f| format!("`{f}` is not expected"));
    missing.chain(unexpected).collect::<Vec<_>>().join(", ")
}

/// Hand-made CSVs saved by spreadsheet programs often start with a byte-order mark, which would
/// otherwise become part of the first column's name.
fn strip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

fn read_header(bytes: &[u8], location: &str) -> Result<Vec<String>, CatalogError> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(bytes);
    let header = reader.headers().map_err(|e| CatalogError::Parse {
        location: location.to_owned(),
        reason: e.to_string(),
    })?;
    if header.is_empty() {
        return Err(CatalogError::Empty {
            location: location.to_owned(),
        });
    }
    Ok(header.iter().map(str::to_owned).collect())
}

/// Reads one CSV of the catalogue into a typed frame, after checking its header.
pub fn read_table(
    spec: &TableSpec,
    bytes: &[u8],
    location: &str,
) -> Result<DataFrame, CatalogError> {
    let bytes = strip_bom(bytes);
    let found = read_header(bytes, location)?;
    for (i, column) in found.iter().enumerate() {
        if found[..i].contains(column) {
            return Err(CatalogError::Duplicate {
                location: location.to_owned(),
                column: column.clone(),
            });
        }
    }
    let kind_of = |name: &str| {
        spec.columns
            .iter()
            .find(|(column, _)| *column == name)
            .map(|(_, kind)| *kind)
    };
    let complete = spec
        .columns
        .iter()
        .all(|(name, _)| found.iter().any(|f| f == name));
    let extras: Vec<&String> = found.iter().filter(|f| kind_of(f).is_none()).collect();
    if !complete || (!spec.extra_columns && !extras.is_empty()) {
        return Err(CatalogError::Header {
            location: location.to_owned(),
            expected: spec.columns.iter().map(|(n, _)| n.to_string()).collect(),
            found,
            extra_allowed: spec.extra_columns,
        });
    }

    let schema: Schema = found
        .iter()
        .map(|name| {
            Field::new(
                name.as_str().into(),
                kind_of(name).unwrap_or(Kind::Text).dtype(),
            )
        })
        .collect();
    let frame = CsvReadOptions::default()
        .with_has_header(true)
        .with_schema(Some(Arc::new(schema)))
        .into_reader_with_file_handle(Cursor::new(bytes.to_vec()))
        .finish()
        .map_err(|e| CatalogError::Parse {
            location: location.to_owned(),
            reason: e.to_string(),
        })?;
    // The catalogue's order, whatever the file's; the columns it allows beyond its own follow, in
    // the file's order.
    let order = spec
        .columns
        .iter()
        .map(|(name, _)| *name)
        .chain(extras.iter().map(|e| e.as_str()));
    frame.select(order).map_err(|e| CatalogError::Parse {
        location: location.to_owned(),
        reason: e.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: TableSpec = TableSpec {
        class: Class::Additional,
        name: "t",
        file: "t.csv",
        columns: &[
            ("Name", Kind::Text),
            ("Fund ID", Kind::Integer),
            ("Value", Kind::Number),
        ],
        extra_columns: false,
        when_absent: None,
    };

    const EXTRA: TableSpec = TableSpec {
        extra_columns: true,
        ..SPEC
    };

    fn read(spec: &TableSpec, text: &str) -> Result<DataFrame, CatalogError> {
        read_table(spec, text.as_bytes(), "/d/t.csv")
    }

    fn names(df: &DataFrame) -> Vec<&str> {
        df.get_column_names()
            .into_iter()
            .map(|n| n.as_str())
            .collect()
    }

    mod header {
        use super::*;

        #[test]
        fn an_exact_header_is_accepted() {
            let df = read(&SPEC, "Name,Fund ID,Value\nA,1,2.5\n").unwrap();
            let names: Vec<&str> = df
                .get_column_names()
                .into_iter()
                .map(|n| n.as_str())
                .collect();
            assert_eq!(names, ["Name", "Fund ID", "Value"]);
        }

        #[test]
        fn a_misspelt_column_is_refused_with_both_headers() {
            let err = read(&SPEC, "Name,Fund Id,Value\n").unwrap_err();
            let text = err.to_string();
            assert!(text.contains("Name,Fund Id,Value"), "{text}");
            assert!(text.contains("Name,Fund ID,Value"), "{text}");
            assert!(text.contains("/d/t.csv"), "{text}");
        }

        #[test]
        fn the_columns_at_fault_are_named() {
            let text = read(&SPEC, "Name,Fund Id,Value\n").unwrap_err().to_string();
            assert!(text.contains("`Fund ID` is missing"), "{text}");
            assert!(text.contains("`Fund Id` is not expected"), "{text}");
            let text = read(&SPEC, "Name,Fund ID\n").unwrap_err().to_string();
            assert!(text.contains("`Value` is missing"), "{text}");
            let text = read(&SPEC, "Name,Fund ID,Value,X\n")
                .unwrap_err()
                .to_string();
            assert!(text.contains("`X` is not expected"), "{text}");
        }

        #[test]
        fn the_order_does_not_matter() {
            // As the engine, which reads its tables by column name.
            let df = read(&SPEC, "Value,Name,Fund ID\n2.5,A,1\n").unwrap();
            assert_eq!(names(&df), ["Name", "Fund ID", "Value"]);
            assert_eq!(df.column("Fund ID").unwrap().i64().unwrap().get(0), Some(1));
            assert_eq!(df.column("Value").unwrap().f64().unwrap().get(0), Some(2.5));
        }

        #[test]
        fn extra_columns_follow_the_catalogue_ones_in_file_order() {
            let df = read(&EXTRA, "Note,Value,Name,Fund ID,Country\nhi,2.0,A,1,IT\n").unwrap();
            assert_eq!(names(&df), ["Name", "Fund ID", "Value", "Note", "Country"]);
        }

        #[test]
        fn a_duplicated_column_is_refused() {
            let text = read(&EXTRA, "Name,Fund ID,Value,Name\n")
                .unwrap_err()
                .to_string();
            assert!(text.contains("`Name` appears twice"), "{text}");
        }

        #[test]
        fn a_missing_column_is_refused() {
            assert!(read(&SPEC, "Name,Fund ID\n").is_err());
        }

        #[test]
        fn an_extra_column_is_refused_unless_allowed() {
            assert!(read(&SPEC, "Name,Fund ID,Value,Note\n").is_err());
            let df = read(&EXTRA, "Name,Fund ID,Value,Note\nA,1,2.0,hi\n").unwrap();
            assert_eq!(df.column("Note").unwrap().dtype(), &DataType::String);
        }

        #[test]
        fn the_message_says_when_extra_columns_are_allowed() {
            let err = read(&EXTRA, "Nome,Fund ID,Value\n").unwrap_err();
            assert!(err.to_string().contains("plus any others"), "{err}");
        }

        #[test]
        fn an_empty_file_is_refused() {
            assert!(matches!(read(&SPEC, ""), Err(CatalogError::Empty { .. })));
        }

        #[test]
        fn a_byte_order_mark_is_ignored() {
            let df = read(&SPEC, "\u{feff}Name,Fund ID,Value\nA,1,2.0\n").unwrap();
            assert_eq!(df.height(), 1);
        }
    }

    mod api_names {
        use super::*;

        #[test]
        fn headers_become_snake_case() {
            for (header, name) in [
                ("ID", "id"),
                ("Market value", "market_value"),
                ("Fund ID", "fund_id"),
                ("% net assets", "pct_net_assets"),
                ("Nominal/Quantity", "nominal_quantity"),
                ("SFDR classification", "sfdr_classification"),
                ("interest_rate", "interest_rate"),
                ("  Country  ", "country"),
            ] {
                assert_eq!(api_name(header), name, "{header}");
            }
        }

        #[test]
        fn a_frame_is_renamed_and_keeps_its_values() {
            let df = read(&SPEC, "Name,Fund ID,Value\nA,1,2.5\n").unwrap();
            let api = api_frame(&df, "/d/t.csv").unwrap();
            assert_eq!(names(&api), ["name", "fund_id", "value"]);
            assert_eq!(
                api.column("fund_id").unwrap().i64().unwrap().get(0),
                Some(1)
            );
        }

        #[test]
        fn two_headers_with_one_name_are_refused() {
            let df = read(&EXTRA, "Name,Fund ID,Value,fund id\n").unwrap();
            let text = api_frame(&df, "/d/t.csv").unwrap_err().to_string();
            assert!(text.contains("`Fund ID` and `fund id`"), "{text}");
            assert!(text.contains("`fund_id`"), "{text}");
        }

        #[test]
        fn every_catalogue_column_has_a_distinct_name_in_its_table() {
            for spec in TABLES {
                let mut names: Vec<String> =
                    spec.columns.iter().map(|(h, _)| api_name(h)).collect();
                assert!(names.iter().all(|n| !n.is_empty()), "{}", spec.file);
                names.sort();
                names.dedup();
                assert_eq!(names.len(), spec.columns.len(), "{}", spec.file);
            }
        }
    }

    mod values {
        use super::*;

        #[test]
        fn a_header_only_file_is_an_empty_table_with_its_columns() {
            let df = read(&SPEC, "Name,Fund ID,Value\n").unwrap();
            assert_eq!(df.height(), 0);
            assert_eq!(df.width(), 3);
        }

        #[test]
        fn columns_have_their_declared_types() {
            let df = read(&SPEC, "Name,Fund ID,Value\nA,1,2\n").unwrap();
            assert_eq!(df.column("Fund ID").unwrap().dtype(), &DataType::Int64);
            assert_eq!(df.column("Value").unwrap().dtype(), &DataType::Float64);
        }

        #[test]
        fn empty_cells_are_null() {
            let df = read(&SPEC, "Name,Fund ID,Value\n,,\n").unwrap();
            for column in ["Name", "Fund ID", "Value"] {
                assert_eq!(df.column(column).unwrap().null_count(), 1, "{column}");
            }
        }

        #[test]
        fn quoted_commas_stay_in_the_cell() {
            let df = read(&SPEC, "Name,Fund ID,Value\n\"A, B\",1,2.0\n").unwrap();
            assert_eq!(
                df.column("Name").unwrap().str().unwrap().get(0),
                Some("A, B")
            );
        }

        #[test]
        fn numbers_keep_every_digit() {
            let df = read(
                &SPEC,
                "Name,Fund ID,Value\nA,1,2877761847.0\nB,2,0.029500000000000002\n",
            )
            .unwrap();
            let values = df.column("Value").unwrap().f64().unwrap();
            assert_eq!(values.get(0), Some(2877761847.0));
            assert_eq!(values.get(1), Some(0.029500000000000002));
        }

        #[test]
        fn windows_line_endings_are_read() {
            let df = read(&SPEC, "Name,Fund ID,Value\r\nA,1,2.0\r\n").unwrap();
            assert_eq!(df.column("Value").unwrap().f64().unwrap().get(0), Some(2.0));
        }

        #[test]
        fn a_value_of_the_wrong_type_is_refused_naming_the_file() {
            let err = read(&SPEC, "Name,Fund ID,Value\nA,one,2.0\n").unwrap_err();
            assert!(matches!(err, CatalogError::Parse { .. }), "{err}");
            assert!(err.to_string().contains("/d/t.csv"), "{err}");
        }
    }
}
