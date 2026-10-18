//! The views: the shapes the frontends read (`docs/api.md` § Views), computed by
//! [`crate::metrics`] for one selection of lists.
//!
//! Field names are a stable contract, `snake_case`; an unknown value is `null`, never left out.

mod shapes;

use std::collections::{BTreeSet, HashMap};

use crate::catalog::{self, Class};
use crate::dataset::sample;
use crate::error::ApiError;
use crate::metrics::{
    self, CompanyFigures, Coverage, FundFigures, GroupFigures, Selection, all_funds, group_figures,
};
use crate::model::{Fund, Group, Holding, Model};

pub use shapes::*;

/// Every figure that depends on the selection, computed once per request.
struct Context<'a> {
    model: &'a Model,
    selection: Selection<'a>,
    funds: HashMap<i64, FundFigures<'a>>,
    /// The figures of every fund for each selected list alone, for `by_list`.
    per_list: Vec<(String, HashMap<i64, FundFigures<'a>>)>,
}

impl<'a> Context<'a> {
    fn new(model: &'a Model, lists: Vec<String>) -> Self {
        let selection = Selection::new(model, lists);
        let funds = all_funds(model, &selection);
        let per_list = selection
            .lists
            .iter()
            .map(|list| {
                let alone = Selection::new(model, vec![list.clone()]);
                (list.clone(), all_funds(model, &alone))
            })
            .collect();
        Self {
            model,
            selection,
            funds,
            per_list,
        }
    }

    fn listed(&self) -> impl Iterator<Item = &'a Holding> + '_ {
        self.model
            .holdings
            .iter()
            .filter(|h| self.selection.listed(h))
    }

    fn listed_of_funds<'b>(&'b self, ids: &'b [i64]) -> impl Iterator<Item = &'a Holding> + 'b {
        self.listed()
            .filter(move |h| h.fund_id.is_some_and(|id| ids.contains(&id)))
    }

    fn envelope<T>(&self, data: T, coverage: Coverage, warnings: Vec<String>) -> Envelope<T> {
        Envelope {
            lists: self.selection.lists.clone(),
            data,
            coverage: CoverageView {
                holdings: coverage.holdings,
                without_adjusted_value: coverage.without_adjusted_value,
            },
            warnings,
        }
    }

    fn fund(&self, fund: &Fund) -> FundView {
        let f = &self.funds[&fund.id];
        FundView {
            fund_id: fund.id,
            name: fund.name.clone(),
            report: fund.report.clone(),
            report_date: fund.report_date.clone(),
            format: fund.format.clone(),
            management_company: fund.management_company.clone(),
            investment_managers: fund.investment_managers.clone(),
            fund_group: fund.fund_group.clone(),
            banking_groups: fund.banking_groups.clone(),
            sfdr: fund.sfdr.clone(),
            currency: fund.currency.clone(),
            total_net_assets: fund.total_net_assets,
            total_net_assets_eur: fund.total_net_assets_eur,
            exposure: f.exposure,
            exposure_pct: f.exposure_pct,
            exposure_eur: f.exposure_eur,
            holdings: f.holdings,
            companies: f.companies.len(),
            by_list: ByList(
                self.per_list
                    .iter()
                    .map(|(list, figures)| {
                        let f = &figures[&fund.id];
                        (
                            list.clone(),
                            FundListFigures {
                                exposure: f.exposure,
                                exposure_pct: f.exposure_pct,
                                exposure_eur: f.exposure_eur,
                                holdings: f.holdings,
                            },
                        )
                    })
                    .collect(),
            ),
        }
    }

    fn group(&self, group: &Group, banking: bool) -> GroupView {
        let g = group_figures(self.model, &group.fund_ids, &self.funds);
        GroupView {
            name: group.name.clone(),
            details: banking.then(|| {
                group.details.as_ref().map(|details| {
                    details
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone().into()))
                        .collect()
                })
            }),
            funds: g.funds,
            total_net_assets_eur: g.total_net_assets_eur,
            exposure_eur: g.exposure_eur,
            exposure_pct: g.exposure_pct,
            covered: CoveredView {
                funds: g.covered.funds,
                exposure_eur: g.covered.exposure_eur,
                total_net_assets_eur: g.covered.total_net_assets_eur,
            },
            holdings: g.holdings,
            companies: g.companies.len(),
            by_list: ByList(
                self.per_list
                    .iter()
                    .map(|(list, figures)| {
                        let g: GroupFigures = group_figures(self.model, &group.fund_ids, figures);
                        (
                            list.clone(),
                            GroupListFigures {
                                exposure_eur: g.exposure_eur,
                                exposure_pct: g.exposure_pct,
                                holdings: g.holdings,
                            },
                        )
                    })
                    .collect(),
            ),
        }
    }

    fn company(&self, c: &CompanyFigures) -> CompanyView {
        CompanyView {
            name: c.name.to_owned(),
            lists: self.lists_of(c.name),
            exposure_eur: c.exposure_eur,
            funds: c.funds.len(),
            banking_groups: c.banking_groups.as_ref().map(BTreeSet::len),
            holdings: c.holdings.len(),
        }
    }

    fn lists_of(&self, company: &str) -> Vec<String> {
        self.model
            .company_lists
            .get(company)
            .cloned()
            .unwrap_or_default()
    }

    /// The warnings about the figures of `funds`: holdings left out of `exposure` or of the EUR
    /// amounts, funds without net assets.
    fn figure_warnings(&self, funds: &[i64]) -> Vec<String> {
        let mut warnings = Vec::new();
        let mut foreign = Vec::new();
        let mut uncovered = Vec::new();
        let mut listed = 0;
        let mut without_assets = Vec::new();
        for id in funds {
            let (Some(fund), Some(f)) = (self.model.fund(*id), self.funds.get(id)) else {
                continue;
            };
            listed += f.holdings;
            for holding_id in &f.foreign {
                let currency = self
                    .model
                    .holdings
                    .iter()
                    .find(|h| h.id == *holding_id)
                    .and_then(|h| h.currency.clone())
                    .unwrap_or_else(|| "no currency".into());
                foreign.push(format!(
                    "{holding_id} ({currency}, fund {} in {})",
                    fund.id,
                    fund.currency.as_deref().unwrap_or_default()
                ));
            }
            uncovered.extend(f.uncovered.iter().map(i64::to_string));
            if fund.currency.is_none() {
                without_assets.push(fund.id.to_string());
            }
        }
        if !foreign.is_empty() {
            warnings.push(format!(
                "{} in a currency other than their fund's net assets {} left out of `exposure` \
                 and `exposure_pct` (they are in the EUR amounts): investment {}",
                count(foreign.len(), "listed holding is", "listed holdings are"),
                if foreign.len() == 1 {
                    "and is"
                } else {
                    "and are"
                },
                sample(&foreign)
            ));
        }
        if !uncovered.is_empty() {
            warnings.push(format!(
                "{} of {listed} listed holdings {} no adjusted value and {} left out of the EUR \
                 amounts: investment {}",
                uncovered.len(),
                if uncovered.len() == 1 { "has" } else { "have" },
                if uncovered.len() == 1 { "is" } else { "are" },
                sample(&uncovered)
            ));
        }
        if !without_assets.is_empty() {
            warnings.push(format!(
                "{} no net assets in the output, so `exposure` and `exposure_pct` are null: fund \
                 {}",
                count(without_assets.len(), "fund has", "funds have"),
                sample(&without_assets)
            ));
        }
        warnings
    }
}

