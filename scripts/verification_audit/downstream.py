#!/usr/bin/env python3
"""Account for consented downstream projects offline. Grants no authority."""

import argparse
from collections import Counter
from datetime import date
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from operational_window import Refusal, load, refuse  # noqa: E402

CORPUS = "semaprax.downstream-corpus.v1"
REPORT = "semaprax.application-workload.v1"
GOAL = 8
SNAPSHOT_FILES = 2050
OWNER = "wavect"
# Shared bytes go to the earliest origin, so a copy never counts as external.
ORIGINS = ("first-party", "vendored", "generated", "fixture", "external")
TARGETS = {"interpreter", "native", "wasm"}
CASES = TARGETS | {
    "format",
    "canonical_roundtrip",
    "wasm_build",
    "invalid_source",
    "edit_graph",
    "stale_edit",
}
CONTROLS = {
    "control_wrong_value": "passed",
    "control_crash": "passed",
    "control_timeout": "passed",
    "control_unavailable_target": "unmeasured",
}
WITHHELD = {"id", "origin", "consent"}
ENTRY = WITHHELD | {
    "maintainer",
    "domain",
    "license",
    "revision",
    "inclusion",
    "targets",
    "expected",
    "expected_failures",
    "locks",
    "files",
}
REPORT_KEYS = {
    "schema",
    "authority",
    "revision",
    "revision_attestation",
    "workload",
    "expected",
    "sources",
    "tools",
    "cases",
    "memory",
}
SLUG = r"[a-z0-9][a-z0-9-]{0,39}"
HANDLE = r"[A-Za-z0-9][A-Za-z0-9-]{0,38}"
COMMIT = r"[0-9a-f]{40}"
DIGEST = r"sha256:[0-9a-f]{64}"


def need(condition, code, detail):
    """Refuse without echoing the offending value, which may be private."""
    if not condition:
        refuse(code, detail)


def text(value, pattern):
    return isinstance(value, str) and re.fullmatch(pattern, value) is not None


def integer(value, low, high):
    return type(value) is int and low <= value <= high


def keys(value, names, label):
    need(isinstance(value, dict) and set(value) == names, "fields", label)


def names(value, allowed, label):
    need(
        isinstance(value, list)
        and all(isinstance(item, str) and item in allowed for item in value)
        and len(set(value)) == len(value),
        "fields",
        label,
    )


def day(value):
    need(text(value, r"\d{4}-\d{2}-\d{2}"), "date", "use YYYY-MM-DD")
    try:
        return date.fromisoformat(value)
    except ValueError:
        refuse("date", "not a calendar date")


def digests(entry):
    return [pin for pins in entry.get("files", {}).values() for pin in pins]


def withheld(entry):
    """Return (status, reason) for an external record without permission."""
    consent = entry.get("consent")
    need(isinstance(consent, dict), "fields", "consent")
    status = consent.get("status")
    if entry.get("origin") != "external" or status not in ("pending", "revoked"):
        return None
    keys(consent, {"status"}, "consent")
    need(set(entry) == WITHHELD, "consent", "remove metadata without approval")
    if status == "pending":
        return "blocked", "consent-pending"
    return "excluded", "consent-revoked"


def permitted(entry, as_of):
    """Check the consent of a complete record. Return None when it is current."""
    consent = entry["consent"]
    if entry["origin"] != "external":
        need(consent == {"status": "first-party"}, "consent", "first-party status")
        return None
    keys(consent, {"status", "approved_on", "expires_on"}, "consent")
    need(consent["status"] == "approved", "consent", "status")
    start, end = day(consent["approved_on"]), day(consent["expires_on"])
    need(start <= as_of, "consent", "approval is in the future")
    need(0 < (end - start).days <= 366, "consent", "approval period")
    return ("excluded", "consent-stale") if end <= as_of else None


