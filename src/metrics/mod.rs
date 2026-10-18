//! Every number of the views, for one selection of lists (`docs/metrics.md`).
//!
//! Sums run in `f64`, in file order, and are never rounded.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::model::{Fund, Holding, Model};

/// The lists a request selected, and the companies they name together: a company in two
/// selected lists counts once.
#[derive(Debug, Clone)]
pub struct Selection<'a> {
    pub lists: Vec<String>,
    companies: HashSet<&'a str>,
}

impl<'a> Selection<'a> {
    /// `lists` must be target lists; the caller checks it ([`check_lists`]).
    pub fn new(model: &'a Model, lists: Vec<String>) -> Self {
        let companies = model
            .company_lists
            .iter()
            .filter(|(_, of)| of.iter().any(|l| lists.contains(l)))
            .map(|(company, _)| company.as_str())
            .collect();
        Self { lists, companies }
    }

    pub fn listed(&self, holding: &Holding) -> bool {
        holding
            .investee
            .as_deref()
            .is_some_and(|i| self.companies.contains(i))
    }

    pub fn names(&self, company: &str) -> bool {
        self.companies.contains(company)
    }
}

/// The selection a `lists` parameter asks for: the run's target lists when absent; otherwise
/// the comma-separated names, each a target list.
pub fn check_lists(model: &Model, parameter: Option<&str>) -> Result<Vec<String>, String> {
    let Some(parameter) = parameter else {
        return Ok(model.target_lists.clone());
    };
    let mut lists: Vec<String> = Vec::new();
    for name in parameter.split(',') {
        if name.is_empty() {
            return Err(format!(
                "`lists` is \"{parameter}\": it is a comma-separated list of names, with no empty \
                 name"
            ));
        }
        if !model.target_lists.iter().any(|t| t == name) {
            let known = if model.lists.iter().any(|l| l.name == name) {
                "is not a target list of the run: the output holds only the companies of the \
                 target lists, so its figures would be silently incomplete"
            } else {
                "is not a list of the input database"
            };
            return Err(format!(
                "`{name}` {known}; the target lists are {}",
                model.target_lists.join(", ")
            ));
        }
        if !lists.iter().any(|l| l == name) {
            lists.push(name.to_owned());
        }
    }
    Ok(lists)
}

/// The figures of one fund (`docs/metrics.md` § Per fund).
#[derive(Debug, Clone, PartialEq)]
pub struct FundFigures<'a> {
    pub exposure: Option<f64>,
    pub exposure_pct: Option<f64>,
    pub exposure_eur: Option<f64>,
    pub holdings: usize,
    pub companies: BTreeSet<&'a str>,
    /// Listed holdings without an adjusted value (only when `adjusted_values.csv` is present).
    pub uncovered: Vec<i64>,
    /// Listed holdings left out of `exposure`: their currency is not the fund's net-assets one.
    pub foreign: Vec<i64>,
}

pub fn fund_figures<'a>(
    model: &Model,
    fund: &Fund,
    holdings: &[&'a Holding],
    selection: &Selection,
) -> FundFigures<'a> {
    let adjusted = model.has("adjusted_values.csv");
    let mut exposure = 0.0;
    let mut exposure_eur = 0.0;
    let mut figures = FundFigures {
        exposure: None,
        exposure_pct: None,
        exposure_eur: None,
        holdings: 0,
        companies: BTreeSet::new(),
        uncovered: Vec::new(),
        foreign: Vec::new(),
    };
    for holding in holdings.iter().filter(|h| selection.listed(h)) {
        figures.holdings += 1;
        if let Some(investee) = holding.investee.as_deref() {
            figures.companies.insert(investee);
        }
        if fund.currency.is_some() && holding.currency == fund.currency {
            exposure += holding.market_value.unwrap_or(0.0);
        } else if fund.currency.is_some() {
            figures.foreign.push(holding.id);
        }
        match holding.market_value_eur {
            Some(value) => exposure_eur += value,
            None if adjusted => figures.uncovered.push(holding.id),
            None => {}
        }
    }
    if fund.currency.is_some() {
        figures.exposure = Some(exposure);
        figures.exposure_pct = fund
            .total_net_assets
            .filter(|tna| *tna != 0.0)
            .map(|tna| exposure / tna);
    }
    // Unknown, not zero, when no listed holding of the fund has an adjusted value.
    let any_covered = figures.uncovered.len() < figures.holdings || figures.holdings == 0;
    if adjusted && any_covered {
        figures.exposure_eur = Some(exposure_eur);
    }
    figures
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Covered {
    pub funds: usize,
    pub exposure_eur: f64,
    pub total_net_assets_eur: f64,
}

/// The figures of a banking group or a fund group (`docs/metrics.md` § Per banking group).
#[derive(Debug, Clone, PartialEq)]
pub struct GroupFigures<'a> {
    pub funds: usize,
    pub exposure_eur: Option<f64>,
    pub total_net_assets_eur: Option<f64>,
    pub exposure_pct: Option<f64>,
    pub covered: Covered,
    pub holdings: usize,
    pub companies: BTreeSet<&'a str>,
}

