# Data sources

*Status: implemented (loading and checks; the views join in the model built at startup). The
download cache and lazy loading come later.*

## The three classes

| Class | Produced by | Required | Served under |
|---|---|---|---|
| **output** | the `freeports` command, `regular` profile | yes | `/data/output/` |
| **additional** | hand-made after the run | no — every file is optional | `/data/additional/` |
| **input-db** | the input database the run used | yes | `/data/input-db/` |

Each class is read from a **source**, configured independently
([configuration.md](configuration.md)):

| Source form | Example | How files are found |
|---|---|---|
| local directory | `/data/out` | the file names below, relative to the directory |
| `http://` or `https://` base URL | `https://raw.githubusercontent.com/org/repo/<commit>/` | the same relative names appended to the base URL |

No directory listing is ever needed: every class has a fixed catalogue of file names, so a plain
static file host (GitHub raw, an S3 bucket behind HTTP, nginx) is enough. Files are read once at
startup ([Loading](#loading)).

## output

The tables of the `regular` profile, with the guarantees `freeports` gives on them: every CSV has
its header even when empty, headers are exact, an absent value is an empty cell. The backend relies
on those guarantees and checks the headers at load time — a header that differs is a startup error
naming the file and the expected header.

| File | Raw table name | Notes |
|---|---|---|
| `investments.csv` | `investments` | one row per holding; `Investee` is a company `Name` of the input-db |
| `investments_add_infos.yaml` | `investments_add_infos` | served as JSON rows `{Investment ID, maturity, interest_rate}` |
| `funds.csv` | `funds` | `Managment company ID` keeps the engine's spelling |
| `funds_assets.csv` | `funds_assets` | a fund can have several rows (one per date) |
| `funds_sfdr_classification.csv` | `funds_sfdr_classification` | |
| `funds_esg_indicators.csv` | `funds_esg_indicators` | |
| `assets_managers.csv` | `assets_managers` | both management companies and investment managers |
| `investments_managers_to_funds.csv` | `investments_managers_to_funds` | |
| `funds_change_name.csv` | `funds_change_name` | |
| `.log.csv` | `log` | the run's diagnostic log — the one optional output file (warning when absent) |

The IDs in these tables (`ID`, `Fund ID`, …) are **valid within one run only**: a new run
renumbers them. The additional files are therefore tied to the run they were written for.

## input-db

| File | Raw table name |
|---|---|
| `metadata.yaml` | `metadata` (served as a JSON object) |
| `companies/companies.csv` | `companies` |
| `companies/companies_additional_buds.csv` | `companies_additional_buds` |
| `companies/companies_additional_regexs.csv` | `companies_additional_regexs` |
| `companies/markets.csv` | `markets` |
| `companies/tickers.csv` | `tickers` |
| `lists/lists.csv` | `lists` |
| `lists/company_to_list.csv` | `company_to_list` |

List membership of a holding is a join: `investments.Investee` → `company_to_list.Company name`.

## additional

Every file is optional. All keys are the **run IDs** of the output.

| File | Columns | Enables when present | When absent |
|---|---|---|---|
| `run.json` | see [below](#runjson) | traceability, target lists, market-value date, input-db consistency check | `/traceability` reports *not recorded*; lists default to all lists of the input-db (warning) |
| `reports.csv` | `Report`, `Date`, `Format` | report date and format on every view | those fields are `null` |
| `fund_grouping.csv` | `Fund group`, `Fund ID` | fund-group views and fields | fund-group views return an empty list with a warning |
| `banking_groups.csv` | `Name`, then any extra columns (passed through) | banking-group names and their extra details | groups are taken from `banking_groups_to_funds.csv` alone |
| `banking_groups_to_funds.csv` | `Banking group`, `Fund ID` | banking-group views (the saver profile) | banking-group views empty, warning |
| `adjusted_values.csv` | `Investment ID`, `Market value` | every amount in EUR (`exposure_eur`) | EUR amounts `null`; percentages per fund still work |
| `adjusted_fund_assets.csv` | `Fund ID`, `Total net assets` | percentages above the fund (banking groups, fund groups) | those percentages `null` |

The adjusted amounts are all in the currency and at the date recorded in `run.json`
(`market_values`).

**Row-level problems are warnings, never silent:** a row referring to an ID that does not exist in
the output is ignored and counted; an investment without an adjusted value is left out of every EUR
sum and counted in the `coverage` of each view ([metrics.md](metrics.md#coverage)). The counts
appear in the startup log and in `/traceability`.

`fund_grouping.csv` was called `fund_groupping.csv` in the first notes; the spelling here is the
one the backend reads.

### `run.json`

The record of how the output was produced. Written by hand today; ideally `freeports` will write it
itself in the future (see the open question in `agent-memory/PLAN.md`).

```json
{
  "schema": "v1",
  "generated_at": "2026-09-06T15:21:00Z",
  "freeports_version": "0.9.0",
  "target_lists": ["OHCHR25", "DBIO25"],
  "market_values": { "date": "2025-06-30", "currency": "EUR" },
  "formats_repo": {
    "url": "https://github.com/org/analysis_finance_reports_formats",
    "description": "Italy - 5 top groups",
    "version": "v0.0.2",
    "validation_sha256": "d304ed…"
  },
  "input_db": {
    "version": "v0.0.0",
    "sha256": { "companies": "931d93…", "lists": "e3b0c4…" }
  }
}
```

| Field | Required in the file | Meaning |
|---|---|---|
| `schema` | yes | version of this format |
| `target_lists` | yes | the lists selected for the run (`target_lists` of the freeports configuration) |
| `market_values.date`, `.currency` | if any `adjusted_*` file is present | when and in what the adjusted amounts were fixed |
| `formats_repo.description`, `.version`, `.validation_sha256` | no | copied from `info` in the `package.yaml` of the format repository the run used — its version, not a git commit |
| `formats_repo.url` | no | URL as recorded; the backend setting `formats_repo_url` overrides it for links, because a run usually points at a local checkout |
| `input_db.version`, `.sha256` | no | copied from the `metadata.yaml` of the input-db the run used |
| `generated_at`, `freeports_version` | no | informative |

## Consistency check at startup

The list membership the views compute comes from the input-db the node **serves**. If that is not
the input-db the run used, every flag is potentially wrong. So:

| `run.json` `input_db` | served `metadata.yaml` | Result |
|---|---|---|
| present | present, same `version` and `sha256` | start |
| present | present, different | **refuse to start**, naming both values |
| absent | — | start, warning: consistency cannot be checked |

A list named in `target_lists` that the input-db does not define is also a startup error.

## Every check, and its outcome

| Situation | Outcome |
|---|---|
| a source directory that does not exist; an HTTP error other than 404 | error |
| a required file missing (every output table but `.log.csv`, `investments_add_infos.yaml`, every input-db file including `metadata.yaml`) | error |
| a header that differs from the catalogue — required or optional file alike | error, naming the first differing column and both headers |
| a value that does not parse as its column's type | error, naming the file |
| `metadata.yaml`, `run.json` or `investments_add_infos.yaml` malformed; `run.json` with an unknown field or a `schema` other than `v1` | error |
| served input-db ≠ the one recorded in `run.json` | error |
| a target list the input-db does not define | error |
| `adjusted_*` present, `run.json` present without `market_values` | error |
| a key given twice: `Investment ID` in `adjusted_values`, `Fund ID` in `adjusted_fund_assets` and `fund_grouping`, `Report` in `reports`, `Name` in `banking_groups` | error — the value would be ambiguous |
| an optional file missing; no additional source at all | warning saying what is lost |
| `run.json` missing | warning; every list of the input-db counts as a target list |
| `run.json` without `input_db` | warning: consistency cannot be checked |
| `adjusted_*` present, `run.json` missing | warning: their currency and date are unknown |
| a row referring to an ID not in the output; a row with an empty key | warning, the row is ignored |
| holdings without an adjusted value | warning with the count |
| a banking group mapped but not described in `banking_groups.csv` | warning |
| reports of the output missing from `reports.csv`, or described but absent | warning |

A fund may belong to several banking groups; that is not a duplicate. A UTF-8 byte-order mark at
the start of a CSV (common in files saved by spreadsheet programs) is ignored.

## Loading

Phase 1: every table is read into memory at startup with an explicit Polars schema, and the joins
the views need are precomputed once. The data of a run is small (the largest real output today is
under 1 MB).

Phase 2 (later): above a configurable size, tables are scanned lazily from disk and query results
are kept in an in-memory cache ([configuration.md](configuration.md)). HTTP sources are downloaded
to a local cache directory first, so the lazy path always reads local files.

Changing the data means restarting the node; there is no hot reload.