fn count(n: usize, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("1 {singular}")
    } else {
        format!("{n} {plural}")
    }
}

/// The warning of each additional file in `files` that is absent, with what is lost.
fn absent(model: &Model, files: &[&str]) -> Vec<String> {
    files
        .iter()
        .filter(|file| !model.has(file))
        .map(|file| {
            let effect = catalog::tables_of(Class::Additional)
                .find(|t| t.file == *file)
                .and_then(|t| t.when_absent)
                .expect("an additional catalogue file");
            format!("`{file}` is not in the additional source: {effect}")
        })
        .collect()
}

fn not_available(file: &str, what: &str) -> ApiError {
    ApiError {
        status: axum::http::StatusCode::SERVICE_UNAVAILABLE,
        message: format!("{what} need `{file}`, which is not in the additional source"),
    }
}

pub fn lists(model: &Model, selected: Vec<String>) -> Envelope<Vec<ListView>> {
    let cx = Context::new(model, selected);
    let data = model
        .lists
        .iter()
        .map(|l| ListView {
            name: l.name.clone(),
            institution: l.institution.clone(),
            date: l.date.clone(),
            companies: l.companies,
            in_target: model.target_lists.contains(&l.name),
        })
        .collect();
    cx.envelope(data, metrics::coverage(cx.listed()), Vec::new())
}

pub fn reports(model: &Model, selected: Vec<String>) -> Envelope<Vec<ReportView>> {
    let cx = Context::new(model, selected);
    let data = model
        .reports
        .iter()
        .map(|r| ReportView {
            report: r.report.clone(),
            date: r.date.clone(),
            format: r.format.clone(),
            funds: model
                .funds
                .iter()
                .filter(|f| f.report.as_ref() == Some(&r.report))
                .count(),
            holdings: cx
                .listed()
                .filter(|h| h.report.as_ref() == Some(&r.report))
                .count(),
        })
        .collect();
    let warnings = absent(model, &["reports.csv"]);
    cx.envelope(data, metrics::coverage(cx.listed()), warnings)
}

