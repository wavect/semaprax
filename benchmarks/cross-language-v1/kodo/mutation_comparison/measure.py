"""Run fixed checked mutation demo with weak and improved assertions."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "scripts/graph_review"))
import mutation  # noqa: E402
import review  # noqa: E402


def require(value, message):
    if not value:
        raise ValueError(message)


def measure(compiler, work):
    require(
        work.is_absolute() and work.is_dir() and not any(work.iterdir()),
        "fresh work directory required",
    )
    reports = {}
    before_tmp = tempfile.tempdir
    try:
        tempfile.tempdir = str(work)
        for suite in ("weak", "strong"):
            baseline = HERE / (suite + "-baseline.spx")
            roots = HERE / (suite + "-roots.json")
            candidates = [
                (name, HERE / (suite + "-" + name + ".spx"))
                for name in ("detected", "survivor")
            ]
            wire, status = mutation.run(
                compiler, baseline, roots, "demo.choose", candidates
            )
            reports[suite] = (wire, status, json.loads(wire))
    finally:
        tempfile.tempdir = before_tmp
    weak, strong = reports["weak"][2], reports["strong"][2]
    require(
        weak["status"] == strong["status"] == "completed",
        "baseline or mutation incomplete",
    )
    require(
        weak["compiler"] == strong["compiler"] and weak["tools"] == strong["tools"],
        "suite tool identity drift",
    )
    weak_cases = {case["name"]: case["status"] for case in weak["mutants"]}
    strong_cases = {case["name"]: case["status"] for case in strong["mutants"]}
    require(
        weak_cases == {"detected": "detected_contract_failure", "survivor": "survived"},
        "weak suite did not exhibit observed survivor",
    )
    require(
        strong_cases
        == {
            "detected": "detected_contract_failure",
            "survivor": "detected_contract_failure",
        },
        "improved suite did not detect both",
    )
    require(reports["weak"][1] == 4 and reports["strong"][1] == 0, "unexpected status")
    return dict(
        schema="semaprax.assertion-mutation-demo.v1",
        authority="none",
        compiler=weak["compiler"],
        weak={
            "status": weak_cases,
            "receipt": review.digest(reports["weak"][0]),
            "details": weak,
        },
        strong={
            "status": strong_cases,
            "receipt": review.digest(reports["strong"][0]),
            "details": strong,
        },
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args()
    try:
        tmp = ROOT / "target"
        require(tmp.is_dir(), "SSD temporary directory unavailable")
        with tempfile.TemporaryDirectory(prefix="mutation-demo-", dir=tmp) as path:
            result = measure(args.compiler, Path(path))
        sys.stdout.buffer.write(review.encode(result))
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
    ) as error:
        print(f"mutation demo refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
