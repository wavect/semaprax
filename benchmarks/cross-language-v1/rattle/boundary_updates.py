"""Measure checked paired receipts and two planning kernels in a trusted checkout."""

import argparse
import json
from pathlib import Path
import statistics
import sys
import tempfile
import time

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parents[2] / "scripts/verification_audit"))
from repair_context.common import TokenCounter  # noqa: E402
import boundary_delta as delta  # noqa: E402
import test_planners as reference  # noqa: E402
import suite  # noqa: E402


def measure(old, current, args):
    timings = {"reference": [], "current": []}
    answer = old(*args)
    for trial in range(7):
        order = [("reference", old), ("current", current)]
        for label, method in order[:: (-1 if trial % 2 else 1)]:
            start = time.perf_counter_ns()
            actual = method(*args)
            elapsed = time.perf_counter_ns() - start
            if actual != answer:
                raise ValueError(f"{label} selection drift")
            timings[label].append(elapsed / 1000)
    return {
        key + "_median_us": round(statistics.median(values), 2)
        for key, values in timings.items()
    }


def planners():
    axes = [delta.pairs.m.Axis(str(i), "i64", 0, 100, ()) for i in range(8)]
    timings = {
        "boundary": measure(
            reference.reference_plan, delta.pairs.plan, (axes, 256, True)
        )
    }
    for name, masks, threshold in (
        ("unique", [1 << i for i in range(16)], 1),
        ("redundant", [1] * 16, 8),
        ("overlap", [1 << (i % 8) for i in range(16)], 1),
        # The first twelve roots cannot cover the last four unique clauses.
        (
            "mixed",
            [1 << (i // 2) for i in range(8)] + [1 << i for i in range(4, 12)],
            1,
        ),
    ):
        roots = {f"root{i:02}": mask for i, mask in enumerate(masks)}
        timings[name] = measure(
            reference.reference_cover, suite.minimum_cover, (roots, threshold)
        )
    return timings


def comparison(compiler, scratch):
    source = HERE.parent / "intent/wide.spx"
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        candidate = Path(root) / "narrow.spx"
        candidate.write_bytes(source.read_bytes().replace(b"x <= 100", b"x <= 99"))
        args = (compiler, source, candidate, Path(root), "wide.edge")
        report = delta.audit(*args)
        wire = delta.review.encode(report)
        if (
            report["decision"] != "masked_failure"
            or report["cases"] != 20
            or report["counts"]["lost_input"] != 3
            or report["counts"]["masked_failure"] != 1
            or wire != delta.review.encode(delta.audit(*args))
        ):
            raise ValueError("unexpected comparison or replay drift")
        brief = delta.brief(report, wire, 2048)
        view = json.loads(brief)
        if (
            view["omitted"]
            or view["evidence"] != delta.review.digest(wire)
            or len(brief) > 2048
            or view["examples"][0]["arguments"] != ["100", "100"]
        ):
            raise ValueError("missing or stale examples")
    tokenizer = TokenCounter()
    return {
        k: dict(bytes=len(data), o200k_base=tokenizer.count(data, "o200k_base"))
        for k, data in (("full", wire), ("brief", brief))
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    options = parser.parse_args()
    if not options.scratch.is_absolute() or not options.compiler.is_absolute():
        parser.error("absolute paths required")
    print(
        json.dumps(
            dict(
                planners=planners(),
                comparison=comparison(options.compiler, options.scratch),
            ),
            sort_keys=True,
        )
    )
