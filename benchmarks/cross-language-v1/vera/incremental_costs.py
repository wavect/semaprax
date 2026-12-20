"""Audit and count serialized replies in two repeated multi-function captures."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import incremental_trial as trial
from incremental_trial import m, edit, require


def calculate(paths):
    inputs = [p.read_bytes() for p in paths]
    one, two = [m.decode(data) for data in inputs]
    require(
        trial.stable(one) == trial.stable(two)
        and one["schema"] == "semaprax.incremental-trial.v1"
        and one["order"] == list(trial.sources("vera")),
        "different trials",
    )
    counter = m.k.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(
        tokenizers
        == m.decode((edit.HERE.parent / "ailang/transfer/local.json").read_bytes())[
            "tokenizers"
        ],
        "tokenizer drift",
    )
    rows = {}
    for key in one["order"]:
        item = one["incremental"]["edits"][key]
        compact = item["compact"]
        require(
            compact == one["baseline_only"]["edits"][key]["compact"]
            and compact["full"] == item["full"],
            "compact binding",
        )
        rows[key] = {
            name: m.k.cost(counter, edit.wire(obj))
            for name, obj in (
                ("semaprax", compact),
                ("vera", one["vera"]["edits"][key]["reply"]),
            )
        }
    totals = {
        lang: {
            name: sum(row[lang][name] for row in rows.values())
            for name in ("bytes", *m.k.PINNED_TOKENIZERS)
        }
        for lang in ("semaprax", "vera")
    }
    return dict(
        schema="semaprax.incremental-cost.v1",
        authority="none",
        captures=[m.k.sha256(data) for data in inputs],
        tokenizers=tokenizers,
        edits=rows,
        totals=totals,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("captures", nargs=2, type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    wire = edit.wire(calculate(args.captures))
    if args.verify:
        require(wire == args.verify.read_bytes(), "reply costs changed")
    sys.stdout.buffer.write(wire)
