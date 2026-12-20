"""Measure grouped and sequential alternatives against fresh proof oracles."""

import argparse
from contextlib import ExitStack
import hashlib
import importlib.metadata
from pathlib import Path
import sys
import tempfile
from time import perf_counter_ns as clock
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import incremental_trial as trial
import session_work
import batch
import body_proof
import preview_edit
import preview_session
import prove_body
import review

m = trial.m
require = m.require
HERE = Path(__file__).resolve().parent


def sources(language, workload):
    values = session_work.sources(trial, language)
    if workload == "repeated":
        return values
    require(workload == "distinct", "unknown workload")
    # Keep the same first four decisions. All remaining edits move different
    # declarations and must have distinct bytes from one another and the base.
    result = {
        name: values[name] for name in ("unchanged", "spacing", "break", "weaken")
    }
    for i in (1, 3, 5):
        needle = (
            f'@id("probe.score{i}")'
            if language == "semaprax"
            else f"public fn score{i}("
        ).encode()
        result[f"move{i}"] = values["unchanged"].replace(needle, b"\n\n" + needle)
    require(len(set(result.values())) == 7, "missing distinct edit")
    return result


def pins(compiler):
    paths = [
        Path(p).resolve()
        for p in (
            __file__,
            trial.__file__,
            trial.edit.__file__,
            m.__file__,
            m.k.__file__,
            session_work.__file__,
        )
    ]
    return dict(
        compiler=m.file_hash(compiler),
        vera=m.vera_identity(),
        lsp=importlib.metadata.version("lsprotocol"),
        engine=preview_edit.tools("body"),
        batch=batch.identities(),
        drivers={str(p.relative_to(m.ROOT)): m.file_hash(p) for p in paths},
    )


def one(compiler, before, work, values, expected, grouped, count):
    base = values["unchanged"]
    start = clock()
    session = preview_session.Session(compiler, before, "body", work, incremental=True)
    init = clock() - start
    metrics = {"compiler_hashes": 0}
    original = hashlib.file_digest

    def track(stream, *args, **kwargs):
        if Path(stream.name).resolve() == compiler:
            metrics["compiler_hashes"] += 1
        return original(stream, *args, **kwargs)

    with ExitStack() as stack:
        if count:
            stack.enter_context(patch.object(hashlib, "file_digest", track))
            mocks = {
                key: stack.enter_context(
                    patch.object(module, name, wraps=getattr(module, name))
                )
                for key, module, name in [
                    ("graphs", review, "compile_snapshot"),
                    ("proofs", body_proof, "prove"),
                    ("inventories", prove_body, "tool_ids"),
                    ("solves", body_proof, "_solve"),
                ]
            }
        start = clock()
        edits = batch.packets(base, list(values.values()))
        answers = (
            session.preview_batch(edits)
            if grouped
            else [session.preview(packet, version) for packet, version in edits]
        )
        elapsed = clock() - start
        if count:
            metrics.update({key: mock.call_count for key, mock in mocks.items()})
    require(
        answers == expected and before.read_bytes() == base,
        "cold mismatch or source drift",
    )
    return metrics if count else dict(initialization_ns=init, elapsed_ns=elapsed)


def case(compiler, work, workload, counter):
    spx, vera = [sources(lang, workload) for lang in ("semaprax", "vera")]
    require(list(spx) == list(vera), "workload mismatch")
    before = work / "before.spx"
    before.write_bytes(spx["unchanged"])
    after = work / "edit.spx"
    expected = []
    for name, value in spx.items():
        after.write_bytes(value)
        doc = preview_edit.generate(compiler, before, after, "body")
        code = preview_edit.EXIT[doc["status"]]
        require(code == (3 if name in ("break", "weaken") else 0), "unexpected verdict")
        expected.append((code, review.encode(doc)))
    timings = {"batch": [], "sequential": []}
    counts = {}
    for mode in ("sequential", "batch", "batch", "sequential"):
        timings[mode].append(
            one(compiler, before, work, spx, expected, mode == "batch", False)
        )
    for mode in timings:
        counts[mode] = one(compiler, before, work, spx, expected, mode == "batch", True)
    require(
        counts["batch"]["inventories"] == 2
        and counts["sequential"]["inventories"] == 14
        and counts["batch"]["graphs"] < counts["sequential"]["graphs"]
        and counts["batch"]["proofs"] == counts["sequential"]["proofs"],
        "unexpected work",
    )
    vera_runs = [trial.vera_run(work, vera) for _ in range(2)]

    def replies(run):
        return [run["edits"][name]["reply"] for name in spx]

    require(replies(vera_runs[0]) == replies(vera_runs[1]), "Vera reply drift")
    timings["vera"] = [
        dict(
            initialization_ns=r["initialization_ns"],
            elapsed_ns=sum(row["elapsed_ns"] for row in r["edits"].values()),
        )
        for r in vera_runs
    ]
    full = batch.assemble(
        batch.identities(),
        m.file_hash(compiler),
        spx["unchanged"],
        list(spx.values()),
        expected,
    )
    packed = batch.render(full)[1]
    brief = batch.render(full, True)[1]
    require(m.decode(brief)["full"] == review.digest(packed), "decision binding")
    forms = dict(
        separate=b"".join(raw for _, raw in expected),
        full=packed,
        decisions=brief,
        vera=b"".join(trial.edit.wire(r) for r in replies(vera_runs[0])),
    )
    return dict(
        order=list(spx),
        decisions=[code for code, _ in expected],
        unique_reports=len(full["reports"]),
        verified=[r["ok"] for r in replies(vera_runs[0])],
        timings=timings,
        counts=counts,
        sources={
            k: [review.digest(v) for v in group.values()]
            for k, group in [("semaprax", spx), ("vera", vera)]
        },
        costs={name: m.k.cost(counter, raw) for name, raw in forms.items()},
    )


def run(compiler, scratch, lsp):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths required",
    )
    if lsp:
        require(lsp.is_absolute() and lsp.is_dir(), "absolute LSP folder required")
        sys.path.append(str(lsp))
    tools = pins(compiler)
    counter = m.k.TokenCounter()
    tokens = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(
        tokens == m.decode((HERE / "edit-local.json").read_bytes())["tokenizers"],
        "tokenizer drift",
    )
    cases = {}
    for name in ("repeated", "distinct"):
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            cases[name] = case(compiler, Path(root), name, counter)
    require(pins(compiler) == tools, "tool drift")
    return dict(
        schema="semaprax.vera-batch-trial.v1",
        authority="none",
        tools=tools,
        tokenizers=tokens,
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
