"""Writes `output/run.json` of the `tiny` and `real` fixtures: a run record of schema v3, as
`freeports --record` writes it (`analysis_finance_reports/packages/freeports/schema/
run-record.schema.json`), with the hashes of the files the fixture actually holds.

Rerun after changing a fixture's output or input-db: the node compares both with the record at
startup and refuses a fixture whose record no longer matches. The record carries the engine's three
methodologies, as the engine writes them, read from the engine repository (`ENGINE`, by default the
sibling of this repository), and no validation documents: `sign_run_record.sh` adds those of
`tiny`.

    python3 make_run_record.py && ./sign_run_record.sh
"""

import hashlib
import json
import os
from pathlib import Path

HERE = Path(__file__).parent
ENGINE = Path(os.environ.get("ENGINE", HERE / "../../../analysis_finance_reports"))
#: The texts the engine writes into every record, by key (`run_record.rs`).
PAGES = ENGINE / "packages/freeports/src/cli/run_record"

def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fingerprint(root: Path, group: str) -> str:
    """The recipe of `fingerprint.sh`: `"<hash>  <path>"` lines in byte order, hashed."""
    paths = sorted(
        (p.relative_to(root).as_posix() for p in (root / group).rglob("*") if p.is_file()),
        key=lambda p: p.encode(),
    )
    listing = "".join(f"{sha256(root / p)}  {p}\n" for p in paths)
    return hashlib.sha256(listing.encode()).hexdigest()


def granted_fingerprint(fixture: str) -> str:
    """`validation_sha256` rebuilt from the fixture's grants (`grants/formats_repo.json`): every
    granted file that exists, by the hash its grant recorded — the recipe of `fingerprint.sh`."""
    model = json.loads((HERE / fixture / "additional" / "grants" / "formats_repo.json").read_text())
    files = {g["path"]: g["sha256"] for g in model["grants"] if g["state"] != "missing"}
    listing = "".join(f"{files[p]}  {p}\n" for p in sorted(files, key=lambda p: p.encode()))
    return hashlib.sha256(listing.encode()).hexdigest()


def outputs(directory: Path) -> dict:
    """Every output file but the log, the record itself and the replay's report."""
    return {
        p.name: sha256(p)
        for p in sorted(directory.iterdir())
        if p.is_file() and p.name not in (".log.csv", "run.json", "replay.json")
    }


def carried_methodologies() -> dict:
    """The methodologies the engine writes into a record: `run-production.rst` as `run_production`."""
    return {
        key: {"format": "rst", "content": (PAGES / f"{key.replace('_', '-')}.rst").read_text()}
        for key in ("run_production", "run_replication", "run_replication_forced")
    }


def input_db(root: Path, description: str, version: str) -> dict:
    groups = {group: fingerprint(root, group) for group in ("companies", "lists")}
    return {
        "url": None,
        "description": description,
        "version": version,
        "modified": False,
        "fingerprints": {"declared": groups, "computed": dict(groups)},
    }


def formats_repo(url: str, description: str, version: str, validation: str) -> dict:
    groups = {
        "content": "a" * 64,
        "metadata": "b" * 64,
        "tests": "c" * 64,
    }
    return {
        "url": url,
        "description": description,
        "version": version,
        "requires_api": "1.0",
        "validation_sha256": validation,
        "modified": False,
        "fingerprints": {"declared": groups, "computed": dict(groups)},
    }


