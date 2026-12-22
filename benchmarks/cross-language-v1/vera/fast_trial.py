"""Rotate fresh sessions over the two seven-proposal Vera X workloads."""

import argparse
from contextlib import ExitStack
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
from time import perf_counter_ns as clock
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import grouped_trial as grouped
import against
import batch
import body_proof
import body_replay
import preview_edit
import preview_session
import review

prior = grouped.prior
m = prior.m
require = m.require
REFERENCE = Path(__file__).resolve().with_name("alternatives-batch.json")
MODES = ("baseline", "fast", "vera")
ROTATION = tuple(MODES[i:] + MODES[:i] for i in range(len(MODES)))


def pins(compiler, library=None, resident=False):
    result = grouped.pins(compiler)
    directory = Path(review.__file__).resolve().parent
    paths = [REFERENCE, Path(__file__).resolve(), Path(review.__file__).resolve()]
    if library is not None:
        result["library"] = m.file_hash(library)
    if resident:
        paths.extend(
            directory / name for name in ("preview_worker.rs", "preview_worker.py")
        )
    for path in paths:
        result["drivers"][str(path.relative_to(m.ROOT))] = m.file_hash(path)
    return result


def reference():
    return m.decode(REFERENCE.read_bytes())["cases"]


def check_sources(saved, spx, vera):
    require(
        len(spx) == 7 and list(spx) == list(vera) == saved["order"], "candidate order"
    )
    for lang, values in (("semaprax", spx), ("vera", vera)):
        require(
            [review.digest(v) for v in values.values()] == saved["sources"][lang],
            "source drift",
        )


def check_replies(expected, actual):
    require(
        len(actual) == len(expected)
        and all(type(code) is int and type(raw) is bytes for code, raw in actual)
        and actual == expected,
        "cold oracle mismatch",
    )


def oracles(compiler, work, saved, spx, vera):
    # Recompile every position. The order and source digests above come from
    # the old trial, but no proof bytes or compiler identities are reused.
    base, edit = work / "before.spx", work / "after.spx"
    base.write_bytes(spx["unchanged"])
    expected = []
    for key, candidate in spx.items():
        edit.write_bytes(candidate)
        doc = preview_edit.generate(compiler, base, edit, "body")
        require(
            doc["contracts"]["status"]
            == ("breaking" if key == "weaken" else "compatible")
            and doc["delta"]["counts"]["lost"] == int(key == "break")
            and doc["after"]["source"] == review.digest(candidate)
            and edit.read_bytes() == candidate,
            "cold preview drift",
        )
        expected.append((preview_edit.EXIT[doc["status"]], review.encode(doc)))
    # This adapter checks each answer against a separately initialized
    # verification session. Its timings never enter the measured sequences.
    original = prior.trial.vera_run(work, vera)
    replies = [original["edits"][key]["reply"] for key in spx]
    require(
        [code for code, _ in expected] == saved["decisions"]
        and [row["ok"] for row in replies] == saved["verified"],
        "decision drift",
    )
    return expected, [prior.trial.edit.wire(row) for row in replies]


def timing(init, elapsed, teardown):
    require(init > 0 and elapsed > 0 and teardown >= 0, "invalid sample")
    return dict(
        initialization_ns=init,
        elapsed_ns=elapsed,
        teardown_ns=teardown,
        total_ns=init + elapsed + teardown,
    )


def medians(rows):
    require(len(rows) == len(ROTATION), "missing timing samples")
    return {key: median(r[key] for r in rows) for key in rows[0]}


def vera_sample(work, values, expected):
    from vera.obligations.session import VerificationSession
    from vera.lsp.extensions import speculative_edit

    file = work / "probe.vera"
    base = values["unchanged"]
    require(file.read_bytes() == base, "Vera source drift")
    start = clock()
    session = VerificationSession()
    initial = session.verify_source(base.decode(), file=str(file))
    require(initial.ok and len(initial.obligations) == 16, "Vera baseline")
    ready = clock()
    actual = [
        prior.trial.edit.wire(
            speculative_edit(
                session, initial.obligations, file.as_uri(), candidate.decode()
            )
        )
        for candidate in values.values()
    ]
    done = clock()
    del session, initial
    end = clock()
    require(
        actual == expected and file.read_bytes() == base, "Vera oracle or source drift"
    )
    return timing(ready - start, done - ready, end - done)


