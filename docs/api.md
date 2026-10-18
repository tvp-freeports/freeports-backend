# API

*Status: implemented — every route of the tree below.*

All endpoints are `GET`, read-only, and answer JSON unless stated otherwise. Errors are JSON
`{"error": "<message in words>"}` with status `400` (bad query), `404` (unknown table, fund, …) or
`503` (the view needs an additional file that is not present — the message names it).

## Tree

```text
/                                   HTML: server status + API documentation
/health                             liveness/readiness probe
/openapi.json                       machine-readable contract of everything below
/traceability                       what produced the data (view)
/lists                              ┐
/reports                            │
/funds                              │
/funds/{fund_id}                    │ views — shortcuts the frontends call all the time,
/funds/{fund_id}/holdings           │ no parameters needed
/banking-groups                     │
/banking-groups/{name}              │
/fund-groups                        │
/fund-groups/{name}                 │
/companies                          │
/companies/{name}                   ┘
/data                               index of every table and document
/data/output/{table}                ┐ tables exactly as read,
/data/additional/{table}            │ with the query grammar below
/data/input-db/{table}              ┘
/data/additional/run                ┐ documents exactly as read, as JSON:
/data/input-db/metadata             ┘ run.json, metadata.yaml
```

## Root page `/`

A self-contained HTML page (no external assets, light and dark) that confirms the node is up and
documents the API:

