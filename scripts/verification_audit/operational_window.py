#!/usr/bin/env python3
"""Check one declared operating window offline. Carries no support authority."""

import argparse
from datetime import datetime, timedelta, timezone
import hashlib
import ipaddress
import json
import os
import stat
from pathlib import Path
import re
import sys
from urllib.parse import urlsplit

PLAN = "semaprax.operational-plan.v1"
EVIDENCE = "semaprax.operational-evidence.v1"
MANIFEST = "semaprax.release-manifest.v1"
SCENARIOS = {"issue-3990", "issue-3991", "issue-3992"}
CLAIMS = ("local", "simulator", "hosted", "physical")
DRILLS = {
    "deployment",
    "rollback",
    "restore",
    "incident-report",
    "vulnerability-response",
}
TARGET = {
    "os",
    "os_version",
    "arch",
    "runtime",
    "browser",
    "native_abi",
    "device",
    "tooling",
}
OPTIONAL_TARGET = {"browser", "native_abi", "device"}
BINDINGS = {"revision", "release_sha256", "application_sha256", "workload_sha256"}
# Suggested starting points, not required limits.
CEILINGS = {
    "max_incorrect": 0,
    "max_error_ppm": 1000,
    "max_unavailable_ppm": 5000,
    "max_p95_ms": 1000,
    "max_peak_kib": 1048576,
    "max_recovery_seconds": 900,
}
NOT_APPLICABLE = "not-applicable"
PLACEHOLDER = re.compile(
    r"\b(?:tbd|todo|fixme|changeme|placeholder|dummy|example)\b|<[^>]*>"
    r"|^\s*(?:unknown|none|null|n/?a|x+|\?+|-*)\s*$",
    re.IGNORECASE,
)


class Refusal(Exception):
    """The input cannot support the requested claim."""


def refuse(code, detail):
    raise Refusal(f"{code}: {detail}")


def read_file(path, limit, *, digest_only=False):
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    if not getattr(os, "O_NOFOLLOW", 0):
        refuse("input", "safe no-follow reads are unavailable")
    try:
        with os.fdopen(os.open(path, flags), "rb") as stream:
            before = os.fstat(stream.fileno())
            if not stat.S_ISREG(before.st_mode) or before.st_size > limit:
                refuse("input", f"{path.name} must be a regular file within its size limit")
            hasher, chunks, size = hashlib.sha256(), [], 0
            while True:
                chunk = stream.read(min(1 << 20, limit + 1 - size))
                if not chunk:
                    break
                size += len(chunk)
                if size > limit:
                    refuse("input", f"{path.name} exceeds its size limit")
                hasher.update(chunk)
                if not digest_only:
                    chunks.append(chunk)
            after = os.fstat(stream.fileno())
            identity = lambda st: (st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns)
            if identity(before) != identity(after) or size != before.st_size:
                refuse("input", f"{path.name} changed while reading")
            return (None if digest_only else b"".join(chunks)), "sha256:" + hasher.hexdigest(), size
    except OSError as error:
        raise Refusal(f"input: cannot safely read {path.name}") from error


def file_digest(path):
    return read_file(path, 1 << 30, digest_only=True)[1]


def load(path):
    def unique(pairs):
        result = dict(pairs)
        if len(result) != len(pairs):
            refuse("duplicate", f"JSON key in {path.name}")
        return result

    data, digest, _ = read_file(path, 4 << 20)
    value = json.loads(data, object_pairs_hook=unique)
    return value, digest


def fields(value, names, label):
    if not isinstance(value, dict):
        refuse("incomplete", f"{label} must be an object")
    if set(value) != set(names):
        refuse("incomplete", f"{label} fields {sorted(set(value) ^ set(names))}")
    return value


def scan(value, label):
    """Refuse nulls and placeholders anywhere in caller-authored records."""
    if value is None or value == "unmeasured":
        refuse("unmeasured", label)
    if isinstance(value, str) and PLACEHOLDER.search(value):
        refuse("placeholder", label)
    if isinstance(value, dict):
        for key, child in value.items():
            scan(child, f"{label}.{key}")
    elif isinstance(value, list):
        for index, child in enumerate(value):
            scan(child, f"{label}[{index}]")


def text(value, label):
    if not isinstance(value, str) or not 1 <= len(value) <= 512:
        refuse("incomplete", f"{label} must be short text")
    return value