def instrument(stack, compiler):
    counters = grouped.instruments(compiler, stack)
    spawn = subprocess.Popen

    def observe(cmd, *args, **kwargs):
        if Path(cmd[0]).resolve() == compiler:
            counters["launches"] += 1
            if list(cmd[1:]) == ["--preview-worker"]:
                counters["worker_starts"] += 1
        return spawn(cmd, *args, **kwargs)

    stack.enter_context(patch.object(subprocess, "Popen", observe))
    mocks = {
        key: stack.enter_context(
            patch.object(module, name, wraps=getattr(module, name))
        )
        for key, module, name in (
            ("replays", body_replay, "replay"),
            ("solves", body_proof, "_solve"),
            ("comparisons", against, "row"),
        )
    }
    return counters, mocks


def work_counts(calls, mocks):
    keys = (
        "compiler_processes",
        "compiler_hashes",
        "single",
        "grouped",
        "proofs",
        "launches",
        "worker_starts",
    )
    return {k: calls[k] for k in keys} | {k: v.call_count for k, v in mocks.items()}


def check_setup(baseline, fast, cache, resident, one_start):
    require(
        baseline["proofs"] == fast["proofs"] == 9
        and baseline["solves"] == fast["solves"] > 0
        and baseline["replays"] == fast["replays"] == 0,
        "setup proof drift",
    )
    for row, worker, reuse in ((baseline, False, False), (fast, resident, one_start)):
        require(
            row["baseline_graphs"] == 1
            and row["single"] == row["compiler_processes"] == int(not reuse)
            and row["grouped"] == 0
            and row["worker_starts"] == int(worker)
            and row["launches"] == int(worker) + int(not reuse),
            "setup launch drift",
        )
    if resident:
        require(
            cache["worker_graph"] == int(one_start)
            and cache["worker_interpret"] == cache["worker_trace"] == 0,
            "setup resident request drift",
        )


def spx_sample(
    compiler,
    work,
    values,
    expected,
    fast,
    graph_batch,
    count=False,
    resident=False,
    one_start=False,
):
    base = work / "before.spx"
    saved = values["unchanged"]
    require(base.read_bytes() == saved, "baseline drift")
    start = clock()
    with ExitStack() as scope:
        with ExitStack() as startup:
            if count:
                calls, mocks = instrument(startup, compiler)
            if fast and one_start:
                session, cache = scope.enter_context(
                    preview_session.Session.open_resident(compiler, base, work)
                )
            else:
                session = preview_session.Session(
                    compiler, base, "body", work, incremental=True
                )
                cache = None
                if fast:
                    cache = scope.enter_context(
                        session.resident() if resident else session.accelerated()
                    )
            if count:
                initial = dict(session.stats)
                before = cache.stats().copy() if fast else {}
                setup = work_counts(calls, mocks)
                setup["baseline_graphs"] = initial["graphs"]
        with ExitStack() as stack:
            if count:
                calls, mocks = instrument(stack, compiler)
            ready = clock()
            edits = batch.packets(saved, list(values.values()))
            answers = session.preview_batch(edits, graph_batch=fast and graph_batch)
            done = clock()
        if count:
            result = work_counts(calls, mocks)
            require(
                result["worker_starts"] == 0
                and result["launches"] == result["compiler_processes"],
                "unexpected preview launch",
            )
            result["setup"] = setup
            result.update(
                proof_hits=session.stats["hits"] - initial["hits"],
                contract_hits=session.stats["contract_hits"] - initial["contract_hits"],
            )
            if fast:
                stats = cache.stats()
                result["acceleration"] = {
                    k: v if k in ("bytes", "files") else v - before[k]
                    for k, v in stats.items()
                }
                result["setup_cache"] = before
    del session, cache, scope
    end = clock()
    check_replies(expected, answers)
    require(base.read_bytes() == saved, "baseline drift")
    return result if count else timing(ready - start, done - ready, end - done)