pub fn group_figures<'a>(
    model: &Model,
    fund_ids: &[i64],
    per_fund: &HashMap<i64, FundFigures<'a>>,
) -> GroupFigures<'a> {
    let mut group = GroupFigures {
        funds: fund_ids.len(),
        exposure_eur: None,
        total_net_assets_eur: None,
        exposure_pct: None,
        covered: Covered::default(),
        holdings: 0,
        companies: BTreeSet::new(),
    };
    for id in fund_ids {
        let (Some(fund), Some(figures)) = (model.fund(*id), per_fund.get(id)) else {
            continue;
        };
        group.holdings += figures.holdings;
        group.companies.extend(figures.companies.iter().copied());
        if let Some(value) = figures.exposure_eur {
            *group.exposure_eur.get_or_insert(0.0) += value;
        }
        if let Some(value) = fund.total_net_assets_eur {
            *group.total_net_assets_eur.get_or_insert(0.0) += value;
        }
        if let (Some(exposure), Some(assets)) = (figures.exposure_eur, fund.total_net_assets_eur) {
            group.covered.funds += 1;
            group.covered.exposure_eur += exposure;
            group.covered.total_net_assets_eur += assets;
        }
    }
    if group.covered.funds > 0 && group.covered.total_net_assets_eur != 0.0 {
        group.exposure_pct = Some(group.covered.exposure_eur / group.covered.total_net_assets_eur);
    }
    group
}

/// The figures of every fund for one selection, by fund ID.
pub fn all_funds<'a>(model: &'a Model, selection: &Selection) -> HashMap<i64, FundFigures<'a>> {
    let by_fund = crate::model::holdings_by_fund(model);
    model
        .funds
        .iter()
        .map(|fund| {
            let holdings = by_fund.get(&fund.id).map(Vec::as_slice).unwrap_or_default();
            (fund.id, fund_figures(model, fund, holdings, selection))
        })
        .collect()
}

/// The figures of one company over every fund holding it (`docs/metrics.md` § Per company).
#[derive(Debug, Clone, PartialEq)]
pub struct CompanyFigures<'a> {
    pub name: &'a str,
    pub exposure_eur: Option<f64>,
    pub funds: BTreeSet<i64>,
    /// `None` when `banking_groups_to_funds.csv` is absent.
    pub banking_groups: Option<BTreeSet<&'a str>>,
    pub holdings: Vec<&'a Holding>,
}

/// Every listed company that is held, in order of first holding.
pub fn companies<'a>(model: &'a Model, selection: &Selection) -> Vec<CompanyFigures<'a>> {
    let mut order: Vec<&'a str> = Vec::new();
    let mut held: HashMap<&'a str, Vec<&'a Holding>> = HashMap::new();
    for holding in model.holdings.iter().filter(|h| selection.listed(h)) {
        let name = holding
            .investee
            .as_deref()
            .expect("a listed holding has an investee");
        held.entry(name)
            .or_insert_with(|| {
                order.push(name);
                Vec::new()
            })
            .push(holding);
    }
    order
        .into_iter()
        .map(|name| company_figures(model, name, held.remove(name).unwrap_or_default()))
        .collect()
}

pub fn company_figures<'a>(
    model: &'a Model,
    name: &'a str,
    holdings: Vec<&'a Holding>,
) -> CompanyFigures<'a> {
    let covered: Vec<f64> = holdings.iter().filter_map(|h| h.market_value_eur).collect();
    let exposure_eur = (model.has("adjusted_values.csv")
        && (!covered.is_empty() || holdings.is_empty()))
    .then(|| covered.iter().sum());
    let funds: BTreeSet<i64> = holdings.iter().filter_map(|h| h.fund_id).collect();
    let banking_groups = model.banking_groups.as_ref().map(|groups| {
        groups
            .iter()
            .filter(|g| g.fund_ids.iter().any(|id| funds.contains(id)))
            .map(|g| g.name.as_str())
            .collect()
    });
    CompanyFigures {
        name,
        exposure_eur,
        funds,
        banking_groups,
        holdings,
    }
}

/// How many listed holdings entered the EUR figures (`docs/metrics.md` § Coverage).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Coverage {
    pub holdings: usize,
    pub without_adjusted_value: usize,
}

pub fn coverage<'a>(holdings: impl IntoIterator<Item = &'a Holding>) -> Coverage {
    let mut coverage = Coverage {
        holdings: 0,
        without_adjusted_value: 0,
    };
    for holding in holdings {
        coverage.holdings += 1;
        if holding.market_value_eur.is_none() {
            coverage.without_adjusted_value += 1;
        }
    }
    coverage
}

#[cfg(test)]
mod tests;
