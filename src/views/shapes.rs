//! The JSON shapes of the views.

use serde::Serialize;
use serde::ser::{SerializeMap, Serializer};
use utoipa::ToSchema;

/// Every view answers this object, so that coverage and warnings travel with the numbers.
#[derive(Debug, Serialize, ToSchema)]
pub struct Envelope<T> {
    /// The lists the figures are for: the `lists` parameter, or the target lists of the run.
    pub lists: Vec<String>,
    /// The view itself.
    pub data: T,
    /// The listed holdings in the scope of the view.
    pub coverage: CoverageView,
    /// What the numbers of this view lack, in words.
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
pub struct CoverageView {
    /// Listed holdings in the scope of the view.
    pub holdings: usize,
    /// Of them, those without an adjusted value, so not in the EUR amounts.
    pub without_adjusted_value: usize,
}

/// A JSON object keyed by list name, in the order of the selection.
#[derive(Debug, Clone, PartialEq)]
pub struct ByList<T>(pub Vec<(String, T)>);

impl<T: Serialize> Serialize for ByList<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (list, value) in &self.0 {
            map.serialize_entry(list, value)?;
        }
        map.end()
    }
}

/// The OpenAPI schema of a [`ByList`]: an object whose values are `T`.
fn by_list<T: ToSchema>() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
    utoipa::openapi::ObjectBuilder::new()
        .description(Some(
            "One entry per selected list, keyed by list name, in the order of the selection",
        ))
        .additional_properties(Some(T::schema()))
        .into()
}

fn fund_by_list() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
    by_list::<FundListFigures>()
}

