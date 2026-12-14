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
/grants                             who vouches for the parts behind the run (view)
/grants/{part}                      one part's grants, whole (view)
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
/data/output/run                    ┐ documents exactly as read, as JSON:
/data/additional/additional         │ run.json, additional.json,
/data/input-db/metadata             ┘ metadata.yaml
/data/output/replay                 replay.json, byte for byte
```

## Root page `/`

A self-contained HTML page (no external assets, light and dark) that confirms the node is up and
documents the API:

- **status**: node version, uptime, the run as `/traceability` shows it (target lists, market
  values, engine, format repository, input database and whether it is the run's, the output files
  checked, the signatures), the three sources, the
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
as are the column names of the tables of `/data` (below). An unknown value is
`null`, never a missing field.

**One optional parameter on every view:** `lists=<name>,<name>,…` restricts "listed" to
companies in those lists. Default: all target lists of the run's jobs (every list of the input
database when `run.json` is absent). A list outside `target_lists` is a `400`, because the output only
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

`/data/output/run` returns `run.json` exactly as recorded, validation documents included (`404` if
absent): the record to download and check with `freeports-validate --repo run.json check-grants
--all`. A forced replication also grants the replay's report, `replay.json`, beside the record:
`/data/output/replay` returns it byte for byte (`404` if absent), to be downloaded beside
`run.json` before the check.

`/traceability` is the view the frontends display:

```json
{
  "recorded": true,
  "target_lists": [ { "name": "OHCHR25", "institution": "UN", "date": "2025-09-26" } ],
  "market_values": { "date": "2025-06-30", "currency": "EUR" },
  "engine": { "version": "0.2.0", "versions": { "plugin": "1.3" }, "modified": false },
  "formats_repo": { "url": "https://github.com/…", "description": "Italy - 5 top groups", "version": "v0.1.0", "requires": { "freeports.plugin": "1.3" }, "validation_sha256": "2f1543…", "modified": false },
  "input_db": { "description": "…", "version": "v1.0.0", "sha256": { "companies": "…", "lists": "…" }, "consistency": "verified" },
  "outputs_verified": [ "assets_managers.csv", "funds.csv", … ],
  "generated_at": "2026-10-19T15:21:00Z",
  "signatures": [
    { "role": "production", "signer": { "name": "…", "email": "…", "key": "<40 hex>" }, "verdict": null, "methodology": { "name": "run production", "sha256": "…", "origin": "internal", "carried_sha256": "…" } },
    { "role": "replication", "signer": { … }, "verdict": "identical", "methodology": { … } }
  ],
  "grants": [ { "part": "formats_repo", "version": "v0.1.0", "consistency": "verified", … } ],
  "sources": { "output": "…", "additional": "…", "input_db": "…" },
  "additional_files": { "additional.json": true, "adjusted_values.csv": false, … },
  "warnings": [ … ]
}
```

- `engine`, `formats_repo` and `generated_at` are copied from `run.json`. `engine.versions` gives
  the version of each engine area that has one — `plugin`, the area a format repository is written
  against. The format repository is identified by the `info` block of its `package.yaml`
  (description, version, `requires` — the areas of the tools it needs, such as `freeports.plugin` —
  and `validation_sha256`), never by a git commit; `url` is the `formats_repo_url` setting, or the
  recorded URL when the setting is absent. `modified` says the run used a tree whose files are not
  the ones its version declares.
- `input_db` is the input database served, as its `metadata.yaml` declares it. `consistency` is
  `verified` when its files hash to the fingerprints the run computed, `declared` when only its
  `metadata.yaml` says it is the run's (a warning says why), and `null` when the run does not
  record its input database; a node whose input database differs refuses to start, so there is no
  third value ([data-sources.md](data-sources.md#consistency-check-at-startup)).
- `outputs_verified` names the output files found identical to the ones the run wrote: every file
  served but the log, since a node whose output differs refuses to start.
- `signatures` are the grants of `run.json` in the validation documents the record carries — who
  produced the run and who replicated it — **as recorded, not verified by the node**, and without
  the signature itself. `role` comes from the methodology the signer vouches under: `run
  production` is `production`, `run replication` and `run replication forced` are `replication`
  with a `verdict` of `identical` or `forced` (the replay differed, and the signer vouched for it
  all the same); any other methodology is its own role, with no verdict. The methodology's
  `origin` is `internal` when the record carries its text, the one a check reads first; `null`
  when a checker reads it from their own sources. `carried_sha256` is the sha256 of the text the
  record carries under that name (`null` when it carries none): the text is whatever the record's
  producer put there, so its hash is what shows a text other than the engine's. The date of a signature
  is in the output's grants (`signed_at`, below). The record served at `/data/output/run` carries
  the documents whole.
- `grants`: one summary per part whose grants the node serves, as `/grants` answers it (below);
  empty when none.
- `market_values` comes from `additional.json`, `null` when it is absent.
- Without `run.json`, `recorded` is `false`; `engine`, `formats_repo` (unless the
  `formats_repo_url` setting gives a URL — then only `url` is known), `generated_at` and
  `input_db.consistency` are `null`, `outputs_verified` and `signatures` are empty, and
  `target_lists` holds every list of the input database.
- `sources.additional` is `null` for a node without additional source; `additional_files` names
  every file of the additional source in catalogue order, `additional.json` first.
- `warnings` are those of the load, the same the node logs at startup.

## Grants

Who vouches for the files of the parts behind the run — the formats repository, the engine, the
input database, and the run record itself (`output`) — under which methodology, and whether it held: the read-only face of
`freeports-validate`'s grants, as an extension of `/traceability` (*Accountability* in the engine's
documentation says why it matters). A node shows the grants of the parts its deployer collected
([data-sources.md](data-sources.md#grants)); none is required.

`/grants` answers one summary per part served, the same `/traceability` carries in `grants`:

```json
{ "data": [ {
  "part": "formats_repo", "version": "v0.1.0", "collected_at": "2026-10-20T07:04:00Z",
  "consistency": "verified", "status": "passing",
  "totals": { "contributors": 1, "methodologies": 1, "grants": 519, "files": 519 },
  "coverage": { "candidates": 896, "granted": 519 },
  "contributors": ["…"], "methodologies": ["basic check"], "not_holding": 0
} ] }
```

`/grants/{part}` (`formats_repo`, `engine`, `input_db`, `output`; `404` for a part not served) answers that
summary plus the whole model: `general_methodology`, `contributors` (one per validation document:
where it is, key, signature and when it was made, version, whether it counts), `methodologies`
(name, published URI, hash, `origin`, declared paths with their glosses, adoptions, candidates),
and every `grant` (path, recorded hash, methodology, contributor, `state`
`current`/`changed`/`missing`, `in_scope`, `verdict` `holds`/`fails`/`unknown`). `coverage.granted`
counts the candidates with a grant that holds. A methodology's `origin` is where `collect` read its
text: `internal` when the part carries it itself — then `uri` says where in it, such as
`run.json › methodologies › run_production` — or `network`, `cache`, `local`. The output has no
`version` (`null`); its documents are inside `run.json`, so their `location` is that file and the
keys under it (`validation`, `documents`, the document's key).

- **As collected, not verified.** The states, signatures and keys are what `freeports-validate
  collect` found when the deployer ran it, at `collected_at`, with the deployer's keyring. The node
  checks none of it — as with the run's signatures. `freeports-validate check-grants --all` at the
  part's root, at that version, checks it all.
- **Tied to the run.** `consistency` is `verified` when the files the grants cover, by the hashes
  they recorded, give the run's `formats_repo.validation_sha256`; `declared` when only the declared
  version is the run's (a warning says why); `null` without `run.json`. A file of another version
  refuses to start. The output's are `verified` when they are the documents and grants the served
  `run.json` carries, and refuse to start otherwise.
- **No local path.** The collect output carries the deployer's paths (`repository.root`,
  `sources`, a page read from a file): they are not served, and the file is not under `/data`. A
  methodology's `uri` is kept only when it is published over HTTP or names a place in the part.

## Data: tables and documents as read

Everything a node serves is also available as read, under `/data` — the views above are
shortcuts over it, and anything they do not show can be composed here. The segment is `/data`,
not a name with a leading underscore, because it is an ordinary, stable part of the API.

`/data` is the index: for each table its class, name, path, columns with their name, the header the
file gives them and their type (`integer`, `number`, `text`), row count and source file; for each document its path and source file. Tables
of a source that is not configured, and optional files that are absent, are not listed.

`/data/{class}/{table}` returns the table as an array of row objects, columns in the catalogue's
order, an empty cell as `null`. Tables: every CSV of the catalogue by its file name without
extension ([data-sources.md](data-sources.md); `.log.csv` is `log`), plus
`output/investments_add_infos` (`investment_id`, `maturity`, `interest_rate`, from the YAML).

**Column names.** Under `/data` a column is named after its file header in `snake_case`, so it can
be written in a URL and read as an identifier, like the fields of the views: lowercase, `%` read as
`pct`, every run of other characters one `_`.

| File header | Name under `/data` |
|---|---|
| `ID` | `id` |
| `Fund ID` | `fund_id` |
| `Market value` | `market_value` |
| `Nominal/Quantity` | `nominal_quantity` |
| `% net assets` | `pct_net_assets` |
| `Managment company ID` | `managment_company_id` (the engine's spelling) |

The rule is the same for every column, including the extra ones of `banking_groups.csv`; the index
lists both names of every column. Every query parameter, every JSON field and every error uses these
names; only the CSV answer keeps the files' headers (below).

`/data/output/run`, `/data/additional/additional` and `/data/input-db/metadata` return `run.json`,
`additional.json` and `metadata.yaml` as JSON, exactly as written, each named after its file; they
take no parameters. `/data/output/replay` returns `replay.json` byte for byte, because a grant
covers its bytes; it takes no parameters either, and is not in the index, since the node reads
nothing in it.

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
| *any column* | `<column>=[not.]<op>.<value>`, repeatable, all ANDed | `currency=eq.EUR` |
| `select` | `<item>,<item>,…`; an item is `[<alias>:]<column>` or `[<alias>:][<column>.]<fn>()` | `select=investee,value:market_value` |
| `order` | `<column>[.asc\|.desc][.nullsfirst\|.nullslast],…` | `order=market_value.desc,investee` |
| `limit`, `offset` | whole number | `limit=50&offset=100` |
| `join` | `<class>/<table>:<left column>=<right column>`, repeatable | `join=output/funds:fund_id=id` |
| `join_how` | `inner` (default) or `left`, for every `join` | `join_how=left` |

**Filters.** Any parameter that is not one of the names above is a filter on the column it
names. Operators: `eq`, `neq`, `gt`, `gte`, `lt`, `lte`; `like` and `ilike` (case-insensitive),
where `*` matches any text and the pattern must match the whole value; `in.(a,b,c)`, with double
quotes around a value that contains a comma or a parenthesis; `is.null`. `not.` before any
operator negates it (`not.in.(EUR,USD)`, `not.is.null`). The value is read as the column's type,
so `fund_id=eq.4` compares integers and `fund_id=eq.four` is a `400`. As in SQL, an empty cell
matches no comparison — not `neq`, not a negated one; only `is.null` finds it. Text compares byte
by byte, so ISO dates order correctly.

**Select and aggregates.** Without `select`, every column. Aggregates: `sum()`, `avg()`, `min()`,
`max()`, `count()`; `<column>.count()` counts the cells with a value, `count()` alone counts
rows. As in PostgREST, when `select` contains an aggregate, its plain columns are the groups:
`select=fund_id,market_value.sum()` is the total per fund. An aggregate is named after its
function (`sum`) unless it has an alias; two output columns with one name are a `400` asking for
an alias. Groups come in order of first appearance, an empty cell forming its own group.

**Order.** Ascending by default; empty cells last when ascending and first when descending, as in
SQL, unless `.nullsfirst`/`.nullslast` says otherwise. Ties keep the table order. `order` sees the
columns `select` produced, aliases included.

**Joins.** Each `join` adds the columns of another table, of any class, matching the left column
(of the table so far) with the right column; the two must have the same type. A joined column
keeps its name unless the table already has one by that name; then it is `<table>.<name>`
(`funds.id`, `funds.report`), and that is how filters, `select` and `order` refer to it. A table
can be joined once.

**Order of application:** join → filters → select (with grouping) → order → offset/limit.

**Paging and count.** Every answer carries `Content-Range: <first>-<last>/<total>`, PostgREST's
header, with the total number of rows that matched before `offset`/`limit` (`*/<total>` when no
row is returned). There is no default limit: the tables are in memory and a run's largest table
is a few tens of thousands of rows.

**CSV.** With `Accept: text/csv` the answer is CSV, header line first, empty cells empty. The header
line carries the **files' headers** (`Fund ID`, and `funds.Report` for a joined column), so an
unfiltered table is the same text as its source file; aliases and aggregates keep their names.

**Not supported** (`400` or unknown parameter read as a filter): PostgREST's `or=`/`and=`,
resource embedding, casts (`::`), JSON operators, full-text search, `Prefer` and `Range` headers.

Examples:

```text
# holdings of one fund, largest first
/data/output/investments?fund_id=eq.4&order=market_value.desc

# total market value and number of holdings per fund and currency
/data/output/investments?select=fund_id,currency,total:market_value.sum(),count()

# companies of a list
/data/input-db/company_to_list?list_name=eq.OHCHR25&select=company_name

# holdings with their fund name
/data/output/investments?join=output/funds:fund_id=id&select=investee,fund:name,market_value

# holdings of the companies in a list
/data/output/investments?join=input-db/company_to_list:investee=company_name&list_name=eq.OHCHR25

# a page of bonds whose name mentions a bank, in CSV
curl -H 'Accept: text/csv' '…/data/output/investments?financial_instrument=eq.BOND&investee=ilike.*bank*&limit=50'
```

## CORS

The API is meant to be called directly from browsers, from frontends hosted anywhere. Allowed
origins are a setting ([configuration.md](configuration.md)); the default `*` is appropriate for a
node that publishes public, read-only data. `Content-Range` is exposed to cross-origin pages, so
that a frontend can read the total.