def check_entry(entry, as_of):
    """Return None when eligible, otherwise (status, reason)."""
    need(isinstance(entry, dict), "fields", "entry")
    # The built-in #3984 workload has a fixed descriptive name.
    bundled = entry.get("id") == "first-party bundled collection pipeline"
    if bundled:
        need(entry.get("origin") == "first-party", "origin", "bundled workload")
    else:
        need(text(entry.get("id"), SLUG), "fields", "id")
    origin = entry.get("origin")
    need(origin in ("external", "first-party"), "fields", "entry origin")
    block = withheld(entry)
    if block:
        return block

    keys(entry, ENTRY, "entry")
    external = origin == "external"
    need(text(entry["maintainer"], HANDLE), "fields", "maintainer")
    own = entry["maintainer"].casefold() == OWNER
    need(own != external, "origin", "maintainer contradicts origin")
    for name in ("domain", "inclusion"):
        need(text(entry[name], SLUG), "fields", name)
    need(text(entry["license"], r"[A-Za-z0-9][A-Za-z0-9.+-]{0,39}"), "fields", "license")
    need(
        text(entry["revision"], COMMIT) or (not external and entry["revision"] is None),
        "fields",
        "revision",
    )
    names(entry["targets"], TARGETS, "targets")
    need(entry["targets"], "fields", "targets")
    need(integer(entry["expected"], -(2**63), 2**63 - 1), "fields", "expected")
    names(entry["expected_failures"], CASES, "expected_failures")

    files = entry["files"]
    need(isinstance(files, dict) and files.get(origin), "files", "no own sources")
    allowed = set(ORIGINS) - {"first-party" if external else "external"}
    need(set(files) <= allowed, "files", "file origin")
    need(all(isinstance(pins, list) for pins in files.values()), "files", "pins")
    pins = digests(entry)
    need(1 <= len(pins) <= 256, "files", "pin 1 to 256 files")
    need(all(text(pin, DIGEST) for pin in pins), "files", "digest")
    names(entry["locks"], set(pins), "locks")
    return permitted(entry, as_of)


def check_report(report):
    """Validate the application_workload.py report; return case results."""
    keys(report, REPORT_KEYS, "report")
    need(report["schema"] == REPORT, "report", "schema")
    need(report["authority"] == "explicit-local-execution", "report", "authority")
    need(text(report["revision"], COMMIT), "report", "revision")
    need(isinstance(report["workload"], str), "report", "workload")
    need(integer(report["expected"], -(2**63), 2**63 - 1), "report", "expected")
    for name in ("sources", "tools"):
        value = report[name]
        need(
            isinstance(value, dict)
            and 1 <= len(value) <= 256
            and all(text(pin, DIGEST) for pin in value.values()),
            "report",
            name,
        )
    need("compiler" in report["tools"], "report", "compiler digest")
    rows = report["cases"]
    need(isinstance(rows, list) and len(rows) <= 32, "report", "cases")
    results = {}
    for row in rows:
        need(isinstance(row, dict), "report", "case")
        name, result = row.get("case"), row.get("result")
        need(isinstance(name, str) and name not in results, "report", "case name")
        need(name in CASES or name in CONTROLS, "report", "unknown case")
        need(result in ("passed", "failed", "unmeasured"), "report", "case result")
        if name in TARGETS and result != "unmeasured":
            matched = row.get("observation") == "matched"
            need(matched == (result == "passed"), "report", "contradictory case")
            if result == "passed":
                need(type(row.get("exit")) is int and row["exit"] == 0, "report", "target exit")
        if name in CONTROLS and result == "passed":
            need(row.get("observation") == name.removeprefix("control_"), "report", "control observation")
        results[name] = result
    need((CASES | set(CONTROLS)) - set(results) <= {"wasm_build"}, "report", "missing case")
    need(
        all(results[name] == result for name, result in CONTROLS.items()),
        "report",
        "harness control",
    )
    if results["wasm"] != "unmeasured":
        need(results.get("wasm_build") == "passed" and "node" in report["tools"], "report", "wasm build or node missing")
    return results


def judge(entry, report, results, revision):
    row = {}
    if (
        report["revision"] != revision
        or report["expected"] != entry["expected"]
        or Counter(report["sources"].values()) != Counter(digests(entry))
    ):
        return {"status": "blocked", "reason": "stale-report"}
    ignored = TARGETS - set(entry["targets"])
    if "wasm" in ignored:
        ignored.add("wasm_build")
    scope = {name: result for name, result in results.items() if name not in ignored}
    failed = {name for name, result in scope.items() if result == "failed"}
    unmeasured = {
        name for name, result in scope.items() if name in CASES and result == "unmeasured"
    }
    # These cases cannot run once the step before them has failed.
    for cause, effect in (("wasm_build", "wasm"), ("edit_graph", "stale_edit")):
        if cause in failed:
            unmeasured.discard(effect)
    row["failed_cases"] = sorted(failed)
    if unmeasured:
        return row | {
            "status": "blocked",
            "reason": "unmeasured-cases",
            "unmeasured_cases": sorted(unmeasured),
        }
    expected = failed == set(entry["expected_failures"])
    row |= {"status": "measured", "outcome": "as-expected" if expected else "unexpected"}
    if not expected:
        row["route_to"] = entry["maintainer"]
    return row


