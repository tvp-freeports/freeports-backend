//! The catalogue itself: every file of every class (`docs/data-sources.md`).

use super::Kind::{Integer as I, Number as N, Text as T};
use super::{Class, TableSpec};

pub const ADD_INFOS_FILE: &str = "investments_add_infos.yaml";
pub const METADATA_FILE: &str = "metadata.yaml";
pub const RUN_FILE: &str = "run.json";
pub const REPLAY_FILE: &str = "replay.json";
pub const ADDITIONAL_FILE: &str = "additional.json";

pub static TABLES: &[TableSpec] = &[
    // output — written by `freeports`, every table always present (header-only when empty).
    TableSpec {
        class: Class::Output,
        name: "investments",
        file: "investments.csv",
        columns: &[
            ("ID", I),
            ("Report", T),
            ("Report page", I),
            ("Triggering text", T),
            ("Investee", T),
            ("Financial instrument", T),
            ("Nominal/Quantity", N),
            ("Market value", N),
            ("Currency", T),
            ("% net assets", N),
            ("Fund ID", I),
            ("Acquisition cost", N),
            ("Acquisition currency", T),
        ],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "funds",
        file: "funds.csv",
        columns: &[
            ("ID", I),
            ("Report", T),
            ("Report page", I),
            ("Name", T),
            ("Managment company ID", I),
        ],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "funds_assets",
        file: "funds_assets.csv",
        columns: &[
            ("ID", I),
            ("Report", T),
            ("Report page", I),
            ("Fund ID", I),
            ("Date", T),
            ("Total assets", N),
            ("Total liabilities", N),
            ("Total net assets", N),
            ("Currency", T),
        ],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "funds_sfdr_classification",
        file: "funds_sfdr_classification.csv",
        columns: &[
            ("Fund ID", I),
            ("SFDR classification", T),
            ("Report page", I),
            ("Report", T),
        ],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "funds_esg_indicators",
        file: "funds_esg_indicators.csv",
        columns: &[
            ("Fund ID", I),
            ("Indicator", T),
            ("Value", T),
            ("Report page", I),
            ("Report", T),
        ],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "assets_managers",
        file: "assets_managers.csv",
        columns: &[("ID", I), ("Report", T), ("Report page", I), ("Name", T)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "investments_managers_to_funds",
        file: "investments_managers_to_funds.csv",
        columns: &[("Investment manager ID", I), ("Fund ID", I)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "funds_change_name",
        file: "funds_change_name.csv",
        columns: &[
            ("ID", I),
            ("Report", T),
            ("Report page", I),
            ("Fund ID", I),
            ("From", T),
            ("Type of event", T),
            ("Old name", T),
        ],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::Output,
        name: "log",
        file: ".log.csv",
        columns: &[
            ("Report", T),
            ("Page", T),
            ("Activity", T),
            ("First coord ref", T),
            ("Second coord ref", T),
            ("First coord", T),
            ("Second coord", T),
            ("Level", T),
            ("Message", T),
        ],
        extra_columns: false,
        // The run's diagnostic log is not data the views use; whoever publishes a run may leave
        // it out.
        when_absent: Some("the run's diagnostic log is not served"),
    },
    // input-db
    TableSpec {
        class: Class::InputDb,
        name: "companies",
        file: "companies/companies.csv",
        columns: &[("Name", T), ("Bud", T), ("Regex", T)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::InputDb,
        name: "companies_additional_buds",
        file: "companies/companies_additional_buds.csv",
        columns: &[("Company name", T), ("Bud", T)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::InputDb,
        name: "companies_additional_regexs",
        file: "companies/companies_additional_regexs.csv",
        columns: &[("Company name", T), ("Regex", T)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::InputDb,
        name: "markets",
        file: "companies/markets.csv",
        columns: &[("Name", T)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::InputDb,
        name: "tickers",
        file: "companies/tickers.csv",
        columns: &[("Company name", T), ("Symbol", T), ("Market name", T)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::InputDb,
        name: "lists",
        file: "lists/lists.csv",
        columns: &[("Name", T), ("Institution", T), ("Date", T)],
        extra_columns: false,
        when_absent: None,
    },
    TableSpec {
        class: Class::InputDb,
        name: "company_to_list",
        file: "lists/company_to_list.csv",
        columns: &[("List name", T), ("Company name", T)],
        extra_columns: false,
        when_absent: None,
    },
    // additional — hand-made, every file optional, keyed by the run's IDs.
    TableSpec {
        class: Class::Additional,
        name: "reports",
        file: "reports.csv",
        columns: &[("Report", T), ("Date", T), ("Format", T)],
        extra_columns: false,
        when_absent: Some("report dates and formats are not available"),
    },
    TableSpec {
        class: Class::Additional,
        name: "fund_grouping",
        file: "fund_grouping.csv",
        columns: &[("Fund group", T), ("Fund ID", I)],
        extra_columns: false,
        when_absent: Some("fund groups are not available"),
    },
    TableSpec {
        class: Class::Additional,
        name: "banking_groups",
        file: "banking_groups.csv",
        columns: &[("Name", T)],
        extra_columns: true,
        when_absent: Some(
            "banking groups have no details beyond the names in banking_groups_to_funds.csv",
        ),
    },
    TableSpec {
        class: Class::Additional,
        name: "banking_groups_to_funds",
        file: "banking_groups_to_funds.csv",
        columns: &[("Banking group", T), ("Fund ID", I)],
        extra_columns: false,
        when_absent: Some("banking groups are not available"),
    },
    TableSpec {
        class: Class::Additional,
        name: "adjusted_values",
        file: "adjusted_values.csv",
        columns: &[("Investment ID", I), ("Market value", N)],
        extra_columns: false,
        when_absent: Some("amounts in the market-value currency are not available"),
    },
    TableSpec {
        class: Class::Additional,
        name: "adjusted_fund_assets",
        file: "adjusted_fund_assets.csv",
        columns: &[("Fund ID", I), ("Total net assets", N)],
        extra_columns: false,
        when_absent: Some("percentages of banking groups and fund groups are not available"),
    },
];

/// The catalogue entry of `class`/`name`.
pub fn table(class: Class, name: &str) -> Option<&'static TableSpec> {
    TABLES.iter().find(|t| t.class == class && t.name == name)
}

pub fn tables_of(class: Class) -> impl Iterator<Item = &'static TableSpec> {
    TABLES.iter().filter(move |t| t.class == class)
}

/// Every file name of the additional class, in catalogue order, `additional.json` first.
pub fn additional_files() -> Vec<&'static str> {
    std::iter::once(ADDITIONAL_FILE)
        .chain(tables_of(Class::Additional).map(|t| t.file))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_and_files_are_unique_within_a_class() {
        for class in Class::ALL {
            let specs: Vec<_> = tables_of(class).collect();
            let names: HashSet<_> = specs.iter().map(|t| t.name).collect();
            let files: HashSet<_> = specs.iter().map(|t| t.file).collect();
            assert_eq!(names.len(), specs.len(), "{class}");
            assert_eq!(files.len(), specs.len(), "{class}");
        }
    }

    #[test]
    fn every_additional_file_is_optional() {
        assert!(tables_of(Class::Additional).all(|t| t.when_absent.is_some()));
    }

    #[test]
    fn the_input_db_is_entirely_required() {
        assert!(tables_of(Class::InputDb).all(|t| t.when_absent.is_none()));
    }

    #[test]
    fn only_banking_groups_take_extra_columns() {
        let extra: Vec<_> = TABLES
            .iter()
            .filter(|t| t.extra_columns)
            .map(|t| t.name)
            .collect();
        assert_eq!(extra, ["banking_groups"]);
    }

    #[test]
    fn lookup_by_class_and_name() {
        assert_eq!(table(Class::Output, "funds").unwrap().file, "funds.csv");
        assert!(table(Class::Additional, "funds").is_none());
    }

    #[test]
    fn additional_files_start_with_additional_json() {
        let files = additional_files();
        assert_eq!(files[0], "additional.json");
        assert_eq!(files.len(), 7);
    }
}
