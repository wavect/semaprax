"""Measure finite probes and full-domain refinement on the same contract edit."""

import argparse
import hashlib
import json
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parents[2] / "scripts"
sys.path.insert(0, str(HERE.parent))
from repair_context.common import TokenCounter  # noqa: E402

SOURCE = b"""module bounds;

@id("bounds.step")
fn step(x: i64) -> i64
    requires x >= 0
    requires x <= 100
    ensures result == x + 1
{
    x + 1
}

@id("app.main")
fn main() -> i64 { 0 }
"""


def require(ok, message):
    if not ok:
        raise ValueError(message)


def measure(compiler, scratch):
    trials = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        old, new = work / "exact.spx", work / "loose.spx"
        old.write_bytes(SOURCE)
        new.write_bytes(
            SOURCE.replace(
                b"result == x + 1", b"result == x + 1 || (x == 37 && result == 909)"
            )
        )
        common = [
            "--compiler",
            compiler,
            "--before",
            old,
            "--after",
            new,
            "--scratch",
            work,
        ]
        commands = {
            "finite": (
                [
                    SCRIPTS / "verification_audit/boundary_delta.py",
                    "--function",
                    "bounds.step",
                    "--midpoints",
                    "--max-cases",
                    "16",
                    "--challenge-results",
                    "4096",
                    "--strict",
                ],
                0,
            ),
            "symbolic": (
                [SCRIPTS / "graph_review/refinement.py", "--root", "bounds.step"],
                3,
            ),
        }

        def invoke(name, extra):
            args, expected = commands[name]
            start = time.perf_counter_ns()
            p = subprocess.run(
                [sys.executable, "-I", "-B", *args, *common, *extra],
                cwd=work,
                capture_output=True,
                timeout=120,
            )
            elapsed = (time.perf_counter_ns() - start) / 1e6
            require(
                p.returncode == expected and not p.stderr,
                f"{name} exited {p.returncode} {p.stderr[:250]!r}",
            )
            return p.stdout, elapsed

        for i in range(3):
            for name in (
                ("finite", "symbolic") if i % 2 == 0 else ("symbolic", "finite")
            ):
                wire, timing = invoke(name, [])
                path = work / (name + ".json")
                path.write_bytes(wire)
                brief, replay = invoke(name, ["--verify", path, "--max-bytes", "1536"])
                digest = "sha256:" + hashlib.sha256(wire).hexdigest()
                require(
                    json.loads(brief)["evidence"] == digest and len(brief) <= 1536,
                    "unbound brief",
                )
                row = trials.setdefault(
                    name, dict(wire=wire, brief=brief, full_ms=[], verify_ms=[])
                )
                require(
                    (wire, brief) == (row["wire"], row["brief"]), "unstable evidence"
                )
                row["full_ms"].append(timing)
                row["verify_ms"].append(replay)
    probes = json.loads(trials["finite"]["wire"])
    require(
        probes["decision"] == "preserved"
        and probes["cases"] == 5
        and probes["challenges"]["counts"]["both_reject"]
        == probes["challenges"]["eligible"]
        == 32,
        "unexpected finite observations",
    )
    symbolic = json.loads(trials["symbolic"]["wire"])
    require(
        symbolic["status"] == "breaking" and symbolic["violations"] == ["added_result"],
        "unexpected relation",
    )
    queries = {q["name"]: q for q in symbolic["queries"]}
    extra = queries["added_result"]
    require(
        extra["arguments"] == ["37"]
        and extra["value"] == "909"
        and queries["after_ambiguous"]["observation"] == extra["observation"]
        and queries["changed_return"]["status"] == "unsat"
        and all(
            extra["checks"][side]["actual"] == "38" for side in ("before", "after")
        ),
        "wrong permission or actual answer",
    )
    view = json.loads(trials["symbolic"]["brief"])
    require(
        view["omitted"] == 0
        and view["witnesses"][0]["names"] == ["added_result", "after_ambiguous"],
        "incomplete or duplicated witness",
    )
    for side in ("before", "after"):
        require(
            probes[side]["source"] == symbolic["snapshots"][side]["source"],
            "different sources",
        )
    require(
        probes["tools"]["compiler"] == symbolic["tools"]["compiler"],
        "different compiler",
    )
    counter = TokenCounter()
    for data in trials.values():
        for key in ("wire", "brief"):
            wire = data.pop(key)
            data[key] = dict(
                bytes=len(wire), o200k_base=counter.count(wire, "o200k_base")
            )
        for key in ("full_ms", "verify_ms"):
            data[key] = round(statistics.median(data[key]), 2)
    return dict(medians_of=3, rows=trials, unique_inputs=len(symbolic["observations"]))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    require(
        args.compiler.is_absolute() and args.scratch.is_absolute(),
        "absolute paths required",
    )
    print(json.dumps(measure(args.compiler, args.scratch), sort_keys=True))
