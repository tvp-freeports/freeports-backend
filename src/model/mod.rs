//! The served data as typed records, built once at startup from the loaded tables: funds with
//! everything the views show about them, holdings with their adjusted value and bond details,
//! list membership, and the groupings of the additional files.
//!
//! Nothing here depends on a list selection; the figures that do are computed per request by
//! [`crate::metrics`].

use std::collections::{BTreeMap, HashMap};

use polars::prelude::*;

use crate::catalog::Class;
use crate::dataset::Dataset;

#[derive(Debug, Clone, PartialEq)]
pub struct Holding {
    pub id: i64,
    pub fund_id: Option<i64>,
    pub report: Option<String>,
    pub report_page: Option<i64>,
    pub triggering_text: Option<String>,
    pub investee: Option<String>,
    pub financial_instrument: Option<String>,
    pub nominal_quantity: Option<f64>,
    pub market_value: Option<f64>,
    pub currency: Option<String>,
    pub pct_net_assets: Option<f64>,
    /// From `adjusted_values.csv`, in the run's market-value currency.
    pub market_value_eur: Option<f64>,
    pub maturity: Option<String>,
    pub interest_rate: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssetsRow {
    pub date: Option<String>,
    pub total_assets: Option<f64>,
    pub total_liabilities: Option<f64>,
    pub total_net_assets: Option<f64>,
    pub currency: Option<String>,
    pub report: Option<String>,
    pub report_page: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NameChange {
    pub from: Option<String>,
    pub type_of_event: Option<String>,
    pub old_name: Option<String>,
    pub report: Option<String>,
    pub report_page: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Fund {
    pub id: i64,
    pub name: Option<String>,
    pub report: Option<String>,
    pub report_date: Option<String>,
    pub format: Option<String>,
    pub management_company: Option<String>,
    pub investment_managers: Vec<String>,
    pub fund_group: Option<String>,
    pub banking_groups: Vec<String>,
    pub sfdr: Option<String>,
    /// Currency and amount of the latest `funds_assets` row.
    pub currency: Option<String>,
    pub total_net_assets: Option<f64>,
    /// From `adjusted_fund_assets.csv`.
    pub total_net_assets_eur: Option<f64>,
    /// Every `funds_assets` row of the fund, oldest first.
    pub assets_history: Vec<AssetsRow>,
    pub name_changes: Vec<NameChange>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct List {
    pub name: String,
    pub institution: Option<String>,
    pub date: Option<String>,
    /// Distinct companies of the list.
    pub companies: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub report: String,
    pub date: Option<String>,
    pub format: Option<String>,
}

/// The extra columns of a `banking_groups.csv` row: (column, value).
pub type Details = Vec<(String, Option<String>)>;

/// A banking group or a fund group.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    /// The extra columns of `banking_groups.csv`, in file order; `None` for a group it does not
    /// describe, and always for fund groups.
    pub details: Option<Details>,
    pub fund_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub funds: Vec<Fund>,
    pub holdings: Vec<Holding>,
    pub lists: Vec<List>,
    pub target_lists: Vec<String>,
    /// Every list naming a company, in the order of `lists.csv`.
    pub company_lists: HashMap<String, Vec<String>>,
    pub reports: Vec<Report>,
    /// `None` when `banking_groups_to_funds.csv` is absent.
    pub banking_groups: Option<Vec<Group>>,
    /// `None` when `fund_grouping.csv` is absent.
    pub fund_groups: Option<Vec<Group>>,
    /// Which additional files are present, by file name.
    pub additional_files: Vec<(&'static str, bool)>,
}

impl Model {
    pub fn fund(&self, id: i64) -> Option<&Fund> {
        self.funds.iter().find(|f| f.id == id)
    }

    pub fn has(&self, file: &str) -> bool {
        self.additional_files
            .iter()
            .any(|(name, present)| *name == file && *present)
    }

    pub fn build(d: &Dataset) -> Self {
        let output = |name| d.table(Class::Output, name).expect("required output table");
        let additional = |name| d.table(Class::Additional, name);
        let input_db = |name| {
            d.table(Class::InputDb, name)
                .expect("required input-db table")
        };

        let holdings = holdings(
            output("investments"),
            output("investments_add_infos"),
            additional("adjusted_values"),
        );

        // list membership
        let list_frame = input_db("lists");
        let list_names = texts(list_frame, "Name");
        let membership = input_db("company_to_list");
        let pairs: Vec<(String, String)> = texts(membership, "List name")
            .into_iter()
            .zip(texts(membership, "Company name"))
            .filter_map(|(l, c)| Some((l?, c?)))
            .collect();
        let mut company_lists: HashMap<String, Vec<String>> = HashMap::new();
        let mut lists = Vec::new();
        for ((name, institution), date) in list_names
            .iter()
            .zip(texts(list_frame, "Institution"))
            .zip(texts(list_frame, "Date"))
        {
            let Some(name) = name else { continue };
            let mut companies: Vec<&String> = pairs
                .iter()
                .filter(|(l, _)| l == name)
                .map(|(_, c)| c)
                .collect();
            companies.sort();
            companies.dedup();
            for company in &companies {
                let entry = company_lists.entry((*company).clone()).or_default();
                if !entry.contains(name) {
                    entry.push(name.clone());
                }
            }
            lists.push(List {
                name: name.clone(),
                institution,
                date,
                companies: companies.len(),
            });
        }

        // reports
        let report_rows: HashMap<String, (Option<String>, Option<String>)> = additional("reports")
            .map(|f| {
                texts(f, "Report")
                    .into_iter()
                    .zip(texts(f, "Date").into_iter().zip(texts(f, "Format")))
                    .filter_map(|(r, v)| Some((r?, v)))
                    .collect()
            })
            .unwrap_or_default();
        let funds_frame = output("funds");
        let mut report_names: Vec<String> = Vec::new();
        for report in texts(funds_frame, "Report")
            .into_iter()
            .chain(texts(output("investments"), "Report"))
            .flatten()
        {
            if !report_names.contains(&report) {
                report_names.push(report);
            }
        }
        let reports: Vec<Report> = report_names
            .into_iter()
            .map(|report| {
                let (date, format) = report_rows.get(&report).cloned().unwrap_or_default();
                Report {
                    report,
                    date,
                    format,
                }
            })
            .collect();

        // groupings
        let fund_ids: Vec<i64> = ints(funds_frame, "ID").into_iter().flatten().collect();
        let fund_groups = additional("fund_grouping").map(|f| {
            groups(
                &[],
                texts(f, "Fund group").into_iter().zip(ints(f, "Fund ID")),
                &fund_ids,
            )
        });
        let banking_groups = additional("banking_groups_to_funds").map(|f| {
            let described: Vec<(String, Details)> = additional("banking_groups")
                .map(banking_group_details)
                .unwrap_or_default();
            groups(
                &described,
                texts(f, "Banking group")
                    .into_iter()
                    .zip(ints(f, "Fund ID")),
                &fund_ids,
            )
        });

        let funds = funds(
            d,
            &fund_ids,
            &reports,
            fund_groups.as_deref(),
            banking_groups.as_deref(),
        );

        Self {
            funds,
            holdings,
            lists,
            target_lists: d.target_lists.clone(),
            company_lists,
            reports,
            banking_groups,
            fund_groups,
            additional_files: d.additional_files.clone(),
        }
    }
}

fn holdings(
    investments: &DataFrame,
    add_infos: &DataFrame,
    adjusted: Option<&DataFrame>,
) -> Vec<Holding> {
    let adjusted: HashMap<i64, f64> = adjusted
        .map(|f| {
            ints(f, "Investment ID")
                .into_iter()
                .zip(floats(f, "Market value"))
                .filter_map(|(id, v)| Some((id?, v?)))
                .collect()
        })
        .unwrap_or_default();
    let infos: HashMap<i64, (Option<String>, Option<f64>)> = ints(add_infos, "Investment ID")
        .into_iter()
        .zip(
            texts(add_infos, "maturity")
                .into_iter()
                .zip(floats(add_infos, "interest_rate")),
        )
        .filter_map(|(id, v)| Some((id?, v)))
        .collect();

    let f = investments;
    let ids = ints(f, "ID");
    let fund_ids = ints(f, "Fund ID");
    let reports = texts(f, "Report");
    let pages = ints(f, "Report page");
    let triggering = texts(f, "Triggering text");
    let investees = texts(f, "Investee");
    let instruments = texts(f, "Financial instrument");
    let quantities = floats(f, "Nominal/Quantity");
    let values = floats(f, "Market value");
    let currencies = texts(f, "Currency");
    let pcts = floats(f, "% net assets");
    (0..f.height())
        .filter_map(|i| {
            let id = ids[i]?;
            let (maturity, interest_rate) = infos.get(&id).cloned().unwrap_or_default();
            Some(Holding {
                id,
                fund_id: fund_ids[i],
                report: reports[i].clone(),
                report_page: pages[i],
                triggering_text: triggering[i].clone(),
                investee: investees[i].clone(),
                financial_instrument: instruments[i].clone(),
                nominal_quantity: quantities[i],
                market_value: values[i],
                currency: currencies[i].clone(),
                pct_net_assets: pcts[i],
                market_value_eur: adjusted.get(&id).copied(),
                maturity,
                interest_rate,
            })
        })
        .collect()
}

/// Groups by name in order of first appearance — described groups first, in the order of their
/// description — keeping only funds of the output, each once.
fn groups(
    described: &[(String, Details)],
    rows: impl Iterator<Item = (Option<String>, Option<i64>)>,
    fund_ids: &[i64],
) -> Vec<Group> {
    let mut list: Vec<Group> = described
        .iter()
        .map(|(name, details)| Group {
            name: name.clone(),
            details: Some(details.clone()),
            fund_ids: Vec::new(),
        })
        .collect();
    for (name, fund_id) in rows {
        let Some(name) = name else { continue };
        let index = match list.iter().position(|g| g.name == name) {
            Some(i) => i,
            None => {
                list.push(Group {
                    name,
                    details: None,
                    fund_ids: Vec::new(),
                });
                list.len() - 1
            }
        };
        if let Some(id) = fund_id.filter(|id| fund_ids.contains(id))
            && !list[index].fund_ids.contains(&id)
        {
            list[index].fund_ids.push(id);
        }
    }
    list
}

fn banking_group_details(frame: &DataFrame) -> Vec<(String, Details)> {
    let extra: Vec<(String, Vec<Option<String>>)> = frame
        .get_column_names()
        .into_iter()
        .skip(1)
        .map(|name| (name.to_string(), texts(frame, name.as_str())))
        .collect();
    texts(frame, "Name")
        .into_iter()
        .enumerate()
        .filter_map(|(i, name)| {
            let details = extra
                .iter()
                .map(|(column, values)| (column.clone(), values[i].clone()))
                .collect();
            Some((name?, details))
        })
        .collect()
}

fn funds(
    d: &Dataset,
    fund_ids: &[i64],
    reports: &[Report],
    fund_groups: Option<&[Group]>,
    banking_groups: Option<&[Group]>,
) -> Vec<Fund> {
    let output = |name| d.table(Class::Output, name).expect("required output table");

    let managers: HashMap<i64, String> = {
        let f = output("assets_managers");
        ints(f, "ID")
            .into_iter()
            .zip(texts(f, "Name"))
            .filter_map(|(id, name)| Some((id?, name?)))
            .collect()
    };
    let mut investment_managers: HashMap<i64, Vec<String>> = HashMap::new();
    {
        let f = output("investments_managers_to_funds");
        for (manager, fund) in ints(f, "Investment manager ID")
            .into_iter()
            .zip(ints(f, "Fund ID"))
        {
            if let (Some(name), Some(fund)) = (manager.and_then(|m| managers.get(&m)), fund) {
                let names = investment_managers.entry(fund).or_default();
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
    }
    let mut sfdr: HashMap<i64, String> = HashMap::new();
    {
        let f = output("funds_sfdr_classification");
        for (fund, class) in ints(f, "Fund ID")
            .into_iter()
            .zip(texts(f, "SFDR classification"))
        {
            if let (Some(fund), Some(class)) = (fund, class) {
                sfdr.entry(fund).or_insert(class);
            }
        }
    }
    let mut history: HashMap<i64, Vec<AssetsRow>> = HashMap::new();
    {
        let f = output("funds_assets");
        let fund = ints(f, "Fund ID");
        let date = texts(f, "Date");
        let assets = floats(f, "Total assets");
        let liabilities = floats(f, "Total liabilities");
        let net = floats(f, "Total net assets");
        let currency = texts(f, "Currency");
        let report = texts(f, "Report");
        let page = ints(f, "Report page");
        for i in 0..f.height() {
            let Some(id) = fund[i] else { continue };
            history.entry(id).or_default().push(AssetsRow {
                date: date[i].clone(),
                total_assets: assets[i],
                total_liabilities: liabilities[i],
                total_net_assets: net[i],
                currency: currency[i].clone(),
                report: report[i].clone(),
                report_page: page[i],
            });
        }
        // ISO dates order as text; a row without a date sorts first, so it is never "latest"
        // while a dated row exists. The sort is stable: equal dates keep the file order.
        for rows in history.values_mut() {
            rows.sort_by(|a, b| a.date.cmp(&b.date));
        }
    }
    let mut name_changes: HashMap<i64, Vec<NameChange>> = HashMap::new();
    {
        let f = output("funds_change_name");
        let fund = ints(f, "Fund ID");
        let from = texts(f, "From");
        let event = texts(f, "Type of event");
        let old = texts(f, "Old name");
        let report = texts(f, "Report");
        let page = ints(f, "Report page");
        for i in 0..f.height() {
            let Some(id) = fund[i] else { continue };
            name_changes.entry(id).or_default().push(NameChange {
                from: from[i].clone(),
                type_of_event: event[i].clone(),
                old_name: old[i].clone(),
                report: report[i].clone(),
                report_page: page[i],
            });
        }
    }
    let adjusted_assets: HashMap<i64, f64> = d
        .table(Class::Additional, "adjusted_fund_assets")
        .map(|f| {
            ints(f, "Fund ID")
                .into_iter()
                .zip(floats(f, "Total net assets"))
                .filter_map(|(id, v)| Some((id?, v?)))
                .collect()
        })
        .unwrap_or_default();
    let in_groups = |groups: Option<&[Group]>, id: i64| -> Vec<String> {
        groups
            .unwrap_or_default()
            .iter()
            .filter(|g| g.fund_ids.contains(&id))
            .map(|g| g.name.clone())
            .collect()
    };

    let f = output("funds");
    let names = texts(f, "Name");
    let fund_reports = texts(f, "Report");
    let companies = ints(f, "Managment company ID");
    let ids = ints(f, "ID");
    debug_assert_eq!(ids.iter().flatten().count(), fund_ids.len());
    (0..f.height())
        .filter_map(|i| {
            let id = ids[i]?;
            let report = fund_reports[i].clone();
            let described = report
                .as_ref()
                .and_then(|r| reports.iter().find(|x| &x.report == r));
            let assets_history = history.remove(&id).unwrap_or_default();
            let latest = assets_history.last();
            Some(Fund {
                id,
                name: names[i].clone(),
                report_date: described.and_then(|r| r.date.clone()),
                format: described.and_then(|r| r.format.clone()),
                report,
                management_company: companies[i].and_then(|c| managers.get(&c).cloned()),
                investment_managers: investment_managers.remove(&id).unwrap_or_default(),
                fund_group: in_groups(fund_groups, id).into_iter().next(),
                banking_groups: in_groups(banking_groups, id),
                sfdr: sfdr.remove(&id),
                currency: latest.and_then(|r| r.currency.clone()),
                total_net_assets: latest.and_then(|r| r.total_net_assets),
                total_net_assets_eur: adjusted_assets.get(&id).copied(),
                assets_history,
                name_changes: name_changes.remove(&id).unwrap_or_default(),
            })
        })
        .collect()
}

pub(crate) fn texts(frame: &DataFrame, column: &str) -> Vec<Option<String>> {
    frame
        .column(column)
        .expect("catalogue column")
        .str()
        .expect("text column")
        .into_iter()
        .map(|v| v.map(str::to_owned))
        .collect()
}

pub(crate) fn ints(frame: &DataFrame, column: &str) -> Vec<Option<i64>> {
    frame
        .column(column)
        .expect("catalogue column")
        .i64()
        .expect("integer column")
        .into_iter()
        .collect()
}

pub(crate) fn floats(frame: &DataFrame, column: &str) -> Vec<Option<f64>> {
    frame
        .column(column)
        .expect("catalogue column")
        .f64()
        .expect("number column")
        .into_iter()
        .collect()
}

/// For tests and the views: a map from fund ID to its holdings, in file order.
pub fn holdings_by_fund(model: &Model) -> BTreeMap<i64, Vec<&Holding>> {
    let mut map: BTreeMap<i64, Vec<&Holding>> = BTreeMap::new();
    for h in &model.holdings {
        if let Some(fund) = h.fund_id {
            map.entry(fund).or_default().push(h);
        }
    }
    map
}

#[cfg(test)]
mod tests;
