"""Measure checked graph retention during a fixed-specification review."""

import argparse
from contextlib import ExitStack
import json
from pathlib import Path
import sys
import tempfile
from time import perf_counter_ns

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fixed_trial as fixed
import grouped_trial as grouped
import behavior_batch as behavior
import review

require = fixed.require
MODES = {
    "ordinary": {},
    "reused": {"reuse_graphs": True},
    "grouped": {"reuse_graphs": True, "graph_batch": True},
}


def pins(compiler):
    return dict(
        compiler=fixed.m.file_hash(compiler),
        drivers={
            p.name: fixed.m.file_hash(p)
            for p in (
                Path(__file__).resolve(),
                Path(fixed.__file__),
                Path(grouped.__file__),
                Path(fixed.m.__file__),
            )
        },
        engine=behavior.preview_edit.tools("body"),
        batch=behavior.batch.identities(),
        behavior=behavior.identities(),
    )


def check_work(counts):
    for mode, singles, groups in (
        ("ordinary", 8, 0),
        ("reused", 4, 0),
        ("grouped", 1, 1),
    ):
        row = counts[mode]
        require(
            row["single"] == singles
            and row["grouped"] == groups
            and row["compiler_processes"] == singles + groups + 2
            and row["proofs"] == counts["ordinary"]["proofs"] > 0
            and row["compiler_hashes"] - singles - groups == 6,
            f"unexpected {mode} work {row}",
        )


def run(compiler, scratch):
    require(
        scratch.is_absolute()
        and scratch.is_dir()
        and compiler.is_absolute()
        and compiler.resolve() == compiler,
        "absolute scratch and resolved compiler required",
    )
    tools = pins(compiler)
    sources = [fixed.fixtures(k)[1] for k in fixed.CASES]
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        paths = []
        for name, data in zip(fixed.CASES, sources, strict=True):
            path = work / (name + ".spx")
            path.write_bytes(data)
            paths.append(path)
        args = compiler, paths[0], paths[1:], work
        # The receipt is regenerated cold for all four pairs including the duplicate.
        expected = behavior.run(*args)
        prior = work / "receipt.json"
        prior.write_bytes(expected[1])
        require(
            expected[0] == 3
            and behavior.run(*args, verify=prior, **MODES["grouped"]) == expected,
            "cold oracle mismatch",
        )
        doc = json.loads(expected[1])
        ordinary = doc["batch"]
        short = json.loads(behavior.batch.render(ordinary, True)[1])
        brief = json.loads(behavior.render(doc, True)[1])
        fixed.validate(
            ordinary,
            doc,
            short,
            brief,
            sources,
            dict(
                compiler=tools["compiler"],
                ordinary=tools["batch"]["batch.py"],
                fixed=tools["behavior"]["behavior_batch.py"],
                symbolic=tools["behavior"]["behavior_preview.py"],
            ),
        )
        require(doc["batch"]["reports"][0]["tools"] == tools["engine"], "engine drift")
        times = {key: [] for key in MODES}
        for key in [*MODES, *reversed(MODES)]:
            start = perf_counter_ns()
            reply = behavior.run(*args, **MODES[key])
            times[key].append(perf_counter_ns() - start)
            require(reply == expected, "timed receipt mismatch")
        counts = {}
        for key, options in MODES.items():
            with ExitStack() as stack:
                counters = grouped.instruments(compiler, stack)
                measured = behavior.run(*args, **options)
            require(measured == expected, "instrumented receipt mismatch")
            counts[key] = {
                k: counters[k]
                for k in (
                    "compiler_hashes",
                    "compiler_processes",
                    "proofs",
                    "single",
                    "grouped",
                )
            }
        check_work(counts)
        require(
            [path.read_bytes() for path in paths] == sources
            and prior.read_bytes() == expected[1],
            "input or receipt drift",
        )
    require(pins(compiler) == tools, "tool drift")
    return dict(
        schema="semaprax.vera-reuse-trial.v1",
        authority="none",
        tools=tools,
        sources={
            key: review.digest(data)
            for key, data in zip(fixed.CASES, sources, strict=True)
        },
        decisions=doc["decisions"],
        reasons=doc["reason_kinds"],
        full=review.digest(expected[1]),
        compact=review.digest(review.encode(brief)),
        counts=counts,
        elapsed_ns=times,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    sys.stdout.buffer.write(review.encode(run(args.compiler, args.scratch)))
