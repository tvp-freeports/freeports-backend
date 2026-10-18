# Metrics

*Status: implemented (`src/metrics/`), tested against the hand-computed values of
`tests/fixtures/README.md`.*

How every number of the views is computed. The frontends display these numbers; they do not
recompute them.

## Listed holding

A holding is **listed** for a set of lists `L` (the `lists` parameter, default the run's
`target_lists`) when its `Investee` is the `Company name` of at least one row of `company_to_list`
whose `List name` is in `L`. A company in two selected lists counts **once**: exposures over a set
of lists are computed on the union of companies, never as a sum of per-list figures. That is why
`by_list` values do not add up to the total.

## Per fund

| Field | Formula | Currency |
|---|---|---|
| `total_net_assets` | `Total net assets` of the fund's `funds_assets` row with the latest `Date` | report currency |
| `exposure` | Σ `Market value` of the fund's listed holdings whose `Currency` equals the net-assets currency | report currency |
| `exposure_pct` | `exposure / total_net_assets` (fraction, like the output's `% net assets`) | — |
| `exposure_eur` | Σ `adjusted_values.Market value` of the fund's listed holdings | `market_values.currency` |
| `total_net_assets_eur` | `adjusted_fund_assets.Total net assets` | `market_values.currency` |
| `holdings`, `companies` | count of listed holdings, of distinct listed investees | — |

`exposure_pct` needs no exchange rate: numerator and denominator come from the same report in the
same currency. A holding in a currency different from the fund's net-assets currency (or with no
currency) is left out of `exposure` and reported as a warning — it is not converted. It still
counts in `holdings`, `companies` and `exposure_eur`.

When a figure is `null` rather than a number:

| Field | `null` when |
|---|---|
| `currency`, `total_net_assets`, `exposure`, `exposure_pct` | the fund has no `funds_assets` row (no net-assets currency to compare with); `exposure_pct` also when the net assets are 0 |
| `exposure_eur` | `adjusted_values.csv` is absent, or the fund has listed holdings and none has an adjusted value (unknown is not zero); a fund with no listed holding has `0` |
| `total_net_assets_eur` | `adjusted_fund_assets.csv` is absent or has no row for the fund |

A fund whose listed holdings are only partly covered has the sum over the covered ones; the
uncovered ones are in the view's `coverage` and named in its warnings.

## Per banking group and per fund group

| Field | Formula |
|---|---|
| `exposure_eur` | Σ `exposure_eur` of the group's funds that have one; `null` if none has |
| `total_net_assets_eur` | Σ `total_net_assets_eur` of the group's funds that have one; `null` if none has |
| `covered.funds` | the group's funds that have **both** `exposure_eur` and `total_net_assets_eur` |
| `covered.exposure_eur`, `covered.total_net_assets_eur` | the two sums over `covered.funds` only |
| `exposure_pct` | `covered.exposure_eur / covered.total_net_assets_eur`; `null` if no fund is covered |
| `funds`, `holdings`, `companies` | counts over the group's funds |

The `covered` sums are returned so that the percentage can always be checked by division: when
coverage is partial, `exposure_eur / total_net_assets_eur` is **not** `exposure_pct`, and the
reader must be able to see why.

`by_list` gives the same figures for each selected list alone. A fund mapped to several banking
groups counts fully in each. Comparisons between groups are
therefore valid; a sum across groups is not, and the API never computes one.

## Per company

`exposure_eur` is Σ adjusted market value over every holding of that investee (`null` as for a
fund: no `adjusted_values.csv`, or no holding covered); `funds` and `banking_groups` are distinct
counts, the latter `null` without `banking_groups_to_funds.csv`.

## Coverage

Every view's `coverage` says how many listed holdings are in its scope and how many of them were
left out of the EUR figures for lack of an adjusted value (all of them when `adjusted_values.csv`
is absent). A frontend must show it next to any EUR total that is incomplete.

## Precision

Amounts are never rounded by the backend: they are served as the `f64` Polars read from the file,
and sums are computed in `f64`. Formatting for display is the frontend's job.
