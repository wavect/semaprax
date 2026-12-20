"""Measure live Kodo name filters against checked SEMAPRAX call impact."""

import argparse
import importlib.util
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "scripts/graph_review"))
import impact  # noqa: E402
import review  # noqa: E402

spec = importlib.util.spec_from_file_location(
    "property_comparison_run", HERE.parent / "property_comparison/run.py"
)
property_run = importlib.util.module_from_spec(spec)
spec.loader.exec_module(property_run)

KODO = b"""module impact_demo {
    meta { purpose: "test selection comparison" version: "1.0" }
    fn increment(x: Int) -> Int { return x + 2 }
    test "checks arithmetic" { assert_eq(increment(1), 2) }
    test "smoke check" { assert(true) }
}
"""
SPX_BEFORE = b"""module impact_demo;
@id("demo.increment")
fn increment(x: i64) -> i64 { x + 1 }
@id("demo.check_arithmetic")
fn check_arithmetic() -> i64 ensures result == 2 { increment(1) }
@id("demo.smoke")
fn smoke() -> i64 ensures result == 1 { 1 }
@id("app.main")
fn main() -> i64 { 0 }
"""
SPX_AFTER = SPX_BEFORE.replace(b"x + 1", b"x + 2")
ROOTS = b'["demo.check_arithmetic","demo.smoke"]\n'
LINE = re.compile(rb"test (checks arithmetic|smoke check) \.\.\. (ok|FAILED)\n")
SUMMARY = re.compile(
    rb"\ntest result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; 0 skipped; 0 todo; ([0-9]+) total\n"
)
ASSERT = re.compile(rb"assertion failed: assert_eq\n  left:  3\n  right: 2\n")


def require(value, message):
    if not value:
        raise ValueError(message)


def stream(data):
    return {"bytes": len(data), "sha256": review.digest(data)}


def kodo_observation(result, expected):
    """Validate complete observed lifecycle; never infer pass from exit status."""
    require(result.returncode == 0, "unexpected Kodo runner status")
    if not expected:
        require(
            result.stdout == b"no tests found\n" and not result.stderr,
            "invalid empty selection",
        )
        return {"selected": [], "passed": 0, "failed": 0, "empty": True}
    cursor = 0
    rows = []
    while True:
        match = LINE.match(result.stdout, cursor)
        if not match:
            break
        rows.append((match.group(1).decode("ascii"), match.group(2).decode("ascii")))
        cursor = match.end()
    summary = SUMMARY.fullmatch(result.stdout[cursor:])
    require(summary is not None, "missing Kodo test lifecycle")
    names = [name for name, _ in rows]
    require(
        names == expected and len(set(names)) == len(names), "unexpected Kodo selection"
    )
    require(
        all(
            outcome == ("FAILED" if name == "checks arithmetic" else "ok")
            for name, outcome in rows
        ),
        "unexpected Kodo test outcomes",
    )
    passed = sum(outcome == "ok" for _, outcome in rows)
    failed = sum(outcome == "FAILED" for _, outcome in rows)
    require(
        (int(summary[2]), int(summary[3]), int(summary[4]))
        == (passed, failed, len(rows)),
        "invalid Kodo counts",
    )
    require(summary[1] == (b"FAILED" if failed else b"ok"), "invalid Kodo verdict")
    if failed:
        require(
            rows.count(("checks arithmetic", "FAILED")) == 1
            and ASSERT.fullmatch(result.stderr) is not None,
            "unexpected Kodo failure details",
        )
    else:
        require(not result.stderr, "unexpected Kodo stderr")
    return {"selected": names, "passed": passed, "failed": failed, "empty": False}


