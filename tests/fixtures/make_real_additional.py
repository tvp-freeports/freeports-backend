"""Regenerates real/input-db/metadata.yaml and real/additional/ from real/output/.

real/output/ and real/input-db/{companies,lists} are copies of the formats repository's test data
(see README.md); everything this script writes is synthetic, built by fixed rules so that a test
can recompute any expected value from the output alone. Run from this directory:
    python3 make_real_additional.py
"""

import csv
import json
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT, DB, ADD = HERE / "real/output", HERE / "real/input-db", HERE / "real/additional"


def rows(path):
    with open(path, newline="") as f:
        return list(csv.DictReader(f))


def write(path, header, body):
    with open(path, "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(header)
        w.writerows(body)


def fingerprint(directory):
    return subprocess.run(
        [str(HERE / "fingerprint.sh"), str(DB), directory], check=True, capture_output=True, text=True
    ).stdout.strip()


sha = {d: fingerprint(d) for d in ("companies", "lists")}
(DB / "metadata.yaml").write_text(
    "schema: v0.0.0\n"
    "info:\n"
    '  description: "freeports-backend test fixture (formats repository test input-db)"\n'
    "  version: v0.0.1\n"
    "sha256:\n"
    f"  companies: {sha['companies']}\n"
    f"  lists: {sha['lists']}\n"
)

ADD.mkdir(exist_ok=True)
funds = rows(OUT / "funds.csv")
investments = rows(OUT / "investments.csv")
assets = rows(OUT / "funds_assets.csv")

(ADD / "run.json").write_text(json.dumps({
    "schema": "v1",
    "generated_at": "2025-10-05T11:58:00Z",
    "freeports_version": "0.0.0-fixture",
    "target_lists": ["TEST"],
    "market_values": {"date": "2025-06-30", "currency": "EUR"},
    "formats_repo": {
        "url": "https://github.com/example/analysis_finance_reports_formats",
        "description": "fixture formats repository",
        "version": "v0.0.1",
        "validation_sha256": "0" * 64,
    },
    "input_db": {"version": "v0.0.1", "sha256": sha},
}, indent=2) + "\n")

write(ADD / "reports.csv", ["Report", "Date", "Format"], [["report", "2025-06-30", "MEDIOLANUM-EN24"]])


def group_of(name):
    if "PROVIDENT" in name:
        return "PROVIDENT"
    if "BOND" in name or "INCOME" in name:
        return "BOND"
    if "OPPORTUNITIES" in name:
        return "SECTOR"
    return "EQUITY"


# Rule: grouped by a keyword of the name. Fund 22 (SOLIDITY AND RETURN) is deliberately left
# ungrouped.
write(ADD / "fund_grouping.csv", ["Fund group", "Fund ID"],
      [[group_of(f["Name"]), f["ID"]] for f in funds if f["ID"] != "22"])

write(ADD / "banking_groups.csv", ["Name", "Country"],
      [["Banca_Mediolanum", "IT"], ["Mediobanca", "IT"]])

# Rule: every fund belongs to Banca_Mediolanum; the provident funds also to Mediobanca (a fund in
# two banking groups); Fund ID 999 does not exist (an orphan row).
mapping = [["Banca_Mediolanum", f["ID"]] for f in funds]
mapping += [["Mediobanca", f["ID"]] for f in funds if "PROVIDENT" in f["Name"]]
mapping += [["Mediobanca", "999"]]
write(ADD / "banking_groups_to_funds.csv", ["Banking group", "Fund ID"], mapping)

# Rule: adjusted value = market value (all holdings are already in EUR); investment 1 has none
# (an uncovered holding); Investment ID 9999 does not exist (an orphan row).
write(ADD / "adjusted_values.csv", ["Investment ID", "Market value"],
      [[i["ID"], i["Market value"]] for i in investments if i["ID"] != "1"] + [["9999", "1.0"]])

# Rule: adjusted net assets = latest Total net assets; fund 23 has none.
latest = {}
for a in assets:
    if a["Fund ID"] not in latest or a["Date"] > latest[a["Fund ID"]]["Date"]:
        latest[a["Fund ID"]] = a
write(ADD / "adjusted_fund_assets.csv", ["Fund ID", "Total net assets"],
      [[k, v["Total net assets"]] for k, v in sorted(latest.items(), key=lambda kv: int(kv[0])) if k != "23"])
