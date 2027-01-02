"""Evidence for a private, single-source release with required property sampling."""

import hashlib
import json
import re

SEED = 7
MAX_CASES = 64
SCHEMA = "semaprax.publish-checks.v1"


def _digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def _count(value):
    return type(value) is int and value >= 0


def validate_checks(checks, refused):
    """Check the closed receipt shape when reading and before publishing."""
    if not (
        isinstance(checks, dict)
        and checks.keys() == {
            "schema", "tests", "properties", "seed", "max_cases", "test_report", "property_report"
        }
        and checks["schema"] == SCHEMA
        and _count(checks["seed"]) and checks["seed"] == SEED
        and _count(checks["max_cases"]) and checks["max_cases"] == MAX_CASES
        and all(_count(checks[key]) and checks[key] > 0 for key in ("tests", "properties"))
        and all(
            isinstance(checks[key], str) and re.fullmatch(r"sha256:[0-9a-f]{64}", checks[key])
            for key in ("test_report", "property_report")
        )
    ):
        raise refused("invalid publication checks")


def _named_tests(report, refused):
    rows = report["tests"]
    if not (
        report["schema"] == "semaprax.declared-input-tests.v1"
        and report["target"] == "interpreter"
        and report["passed"] is True
        and "incomplete" not in report
        and isinstance(rows, list)
        and all(row["passed"] is True for row in rows)
    ):
        raise refused("required named tests did not pass")
    named = {
        row["stable_id"] for row in rows
        if isinstance(row["name"], str) and row["name"].startswith("test_")
    }
    if not named or any(not isinstance(key, str) or not key for key in named):
        raise refused("publication requires at least one named test")
    return len(named)


def _properties(report, source, refused):
    # The property report uses the versioned domain from src/properties.rs.
    expected = _digest(
        b"semaprax.property-tests.source.v1\0" + len(source).to_bytes(8, "little") + source
    )
    rows = report["functions"]
    if not (
        report["schema"] == "semaprax.properties-brief.v1"
        and report["sha256"] == expected
        and report["seed"] == str(SEED)
        and report["truncation"] == {"truncated": False, "reasons": [], "omitted_functions": 0}
        and isinstance(rows, list)
    ):
        raise refused("incomplete or mismatched property report")
    totals = {
        "functions_total": len(rows), "functions_analyzed": len(rows),
        "functions_deferred": 0, "functions_with_counterexamples": 0,
        "cases_attempted": 0, "filtered_cases": 0, "discharged_cases": 0,
        "runtime_failure_cases": 0,
    }
    seen = set()
    checked = 0
    for row in rows:
        key = row["stable_id"]
        if not (
            isinstance(key, str) and key and key not in seen
            and row["outcome"] == "analyzed"
            and "counterexample" not in row
            and _count(row["ensures"])
            and _count(row["runtime_failures"]) and row["runtime_failures"] == 0
            and row["runtime_reasons"] == []
        ):
            raise refused("property function failed or was deferred")
        seen.add(key)
        for field in ("cases_attempted", "filtered_cases", "discharged_cases"):
            if not _count(row[field]):
                raise refused("invalid property count")
            totals[field] += row[field]
        if not 0 < row["cases_attempted"] <= MAX_CASES or (
            row["filtered_cases"] + row["discharged_cases"] != row["cases_attempted"]
        ):
            raise refused("incomplete property sampling")
        # A function without a postcondition also contributes to the compiler's
        # discharged total. Only count tuples that actually exercised contracts.
        if row["ensures"]:
            if not row["discharged_cases"]:
                raise refused("no discharged property cases for a required postcondition")
            checked += row["discharged_cases"]
    if not checked:
        raise refused("publication requires at least one discharged property case")
    summary = report["summary"]
    if any(not _count(summary[k]) or summary[k] != v for k, v in totals.items()):
        raise refused("inconsistent property summary")
    return checked


def run_checks(compiler, work, run_compiler, refused, source):
    def run(*args):
        data = run_compiler(compiler, work, *args)
        if (work / "package.spx").read_bytes() != source:
            raise refused("checked source changed")
        return data

    tests = run("test", "package.spx", "--json")
    named = _named_tests(json.loads(tests), refused)
    properties = run(
        "properties", "package.spx", "--strict", "--brief",
        "--seed", str(SEED), "--max-cases", str(MAX_CASES),
    )
    report = json.loads(properties)
    checks = {
        "schema": SCHEMA, "seed": SEED, "max_cases": MAX_CASES,
        "tests": named, "properties": _properties(report, source, refused),
        "test_report": _digest(tests), "property_report": _digest(properties),
    }
    validate_checks(checks, refused)
    return checks, {row["stable_id"]: row["ensures"] for row in report["functions"]}