def measure(compiler, kodoc, runtime, z3, work):
    artifacts = {
        "compiler": compiler,
        "kodoc": kodoc,
        "runtime": runtime,
        "z3_library": z3,
        **{
            name: ROOT / "scripts/graph_review" / (name + ".py")
            for name in ("review", "policy", "impact", "regression", "run_impacted")
        },
    }
    for path in artifacts.values():
        require(
            path.is_absolute() and path.is_file(), "absolute artifact path required"
        )
    require(
        work.is_absolute() and work.is_dir() and not any(work.iterdir()),
        "fresh work directory required",
    )
    identities = {
        name: property_run.file_digest(path) for name, path in artifacts.items()
    }
    env = property_run.process_env(work, runtime, z3)
    (work / "case.ko").write_bytes(KODO)
    (work / "old.spx").write_bytes(SPX_BEFORE)
    (work / "new.spx").write_bytes(SPX_AFTER)
    (work / "roots.json").write_bytes(ROOTS)
    observations = []
    for label, args, expected in (
        ("all", [], ["checks arithmetic", "smoke check"]),
        ("helper_name", ["--filter", "increment"], []),
        ("empty_filter", ["--filter", ""], ["checks arithmetic", "smoke check"]),
        (
            "affected_test_name",
            ["--filter", "checks arithmetic"],
            ["checks arithmetic"],
        ),
    ):
        result = property_run.invoke([str(kodoc), "test", "case.ko", *args], work, env)
        observation = kodo_observation(result, expected)
        observations.append(
            dict(
                case=label,
                observation=observation,
                exit=result.returncode,
                stdout=stream(result.stdout),
                stderr=stream(result.stderr),
            )
        )
    # Use the same functions as the CLI: the full receipt is generated fresh and
    # the brief is rendered only after fresh full-byte replay.
    previous_tmp = tempfile.tempdir
    try:
        tempfile.tempdir = str(work)
        full = impact.generate(
            compiler, work / "old.spx", work / "new.spx", work / "roots.json"
        )
        again = impact.generate(
            compiler, work / "old.spx", work / "new.spx", work / "roots.json"
        )
    finally:
        tempfile.tempdir = previous_tmp
    require(full == again, "impact replay drift")
    doc = json.loads(full)
    require(
        doc["schema"] == "semaprax.checked-call-impact.v1"
        and doc["authority"] == "none",
        "invalid impact",
    )
    require(
        doc["compiler"] == identities["compiler"]
        and doc["inventory"] == review.digest(ROOTS),
        "impact binding drift",
    )
    by_id = {row["id"]: row for row in doc["roots"]}
    require(
        set(by_id) == {"demo.check_arithmetic", "demo.smoke"}
        and by_id["demo.check_arithmetic"]["selected"]
        and not by_id["demo.smoke"]["selected"],
        "affected root missing",
    )
    brief = impact.brief(full, 4096)
    short = json.loads(brief)
    require(
        short["receipt"] == review.digest(full)
        and short["selected"] == doc["selected"],
        "brief mismatch",
    )
    (work / "impact.json").write_bytes(full)
    assertion_cmd = [
        sys.executable,
        "-I",
        "-B",
        str(ROOT / "scripts/graph_review/run_impacted.py"),
        "--compiler",
        str(compiler),
        "--before",
        "old.spx",
        "--after",
        "new.spx",
        "--roots",
        "roots.json",
        "--verify",
        "impact.json",
    ]
    execution = property_run.invoke(assertion_cmd, work, env)
    require(
        execution.returncode == 3 and not execution.stderr,
        "assertion runner refused or missed failure",
    )
    executed = json.loads(execution.stdout)
    require(
        executed.get("schema") == "semaprax.impacted-assertions.v1"
        and executed.get("authority") == "none"
        and executed.get("impact") == review.digest(full)
        and executed.get("selected") == 1
        and executed.get("status") == "failed"
        and len(executed.get("cases", [])) == 1
        and executed["cases"][0].get("id") == "demo.check_arithmetic"
        and executed["cases"][0].get("outcome") == "postcondition_failed",
        "unexpected impacted assertion outcome",
    )
    require(
        all(
            (work / name).read_bytes() == data
            for name, data in [
                ("case.ko", KODO),
                ("old.spx", SPX_BEFORE),
                ("new.spx", SPX_AFTER),
                ("roots.json", ROOTS),
            ]
        ),
        "fixture drift",
    )
    require(
        {name: property_run.file_digest(path) for name, path in artifacts.items()}
        == identities,
        "tool drift",
    )
    return dict(
        schema="semaprax.kodo-impact-comparison.v1",
        authority="none",
        tools=identities,
        sources={
            "kodo_after": stream(KODO),
            "spx_before": stream(SPX_BEFORE),
            "spx_after": stream(SPX_AFTER),
            "roots": stream(ROOTS),
        },
        kodo=observations,
        semaprax={
            "selected": [r["id"] for r in doc["roots"] if r["selected"]],
            "unselected": [r["id"] for r in doc["roots"] if not r["selected"]],
            "noncall_change": doc["noncall_change"],
            "changes": doc["changes"],
            "full": stream(full),
            "brief": stream(brief),
            "assertion_execution": {
                "exit": execution.returncode,
                "status": executed["status"],
                "cases": [
                    {"id": case["id"], "outcome": case["outcome"]}
                    for case in executed["cases"]
                ],
                "stdout": stream(execution.stdout),
                "stderr": stream(execution.stderr),
            },
            "brief_omitted": short["omitted"],
        },
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "kodoc", "runtime", "z3-library", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        tmp = args.scratch
        require(
            tmp.is_absolute() and tmp.is_dir(), "absolute scratch directory required"
        )
        with tempfile.TemporaryDirectory(prefix="impact-comparison-", dir=tmp) as path:
            result = measure(
                args.compiler, args.kodoc, args.runtime, args.z3_library, Path(path)
            )
        sys.stdout.buffer.write(review.encode(result))
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"comparison refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
