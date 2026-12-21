#!/usr/bin/env python3
"""Compare resident receipt + projection with and without UTF-16 index reuse.

This isolated Python microbenchmark excludes compiler and transport time. Both
arms validate the same synthetic compiler receipt and serialize identical LSP
publications. Run from any directory with Python 3; no dependencies are used.
"""

import json
from pathlib import Path
import statistics
import sys
import time
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts/editor_lsp"))
from interactive.resident import _receipt  # noqa: E402
from positions import Index  # noqa: E402
from projection import _publish_indexed, digest, publish  # noqa: E402
from wire import compact, require  # noqa: E402

source = (
    "// 🐝 text\n" * 5000 + '@id("app.main") fn main() -> i64 { 42; 0 }\n'
).encode()
request = compact({"lintReview": source.decode()})
start = source.index(b"42")
review = dict(
    schema="semaprax.lint-review.v1",
    authority="none",
    source=digest(source),
    revision=digest(b"graph"),
    functions=[dict(id="app.main", persistent=True, skipped=None)],
    complete=True,
    compiler_warnings=0,
    total=1,
    counts={"SPX-LINT001": 1},
    findings=[
        dict(
            code="SPX-LINT001",
            function="app.main",
            subject=digest(b"42"),
            start=start,
            end=start + 2,
            line=5001,
        )
    ],
)
reply = (
    compact(
        dict(
            schema="semaprax.editor-lint.v1",
            request=digest(request),
            items=[[0]],
            review=review,
        )
    )
    + b"\n"
)


def run(reuse):
    _, (rows, _, extra), index = _receipt(reply, request, source)
    rows += extra
    if reuse:
        result = _publish_indexed("untitled:bench", 1, source, rows, index)
    else:
        result = publish("untitled:bench", 1, source, rows, "utf-16")
    return compact(result)


original = Index.__init__
counts = {"old": 0, "reuse": 0}
outputs = {}
timings = {}
for name, reuse in (("old", False), ("reuse", True)):

    def counted(self, *args, **kwargs):
        counts[name] += 1
        original(self, *args, **kwargs)

    with patch.object(Index, "__init__", counted):
        outputs[name] = run(reuse)
    samples = []
    for _ in range(9):
        before = time.perf_counter_ns()
        require(run(reuse) == outputs[name])
        samples.append(time.perf_counter_ns() - before)
    timings[name] = int(statistics.median(samples))
require(outputs["old"] == outputs["reuse"])
require(counts == {"old": 2, "reuse": 1})
print(
    json.dumps(
        dict(
            source_bytes=len(source),
            response_sha256=digest(outputs["old"]),
            index_builds=counts,
            median_ns=timings,
        ),
        sort_keys=True,
    )
)