fn group_by_list() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
    by_list::<GroupListFigures>()
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct ListView {
    pub name: String,
    pub institution: Option<String>,
    pub date: Option<String>,
    /// Distinct companies the list names.
    pub companies: usize,
    /// Whether the run searched this list (only target lists can be selected).
    pub in_target: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct ReportView {
    pub report: String,
    /// From `reports.csv`.
    pub date: Option<String>,
    /// From `reports.csv`.
    pub format: Option<String>,
    /// Funds read from the report.
    pub funds: usize,
    /// Listed holdings read from the report.
    pub holdings: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct FundListFigures {
    /// As `exposure`, for this list alone.
    pub exposure: Option<f64>,
    /// As `exposure_pct`, for this list alone.
    pub exposure_pct: Option<f64>,
    /// As `exposure_eur`, for this list alone.
    pub exposure_eur: Option<f64>,
    /// Holdings of companies of this list.
    pub holdings: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct FundView {
    pub fund_id: i64,
    pub name: Option<String>,
    /// The report the fund was read from.
    pub report: Option<String>,
    /// From `reports.csv`.
    pub report_date: Option<String>,
    /// The format that read the report, from `reports.csv`.
    pub format: Option<String>,
    pub management_company: Option<String>,
    pub investment_managers: Vec<String>,
    /// From `fund_grouping.csv`.
    pub fund_group: Option<String>,
    /// From `banking_groups_to_funds.csv`.
    pub banking_groups: Vec<String>,
    /// SFDR classification (article 6, 8 or 9).
    pub sfdr: Option<String>,
    /// Currency of the latest net assets.
    pub currency: Option<String>,
    /// Latest net assets, in `currency`.
    pub total_net_assets: Option<f64>,
    /// Net assets adjusted to EUR, from `adjusted_fund_assets.csv`.
    pub total_net_assets_eur: Option<f64>,
    /// Market value of the listed holdings in the fund's `currency` (holdings in another currency are left out and warned).
    pub exposure: Option<f64>,
    /// `exposure` / `total_net_assets`.
    pub exposure_pct: Option<f64>,
    /// Adjusted EUR value of the listed holdings, from `adjusted_values.csv`.
    pub exposure_eur: Option<f64>,
    /// Listed holdings.
    pub holdings: usize,
    /// Distinct listed companies held.
    pub companies: usize,
    /// The same figures for each selected list alone.
    #[schema(schema_with = fund_by_list)]
    pub by_list: ByList<FundListFigures>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct AssetsView {
    pub date: Option<String>,
    pub total_assets: Option<f64>,
    pub total_liabilities: Option<f64>,
    pub total_net_assets: Option<f64>,
    pub currency: Option<String>,
    pub report: Option<String>,
    pub report_page: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct NameChangeView {
    pub from: Option<String>,
    pub type_of_event: Option<String>,
    pub old_name: Option<String>,
    pub report: Option<String>,
    pub report_page: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct FundDetail {
    #[serde(flatten)]
    pub fund: FundView,
    /// Every net-assets figure read for the fund, oldest first.
    pub assets_history: Vec<AssetsView>,
    /// Former names of the fund.
    pub name_changes: Vec<NameChangeView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct HoldingView {
    pub investment_id: i64,
    pub report: Option<String>,
    /// The page of the report the holding was read from.
    pub report_page: Option<i64>,
    /// The text of the report that named the investee.
    pub triggering_text: Option<String>,
    /// The listed company, as named in the input database.
    pub investee: Option<String>,
    /// Every list of the input database naming the investee.
    pub lists: Vec<String>,
    pub financial_instrument: Option<String>,
    pub nominal_quantity: Option<f64>,
    /// In `currency`, as read.
    pub market_value: Option<f64>,
    pub currency: Option<String>,
    /// Share of the fund's net assets, as read.
    pub pct_net_assets: Option<f64>,
    /// Adjusted EUR value, from `adjusted_values.csv`.
    pub market_value_eur: Option<f64>,
    /// Bonds only.
    pub maturity: Option<String>,
    /// Bonds only.
    pub interest_rate: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, ToSchema)]
pub struct CoveredView {
    /// Funds having both `exposure_eur` and `total_net_assets_eur`.
    pub funds: usize,
    /// Sum of their `exposure_eur`.
    pub exposure_eur: f64,
    /// Sum of their `total_net_assets_eur`.
    pub total_net_assets_eur: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct GroupListFigures {
    /// As `exposure_eur`, for this list alone.
    pub exposure_eur: Option<f64>,
    /// As `exposure_pct`, for this list alone.
    pub exposure_pct: Option<f64>,
    /// Holdings of companies of this list.
    pub holdings: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct GroupView {
    pub name: String,
    /// Banking groups only: the extra columns of `banking_groups.csv`, `null` for a group it
    /// does not describe. Absent from fund groups.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>, required = false)]
    pub details: Option<Option<serde_json::Map<String, serde_json::Value>>>,
    /// Funds of the group.
    pub funds: usize,
    /// Sum over the funds that have it.
    pub total_net_assets_eur: Option<f64>,
    /// Sum over the funds that have it.
    pub exposure_eur: Option<f64>,
    /// `covered.exposure_eur` / `covered.total_net_assets_eur`.
    pub exposure_pct: Option<f64>,
    /// The funds the percentage is computed over.
    pub covered: CoveredView,
    /// Listed holdings of the group's funds.
    pub holdings: usize,
    /// Distinct listed companies held by the group's funds.
    pub companies: usize,
    /// The same figures for each selected list alone.
    #[schema(schema_with = group_by_list)]
    pub by_list: ByList<GroupListFigures>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct CompanyView {
    pub name: String,
    /// The selected lists naming the company.
    pub lists: Vec<String>,
    /// Adjusted EUR value of its holdings.
    pub exposure_eur: Option<f64>,
    /// Funds holding it.
    pub funds: usize,
    /// `null` when `banking_groups_to_funds.csv` is absent.
    pub banking_groups: Option<usize>,
    /// Holdings of the company.
    pub holdings: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct GroupDetail {
    #[serde(flatten)]
    pub group: GroupView,
    /// The group's funds, as in `/funds`.
    pub members: Vec<FundView>,
    /// The companies held by the group's funds, largest EUR exposure first.
    pub top_companies: Vec<CompanyView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct HeldBy {
    pub fund_id: Option<i64>,
    pub fund_name: Option<String>,
    /// The banking groups of the fund.
    pub banking_groups: Vec<String>,
    pub investment_id: i64,
    pub market_value: Option<f64>,
    pub currency: Option<String>,
    pub market_value_eur: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, ToSchema)]
pub struct CompanyDetail {
    #[serde(flatten)]
    pub company: CompanyView,
    /// One entry per holding.
    pub held_by: Vec<HeldBy>,
}