const FUND_FILES: [&str; 5] = [
    "reports.csv",
    "fund_grouping.csv",
    "banking_groups_to_funds.csv",
    "adjusted_values.csv",
    "adjusted_fund_assets.csv",
];

pub fn funds(model: &Model, selected: Vec<String>) -> Envelope<Vec<FundView>> {
    let cx = Context::new(model, selected);
    let data = model.funds.iter().map(|f| cx.fund(f)).collect();
    let ids: Vec<i64> = model.funds.iter().map(|f| f.id).collect();
    let mut warnings = absent(model, &FUND_FILES);
    warnings.extend(cx.figure_warnings(&ids));
    cx.envelope(data, metrics::coverage(cx.listed()), warnings)
}

fn find_fund(model: &Model, id: i64) -> Result<&Fund, ApiError> {
    model
        .fund(id)
        .ok_or_else(|| ApiError::not_found(format!("there is no fund with ID {id} in the output")))
}

pub fn fund(
    model: &Model,
    selected: Vec<String>,
    id: i64,
) -> Result<Envelope<FundDetail>, ApiError> {
    let fund = find_fund(model, id)?;
    let cx = Context::new(model, selected);
    let data = FundDetail {
        fund: cx.fund(fund),
        assets_history: fund
            .assets_history
            .iter()
            .map(|r| AssetsView {
                date: r.date.clone(),
                total_assets: r.total_assets,
                total_liabilities: r.total_liabilities,
                total_net_assets: r.total_net_assets,
                currency: r.currency.clone(),
                report: r.report.clone(),
                report_page: r.report_page,
            })
            .collect(),
        name_changes: fund
            .name_changes
            .iter()
            .map(|c| NameChangeView {
                from: c.from.clone(),
                type_of_event: c.type_of_event.clone(),
                old_name: c.old_name.clone(),
                report: c.report.clone(),
                report_page: c.report_page,
            })
            .collect(),
    };
    let ids = [id];
    let mut warnings = absent(model, &FUND_FILES);
    warnings.extend(cx.figure_warnings(&ids));
    let coverage = metrics::coverage(cx.listed().filter(|h| h.fund_id == Some(id)));
    Ok(cx.envelope(data, coverage, warnings))
}

pub fn fund_holdings(
    model: &Model,
    selected: Vec<String>,
    id: i64,
) -> Result<Envelope<Vec<HoldingView>>, ApiError> {
    find_fund(model, id)?;
    let cx = Context::new(model, selected);
    let holdings: Vec<&Holding> = cx.listed().filter(|h| h.fund_id == Some(id)).collect();
    let data = holdings
        .iter()
        .map(|h| HoldingView {
            investment_id: h.id,
            report: h.report.clone(),
            report_page: h.report_page,
            triggering_text: h.triggering_text.clone(),
            investee: h.investee.clone(),
            lists: h
                .investee
                .as_deref()
                .map(|i| cx.lists_of(i))
                .unwrap_or_default(),
            financial_instrument: h.financial_instrument.clone(),
            nominal_quantity: h.nominal_quantity,
            market_value: h.market_value,
            currency: h.currency.clone(),
            pct_net_assets: h.pct_net_assets,
            market_value_eur: h.market_value_eur,
            maturity: h.maturity.clone(),
            interest_rate: h.interest_rate,
        })
        .collect();
    let mut warnings = absent(model, &["adjusted_values.csv"]);
    warnings.extend(cx.figure_warnings(&[id]));
    Ok(cx.envelope(data, metrics::coverage(holdings), warnings))
}

/// Banking groups (`banking = true`) or fund groups.
fn groups_of(model: &Model, banking: bool) -> Result<&[Group], ApiError> {
    let (groups, file, what) = if banking {
        (
            &model.banking_groups,
            "banking_groups_to_funds.csv",
            "banking groups",
        )
    } else {
        (&model.fund_groups, "fund_grouping.csv", "fund groups")
    };
    groups
        .as_deref()
        .ok_or_else(|| not_available(file, &format!("the {what}")))
}

fn group_files(banking: bool) -> &'static [&'static str] {
    if banking {
        &[
            "banking_groups.csv",
            "adjusted_values.csv",
            "adjusted_fund_assets.csv",
        ]
    } else {
        &["adjusted_values.csv", "adjusted_fund_assets.csv"]
    }
}

