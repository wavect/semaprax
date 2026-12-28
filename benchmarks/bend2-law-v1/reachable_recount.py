"""Recount the committed crossed comparison offline, without running any binaries."""
from __future__ import annotations

import hashlib
import itertools
import json
from pathlib import Path
import statistics
import sys

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "cross-language-v1")]
from reachable_mask import ARMS, FIXTURES, NAMES, ORDER, PIN, RECEIPT, identity, oracle, require
from repair_context.common import PINNED_TOKENIZERS, TokenCounter


def recount():
    raw = RECEIPT.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == PIN, "original receipt")
    old = json.loads(raw)
    run = json.loads((RECEIPT.parent / "reachable-cross-v1.json").read_bytes())
    require(run["schema"] == "semaprax.reachable-cross.native.v1" and
            run["authority"] is False and run["prior_sha256"] == PIN, "receipt")
    require(set(run["arms"]) == set(NAMES) and len(NAMES) == 10, "arm set")
    indices = set(range(len(NAMES)))
    require(all(set(row) == indices for row in (*ORDER, *zip(*ORDER))), "positions")
    require(sorted(pair for row in ORDER for pair in zip(row, row[1:])) ==
            sorted(itertools.permutations(indices, 2)), "ordered pairs")
    sequence = [("warmup", a) for a in NAMES]
    sequence += [(b, NAMES[i]) for b, order in enumerate(ORDER) for i in order]
    require([(r["block"], r["arm"]) for r in run["samples"]] == sequence, "sample order")
    output = oracle()
    require(output.decode() == run["expected"] == old["expected"], "oracle")
    for row in run["samples"]:
        require(row["stdout"].encode() == output and row["status"] == row["stderr_bytes"] == 0
                and row["stdout_sha256"] == hashlib.sha256(output).hexdigest()
                and type(row["ns"]) is int and row["ns"] > 0, "observed outcome")
    counter = TokenCounter()
    print("arm", "source", *PINNED_TOKENIZERS, "median_ns", "executable", "unit")
    for arm in NAMES:
        path = FIXTURES / arm.replace("-guard.spx", ".spx")
        row = run["arms"][arm]
        require(row["source"] == identity(path), arm)
        if arm in ARMS:
            require(all(row[k] == v for k, v in old["arms"][arm].items() if k != "median_ns"), arm)
        else:
            base = path.name.replace("-mask.spx", ".spx")
            require(row["clang_argv"] == old["arms"][base]["clang_argv"], arm)
        median = statistics.median(r["ns"] for r in run["samples"]
                                   if r["block"] != "warmup" and r["arm"] == arm)
        require(row["median_ns"] == median, arm)
        source = path.read_bytes()
        print(arm, len(source), *(counter.count(source, key) for key in PINNED_TOKENIZERS),
              median, row["binary"]["size"], row["translation_unit"]["size"])


if __name__ == "__main__":
    recount()
