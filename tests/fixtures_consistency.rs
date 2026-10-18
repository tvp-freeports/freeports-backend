//! The fixtures stand in for real `freeports` runs, so they must keep the engine's exact headers:
//! a fixture that drifted would let the loader's header check pass on a shape no run produces.

use std::fs;
use std::path::{Path, PathBuf};

const OUTPUT_TABLES: [&str; 9] = [
    "investments.csv",
    "funds.csv",
    "funds_assets.csv",
    "funds_sfdr_classification.csv",
    "funds_esg_indicators.csv",
    "assets_managers.csv",
    "investments_managers_to_funds.csv",
    "funds_change_name.csv",
    ".log.csv",
];

const INPUT_DB_TABLES: [&str; 7] = [
    "companies/companies.csv",
    "companies/companies_additional_buds.csv",
    "companies/companies_additional_regexs.csv",
    "companies/markets.csv",
    "companies/tickers.csv",
    "lists/lists.csv",
    "lists/company_to_list.csv",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn header(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().next().unwrap_or_default().to_owned()
}

fn assert_same_headers(tables: &[&str], reference: &Path, other: &Path) {
    for table in tables {
        assert_eq!(
            header(&other.join(table)),
            header(&reference.join(table)),
            "header of {table} in {} differs from {}",
            other.display(),
            reference.display()
        );
    }
}

mod headers {
    use super::*;

    #[test]
    fn tiny_output_matches_the_real_run() {
        let f = fixtures();
        assert_same_headers(
            &OUTPUT_TABLES,
            &f.join("real/output"),
            &f.join("tiny/output"),
        );
    }

    #[test]
    fn tiny_input_db_matches_the_real_one() {
        let f = fixtures();
        assert_same_headers(
            &INPUT_DB_TABLES,
            &f.join("real/input-db"),
            &f.join("tiny/input-db"),
        );
    }

    #[test]
    fn bad_header_variant_differs_only_in_investments() {
        let f = fixtures();
        let others: Vec<&str> = OUTPUT_TABLES
            .into_iter()
            .filter(|t| *t != "investments.csv")
            .collect();
        let variant = f.join("tiny-variants/bad-header-output");
        assert_same_headers(&others, &f.join("tiny/output"), &variant);
        assert_ne!(
            header(&variant.join("investments.csv")),
            header(&f.join("tiny/output/investments.csv"))
        );
    }
}