def record(fixture: str, *, generated_at, formats, db, jobs) -> dict:
    base = HERE / fixture
    engine_groups = {"core": "d" * 64, "dependencies": "e" * 64, "plugin_api": "f" * 64}
    out = {
        "schema": "v3",
        "generated_at": generated_at,
        "duration_s": 1.5,
        "engine": {
            "version": "0.0.0-fixture",
            "api_version": "1.0",
            "modified": False,
            "fingerprints": {"declared": engine_groups, "computed": dict(engine_groups)},
            "build_profile": "release",
            "python": "3.12.0",
            "pymupdf": "1.27.2.3",
            "platform": {"os": "linux", "arch": "x86_64"},
        },
        "formats_repo": formats,
        "input_db": input_db(base / "input-db", *db),
        "configuration": {
            "out_profile": "regular",
            "out_flags": {"separate_out": False, "archive": False},
            "non_functional": {
                "parallelism": {"jobs": "auto", "pages": "auto"},
                "verbosity": "info",
                "save_pdf": False,
            },
        },
        "jobs": jobs,
        "outputs": outputs(base / "output"),
        "validation": {"methodologies": carried_methodologies(), "documents": {}},
    }
    return out


def job(index: int, fmt: str, lists: list, report: str, digit: str) -> dict:
    return {
        "index": index,
        "status": "succeeded",
        "configured_format": fmt,
        "format": fmt,
        "format_origin": "configuration",
        "target_lists": lists,
        "documents": [
            {"name": report, "source": f"{report}.pdf", "sha256": digit * 64, "size": 1000, "status": "read"}
        ],
    }


def replay_report(data: dict) -> dict:
    """`replay.json` as `freeports replay` writes it after an identical replay of the record `data`
    (`analysis_finance_reports/packages/freeports/schema/replay.schema.json`): every input and
    result the same, and the record's body embedded."""

    def component(recorded):
        if recorded is None:
            return None
        return {"recorded_version": recorded["version"], "version": recorded["version"], "differing": []}

    engine = data["engine"]
    documents = [
        {"job": j["index"], "name": d["name"], "source": d["source"], "sha256": d["sha256"], "check": "found"}
        for j in data["jobs"]
        for d in j["documents"]
    ]
    return {
        "schema": "v1",
        "generated_at": data["generated_at"],
        "verdict": "identical",
        "inputs": {
            "same": True,
            "engine": component(engine),
            "formats_repo": component(data["formats_repo"]),
            "input_db": component(data["input_db"]),
            "pymupdf": {"recorded": engine["pymupdf"], "current": engine["pymupdf"]},
            "documents": documents,
        },
        "results": {
            "same": True,
            "replayed": len(data["jobs"]),
            "jobs": [],
            "outputs": {"same": len(data["outputs"]), "different": [], "missing": [], "extra": []},
        },
        "record": {key: value for key, value in data.items() if key != "validation"},
    }


def write_replay(fixture: str, data: dict) -> None:
    path = HERE / fixture / "output" / "replay.json"
    path.write_text(json.dumps(replay_report(data), indent=2) + "\n")
    print(f"wrote {path.relative_to(HERE)}")


def write(fixture: str, data: dict) -> None:
    path = HERE / fixture / "output" / "run.json"
    path.write_text(json.dumps(data, indent=2) + "\n")
    print(f"wrote {path.relative_to(HERE)}")
    write_replay(fixture, data)


write(
    "tiny",
    record(
        "tiny",
        generated_at="2026-01-31T10:00:00Z",
        formats=formats_repo(
            "https://github.com/example/formats", "tiny fixture formats", "v0.1.0",
            # Its grants have one `changed`, so the node can only take them as declared: this
            # value is filler.
            "1" * 64
        ),
        db=("freeports-backend tiny fixture", "v1.0.0"),
        # Two jobs so that the target lists are a union: L1 first, then L2.
        jobs=[job(0, "TINY-EN25", ["L1"], "R1", "2"), job(1, "TINY-EN25", ["L1", "L2"], "R2", "3")],
    ),
)
write(
    "real",
    record(
        "real",
        generated_at="2025-10-05T11:58:00Z",
        formats=formats_repo(
            "https://github.com/example/analysis_finance_reports_formats",
            "fixture formats repository",
            "v0.1.0",
            granted_fingerprint("real"),
        ),
        db=("freeports-backend test fixture (formats repository test input-db)", "v0.0.1"),
        jobs=[job(0, "MEDIOLANUM-EN24", ["TEST"], "MEDIOLANUM-EN24", "5")],
    ),
)