pub fn groups(
    model: &Model,
    selected: Vec<String>,
    banking: bool,
) -> Result<Envelope<Vec<GroupView>>, ApiError> {
    let groups = groups_of(model, banking)?;
    let cx = Context::new(model, selected);
    let data = groups.iter().map(|g| cx.group(g, banking)).collect();
    let mut members: Vec<i64> = groups.iter().flat_map(|g| g.fund_ids.clone()).collect();
    members.sort_unstable();
    members.dedup();
    let mut warnings = absent(model, group_files(banking));
    warnings.extend(cx.figure_warnings(&members));
    let coverage = metrics::coverage(cx.listed_of_funds(&members).collect::<Vec<_>>());
    Ok(cx.envelope(data, coverage, warnings))
}

pub fn group(
    model: &Model,
    selected: Vec<String>,
    banking: bool,
    name: &str,
) -> Result<Envelope<GroupDetail>, ApiError> {
    let groups = groups_of(model, banking)?;
    let group = groups.iter().find(|g| g.name == name).ok_or_else(|| {
        ApiError::not_found(format!(
            "there is no {} `{name}`; the groups are {}",
            if banking {
                "banking group"
            } else {
                "fund group"
            },
            groups
                .iter()
                .map(|g| g.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })?;
    let cx = Context::new(model, selected);
    let members: Vec<FundView> = group
        .fund_ids
        .iter()
        .filter_map(|id| model.fund(*id))
        .map(|f| cx.fund(f))
        .collect();
    let holdings: Vec<&Holding> = cx.listed_of_funds(&group.fund_ids).collect();
    let mut by_company: Vec<CompanyFigures> = Vec::new();
    for holding in &holdings {
        let name = holding.investee.as_deref().expect("listed");
        match by_company.iter_mut().find(|c| c.name == name) {
            Some(c) => c.holdings.push(holding),
            None => by_company.push(CompanyFigures {
                name,
                exposure_eur: None,
                funds: BTreeSet::new(),
                banking_groups: None,
                holdings: vec![holding],
            }),
        }
    }
    let mut top_companies: Vec<CompanyView> = by_company
        .into_iter()
        .map(|c| cx.company(&metrics::company_figures(model, c.name, c.holdings)))
        .collect();
    top_companies.sort_by(|a, b| {
        b.exposure_eur
            .partial_cmp(&a.exposure_eur)
            .expect("amounts are finite")
            .then_with(|| a.name.cmp(&b.name))
    });
    let data = GroupDetail {
        group: cx.group(group, banking),
        members,
        top_companies,
    };
    let mut warnings = absent(model, group_files(banking));
    warnings.extend(cx.figure_warnings(&group.fund_ids));
    Ok(cx.envelope(data, metrics::coverage(holdings), warnings))
}

const COMPANY_FILES: [&str; 2] = ["adjusted_values.csv", "banking_groups_to_funds.csv"];

pub fn companies(model: &Model, selected: Vec<String>) -> Envelope<Vec<CompanyView>> {
    let cx = Context::new(model, selected);
    let data = metrics::companies(model, &cx.selection)
        .iter()
        .map(|c| cx.company(c))
        .collect();
    cx.envelope(
        data,
        metrics::coverage(cx.listed()),
        absent(model, &COMPANY_FILES),
    )
}

pub fn company(
    model: &Model,
    selected: Vec<String>,
    name: &str,
) -> Result<Envelope<CompanyDetail>, ApiError> {
    let cx = Context::new(model, selected);
    if !cx.selection.names(name) {
        return Err(ApiError::not_found(format!(
            "`{name}` is not a company of the lists {}",
            cx.selection.lists.join(", ")
        )));
    }
    let holdings: Vec<&Holding> = cx
        .listed()
        .filter(|h| h.investee.as_deref() == Some(name))
        .collect();
    let figures = metrics::company_figures(model, name_ref(model, name), holdings.clone());
    let held_by = holdings
        .iter()
        .map(|h| {
            let fund = h.fund_id.and_then(|id| model.fund(id));
            HeldBy {
                fund_id: h.fund_id,
                fund_name: fund.and_then(|f| f.name.clone()),
                banking_groups: fund.map(|f| f.banking_groups.clone()).unwrap_or_default(),
                investment_id: h.id,
                market_value: h.market_value,
                currency: h.currency.clone(),
                market_value_eur: h.market_value_eur,
            }
        })
        .collect();
    let data = CompanyDetail {
        company: cx.company(&figures),
        held_by,
    };
    Ok(cx.envelope(
        data,
        metrics::coverage(holdings),
        absent(model, &COMPANY_FILES),
    ))
}

/// `name` borrowed from the model, so that the figures can outlive the request's path string.
fn name_ref<'a>(model: &'a Model, name: &str) -> &'a str {
    model
        .company_lists
        .get_key_value(name)
        .map(|(k, _)| k.as_str())
        .expect("a selected company is in the input database")
}

#[cfg(test)]
mod tests;
