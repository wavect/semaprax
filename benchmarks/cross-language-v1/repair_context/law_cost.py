"""Compare complete replays with inclusive integer thresholds per edit density."""

import argparse
import sys

from common import CheckedFailure, PINNED_TOKENIZERS, TokenCounter, dumps, sha256, strict_json
from update_trace import DENSITIES, ROOT, measure

# Uncompressed fixture bytes for the two published 30-edit streams.
WORKLOAD = {
    "baseline": "sha256:12fb7758d99ddd28481fc0cae2dda8947b40acdfe70d48a546ecb7d93fa4f02b",
    "updates": "sha256:3dc0ca4840174fd44725dbc0d60d6c9a50191644d4a9a9684bf59b328c44c173",
}
ROUTES = ("ordinary", "delta", "update")
METRICS = ("sent", "received", "total", "calls")


def require(ok, why):
    if not ok:
        raise CheckedFailure("invalid_law_cost", why)


def increased(before, after, bps, minimum):
    """Integer basis points. From zero, any positive increase meeting the floor counts."""
    require(
        all(type(v) is int and v >= 0 for v in (before, after, bps, minimum)), "invalid measure"
    )
    difference = after - before
    return difference > 0 and difference >= minimum and difference * 10000 >= before * bps


def verified(data):
    require(len(data) <= 128 * 1024, "oversized recount")
    parsed = strict_json(data, "law costs")
    require(
        isinstance(parsed, dict) and all(parsed.get(k) == v for k, v in WORKLOAD.items()),
        "trace drift",
    )
    fresh = measure()
    # Canonical serialization also distinguishes booleans and floats from
    # integers that happen to compare equal in Python.
    require(dumps(parsed) == dumps(fresh), "record differs from exact trace replay")
    return fresh


def compare(doc, before, after, bps=1000, tokens=100, calls=1):
    require(before in ROUTES and after in ROUTES and before != after, "invalid routes")
    require([cell["density"] for cell in doc["densities"]] == list(DENSITIES), "wrong workload")
    flags = []
    totals = {}
    for encoding in PINNED_TOKENIZERS:
        totals[encoding] = {route: {metric: 0 for metric in METRICS} for route in (before, after)}
        for cell in doc["densities"]:
            costs = cell[encoding]
            for route in (before, after):
                row = costs[route]
                require(
                    set(row) == set(METRICS) and row["sent"] + row["received"] == row["total"],
                    "invalid totals",
                )
                for metric, value in row.items():
                    require(type(value) is int and value >= 0, "invalid count")
                    totals[encoding][route][metric] += value
            for metric in METRICS:
                old, new = (costs[route][metric] for route in (before, after))
                if increased(old, new, bps, calls if metric == "calls" else tokens):
                    flags.append(
                        dict(
                            encoding=encoding,
                            density=cell["density"],
                            metric=metric,
                            before=old,
                            after=new,
                        )
                    )
    return dict(
        before=before,
        after=after,
        comparisons=len(DENSITIES) * len(PINNED_TOKENIZERS) * len(METRICS),
        regressions=flags,
        totals=totals,
        decision="inspect" if flags else "within_thresholds",
    )


def report(path, bps, tokens, calls):
    with path.open("rb") as f:
        doc = verified(f.read(128 * 1024 + 1))
    counter = TokenCounter()
    return dict(
        schema="semaprax.law-cost.v1",
        authority="none",
        trace=doc["baseline"],
        updates=doc["updates"],
        measurements=sha256(dumps(doc)),
        tokenizers=[counter.identity(name) for name in PINNED_TOKENIZERS],
        thresholds=dict(inclusive_basis_points=bps, min_tokens=tokens, min_calls=calls),
        comparisons=[
            compare(doc, b, a, bps, tokens, calls)
            for b, a in (("ordinary", "delta"), ("ordinary", "update"), ("delta", "update"))
        ],
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--basis-points", type=int, default=1000)
    parser.add_argument("--min-tokens", type=int, default=100)
    parser.add_argument("--min-calls", type=int, default=1)
    args = parser.parse_args()
    try:
        data = report(
            ROOT / "update-tokens.json", args.basis_points, args.min_tokens, args.min_calls
        )
    except (OSError, ValueError, CheckedFailure, RecursionError) as error:
        parser.exit(2, f"{error}\n")
    sys.stdout.buffer.write(dumps(data))
    # This is a report. A historical regression is a valid observation.
    return 0


if __name__ == "__main__":
    sys.exit(main())
