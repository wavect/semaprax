"""Receipt for a required whole-module contract proof of a single-source release.

These functions only read a report. The publisher must obtain it from its own
live verifier run and must never accept one from a caller.
"""

import hashlib
import json
import re

SCHEMA = "semaprax.publish-proof.v1"
REPORT_SCHEMA = "semaprax.contract-verification.v1"
CHECK_SCHEMA = "semaprax.graph-contract-check.v1"
SOLVER_PACKAGE = "5.5.0.0"
# These mirror the verifier's limits in scripts/graph_review.
LIMITS = {"timeout_ms": 1000, "rlimit": 100000}
MAX_REPORT = 4 << 20
MAX_FUNCTIONS = 32
MAX_FINITE_INPUTS = 64


def _digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def _wire(value):
    return (
        json.dumps(
            value, sort_keys=True, ensure_ascii=False, allow_nan=False, separators=(",", ":")
        ) + "\n"
    ).encode()


def _same(actual, expected):
    # Python equates 1, 1.0 and True. Their JSON encodings differ.
    return _wire(actual) == _wire(expected)


def _is_digest(value):
    return isinstance(value, str) and re.fullmatch(r"sha256:[0-9a-f]{64}", value) is not None


def _text(value):
    return isinstance(value, str) and bool(value)


def _keys(value, *names):
    return isinstance(value, dict) and value.keys() == set(names)


def validate_proof(proof, refused):
    """Check the closed receipt shape when reading and before publishing."""
    if not (
        _keys(proof, "schema", "functions", "report", "graph", "python", "solver")
        and proof["schema"] == SCHEMA
        and type(proof["functions"]) is int
        and 0 < proof["functions"] <= MAX_FUNCTIONS
        and all(_is_digest(proof[key]) for key in ("report", "graph", "python", "solver"))
    ):
        raise refused("invalid publication proof")


def _tools(tools, python_digest):
    return (
        _keys(tools, "review", "python", "solver")
        and tools["python"] == python_digest
        and isinstance(tools["review"], dict)
        and bool(tools["review"])
        and all(_text(k) and _is_digest(v) for k, v in tools["review"].items())
        and _keys(tools["solver"], "version", "package", "bindings", "library")
        and _text(tools["solver"]["version"])
        and tools["solver"]["package"] == SOLVER_PACKAGE
        and _is_digest(tools["solver"]["bindings"])
        and _is_digest(tools["solver"]["library"])
    )


def _obligation(item, phase, index):
    """Check one proved row at its exact place in the verifier's order."""
    if not isinstance(item, dict):
        return False
    item = dict(item)
    # Present only when the verifier decided this query by finite evaluation.
    if "inputs_checked" in item:
        checked = item.pop("inputs_checked")
        if not (
            phase in ("body", "ensures")
            and type(checked) is int
            and 0 < checked <= MAX_FINITE_INPUTS
        ):
            return False
    reason = {"domain": "satisfiable", "ensures": "holds"}.get(phase, "safe")
    clause, args = item.get("clause"), item.get("args")
    return (
        _same(
            item,
            {
                "phase": phase, "index": index, "status": "proved",
                "reason": reason, "clause": clause, "args": args,
            },
        )
        and (_text(clause) if phase in ("requires", "ensures") else clause is None)
        and (
            isinstance(args, list) and all(_text(arg) for arg in args)
            if phase == "domain" else args is None
        )
    )


def _function(row, identity, ensures, expected):
    """Require every obligation of one function, with nothing added or skipped."""
    if not (
        _keys(row, "id", "status", "obligations", "dependencies")
        and row["id"] == identity
        and row["status"] == "proved"
        and isinstance(row["obligations"], list)
        and isinstance(row["dependencies"], list)
        and all(
            isinstance(key, str) and key in expected and key != identity
            for key in row["dependencies"]
        )
        and row["dependencies"] == sorted(set(row["dependencies"]))
    ):
        return False
    items = row["obligations"]
    # The property report gives no precondition count, so derive it from the total.
    requires = len(items) - 2 - ensures
    if requires < 0:
        return False
    slots = [("requires", i) for i in range(requires)]
    slots += [("domain", 0), ("body", 0)]
    slots += [("ensures", i) for i in range(ensures)]
    return all(_obligation(item, *slot) for item, slot in zip(items, slots))


