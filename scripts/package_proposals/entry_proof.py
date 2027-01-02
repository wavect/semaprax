"""Tie a fresh linked entry proof to a locked direct library's review."""

import json
import re

from publication_proof import MAX_REPORT, _digest, _tools, _wire

SCHEMA = "semaprax.publish-entry-proof.v1"


def _positive(value):
    return type(value) is int and value > 0


def validate_entry_proof(proof, refused):
    if not (
        isinstance(proof, dict)
        and proof.keys() == {
            "schema", "functions", "cases", "tests", "report", "test_report", "python", "solver"
        }
        and proof["schema"] == SCHEMA
        and _positive(proof["tests"]) and _positive(proof["cases"])
        and isinstance(proof["functions"], list)
        and 0 < len(proof["functions"]) <= min(proof["cases"], 32)
        and all(isinstance(item, str) and item for item in proof["functions"])
        and proof["functions"] == sorted(set(proof["functions"]))
        and all(
            isinstance(proof[k], str) and re.fullmatch(r"sha256:[0-9a-f]{64}", proof[k])
            for k in ("report", "test_report", "python", "solver")
        )
    ):
        raise refused("invalid entry proof receipt")


def _binding(project, root, payload, refused):
    if not (
        project["scope"] == "scalar_entry" and project["instances"] == []
        and project["name"] == payload["package"] and project["version"] == payload["version"]
        and project["lock"] == json.loads((root / "semaprax.lock").read_bytes())["digest"]
        and project["manifest"] == _digest((root / "semaprax.toml").read_bytes())
    ):
        raise refused("entry proof differs from locked project")
    # The digest inside a subject envelope identifies its payload. The publisher
    # pins the SHA-256 of the entire envelope, including its framing.
    inputs = []
    for pin, text in zip(payload["inputs"], payload["objects"], strict=True):
        digest = _digest(text.encode())
        if digest != pin["sha256"]:
            raise refused("changed entry proof input")
        inputs.append((pin["package"], pin["version"], digest, json.loads(text)["digest"]))
    subjects = [
        (r["name"], r["version"], r["file_digest"], r["subject_digest"])
        for r in project["subjects"]
    ]
    if not inputs or sorted(subjects) != sorted(inputs) or (
        sorted(project["dependency_inputs"]) != sorted(row[2] for row in inputs)
    ):
        raise refused("entry proof has different pinned subjects")
    ids = [row["id"] for row in project["declarations"]]
    if not ids or len(ids) != len(set(ids)) or project["entry"] not in ids:
        raise refused("invalid entry proof inventory")
    return sorted(ids)


def entry_receipt(raw, tests, root, payload, compiler_digest, python_digest, refused):
    """Only accept the live compiler's strict, fully covered scalar entry."""
    report = json.loads(raw)
    if len(raw) > MAX_REPORT or _wire(report) != raw:
        raise refused("invalid entry verification envelope")
    project = report["project"]
    ids = _binding(project, root, payload, refused)
    analysis, exercise = report["analysis"], report["exercise"]
    tools = report["tools"]
    if not (
        report["schema"] == "semaprax.contract-exercise.v1"
        and report["authority"] == "none" and report["runtime_limits_proved"] is False
        and report["compiler"] == compiler_digest and report["source"] == project["projection"]
        and _tools(tools, python_digest)
        and report["status"] == analysis["status"] == exercise["static_status"] == "proved"
        and report["engine"] == analysis["engine"] == "calls"
        and analysis["schema"] == "semaprax.graph-contract-check.v1"
        and analysis["authority"] == "none" and analysis["runtime_limits_proved"] is False
        and analysis["templates"] == [] and analysis["variants"] is False
        and all(analysis["input"][k] == report[k] for k in ("compiler", "graph", "source"))
        and exercise["engine"] == "interpreter" and exercise["strict"] is True
        and exercise["status"] == "passed" and exercise["contradiction"] is None
        and exercise["covered"] == len(ids) and exercise["limit"] == 32
    ):
        raise refused("incomplete or mismatched entry proof")
    static, live = analysis["functions"], exercise["functions"]
    if not (
        sorted(row["id"] for row in static) == ids == sorted(row["id"] for row in live)
        and all(
            row["status"] == "proved"
            and {"body", "domain", "ensures"} <= {o["phase"] for o in row["obligations"]}
            and all(o["status"] == "proved" for o in row["obligations"])
            for row in static
        )
        and all(
            row["status"] == "passed" and row["selector"] == row["id"] and row["cases"]
            and all(
                case["actual"]["kind"] == "returned"
                and case["actual"]["value"] == case["expected"]
                for case in row["cases"]
            )
            for row in live
        )
        and exercise["executions"] == sum(len(row["cases"]) for row in live)
    ):
        raise refused("entry proof has missing functions or interpreter cases")
    test_report = json.loads(tests)
    # Ordinary project tests can also list main. It is not a named case.
    if test_report["schema"] == "semaprax.declared-input-tests.v1":
        count = len({row["stable_id"] for row in test_report["tests"] if row["name"].startswith("test_")})
    else:
        count = len(test_report["cases"])
    evidence = {
        "schema": SCHEMA, "functions": ids, "cases": exercise["executions"],
        "tests": count, "test_report": _digest(tests),
        "report": _digest(raw), "python": python_digest,
        "solver": _digest(_wire(tools["solver"])),
    }
    validate_entry_proof(evidence, refused)
    return evidence