- **status**: node version, uptime, the run as `/traceability` shows it (target lists, market
  values, format repository, input database and whether it is the run's), the three sources, the
  additional files present and absent, every warning raised at load, each table with its row and
  column counts;
- **documentation**: every endpoint of the contract with its one-line purpose and a live example,
  the fields of every view (and of the envelope around `data`) with type and meaning, the query
  grammar with worked examples.

The page is generated from the OpenAPI contract and from the node's own data, so it cannot drift
from either: summaries and field descriptions are those of `/openapi.json`, and every example
uses a fund, group, company, list and table this node actually has. An endpoint the node cannot
answer here (no banking-group file, no `run.json`, …) says so instead of offering a link. Links
are relative, so the page works behind a reverse proxy that mounts the node under a prefix.

## Health `/health`

`{"status": "ok", "version": "<node version>"}` with status `200`. A node starts serving only
once its data is loaded and checked, so being up is being ready: the one route serves as liveness
and readiness probe.

## Contract `/openapi.json`

OpenAPI 3.1, generated from the code: every route of the tree with its parameters, statuses and
the schema of its answer. Every field of a view is `required` — an unknown value is `null`, never
a missing field — except `details`, absent from fund groups. The data of each view refers to its
named schema (`FundView`, `GroupDetail`, …). The tables under `/data` are described as arrays of
objects, since their columns are those of the files (`/data` lists them).

## Views

Views are computed from a model built once at startup, with the formulas of
[metrics.md](metrics.md). Their field names are `snake_case` English and form a stable contract,
unlike the tables of `/data`, whose column names are those of the files. An unknown value is
`null`, never a missing field.

**One optional parameter on every view:** `lists=<name>,<name>,…` restricts "listed" to
companies in those lists. Default: all `target_lists` of the run (every list of the input database
when `run.json` is absent). A list outside `target_lists` is a `400`, because the output only
contains holdings of companies in the target lists and any other list would give silently
incomplete numbers. Any other parameter is a `400` pointing at `/data`, where filtering and
sorting live.

Every view response is an object, not a bare array, so that coverage and warnings travel with the
numbers:

```json
{
  "lists": ["OHCHR25", "DBIO25"],
  "data": [ … ],
  "coverage": { "holdings": 7396, "without_adjusted_value": 12 },
  "warnings": ["`adjusted_fund_assets.csv` is not in the additional source: percentages of banking groups and fund groups are not available"]
}
```

- `lists`: the selection the figures are for.
- `coverage`: the listed holdings within the view's scope (all of them for the lists, a fund's for
  `/funds/{fund_id}`, a group's funds for a group, …), and how many of them have no adjusted value
  and so are not in the EUR amounts.
- `warnings`: what the numbers of this view lack — each additional file it uses that is absent,
  with what is lost; listed holdings left out of `exposure` for their currency, or of the EUR
  amounts for lack of an adjusted value (by investment ID); funds without net assets. The warnings
  about the data as a whole (orphan rows, …) are in `/traceability`.

| View | One element of `data` | Needs |
|---|---|---|
| `/lists` | `name`, `institution`, `date`, `companies` (count), `in_target` | — |
| `/reports` | `report`, `date`, `format`, `funds`, `holdings` (listed) | `reports.csv` for date/format |
| `/funds` | `fund_id`, `name`, `report`, `report_date`, `format`, `management_company`, `investment_managers[]`, `fund_group`, `banking_groups[]`, `sfdr`, `currency`, `total_net_assets`, `total_net_assets_eur`, `exposure`, `exposure_pct`, `exposure_eur`, `holdings`, `companies`, `by_list{list → {exposure, exposure_pct, exposure_eur, holdings}}` | output; additional files fill the optional fields |
| `/funds/{fund_id}` | the same object, plus `assets_history[]` (`date`, `total_assets`, `total_liabilities`, `total_net_assets`, `currency`, `report`, `report_page`; oldest first) and `name_changes[]` (`from`, `type_of_event`, `old_name`, `report`, `report_page`) | |
| `/funds/{fund_id}/holdings` | the fund's listed holdings: `investment_id`, `report`, `report_page`, `triggering_text`, `investee`, `lists[]` (every list of the input database naming the investee), `financial_instrument`, `nominal_quantity`, `market_value`, `currency`, `pct_net_assets`, `market_value_eur`, `maturity`, `interest_rate` | |
| `/banking-groups` | `name`, `details` (the extra columns of `banking_groups.csv` as an object; `null` for a group it does not describe), `funds`, `total_net_assets_eur`, `exposure_eur`, `exposure_pct`, `covered{funds, exposure_eur, total_net_assets_eur}`, `holdings`, `companies`, `by_list{list → {exposure_eur, exposure_pct, holdings}}` | `banking_groups_to_funds.csv`, else `503` |
| `/banking-groups/{name}` | the same object, plus `members[]` (the group's funds, as in `/funds`) and `top_companies[]` (as in `/companies`, over the group's funds only, largest `exposure_eur` first) | |
| `/fund-groups`, `/fund-groups/{name}` | as banking groups, grouped by `fund_grouping.csv`, without `details` | `fund_grouping.csv`, else `503` |
| `/companies` | every held company of the selection: `name`, `lists[]`, `exposure_eur`, `funds`, `banking_groups` (count; `null` without `banking_groups_to_funds.csv`), `holdings` | |
| `/companies/{name}` | the same object, plus `held_by[]`, one per holding: `fund_id`, `fund_name`, `banking_groups[]`, `investment_id`, `market_value`, `currency`, `market_value_eur` | |

Counts (`funds`, `holdings`, `companies`) are integers; in a group's detail the count stays
`funds` and the fund objects are `members`. Unknown fund, group or company: `404` (a company is
known when a selected list names it; an unheld one answers with zero counts). A fund ID that is not
an integer: `400`. Path segments are percent-decoded: `/banking-groups/Bank%20X`.

`report` + `report_page` on every holding are the row-level traceability: they point at the page of
the PDF the number was read from.

## Traceability

`/data/additional/run` returns `run.json` exactly as recorded (`404` if absent).

`/traceability` is the view the frontends display:

```json
{
  "recorded": true,
  "target_lists": [ { "name": "OHCHR25", "institution": "UN", "date": "2025-09-26" } ],
  "market_values": { "date": "2025-06-30", "currency": "EUR" },
  "formats_repo": { "url": "https://github.com/…", "description": "Italy - 5 top groups", "version": "v0.0.2", "validation_sha256": "d304ed…" },
  "input_db": { "description": "…", "version": "v0.0.0", "sha256": { "companies": "…", "lists": "…" }, "consistent": true },
  "freeports_version": "0.9.0",
  "generated_at": "2026-09-06T15:21:00Z",
  "sources": { "output": "…", "additional": "…", "input_db": "…" },
  "additional_files": { "run.json": true, "adjusted_values.csv": false, … },
  "warnings": [ … ]
}
```

The format repository is identified by the `info` block of its `package.yaml` as recorded in
`run.json` (description, version, `validation_sha256`), never by a git commit; `url` is the
`formats_repo_url` setting, or the recorded URL when the setting is absent.

- `input_db` is the input database served, as its `metadata.yaml` declares it. `consistent` is
  `true` when `run.json` records the same version and fingerprints — a node whose input database
  differs refuses to start, so it is never `false` — and `null` when the run does not record them.
- Without `run.json`, `recorded` is `false`; `market_values`, `freeports_version` and
  `generated_at` are `null`, `target_lists` holds every list of the input database, and
  `formats_repo` is `null` unless the `formats_repo_url` setting gives a URL (then only `url` is
  known).
- `sources.additional` is `null` for a node without additional source; `additional_files` names
  every file of the additional source in catalogue order, `run.json` first.
- `warnings` are those of the load, the same the node logs at startup.

## Data: tables and documents as read

Everything a node serves is also available as read, under `/data` — the views above are
shortcuts over it, and anything they do not show can be composed here. The segment is `/data`,
not a name with a leading underscore, because it is an ordinary, stable part of the API.

`/data` is the index: for each table its class, name, path, columns with their type (`integer`,
`number`, `text`), row count and source file; for each document its path and source file. Tables
of a source that is not configured, and optional files that are absent, are not listed.

`/data/{class}/{table}` returns the table as an array of row objects, columns named and ordered
as in the file, an empty cell as `null`. Tables: every CSV of the catalogue by its file name
without extension ([data-sources.md](data-sources.md); `.log.csv` is `log`), plus
`output/investments_add_infos` (`Investment ID`, `maturity`, `interest_rate`, from the YAML).

`/data/additional/run` and `/data/input-db/metadata` return `run.json` and `metadata.yaml` as
JSON, exactly as written; they take no parameters.

| Answer | When |
|---|---|
| `404` naming the classes | the class is not `output`, `additional` or `input-db` |
| `404` "`<file>` is not in the `<class>` source" | a catalogue file that is absent (optional, or no additional source) |
| `404` listing the tables of the class | a name that is not in the catalogue |
| `400` saying what is wrong and how to write it | a query that does not parse, or names a column, table, operator or type that does not fit |

## The query grammar

The grammar is [PostgREST](https://postgrest.org/en/stable/references/api/tables_views.html)'s,
the most widespread convention for REST APIs over tables, restricted to what fits read-only
files. Anyone who has used PostgREST or Supabase can query a node without reading further; the
only addition is `join`, because PostgREST joins through foreign keys and the files declare
none.

| Parameter | Form | Example |
|---|---|---|
| *any column* | `<column>=[not.]<op>.<value>`, repeatable, all ANDed | `Currency=eq.EUR` |
| `select` | `<item>,<item>,…`; an item is `[<alias>:]<column>` or `[<alias>:][<column>.]<fn>()` | `select=Investee,value:Market value` |
| `order` | `<column>[.asc\|.desc][.nullsfirst\|.nullslast],…` | `order=Market value.desc,Investee` |
| `limit`, `offset` | whole number | `limit=50&offset=100` |
| `join` | `<class>/<table>:<left column>=<right column>`, repeatable | `join=output/funds:Fund ID=ID` |
| `join_how` | `inner` (default) or `left`, for every `join` | `join_how=left` |

**Filters.** Any parameter that is not one of the names above is a filter on the column it
names. Operators: `eq`, `neq`, `gt`, `gte`, `lt`, `lte`; `like` and `ilike` (case-insensitive),
where `*` matches any text and the pattern must match the whole value; `in.(a,b,c)`, with double
quotes around a value that contains a comma or a parenthesis; `is.null`. `not.` before any
operator negates it (`not.in.(EUR,USD)`, `not.is.null`). The value is read as the column's type,
so `Fund ID=eq.4` compares integers and `Fund ID=eq.four` is a `400`. As in SQL, an empty cell
matches no comparison — not `neq`, not a negated one; only `is.null` finds it. Text compares byte
by byte, so ISO dates order correctly.

**Select and aggregates.** Without `select`, every column. Aggregates: `sum()`, `avg()`, `min()`,
`max()`, `count()`; `<column>.count()` counts the cells with a value, `count()` alone counts
rows. As in PostgREST, when `select` contains an aggregate, its plain columns are the groups:
`select=Fund ID,Market value.sum()` is the total per fund. An aggregate is named after its
function (`sum`) unless it has an alias; two output columns with one name are a `400` asking for
an alias. Groups come in order of first appearance, an empty cell forming its own group.

**Order.** Ascending by default; empty cells last when ascending and first when descending, as in
SQL, unless `.nullsfirst`/`.nullslast` says otherwise. Ties keep the table order. `order` sees the
columns `select` produced, aliases included.

**Joins.** Each `join` adds the columns of another table, of any class, matching the left column
(of the table so far) with the right column; the two must have the same type. A joined column
keeps its name unless the table already has one by that name; then it is `<table>.<name>`
(`funds.ID`, `funds.Report`), and that is how filters, `select` and `order` refer to it. A table
can be joined once.

**Order of application:** join → filters → select (with grouping) → order → offset/limit.

**Paging and count.** Every answer carries `Content-Range: <first>-<last>/<total>`, PostgREST's
header, with the total number of rows that matched before `offset`/`limit` (`*/<total>` when no
row is returned). There is no default limit: the tables are in memory and a run's largest table
is a few tens of thousands of rows.

**CSV.** With `Accept: text/csv` the answer is CSV, header line first, empty cells empty — the
same text as the source file for an unfiltered table.

**Not supported** (`400` or unknown parameter read as a filter): PostgREST's `or=`/`and=`,
resource embedding, casts (`::`), JSON operators, full-text search, `Prefer` and `Range` headers.

Examples (spaces written as such; a client encodes them as `%20`):

```text
# holdings of one fund, largest first
/data/output/investments?Fund ID=eq.4&order=Market value.desc

# total market value and number of holdings per fund and currency
/data/output/investments?select=Fund ID,Currency,total:Market value.sum(),count()

# companies of a list
/data/input-db/company_to_list?List name=eq.OHCHR25&select=Company name

# holdings with their fund name
/data/output/investments?join=output/funds:Fund ID=ID&select=Investee,fund:Name,Market value

# holdings of the companies in a list
/data/output/investments?join=input-db/company_to_list:Investee=Company name&List name=eq.OHCHR25

# a page of bonds whose name mentions a bank, in CSV
curl -H 'Accept: text/csv' '…/data/output/investments?Financial instrument=eq.BOND&Investee=ilike.*bank*&limit=50'
```

## CORS

The API is meant to be called directly from browsers, from frontends hosted anywhere. Allowed
origins are a setting ([configuration.md](configuration.md)); the default `*` is appropriate for a
node that publishes public, read-only data. `Content-Range` is exposed to cross-origin pages, so
that a frontend can read the total.