def _check(report, source_digest, compiler_digest, python_digest, expected, refused):
    if not (
        _keys(
            report, "schema", "status", "authority", "runtime_limits_proved", "engine",
            "source", "graph", "compiler", "tools", "analysis",
        )
        and report["schema"] == REPORT_SCHEMA
        and report["authority"] == "none"
        and report["runtime_limits_proved"] is False
    ):
        raise refused("invalid contract proof report")
    if report["status"] != "proved" or report["engine"] != "calls":
        raise refused("module is not proved in the acyclic scalar profile")
    if not (
        report["source"] == source_digest
        and report["compiler"] == compiler_digest
        and _is_digest(report["graph"])
        and _tools(report["tools"], python_digest)
    ):
        raise refused("contract proof has mismatched inputs or tools")

    analysis = report["analysis"]
    if not (
        _keys(
            analysis, "schema", "authority", "engine", "variants", "status", "functions",
            "templates", "input", "runtime_limits_proved", "limits",
        )
        and analysis["schema"] == CHECK_SCHEMA
        and analysis["authority"] == "none"
        and analysis["engine"] == "calls"
        and analysis["variants"] is False
        and analysis["status"] == "proved"
        and analysis["templates"] == []
        and analysis["runtime_limits_proved"] is False
        and _same(analysis["limits"], LIMITS)
    ):
        raise refused("incomplete or unsupported contract analysis")
    bound = analysis["input"]
    if not (
        _keys(bound, "schema", "compiler", "revision", "graph", "source")
        and isinstance(bound["schema"], str)
        and re.fullmatch(r"semaprax\.graph\.v[1-9][0-9]*", bound["schema"])
        and _text(bound["revision"])
        and all(bound[key] == report[key] for key in ("source", "compiler", "graph"))
    ):
        raise refused("contract analysis has mismatched inputs")

    rows = analysis["functions"]
    names = sorted(expected)
    if not (
        isinstance(rows, list)
        and len(rows) == len(names)
        and all(_function(row, key, expected[key], expected) for row, key in zip(rows, names))
    ):
        raise refused("contract proof does not cover every function and postcondition")


def proof_receipt(raw, source_digest, compiler_digest, python_digest, expected, refused):
    """Check a live full report against the independent inventory and bind it.

    `expected` maps every stable ID, including main and the named tests, to
    its number of postconditions. Any other shape or verdict is refused.
    """
    if not all(_is_digest(value) for value in (source_digest, compiler_digest, python_digest)):
        raise refused("invalid contract proof inputs")
    if not (
        isinstance(expected, dict)
        and 0 < len(expected) <= MAX_FUNCTIONS
        and all(_text(key) and type(count) is int for key, count in expected.items())
    ):
        raise refused("invalid contract proof inventory")
    if any(count < 1 for count in expected.values()):
        raise refused("required proof needs a postcondition on every function")
    if not isinstance(raw, bytes) or len(raw) > MAX_REPORT:
        raise refused("invalid contract proof report")
    try:
        report = json.loads(raw.decode("utf-8"))
        # Exact re-encoding also rejects repeated keys and trailing bytes.
        canonical = _wire(report) == raw
    except (ValueError, RecursionError) as error:
        raise refused("invalid contract proof report") from error
    if not canonical:
        raise refused("contract proof report is not canonical")
    _check(report, source_digest, compiler_digest, python_digest, expected, refused)
    proof = {
        "schema": SCHEMA,
        "functions": len(expected),
        "report": _digest(raw),
        "graph": report["graph"],
        "python": python_digest,
        "solver": _digest(_wire(report["tools"]["solver"])),
    }
    validate_proof(proof, refused)
    return proof
