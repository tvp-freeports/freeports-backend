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
on those guarantees and checks the headers at load time, **by name as the engine reads them**: every
column of the catalogue must be there, spelt exactly, in any order — a column missing, misspelt,
unexpected or given twice is a startup error naming the file and the columns at fault. Under `/data`
the columns are served in the catalogue's order and named in `snake_case`
([api.md](api.md#data-tables-and-documents-as-read)).

| File | Raw table name | Notes |
|---|---|---|
| `investments.csv` | `investments` | one row per holding; `Investee` is a company `Name` of the input-db |
| `investments_add_infos.yaml` | `investments_add_infos` | served as JSON rows `{investment_id, maturity, interest_rate}` |
| `funds.csv` | `funds` | `Managment company ID` keeps the engine's spelling |
| `funds_assets.csv` | `funds_assets` | a fund can have several rows (one per date) |
| `funds_sfdr_classification.csv` | `funds_sfdr_classification` | |
| `funds_esg_indicators.csv` | `funds_esg_indicators` | |
| `assets_managers.csv` | `assets_managers` | both management companies and investment managers |
| `investments_managers_to_funds.csv` | `investments_managers_to_funds` | |
| `funds_change_name.csv` | `funds_change_name` | |
| `.log.csv` | `log` | the run's diagnostic log — optional (warning when absent) |
| `run.json` | `run` (served as a JSON object) | the run record `freeports --record` writes beside the outputs — optional ([below](#runjson)) |
| `replay.json` | `replay` (served byte for byte) | the report of a replay of the run, which a forced replication grants beside the record — optional ([below](#runjson)) |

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
| `additional.json` | see [below](#additionaljson) | the date and currency of the adjusted amounts | needed only with an `adjusted_*` file: warning, their currency and date are unknown |
| `reports.csv` | `Report`, `Date`, `Format` | report date and format on every view | those fields are `null` |
| `fund_grouping.csv` | `Fund group`, `Fund ID` | fund-group views and fields | fund-group views return an empty list with a warning |
| `banking_groups.csv` | `Name`, then any extra columns (passed through) | banking-group names and their extra details | groups are taken from `banking_groups_to_funds.csv` alone |
| `banking_groups_to_funds.csv` | `Banking group`, `Fund ID` | banking-group views (the saver profile) | banking-group views empty, warning |
| `adjusted_values.csv` | `Investment ID`, `Market value` | every amount in EUR (`exposure_eur`) | EUR amounts `null`; percentages per fund still work |
| `adjusted_fund_assets.csv` | `Fund ID`, `Total net assets` | percentages above the fund (banking groups, fund groups) | those percentages `null` |
| `grants/<part>.json` | the output of `freeports-validate collect`, [below](#grantspartjson) | who vouches for the files of the run's formats repository, engine, input database (`/grants`) | nothing about grants is shown |

The adjusted amounts are all in the currency and at the date given in `additional.json`
(`market_values`).

**Row-level problems are warnings, never silent:** a row referring to an ID that does not exist in
the output is ignored and counted; an investment without an adjusted value is left out of every EUR
sum and counted in the `coverage` of each view ([metrics.md](metrics.md#coverage)). The counts
appear in the startup log and in `/traceability`.

`fund_grouping.csv` was called `fund_groupping.csv` in the first notes; the spelling here is the
one the backend reads.

### `additional.json`

What the node knows about its additional files that no file says itself. Written by hand.

```json
{ "market_values": { "date": "2025-06-30", "currency": "EUR" },
  "grants": { "formats_repo": { "version": "v0.1.0", "collected_at": "2026-10-20T07:04:00Z" } } }
```

| Field | Required in the file | Meaning |
|---|---|---|
| `market_values.date`, `.currency` | if any `adjusted_*` file is present | when and in what the adjusted amounts were fixed |
| `grants.<part>.version`, `.collected_at` | for each `grants/<part>.json` present | the part's version the grants were collected at, and when (RFC 3339) |

Any other key is an error, so that a misspelt one is not silently ignored.

### `grants/<part>.json`

Who vouches for the files of a part behind the run: `formats_repo`, `engine`, `input_db`, or
`output` (the run record itself). Each is the **unchanged** output of

```console
$ git checkout <the run's version>            # at the part's root
$ freeports-validate --no-offline collect > <additional>/grants/formats_repo.json
```

and is described in `additional.json` (`grants`, above): the file does not say which version it
was collected at, nor when. The output has no version, so its description gives only
`collected_at`. A file without its description, or a description without its file, is an error.
At startup each is tied to the run like the input database:

| The grants | Result | `consistency` |
|---|---|---|
| the files they cover, by the hashes they recorded, give the run's `formats_repo.validation_sha256` | start | `verified` |
| that fingerprint cannot be rebuilt (a granted file had changed when collected), the run records none, or the part is the engine; the declared version is the run's and the run's part was not modified | start, warning | `declared` |
| another version, another fingerprint, or a modified part without a fingerprint | **refuse to start** | — |
| no `run.json`, or it does not record the part | start, warning | `null` |

The grants of the **output** are collected from the record itself, which is a container of its own
validation documents (under `validation.documents` in `run.json`): `freeports-validate --repo
<output>/run.json collect > <additional>/grants/output.json`. They are tied to the record the node
serves by what both state — the same documents (by their key in `validation.documents`), each vouching for
the same hash of `run.json` under the same methodologies — and are then `verified`. Grants
collected from another record, or from this one before a document was added or changed, **refuse
to start**, and so do output grants without a `run.json` or with a `version`. The node cannot
rebuild the hash a document covers (the record without its `validation`), so whether the grants
hold is what `collect` found.

The fingerprint is `validation_sha256`'s recipe over every granted file that exists (grants of a
`missing` file are left out): `"<sha256>  <path>"` lines in byte order of path, hashed — the
engine's `guides/devops/fingerprints.rst`. What the grants say — states, signatures, keys — is as
collected and is not checked by the node ([api.md](api.md#grants)).

### `run.json`

The record of how the output was produced, written by `freeports` beside the outputs when its
`record` setting is on — so it is part of the **output** source, not of the additional one. Its
shape is the engine's (schema `v4`, `packages/freeports/schema/run-record.schema.json` in the
engine repository); the node serves it exactly as written at `/data/output/run`, validation
documents included, and reads from it. `run.json` itself, like the log, is not an output: the node
does not list it among the files it checks.

| Field | Used for |
|---|---|
| `schema` | must be `v4`; another value, an older record included, is a startup error |
| `jobs[].target_lists` | the target lists: their union, in order of first appearance |
| `input_db` | the [consistency check](#consistency-check-at-startup) |
| `outputs` | the sha256 of every output file the run wrote, checked against the files served |
| `engine`, `formats_repo`, `generated_at` | shown in `/traceability` — the format repository by its `info` (description, version, `requires_api`, `validation_sha256`), never by a git commit; its `url` is overridden by the backend setting `formats_repo_url`, because a run usually points at a local checkout |
| `validation` | what is said about the record, in two parts: `methodologies`, the texts the record carries by key (the engine writes `run_production`, `run_replication`, `run_replication_forced`), and `documents`, the validation documents of the people who vouch for it, by document key (`{}` for a record nobody has signed). `/traceability` shows `signatures` from the documents that grant `run.json`: the role from the methodology (`run production`, `run replication`, `run replication forced`), and `origin: internal` with `carried_sha256`, the hash of that text, when the record carries that methodology's text. The node does not verify them; `freeports-validate check-grants --all`, run on the record downloaded from `/data/output/run`, does |

`replay.json`, the report `freeports replay` writes, is copied beside the record by whoever
replayed the run, when the replay was not identical and they grant it under `run replication
forced` with the record. The node reads nothing in it and serves it byte for byte at
`/data/output/replay`, so that the record downloaded with it can be checked whole; like `run.json`
it is not an output. A record whose documents grant `replay.json` while the output source has
none is a warning: that grant cannot be checked from what the node serves.

Without `run.json` the node serves the output as it is: `/traceability` reports *not recorded*,
every list of the input-db counts as a target list, and nothing is checked against a run.

## Consistency check at startup

The list membership the views compute comes from the input-db the node **serves**, and the views
show the output the node **serves**. If either is not what the run used and wrote, every figure is
potentially wrong. So, when `run.json` is present:

**Input-db.** The node hashes the files it read, with the recipe of `metadata.yaml`
(`analysis_finance_reports/docs/source/guides/devops/fingerprints.rst`), and compares them with the
fingerprints the run **computed** on its own input-db.

| Served input-db | Result | `/traceability` `input_db.consistency` |
|---|---|---|
| its files hash to the run's `computed` fingerprints | start | `verified` |
| they do not, but `metadata.yaml` declares the run's version and `declared` fingerprints, and the run's input-db was not `modified` | start, warning | `declared` |
| anything else | **refuse to start**, naming both versions and fingerprints | — |
| the run does not record its input-db | start, warning | `null` |

The middle row is a served input-db with files beyond the catalogue (a README in `lists/`, say),
or one edited without updating its `metadata.yaml`: the node cannot tell which, so it serves on
the declaration and says so. The catalogue is every file of an input-db as published, so the
first row is the normal case.

**Output.** Every output file served, the log excepted, must have the sha256 `outputs` records for
it: a different hash, or a file `outputs` does not list, refuses to start, naming the file. The log
is not an output of the run (it carries timestamps); files `outputs` lists that the node does not
serve are not its concern.

A list named in a job's `target_lists` that the input-db does not define is also a startup error.

## Every check, and its outcome

| Situation | Outcome |
|---|---|
| a source directory that does not exist; an HTTP error other than 404 | error |
| a required file missing (every output table but `.log.csv`, `investments_add_infos.yaml`, every input-db file including `metadata.yaml`) | error |
| a header without a column of the catalogue, or with a column it does not allow, or with one column twice — required or optional file alike; the order does not matter | error, naming the columns at fault and both headers |
| two columns of one file that would have the same name under `/data` (an extra column of `banking_groups.csv` differing only in case, say) | error, naming both |
| a value that does not parse as its column's type | error, naming the file |
| `metadata.yaml`, `run.json`, `additional.json`, `investments_add_infos.yaml` or `replay.json` malformed; `run.json` with a `schema` other than `v3`; `additional.json` with an unknown key | error |
| served input-db neither verified nor declared to be the one recorded in `run.json` | error |
| an output file other than the one recorded in `run.json`, or not recorded there | error |
| a target list the input-db does not define | error |
| `adjusted_*` present, `additional.json` present without `market_values` | error |
| `grants/<part>.json` without its description in `additional.json`, or the reverse; grants of another version or fingerprint than the run's | error |
| grants tied to the run only by their declared version, or not tied (no `run.json`) | warning |
| a key given twice: `Investment ID` in `adjusted_values`, `Fund ID` in `adjusted_fund_assets` and `fund_grouping`, `Report` in `reports`, `Name` in `banking_groups` | error — the value would be ambiguous |
| an optional file missing; no additional source at all | warning saying what is lost |
| `run.json` missing | warning; every list of the input-db counts as a target list, nothing is checked against a run |
| `run.json` without `input_db` | warning: consistency cannot be checked |
| `run.json` granting `replay.json`, which the output source lacks | warning: that grant cannot be checked from what the node serves |
| served input-db declared but not verified to be the run's | warning |
| `adjusted_*` present, `additional.json` missing | warning: their currency and date are unknown |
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