def count_files(entries, provenance=None):
    """Count unique bytes by origin; also name entries with new external bytes."""
    # A missing workload does not make its known first-party or vendored bytes
    # independent. Classify measured bytes using every eligible provenance.
    owners = {}
    for origin in ORIGINS[:-1]:
        for entry in provenance if provenance is not None else entries:
            for pin in entry["files"].get(origin, []):
                owners.setdefault(pin, origin)
    seen, counts, fresh, total = set(), Counter(), set(), 0
    for origin in ORIGINS:
        for entry in entries:
            for pin in entry["files"].get(origin, []):
                total += 1
                if pin in seen:
                    continue
                seen.add(pin)
                category = owners.get(pin, origin)
                counts[category] += 1
                if category == "external":
                    fresh.add(entry["id"])
    unique = {origin: counts[origin] for origin in ORIGINS}
    return {"unique": unique, "duplicates": total - len(seen)}, fresh


def maintainers(entries, fresh):
    return len({e["maintainer"].casefold() for e in entries if e["id"] in fresh})


def account(corpus, reports, as_of, revision=None):
    keys(corpus, {"schema", "refresh_owner", "retention_days", "entries"}, "corpus")
    need(corpus["schema"] == CORPUS, "fields", "corpus schema")
    owner, retention = corpus["refresh_owner"], corpus["retention_days"]
    need(owner is None or text(owner, HANDLE), "fields", "refresh_owner")
    need(retention is None or integer(retention, 1, 3650), "fields", "retention_days")
    entries = corpus["entries"]
    need(isinstance(entries, list) and 1 <= len(entries) <= 256, "fields", "entries")
    need(not reports or text(revision, COMMIT), "revision", "full tested revision required")

    blocks = [check_entry(entry, as_of) for entry in entries]
    known = {entry["id"] for entry in entries}
    need(len(known) == len(entries), "duplicate", "entry id")
    supplied, compilers = {}, set()
    for report in reports:
        results = check_report(report)
        name = report["workload"]
        need(name in known, "report", "no matching entry")
        need(name not in supplied, "duplicate", "report")
        supplied[name] = report, results
        compilers.add(report["tools"]["compiler"])
    need(len(compilers) <= 1, "report", "use one compiler binary per accounting")

    rows, eligible, measured = [], [], []
    for entry, block in zip(entries, blocks):
        row = {"id": entry["id"], "origin": entry["origin"]}
        if block:
            row |= {"status": block[0], "reason": block[1]}
        else:
            eligible.append(entry)
            if entry["id"] in supplied:
                row |= judge(entry, *supplied[entry["id"]], revision)
            else:
                row |= {"status": "missing", "reason": "no-report"}
            if row["status"] == "measured":
                measured.append(entry)
        rows.append(row)

    declared, declared_fresh = count_files(eligible)
    checked, checked_fresh = count_files(measured, eligible)
    independent = maintainers(measured, checked_fresh)
    statuses = Counter(row["status"] for row in rows)
    external = checked["unique"]["external"]
    return {
        "schema": "semaprax.downstream-accounting.v1",
        "authority": "none",
        "consent_proof": "operator-held, not checked",
        "as_of": as_of.isoformat(),
        "revision": revision,
        "compiler": next(iter(compilers), None),
        "refresh_owner": owner,
        "retention_days": retention,
        "entries": rows,
        "statuses": {
            name: statuses[name] for name in ("measured", "missing", "blocked", "excluded")
        },
        "files": {"declared": declared, "checked": checked},
        "independent": {
            "goal": GOAL,
            "declared": maintainers(eligible, declared_fresh),
            "measured": independent,
            "remaining": max(0, GOAL - independent),
        },
        "comparison": {
            "snapshot": "AILANG v1.10.0, approximate, includes its own examples",
            "snapshot_files": SNAPSHOT_FILES,
            "external_checked_files": external,
            "gap": SNAPSHOT_FILES - external,
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--corpus", type=Path, default=Path(__file__).resolve().with_name("downstream.json")
    )
    parser.add_argument("--as-of", required=True, help="consent date, YYYY-MM-DD")
    parser.add_argument("--revision", help="tested compiler commit, needed with reports")
    parser.add_argument("--report", type=Path, action="append", default=[])
    args = parser.parse_args()
    need(len(args.report) <= 256, "report", "too many reports")
    result = account(
        load(args.corpus)[0],
        [load(path)[0] for path in args.report],
        day(args.as_of),
        args.revision,
    )
    print(json.dumps(result, sort_keys=True, separators=(",", ":")))
    return int(any(row.get("outcome") == "unexpected" for row in result["entries"]))


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Refusal as error:
        print(f"downstream accounting refused: {error}", file=sys.stderr)
    except (ValueError, RecursionError):
        print("downstream accounting refused: input: invalid JSON", file=sys.stderr)
    sys.exit(2)
