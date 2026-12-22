"""Review standalone candidate files together or regenerate all previews cold."""

import argparse
from contextlib import nullcontext
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from types import MappingProxyType

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_packet
import preview_edit as preview
import preview_session as ps
import review
from regression import file_digest, require


def identities():
    return {
        p.name: file_digest(p)
        for p in (
            Path(m.__file__).resolve()
            for m in (sys.modules[__name__], ps, edit_packet, preview, ps.batch_graphs)
        )
    }


def inputs(before, paths):
    require(0 < len(paths) <= ps.MAX_BATCH, "candidate count")
    require(all(p.is_absolute() for p in [before, *paths]), "expected absolute paths")
    baseline = review.read(before, review.MAX_SOURCE)
    baseline.decode("utf-8")
    data = []
    size = 0
    for p in paths:
        raw = review.read(p, review.MAX_SOURCE)
        size += len(raw)
        require(size <= ps.BATCH_INPUT_LIMIT, "candidate budget")
        data.append(raw)
    return baseline, data


def packets(baseline, data):
    size = 0
    edits = []
    for i, raw in enumerate(data):
        packet = edit_packet.pack(baseline, raw)
        size += len(packet)
        require(size <= ps.BATCH_INPUT_LIMIT, "packet budget")
        edits.append((packet, i))
    return edits


def assemble(tools, compiler, baseline, data, replies):
    require(0 < len(data) == len(replies) <= ps.MAX_BATCH, "missing preview")
    reports = []
    unique = {}
    rows = []
    total = 0
    for i, (source, (code, raw)) in enumerate(zip(data, replies, strict=True)):
        total += len(raw)
        require(total <= review.MAX_REPORT, "aggregate response limit")
        if raw not in unique:
            doc = json.loads(raw)
            require(
                doc["schema"] == "semaprax.edit-preview.v1"
                and doc["authority"] == "none"
                and doc["profile"] == "body"
                and review.encode(doc) == raw,
                "invalid preview",
            )
            unique[raw] = len(reports)
            reports.append(doc)
        index = unique[raw]
        report = reports[index]
        require(
            preview.EXIT[report["status"]] == code
            and report["before"]["source"] == review.digest(baseline)
            and report["after"]["source"] == review.digest(source)
            and all(
                report[side]["compiler"] == compiler for side in ("before", "after")
            ),
            "wrong preview binding",
        )
        rows.append([i, review.digest(source), code, index])
    return dict(
        schema="semaprax.batch-preview.v1",
        authority="none",
        tools=tools,
        compiler=compiler,
        baseline=review.digest(baseline),
        rows=rows,
        reports=reports,
    )


def render(doc, compact=False, budget=review.MAX_REPORT, prior=None):
    raw = review.encode(doc)
    require(len(raw) <= review.MAX_REPORT, "full batch limit")
    require(prior is None or raw == prior, "stale batch")
    decisions = [r[2] for r in doc["rows"]]
    wire = (
        review.encode(
            dict(
                schema="semaprax.batch-decisions.v1",
                authority="none",
                full=review.digest(raw),
                decisions=decisions,
            )
        )
        if compact
        else raw
    )
    require(
        type(budget) is int and len(wire) <= budget <= review.MAX_REPORT,
        "batch output limit",
    )
    return (3 if 3 in decisions else 4 if 4 in decisions else 0), wire


def cold(compiler, before, paths):
    remaining = review.MAX_REPORT
    results = []
    for path in paths:
        doc = preview.generate(compiler, before, path, "body")
        raw = preview.render(doc, False, remaining, None)
        results.append((preview.EXIT[doc["status"]], raw))
        remaining -= len(raw)
    return results


MAX_RETAINED = 32 << 20


class _Graphs:
    """One fresh batch, exact graph bytes only. No path for importing a cache."""

    def __init__(self, compiler, baseline, data):
        self.compiler = compiler
        self.expected = {baseline, *data}
        self.remaining = MAX_RETAINED
        self.items = {}

    def record(self, compiler, binary, source, raw):
        require(
            compiler == self.compiler
            and source in self.expected
            and type(raw) is bytes
            and len(raw) <= review.MAX_GRAPH,
            "unexpected retained graph",
        )
        item = raw, binary
        if source in self.items:
            require(self.items[source] == item, "retained graph conflict")
            return
        require(len(raw) <= self.remaining, "retained graph limit")
        self.remaining -= len(raw)
        self.items[source] = item

    def finish(self, binary):
        require(
            self.items.keys() == self.expected
            and all(tool == binary for _, tool in self.items.values()),
            "retained graph inventory drift",
        )
        return MappingProxyType(self.items.copy())


def run(
    compiler,
    before,
    paths,
    scratch,
    verify=None,
    compact=False,
    budget=review.MAX_REPORT,
    *,
    graph_batch=False,
    resident=False,
):
    result, _ = _run(
        compiler,
        before,
        paths,
        scratch,
        verify,
        compact,
        budget,
        graph_batch=graph_batch,
        retain=False,
        resident=resident,
    )
    return result


def _run(
    compiler,
    before,
    paths,
    scratch,
    verify=None,
    compact=False,
    budget=review.MAX_REPORT,
    *,
    graph_batch,
    retain,
    resident=False,
):
    require(
        type(resident) is bool
        and not (resident and (graph_batch or retain or verify is not None)),
        "invalid resident mode",
    )
    require(
        type(retain) is bool and not (retain and verify is not None),
        "invalid graph retention",
    )
    require(
        scratch.is_absolute() and scratch.is_dir(), "private absolute scratch required"
    )
    require(type(graph_batch) is bool, "invalid graph batch flag")
    old = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        prior = review.read(verify, review.MAX_REPORT) if verify is not None else None
        baseline, data = inputs(before, paths)
        edits = packets(baseline, data)
        tools = identities()
        retained = _Graphs(compiler, baseline, data) if retain else None
        if resident:
            scope = ps.Session.open_resident(compiler, before, scratch)
        else:
            scope = nullcontext(
                (
                    ps.Session(
                        compiler,
                        before,
                        "body",
                        scratch,
                        incremental=True,
                        _record_graph=retained.record if retain else None,
                    ),
                    None,
                )
            )
        with scope as (session, _):
            require(
                session.source == baseline and session.cached is not None,
                "expected proved baseline",
            )
            if prior is not None:
                replies = cold(compiler, before, paths)
                session._check()
            elif graph_batch:
                replies = session.preview_batch(edits, graph_batch=True)
            else:
                replies = session.preview_batch(edits)
        doc = assemble(tools, session.binary, baseline, data, replies)
        result = render(doc, compact, budget, prior)
        require(
            inputs(before, paths) == (baseline, data)
            and identities() == tools
            and (verify is None or review.read(verify, review.MAX_REPORT) == prior),
            "batch drift",
        )
        # No graph can leave the operation before source, tool and reply checks.
        return result, retained.finish(session.binary) if retain else None
    finally:
        tempfile.tempdir = old


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--after", type=Path, action="append", required=True)
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--graph-batch", action="store_true")
    modes.add_argument(
        "--resident",
        action="store_true",
        help="start the private preview worker for a fresh batch",
    )
    args = parser.parse_args()
    try:
        code, out = run(
            args.compiler,
            args.before,
            args.after,
            args.scratch,
            args.verify,
            args.compact,
            args.max_bytes,
            graph_batch=args.graph_batch,
            resident=args.resident,
        )
        sys.stdout.buffer.write(out)
        return code
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        AttributeError,
        ArithmeticError,
        RecursionError,
        subprocess.SubprocessError,
    ) as e:
        print("Batch refused.", e, file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