def number(value, label, low=0):
    if type(value) is not int or not low <= value < 2**53:
        refuse("incomplete", f"{label} must be an integer of at least {low}")
    return value


def hexadecimal(value, label, prefix="sha256:", size=64):
    if not isinstance(value, str) or not re.fullmatch(
        f"{prefix}[0-9a-f]{{{size}}}", value
    ):
        refuse("incomplete", f"{label} must be an exact digest or revision")
    if len(set(value.removeprefix(prefix))) < 4:
        refuse("placeholder", label)
    return value


def instant(value, label):
    if not isinstance(value, str) or not re.fullmatch(
        r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", value
    ):
        refuse("incomplete", f"{label} must be UTC seconds ending in Z")
    return datetime.strptime(value, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc)


def span(row, label):
    start = instant(row["started_at"], f"{label}.started_at")
    end = instant(row["ended_at"], f"{label}.ended_at")
    if end <= start:
        refuse("incomplete", f"{label} has no duration")
    return start, end


def source(value, claim, label):
    if claim not in ("hosted", "physical"):
        text(value, label)
        return
    url = urlsplit(text(value, label))
    host = (url.hostname or "").rstrip(".")
    reserved = {"localhost", "local", "internal", "test", "invalid", "example"}
    try:
        ipaddress.ip_address(host)
        address = True
    except ValueError:
        address = False
    if (
        url.scheme != "https"
        or url.username is not None
        or "." not in host
        or address
        or host.rsplit(".", 1)[-1] in reserved
        or url.path in ("", "/")
    ):
        refuse("local-only", f"{label} needs a specific remote https record")


def check_plan(plan, claim):
    fields(
        plan,
        {
            "schema",
            "declared_at",
            "scenario",
            "workload",
            "environment",
            "owner",
            "target",
            "bindings",
            "window_seconds",
            "max_interval_seconds",
            "max_age_seconds",
            "criteria",
        },
        "plan",
    )
    scan(plan, "plan")
    if plan["schema"] != PLAN or plan["scenario"] not in SCENARIOS:
        refuse("incomplete", "plan schema or scenario")
    if plan["environment"] != claim:
        refuse("environment", f"plan cannot support a {claim} claim")
    for name in ("workload", "owner"):
        text(plan[name], f"plan.{name}")
    for name, value in fields(plan["target"], TARGET, "target").items():
        text(value, f"target.{name}")
        if value == NOT_APPLICABLE and (
            name not in OPTIONAL_TARGET or (claim == "physical" and name == "device")
        ):
            refuse("incomplete", f"target.{name} must be named")
    for name, value in fields(plan["bindings"], BINDINGS, "bindings").items():
        if name == "revision":
            hexadecimal(value, name, "", 40)
        else:
            hexadecimal(value, name)
    names = set(CEILINGS) | {"min_operations_per_hour"}
    criteria = fields(plan["criteria"], names, "criteria")
    for name in CEILINGS:
        number(criteria[name], name)
    if criteria["max_error_ppm"] > 1000000 or criteria["max_unavailable_ppm"] > 1000000:
        refuse("criteria", "parts per million cannot exceed one million")
    number(criteria["min_operations_per_hour"], "min_operations_per_hour", 1)
    number(plan["window_seconds"], "window_seconds", 1)
    number(plan["max_interval_seconds"], "max_interval_seconds", 1)
    number(plan["max_age_seconds"], "max_age_seconds", 1)


def check_release(manifest, release, application, workload, bindings):
    if not isinstance(manifest, dict) or manifest.get("schema") != MANIFEST:
        refuse("artifact", "unsupported release manifest")
    if manifest.get("commit") != bindings["revision"]:
        refuse("artifact", "release revision differs")
    _, release_digest, release_size = read_file(release, 1 << 30, digest_only=True)
    if (
        release_digest != bindings["release_sha256"]
        or file_digest(application) != bindings["application_sha256"]
        or file_digest(workload) != bindings["workload_sha256"]
    ):
        refuse("artifact", "distributed bytes differ from the plan")
    rows = manifest.get("artifacts")
    matches = [
        row
        for row in (rows if isinstance(rows, list) else [])
        if isinstance(row, dict) and row.get("digest") == bindings["release_sha256"]
    ]
    if len(matches) > 1:
        refuse("duplicate", "release artifact")
    if (
        not matches
        or matches[0].get("name") != release.name
        or matches[0].get("size") != release_size
    ):
        refuse("artifact", "archive is not listed by this release manifest")
    return matches[0]