def check_work(baseline, fast, novel, graph_batch, resident=False):
    require(
        baseline["proofs"] == fast["proofs"] == 2
        and baseline["solves"] == fast["solves"] == 6
        and baseline["replays"] == fast["replays"] == 1
        and all(
            baseline[k] == fast[k] > 0
            for k in ("comparisons", "proof_hits", "contract_hits")
        ),
        "proof or replay work drift",
    )
    cache = fast["acceleration"]
    require(cache["hits"] > 0 and cache["compared_bytes"] > 0, "accelerator unused")
    for row, grouped_graphs in ((baseline, False), (fast, graph_batch)):
        if resident and row is fast:
            require(
                not grouped_graphs
                and row["single"] == row["grouped"] == row["compiler_processes"] == 0
                and cache["worker_graph"] == novel + 1
                and cache["worker_interpret"] == cache["worker_trace"] == 1,
                "resident graph, interpreter or trace drift",
            )
            continue
        require(
            row["single"] == (1 if grouped_graphs else novel + 1)
            and row["grouped"] == int(grouped_graphs)
            and row["compiler_processes"] == row["single"] + row["grouped"] + 2,
            "graph or interpreter work drift",
        )


def case(compiler, work, name, saved, graph_batch, resident=False, one_start=False):
    spx, vera = (prior.sources(lang, name) for lang in ("semaprax", "vera"))
    check_sources(saved, spx, vera)
    expected, replies = oracles(compiler, work, saved, spx, vera)
    timings = {mode: [] for mode in MODES}
    for iteration in ROTATION:
        for mode in iteration:
            sample = (
                vera_sample(work, vera, replies)
                if mode == "vera"
                else spx_sample(
                    compiler,
                    work,
                    spx,
                    expected,
                    mode == "fast",
                    graph_batch,
                    resident=resident,
                    one_start=one_start,
                )
            )
            timings[mode].append(sample)
    counts = {
        mode: spx_sample(
            compiler,
            work,
            spx,
            expected,
            mode == "fast",
            graph_batch,
            count=True,
            resident=resident,
            one_start=one_start,
        )
        for mode in ("baseline", "fast")
    }
    check_setup(
        counts["baseline"]["setup"],
        counts["fast"]["setup"],
        counts["fast"]["setup_cache"],
        resident,
        one_start,
    )
    check_work(
        counts["baseline"],
        counts["fast"],
        len(set(spx.values())) - 1,
        graph_batch,
        resident,
    )
    check_sources(saved, spx, vera)
    return dict(
        order=list(spx),
        sources=saved["sources"],
        decisions=saved["decisions"],
        verified=saved["verified"],
        reports=[review.digest(raw) for _, raw in expected],
        vera=[review.digest(raw) for raw in replies],
        counts=counts,
        timings=timings,
        medians={k: medians(v) for k, v in timings.items()},
    )


def run(
    compiler,
    scratch,
    lsp,
    graph_batch=False,
    *,
    resident=False,
    library=None,
    one_start=False,
):
    require(
        type(resident) is bool
        and type(one_start) is bool
        and (not one_start or resident)
        and not (resident and graph_batch)
        and (not resident or library is not None)
        and (library is None or (library.is_absolute() and library.is_file())),
        "resident mode needs a pinned absolute library and excludes graph batching",
    )
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir()
        and type(graph_batch) is bool,
        "expected absolute paths and boolean graph option",
    )
    if lsp:
        require(lsp.is_absolute() and lsp.is_dir(), "absolute LSP directory required")
        sys.path.append(str(lsp))
    tools = pins(compiler, library, resident)
    saved = reference()
    cases = {}
    for name in ("repeated", "distinct"):
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            cases[name] = case(
                compiler,
                Path(root),
                name,
                saved[name],
                graph_batch,
                resident,
                one_start,
            )
    require(pins(compiler, library, resident) == tools, "tool drift")
    return dict(
        schema="semaprax.vera-fast-trial.v1",
        authority="none",
        tools=tools,
        graph_batch=graph_batch,
        resident=resident,
        one_start=one_start,
        rotation=ROTATION,
        cases=cases,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "lsp-dir"):
        parser.add_argument("--" + name, type=Path, required=name != "lsp-dir")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--graph-batch", action="store_true")
    modes.add_argument("--resident", action="store_true")
    parser.add_argument("--library", type=Path)
    parser.add_argument("--one-start", action="store_true")
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private scratch required",
        )
        tempfile.tempdir = str(args.scratch)
        report = review.encode(
            run(
                args.compiler,
                args.scratch,
                args.lsp_dir,
                args.graph_batch,
                resident=args.resident,
                library=args.library,
                one_start=args.one_start,
            )
        )
        require(len(report) <= m.LIMIT, "capture limit")
        sys.stdout.buffer.write(report)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print("Fast trial refused.", exc, file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
