"""Offline byte and token accounting for ten pinned scalar source pairs."""

import argparse
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path[:0] = [
    str(HERE),
    str(HERE.parent),
    str(HERE.parents[2] / "scripts/graph_review"),
]
from verify import PIN, TASKS, FUNCTIONS, require, sha, upstream  # noqa: E402
from repair_context.common import PINNED_TOKENIZERS, TokenCounter  # noqa: E402
from review import compile_snapshot, review, encode, compact  # noqa: E402

BUDGET = 512
VERSION = "0.12.0"


def algorithm(data, function, kodo):
    """Slice the exact function including its contracts and original indentation.

    This is specific to these two fixture layouts. Refuse ambiguous splits.
    SEMAPRAX stable IDs are included. Both entrypoints are excluded.
    """
    start = b"    fn " + function.encode() + b"(" if kodo else b'@id("v'
    end = b"    fn main(" if kodo else b'@id("app.main")'
    require(
        data.count(start) == 1 and data.count(end) == 1, "ambiguous function boundary"
    )
    fragment = data[data.index(start) : data.index(end)]
    require(
        fragment.endswith(b"}\n\n")
        and fragment.count(b"fn ") == 1
        and b"fn " + function.encode() + b"(" in fragment,
        "unexpected function slice",
    )
    return fragment[:-1]


def measure(compiler, kodo):
    counter = TokenCounter()
    pins = [counter.identity(name) for name in PINNED_TOKENIZERS]
    require(
        all(pin["package_version"] == VERSION for pin in pins),
        "unexpected tiktoken version",
    )

    def account(raw):
        return {
            "sha256": sha(raw),
            "bytes": len(raw),
            **{name: counter.count(raw, name) for name in PINNED_TOKENIZERS},
        }

    cases = []
    compilers = set()
    for i, (task, function) in enumerate(zip(TASKS, FUNCTIONS, strict=True), 1):
        key = f"v{i:03}"
        task_raw = upstream(kodo, "tasks/" + task + ".json")
        spec = json.loads(task_raw)
        require(
            spec["id"] == task and spec["solution"] == f"solutions/{key}.ko",
            "unexpected upstream task",
        )
        ko = upstream(kodo, spec["solution"])
        spx = (HERE / (key + ".spx")).read_bytes()
        wire, binary = compile_snapshot(compiler, spx)
        compilers.add(binary)
        full = review(wire, spx, binary, "app.main")
        require(
            [row["id"] for row in full["functions"]]
            == ["app.main", key + "." + function],
            "unexpected reachability",
        )
        brief = compact(full, BUDGET)
        projected = json.loads(brief)
        require(
            projected["omitted"] == 0
            and len(projected["rows"]) == 2
            and len(brief) <= BUDGET,
            "brief must include both functions",
        )
        packed = compact(full, BUDGET, packed=True)
        layout = json.loads(packed)
        require(
            layout[4] == 0 and len(layout[7]) == 2 and len(packed) <= BUDGET,
            "packed omission",
        )
        samples = {
            "kodo_file": ko,
            "semaprax_file": spx,
            "kodo_algorithm": algorithm(ko, function, True),
            "semaprax_algorithm": algorithm(spx, function, False),
            "semaprax_graph": wire,
            "review": encode(full),
            "brief": brief,
            "packed": packed,
        }
        cases.append(
            dict(
                task=task,
                task_sha256=sha(task_raw),
                omitted=projected["omitted"],
                samples={label: account(raw) for label, raw in samples.items()},
            )
        )
    require(len(compilers) == 1, "compiler changed")
    totals = {
        label: {
            metric: sum(row["samples"][label][metric] for row in cases)
            for metric in ("bytes", *PINNED_TOKENIZERS)
        }
        for label in cases[0]["samples"]
    }
    primer = account((HERE / "packed-key.txt").read_bytes())
    for name in PINNED_TOKENIZERS:
        require(
            totals["packed"][name] + primer[name] < totals["semaprax_file"][name],
            "packed token regression",
        )
    return dict(
        schema="semaprax.kodo-source-measurement.v2",
        one_time_packed_key=primer,
        compiler_sha256=compilers.pop(),
        kodo_commit=PIN,
        kodo_execution=False,
        max_brief_bytes=BUDGET,
        tokenizers=pins,
        cases=cases,
        totals=totals,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--kodo", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(measure(args.compiler, args.kodo), sort_keys=True, indent=2))