def measure(rows, start, end, plan):
    """Recompute totals from contiguous intervals. Supplied verdicts are ignored."""
    if not isinstance(rows, list) or not rows:
        refuse("unmeasured", "no intervals")
    totals = dict.fromkeys(
        ("operations", "errors", "incorrect", "unavailable_seconds"), 0
    )
    p95, peak, slow = 0, 0, 0
    cursor = start
    names = set(totals) | {"started_at", "ended_at", "p95_ms", "peak_kib"}
    for index, row in enumerate(rows):
        label = f"intervals[{index}]"
        fields(row, names, label)
        first, last = span(row, label)
        if first < cursor:
            refuse("duplicate", f"{label} overlaps or repeats an earlier interval")
        if first > cursor:
            refuse("incomplete", f"gap before {label}")
        seconds = int((last - first).total_seconds())
        if seconds > plan["max_interval_seconds"]:
            refuse("incomplete", f"{label} is longer than declared")
        for name in totals:
            totals[name] += number(row[name], f"{label}.{name}")
        if not row["operations"]:
            refuse("unmeasured", f"{label} has no operations")
        if (
            row["errors"] + row["incorrect"] > row["operations"]
            or row["unavailable_seconds"] > seconds
        ):
            refuse("incomplete", f"{label} counts are inconsistent")
        p95 = max(p95, number(row["p95_ms"], f"{label}.p95_ms"))
        peak = max(peak, number(row["peak_kib"], f"{label}.peak_kib", 1))
        slow += row["p95_ms"] > plan["criteria"]["max_p95_ms"]
        cursor = last
    if cursor != end:
        refuse("incomplete", "intervals do not cover the whole window")
    return {
        **totals,
        "worst_p95_ms": p95,
        "peak_kib": peak,
        "intervals": len(rows),
        "slow_intervals": slow,
    }


def check_drills(rows, start, end, claim):
    if not isinstance(rows, list):
        refuse("incomplete", "drills")
    seen = {}
    for index, row in enumerate(rows):
        label = f"drills[{index}]"
        fields(
            row,
            {
                "kind",
                "result",
                "owner",
                "started_at",
                "ended_at",
                "report_sha256",
                "source",
            },
            label,
        )
        kind = text(row["kind"], f"{label}.kind")
        if kind in seen:
            refuse("duplicate", f"drill {kind}")
        if kind not in DRILLS or row["result"] not in ("passed", "failed"):
            refuse("incomplete", label)
        text(row["owner"], f"{label}.owner")
        source(row["source"], claim, f"{label}.source")
        first, last = span(row, label)
        if first < start or last > end:
            refuse("stale", f"drill {kind} is outside the window")
        seen[kind] = (row["result"], int((last - first).total_seconds()))
    if set(seen) != DRILLS:
        refuse("incomplete", f"missing drills {sorted(DRILLS - set(seen))}")
    return seen


