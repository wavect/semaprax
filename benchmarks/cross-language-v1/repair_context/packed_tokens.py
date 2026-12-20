"""Recount exact inputs from the published packed comparison with offline tokenizers."""

from common import PINNED_TOKENIZERS, TokenCounter, dumps, sha256
from exprc_pair import layouts, notation
from independent_pair import new_summary, update_summary
from packed_evidence import load, verify
from packed_replay import records


def measure():
    evidence = load()
    verify(*evidence)
    counter = TokenCounter()
    counts = new_summary()
    for entry in counts.values():
        entry["executed"] = entry["minimal"].copy()
    inputs = []
    for name, source, answer in records():
        upstream = notation(source, answer)
        spaced, minimal = layouts(source)
        inputs.append([name, sha256(source), sha256(upstream)])
        update_summary(counts, counter, "executed", source, upstream)
        update_summary(counts, counter, "minimal", minimal, upstream[:-1])
        update_summary(counts, counter, "spaced", spaced, upstream)
    return {
        "schema": "semaprax.packed-input-cost.v1",
        "tokenizers": PINNED_TOKENIZERS,
        "inputs": sha256(dumps(inputs)),
        "pairs": len(inputs),
        "comparison": evidence[0]["metrics"]["binding"],
        "counts": counts,
    }


if __name__ == "__main__":
    print(dumps(measure()).decode(), end="")
