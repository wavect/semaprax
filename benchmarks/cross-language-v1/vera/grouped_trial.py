"""Measure grouped graph execution for already available scalar alternatives."""

import argparse
from collections import Counter
from contextlib import ExitStack
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile
from time import perf_counter_ns
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import batch_trial as prior
import batch
import body_proof
import preview_edit
import preview_session
import review

require = prior.require
m = prior.m


def pins(compiler):
    result = prior.pins(compiler)
    result["drivers"][str(Path(__file__).resolve().relative_to(m.ROOT))] = m.file_hash(
        Path(__file__).resolve()
    )
    return result


def instruments(compiler, stack):
    work = Counter()
    original = subprocess.run
    digest = hashlib.file_digest
    prove = body_proof.prove

    def invoke(cmd, *args, **kwargs):
        if Path(cmd[0]).resolve() == compiler:
            work["compiler_processes"] += 1
            if cmd[1] == "graph":
                work["grouped" if cmd[2] == "--batch-json" else "single"] += 1
        return original(cmd, *args, **kwargs)

    def hashed(stream, *args, **kwargs):
        if Path(stream.name).resolve() == compiler:
            work["compiler_hashes"] += 1
        return digest(stream, *args, **kwargs)

    def proof(*args, **kwargs):
        work["proofs"] += 1
        return prove(*args, **kwargs)

    stack.enter_context(patch.object(subprocess, "run", invoke))
    stack.enter_context(patch.object(hashlib, "file_digest", hashed))
    stack.enter_context(patch.object(body_proof, "prove", proof))
    return work


def measure(compiler, base, work, values, oracle, grouped, count):
    start = perf_counter_ns()
    session = preview_session.Session(compiler, base, "body", work, incremental=True)
    init = perf_counter_ns() - start
    with ExitStack() as stack:
        if count:
            counters = instruments(compiler, stack)
        start = perf_counter_ns()
        edits = batch.packets(values["unchanged"], list(values.values()))
        answers = session.preview_batch(edits, graph_batch=grouped)
        elapsed = perf_counter_ns() - start
    require(
        answers == oracle and base.read_bytes() == values["unchanged"],
        "fresh oracle mismatch",
    )
    if count:
        return {
            key: counters[key]
            for key in (
                "compiler_processes",
                "compiler_hashes",
                "single",
                "grouped",
                "proofs",
            )
        }
    return dict(initialization_ns=init, elapsed_ns=elapsed)


def case(compiler, work, name):
    spx, vera = [prior.sources(lang, name) for lang in ("semaprax", "vera")]
    require(list(spx) == list(vera), "candidate order")
    base, edit = work / "before.spx", work / "after.spx"
    base.write_bytes(spx["unchanged"])
    oracle = []
    for key, source in spx.items():
        edit.write_bytes(source)
        doc = preview_edit.generate(compiler, base, edit, "body")
        code = preview_edit.EXIT[doc["status"]]
        require(
            code == (3 if key in ("break", "weaken") else 0),
            "unexpected preview verdict",
        )
        oracle.append((code, review.encode(doc)))
    timings = {"ordinary": [], "grouped": [], "vera": []}
    counts = {}
    for mode in ("ordinary", "grouped", "grouped", "ordinary"):
        timings[mode].append(
            measure(compiler, base, work, spx, oracle, mode == "grouped", False)
        )
    for mode in ("ordinary", "grouped"):
        counts[mode] = measure(
            compiler, base, work, spx, oracle, mode == "grouped", True
        )
    check_work(counts, len(set(spx.values())) - 1)
    reference = None
    for _ in range(2):
        run = prior.trial.vera_run(work, vera)
        timings["vera"].append(
            dict(
                initialization_ns=run["initialization_ns"],
                elapsed_ns=sum(row["elapsed_ns"] for row in run["edits"].values()),
            )
        )
        replies = [run["edits"][key]["reply"] for key in spx]
        require(reference is None or reference == replies, "Vera response drift")
        reference = replies
    return dict(
        order=list(spx),
        counts=counts,
        timings=timings,
        sources={
            lang: [review.digest(v) for v in group.values()]
            for lang, group in [("semaprax", spx), ("vera", vera)]
        },
        decisions=[code for code, _ in oracle],
        verified=[reply["ok"] for reply in reference],
        reports=[review.digest(raw) for _, raw in oracle],
        vera=review.digest(review.encode(reference)),
    )


def check_work(counts, novel):
    a, b = counts["ordinary"], counts["grouped"]
    require(
        a["single"] == novel + 1
        and a["grouped"] == 0
        and b["single"] == b["grouped"] == 1,
        f"unexpected graph or replay count {counts}",
    )
    require(
        a["compiler_hashes"] == novel + 3
        and b["compiler_hashes"] == 4
        and a["compiler_processes"] - b["compiler_processes"] == novel - 1
        and a["proofs"] == b["proofs"] == 2,
        f"unexpected compiler or proof work {counts}",
    )


def run(compiler, scratch, lsp):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "expected absolute paths",
    )
    if lsp:
        require(lsp.is_absolute() and lsp.is_dir(), "expected absolute LSP directory")
        sys.path.append(str(lsp))
    tools = pins(compiler)
    cases = {}
    for name in ("repeated", "distinct"):
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            cases[name] = case(compiler, Path(root), name)
    require(pins(compiler) == tools, "tool drift")
    return dict(
        schema="semaprax.vera-grouped-trial.v1",
        authority="none",
        tools=tools,
        cases=cases,
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "lsp-dir"):
        p.add_argument("--" + name, type=Path, required=name != "lsp-dir")
    args = p.parse_args()
    require(
        args.scratch.is_absolute() and args.scratch.is_dir(), "private scratch required"
    )
    tempfile.tempdir = str(args.scratch)
    sys.stdout.buffer.write(
        review.encode(run(args.compiler, args.scratch, args.lsp_dir))
    )