def check(args, now):
    plan, plan_digest = load(args.plan)
    evidence, evidence_digest = load(args.evidence)
    check_plan(plan, args.claim)
    fields(
        evidence,
        {
            "schema",
            "plan_sha256",
            "scenario",
            "environment",
            "origin",
            "target",
            "bindings",
            "started_at",
            "ended_at",
            "source",
            "report_sha256",
            "intervals",
            "drills",
            "blockers",
        },
        "evidence",
    )
    scan(evidence, "evidence")
    if evidence["schema"] != EVIDENCE:
        refuse("incomplete", "evidence schema")
    if evidence["environment"] != args.claim:
        refuse("environment", f"evidence cannot support a {args.claim} claim")
    if evidence["origin"] not in ("measured", "synthetic"):
        refuse("incomplete", "evidence origin")
    if evidence["origin"] == "synthetic" and args.claim in ("hosted", "physical"):
        refuse("synthetic", f"inputs cannot support a {args.claim} claim")
    if evidence["bindings"] != plan["bindings"]:
        refuse("artifact", "evidence covers a different artifact or workload")
    if (
        evidence["plan_sha256"] != plan_digest
        or evidence["scenario"] != plan["scenario"]
        or evidence["target"] != plan["target"]
    ):
        refuse("plan", "evidence does not match the declared plan")
    source(evidence["source"], args.claim, "evidence.source")
    start, end = span(evidence, "evidence")
    if instant(plan["declared_at"], "declared_at") >= start:
        refuse("plan", "criteria were declared after collection began")
    if end > now:
        refuse("incomplete", "the window has not ended")
    expires = end + timedelta(seconds=plan["max_age_seconds"])
    if now > expires:
        refuse("stale", f"evidence expired at {expires:%Y-%m-%dT%H:%M:%SZ}")
    seconds = int((end - start).total_seconds())
    if seconds < plan["window_seconds"]:
        refuse("incomplete", "the window is shorter than declared")
    manifest, manifest_digest = load(args.release_manifest)
    artifact = check_release(manifest, args.release, args.application, args.workload, plan["bindings"])
    totals = measure(evidence["intervals"], start, end, plan)
    drills = check_drills(evidence["drills"], start, end, args.claim)
    reports = [evidence["report_sha256"]] + [
        row["report_sha256"] for row in evidence["drills"]
    ]
    for report in reports:
        name = hexadecimal(report, "report_sha256").removeprefix("sha256:")
        if file_digest(args.reports / name) != report:
            refuse("artifact", "attached report bytes differ")
    if len(set(reports)) != len(reports):
        refuse("duplicate", "one report cannot stand for several results")
    if not isinstance(evidence["blockers"], list):
        refuse("incomplete", "blockers")
    blockers = {}
    for row in evidence["blockers"]:
        fields(row, {"id", "owner", "mitigation", "status"}, "blocker")
        for name in row:
            text(row[name], f"blocker.{name}")
        if row["id"] in blockers:
            refuse("duplicate", "blocker")
        if row["status"] not in ("open", "resolved"):
            refuse("incomplete", "blocker status")
        blockers[row["id"]] = row["status"]

    limits = plan["criteria"]
    passed = {
        "correctness": totals["incorrect"] <= limits["max_incorrect"],
        "errors": totals["errors"] * 10**6
        <= limits["max_error_ppm"] * totals["operations"],
        "availability": totals["unavailable_seconds"] * 10**6
        <= limits["max_unavailable_ppm"] * seconds,
        "latency": totals["worst_p95_ms"] <= limits["max_p95_ms"],
        "throughput": totals["operations"] * 3600
        >= limits["min_operations_per_hour"] * seconds,
        "memory": totals["peak_kib"] <= limits["max_peak_kib"],
        "recovery": max(drills["rollback"][1], drills["restore"][1])
        <= limits["max_recovery_seconds"],
        "drills": all(result == "passed" for result, _ in drills.values()),
        "blockers": "open" not in blockers.values(),
    }
    return {
        "schema": "semaprax.operational-check.v1",
        "authority": "none",
        "attestation": "caller supplied",
        "result": "criteria-met" if all(passed.values()) else "criteria-unmet",
        "environment": args.claim,
        "origin": evidence["origin"],
        "owner": plan["owner"],
        "source": evidence["source"],
        "scenario": plan["scenario"],
        "target": plan["target"],
        "bindings": plan["bindings"],
        "release_artifact": artifact["name"],
        "plan_sha256": plan_digest,
        "evidence_sha256": evidence_digest,
        "release_manifest_sha256": manifest_digest,
        "checked_at": f"{now:%Y-%m-%dT%H:%M:%SZ}",
        "expires_at": f"{expires:%Y-%m-%dT%H:%M:%SZ}",
        "window_seconds": seconds,
        "totals": totals,
        "criteria": {
            name: "met" if value else "unmet" for name, value in passed.items()
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in (
        "plan",
        "evidence",
        "release-manifest",
        "release",
        "application",
        "workload",
        "reports",
    ):
        parser.add_argument(f"--{name}", type=Path, required=True)
    parser.add_argument("--claim", choices=CLAIMS, required=True)
    parser.add_argument("--as-of", help="replay at an earlier or later UTC time")
    args = parser.parse_args()
    now = instant(args.as_of, "as-of") if args.as_of else datetime.now(timezone.utc)
    report = check(args, now)
    print(json.dumps(report, sort_keys=True, separators=(",", ":")))
    return int(report["result"] != "criteria-met")


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Refusal as error:
        print(f"operational window refused: {error}", file=sys.stderr)
    except (OSError, ValueError, TypeError, OverflowError, RecursionError) as error:
        print(
            f"operational window refused: input: {type(error).__name__}",
            file=sys.stderr,
        )
    sys.exit(2)
