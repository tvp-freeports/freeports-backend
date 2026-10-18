# Test fixtures

Each fixture is a complete set of the three sources a node serves (`docs/data-sources.md`):
`output/`, `input-db/`, `additional/`.

| Fixture | Purpose |
|---|---|
| `real/` | a real `freeports` run: smoke tests, query examples, load-time behaviour on real shapes |
| `tiny/` | a hand-built run small enough that every metric is computed by hand below |
| `tiny-variants/` | single-purpose deviations from `tiny/`, each used in place of one of its sources |

## `real/`

| Path | Provenance |
|---|---|
| `output/` | copy of `analysis_finance_reports_formats/tests/formats/MEDIOLANUM-EN24/out/` (formats repository commit `5bffce4`): 23 funds, 189 holdings, all in EUR |
| `input-db/companies/`, `input-db/lists/` | copy of `analysis_finance_reports_formats/tests/input_db/` (same commit): one list, `TEST` |
| `input-db/metadata.yaml` | written by `make_real_additional.py`, fingerprints computed with `fingerprint.sh` |
| `additional/` | synthetic, written by `make_real_additional.py` — the rules are in its comments |

Deliberate gaps in `real/additional/`: investment 1 has no adjusted value; fund 22 has no fund
group; fund 23 has no adjusted net assets; `banking_groups_to_funds.csv` names Fund ID 999 and
`adjusted_values.csv` Investment ID 9999, neither of which exists. The provident funds (6, 18–21)
belong to two banking groups.

To regenerate after changing the copied data: `python3 make_real_additional.py`.

`fingerprint.sh <input-db root> <companies|lists>` reproduces the `sha256` recipe of
`metadata.yaml` (`analysis_finance_reports/docs/source/guides/devops/fingerprints.rst`).

## `tiny/`

Target lists `L1`, `L2`; `L3` exists in the input-db but is not a target list.

| Company | Lists |
|---|---|
| Alpha | L1 |
| Beta | L1, L2 |
| Gamma | L2 |
| Delta | L3 |

| Fund | Report | Latest net assets | Older row | Banking groups | Fund group | Adjusted net assets |
|---|---|---|---|---|---|---|
| 1 FUND ONE | R1 | 2 000 000 EUR (2025-12-31) | 1 000 000 (2024-12-31) | Bank X | G-EQUITY | 2 020 000 |
| 2 FUND TWO | R1 | 500 000 EUR | — | Bank X, Bank Y | G-MIXED | 505 000 |
| 3 FUND THREE | R2 | 300 000 USD | — | Bank Y | G-EQUITY | — |

| Inv. | Fund | Investee | Market value | Cur. | Adjusted (EUR) | Note |
|---|---|---|---|---|---|---|
| 1 | 1 | Alpha | 10 000 | EUR | 10 100 | |
| 2 | 1 | Beta | 20 000 | EUR | 20 200 | triggering text contains a comma |
| 3 | 1 | Gamma | 5 000 | USD | 4 600 | currency ≠ fund's: out of `exposure`, in `exposure_eur` |
| 4 | 1 | Delta | 4 000 | EUR | 4 040 | L3 only: never listed; bond with add-infos |
| 5 | 2 | Beta | 8 000 | EUR | 8 080 | |
| 6 | 2 | Gamma | 2 000 | EUR | 2 020 | |
| 7 | 3 | Alpha | 3 000 | USD | 2 760 | |
| 8 | 3 | Beta | 6 000 | USD | 5 520 | bond with add-infos |
| 9 | 3 | Gamma | 1 500 | USD | 1 380 | |
| 10 | 3 | Alpha | 750 | USD | — | no adjusted value: uncovered |

### Expected metrics (`docs/metrics.md`)

Computed by hand, then cross-checked by an independent script. Percentages are fractions.

**Lists `L1`+`L2` (default) — companies Alpha, Beta, Gamma**

| | exposure | exposure_pct | exposure_eur | holdings | companies | uncovered | total_net_assets_eur |
|---|---|---|---|---|---|---|---|
| fund 1 | 30 000 | 0.015 | 34 900 | 3 | 3 | 0 | 2 020 000 |
| fund 2 | 10 000 | 0.02 | 10 100 | 2 | 2 | 0 | 505 000 |
| fund 3 | 11 250 | 0.0375 | 9 660 | 4 | 3 | 1 | null |
| Bank X (1, 2) | — | 45 000 / 2 525 000 = 0.017821782… | 45 000 | 5 | 3 | 0 | 2 525 000 |
| Bank Y (2, 3) | — | 10 100 / 505 000 = 0.02 (fund 3 lacks adjusted net assets) | 19 760 | 6 | 3 | 1 | 505 000 |

`covered` under the default: Bank X — funds 1, 2; 45 000; 2 525 000. Bank Y — fund 2 only;
10 100; 505 000.

**Lists `L1` only — Alpha, Beta**

| | exposure | exposure_pct | exposure_eur | holdings | companies |
|---|---|---|---|---|---|
| fund 1 | 30 000 | 0.015 | 30 300 | 2 | 2 |
| fund 2 | 8 000 | 0.016 | 8 080 | 1 | 1 |
| fund 3 | 9 750 | 0.0325 | 8 280 | 3 | 2 |
| Bank X | — | 0.0152 | 38 380 | 3 | 2 |
| Bank Y | — | 0.016 | 16 360 | 4 | 2 |

**Lists `L2` only — Beta, Gamma** (also fund 1's `by_list.L2` under the default)

| | exposure | exposure_pct | exposure_eur | holdings | companies |
|---|---|---|---|---|---|
| fund 1 | 20 000 | 0.01 | 24 800 | 2 | 2 |
| fund 2 | 10 000 | 0.02 | 10 100 | 2 | 2 |
| fund 3 | 7 500 | 0.025 | 6 900 | 2 | 2 |

Under the default, fund 1's `by_list` gives L1 30 000 + L2 20 000 = 50 000 ≠ 30 000: the union
rule, on purpose.

`lists=L3` is a `400` (not a target list).

## `tiny-variants/`

| Variant | Replaces | Expected |
|---|---|---|
| `empty-additional/` | `additional` | starts; every optional feature off, one warning per missing file |
| `mismatch-additional/` | `additional` (only `run.json`, input-db version and sha256 changed) | refuses to start, naming both values |
| `unknown-list-additional/` | `additional` (`target_lists` names `L9`) | refuses to start |
| `orphans-additional/` | `additional` (Fund ID 77, Investment ID 88) | starts; orphan rows ignored and counted |
| `bad-header-output/` | `output` (`Market Value` instead of `Market value`) | refuses to start, naming file, expected and found header |
