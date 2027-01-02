#!/usr/bin/env python3
"""Replay every published operating claim offline. Carries no support authority."""

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import operational_window as window  # noqa: E402
from operational_window import Refusal, refuse  # noqa: E402

REGISTER = "semaprax.operational-claims.v1"
COMMON = {
    "id",
    "status",
    "scenario",
    "environment",
    "owner",
    "revision",
    "target",
    "evidence_url",
}
# Only a qualified row asserts anything that evidence must support.
DETAIL = {"qualified": "records", "experimental": "reason", "unsupported": "reason"}
FILES = {"directory", "release", "application", "workload"}
MAX_CLAIMS = 256


def component(value, label):
    """One plain path component, so a row cannot name files outside the root."""
    if not isinstance(value, str) or not re.fullmatch(
        r"[A-Za-z0-9][A-Za-z0-9._-]{0,127}", value
    ):
        refuse("input", f"{label} must be one plain file name")
    return value


def check_row(row, index):
    label = f"claims[{index}]"
    status = row.get("status") if isinstance(row, dict) else None
    if not isinstance(status, str) or status not in DETAIL:
        refuse("incomplete", f"{label}.status must be one of {sorted(DETAIL)}")
    window.fields(row, COMMON | {DETAIL[status]}, label)
    window.scan(row, label)
    for name in ("id", "owner", "scenario", "environment"):
        window.text(row[name], f"{label}.{name}")
    if row["scenario"] not in window.SCENARIOS or row["environment"] not in window.CLAIMS:
        refuse("incomplete", f"{label} scenario or environment")
    window.hexadecimal(row["revision"], f"{label}.revision", "", 40)
    for name, value in window.fields(
        row["target"], window.TARGET, f"{label}.target"
    ).items():
        window.text(value, f"{label}.target.{name}")
    window.source(row["evidence_url"], row["environment"], f"{label}.evidence_url")
    if status == "qualified":
        records = window.fields(row["records"], FILES, f"{label}.records")
        for name, value in records.items():
            component(value, f"{label}.records.{name}")
    else:
        window.text(row["reason"], f"{label}.reason")


def load_register(path):
    register, digest = window.load(path)
    window.fields(register, {"schema", "claims"}, "register")
    if register["schema"] != REGISTER:
        refuse("incomplete", "register schema")
    rows = register["claims"]
    if not isinstance(rows, list) or not 1 <= len(rows) <= MAX_CLAIMS:
        refuse("incomplete", f"register needs 1 to {MAX_CLAIMS} claims")
    ids, subjects = set(), set()
    for index, row in enumerate(rows):
        check_row(row, index)
        # One combination cannot be both qualified and unsupported.
        subject = json.dumps(
            [row["scenario"], row["environment"], row["revision"], row["target"]],
            sort_keys=True,
        )
        if row["id"] in ids or subject in subjects:
            refuse("duplicate", f"claims[{index}] repeats an id or combination")
        ids.add(row["id"])
        subjects.add(subject)
    return rows, digest


def replay(row, root, now):
    """Recheck one qualified row against its records. Returns the window report."""
    records = row["records"]
    directory = root / records["directory"]
    for path in (directory, directory / "reports"):
        if path.is_symlink() or not path.is_dir():
            refuse("input", f"{path.name} must be a directory, not a link")
    report = window.check(
        argparse.Namespace(
            plan=directory / "plan.json",
            evidence=directory / "evidence.json",
            release_manifest=directory / "release-manifest.json",
            reports=directory / "reports",
            release=directory / records["release"],
            application=directory / records["application"],
            workload=directory / records["workload"],
            claim=row["environment"],
        ),
        now,
    )
    if report["origin"] != "measured":
        refuse("synthetic", "a qualified claim needs measured results")
    for name, published, recorded in (
        ("scenario", row["scenario"], report["scenario"]),
        ("owner", row["owner"], report["owner"]),
        ("revision", row["revision"], report["bindings"]["revision"]),
        ("target", row["target"], report["target"]),
        ("evidence_url", row["evidence_url"], report["source"]),
    ):
        if published != recorded:
            refuse("claim", f"published {name} differs from its records")
    if report["result"] != "criteria-met":
        unmet = sorted(k for k, v in report["criteria"].items() if v != "met")
        refuse("criteria-unmet", ", ".join(unmet))
    return report


def evaluate(row, root, now):
    result = {name: row[name] for name in COMMON - {"status"}}
    result["published_status"] = result["status"] = row["status"]
    if row["status"] != "qualified":
        return {**result, "reason": row["reason"]}
    try:
        report = replay(row, root, now)
    except Refusal as error:
        return {**result, "status": "withdrawn", "reason": str(error)}
    except (OSError, ValueError, TypeError, OverflowError, RecursionError) as error:
        reason = f"input: {type(error).__name__}"
        return {**result, "status": "withdrawn", "reason": reason}
    for name in ("expires_at", "release_artifact", "bindings", "evidence_sha256"):
        result[name] = report[name]
    return result


def check(register, root, now):
    rows, digest = load_register(register)
    claims = [evaluate(row, root, now) for row in rows]
    expiries = [row["expires_at"] for row in claims if row["status"] == "qualified"]
    withdrawn = any(row["status"] == "withdrawn" for row in claims)
    return {
        "schema": "semaprax.operational-claims-check.v1",
        "authority": "none",
        "attestation": "caller supplied",
        "result": "claims-withdrawn" if withdrawn else "claims-current",
        "register_sha256": digest,
        "checked_at": f"{now:%Y-%m-%dT%H:%M:%SZ}",
        # The first moment after which this output may overstate a claim.
        "recheck_by": min(expiries, default=None),
        "claims": claims,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--register", type=Path, required=True)
    parser.add_argument("--records", type=Path, required=True)
    parser.add_argument("--as-of", help="replay at an earlier or later UTC time")
    args = parser.parse_args()
    now = (
        window.instant(args.as_of, "as-of") if args.as_of else datetime.now(timezone.utc)
    )
    report = check(args.register, args.records, now)
    print(json.dumps(report, sort_keys=True, separators=(",", ":")))
    return int(report["result"] != "claims-current")


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Refusal as error:
        print(f"operational claims refused: {error}", file=sys.stderr)
    except (OSError, ValueError, TypeError, OverflowError, RecursionError) as error:
        print(
            f"operational claims refused: input: {type(error).__name__}",
            file=sys.stderr,
        )
    sys.exit(2)
