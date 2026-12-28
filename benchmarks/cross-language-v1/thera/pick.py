"""Compare find and pick on the six installed library queries with one compiler.

Each command runs once. Both routes pay for every exact lookup they need.
Counts include the LF after each request and tokenize each message separately.
"""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import installed
from installed import LOOKUPS, UNITS, c, encode, read, require, review


def counts(calls):
    result = {"launches": len(calls)}
    for side in ("request", "reply"):
        result[side] = {
            unit: sum(call[side][unit] for call in calls) for unit in UNITS
        }
    result["total"] = {
        unit: result["request"][unit] + result["reply"][unit] for unit in UNITS
    }
    return result


def compare(spx, work, enc):
    require(len(LOOKUPS) == 6, "installed query set changed")
    measured = {}

    def call(selector):
        require(selector not in measured, f"duplicate selector {selector}")
        args = ("help", "library", selector)
        reply = installed.invoke(spx, work, args)
        # installed.cost measures installed.wire(args) and the raw reply.
        measured[selector] = installed.cost(enc, args, reply)
        return reply, measured[selector]

    rows = []
    routes = {"find": [], "pick": []}
    reused = 0
    for query, ids in LOOKUPS.items():
        first, find = call(f"find:{query}:0")
        installed.parse_page(first, ids)
        cards = []
        expected = first
        for key in ids:
            card, cost = call(key)
            require(
                card.startswith((key + "\ndependency ").encode())
                and b"\nprofile " in card
                and card.endswith(b"\n"),
                f"wrong exact card for {key}",
            )
            cards.append(cost)
            # All three unique cards in this fixed corpus must fit.
            if len(ids) == 1:
                expected = card

        reply, pick = call(f"pick:{query}")
        require(reply == expected and len(reply) <= 1024, f"wrong pick for {query}")
        fallback = [] if len(ids) == 1 else cards
        reused += len(fallback)
        row = {"query": query, "ids": ids}
        for route, calls in (("find", [find, *cards]), ("pick", [pick, *fallback])):
            row[route] = counts(calls)
            routes[route].extend(calls)
        rows.append(row)

    return {
        "queries": rows,
        "totals": {route: counts(calls) for route, calls in routes.items()},
        "measured_launches": len(measured),
        "reused_exact_calls": reused,
        "accounting": "Pick fallback charges the same measured exact calls again, "
        "including requests, replies and launches, without re-execution.",
        "measurements_sha256": installed.digest(encode(measured)),
    }


def run(spx, scratch):
    require(
        spx.is_absolute() and scratch.is_absolute() and scratch.is_dir(),
        "absolute paths required",
    )

    def pins():
        return {
            "compiler": review._file_digest(spx),
            "drivers": installed.live.local_pins()
            | {
                str(p.relative_to(c.ROOT)): review._file_digest(p)
                for p in (Path(__file__).resolve(), c.HERE / "installed.py")
            },
        }

    tools = pins()
    enc = c.encoders()
    with tempfile.TemporaryDirectory(dir=scratch) as dest:
        work = Path(dest)
        result = compare(spx, work, enc)
        require(not list(work.iterdir()) and tools == pins(), "workspace or tool drift")
    return {"schema": "semaprax.thera.pick.v1", "tools": tools, **result}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        report = encode(run(args.compiler, args.scratch))
        if args.verify:
            require(read(args.verify, 1 << 20) == report, "receipt drift")
        sys.stdout.buffer.write(report)
    except (ValueError, TypeError, OSError, KeyError, subprocess.SubprocessError) as err:
        sys.exit(f"library comparison refused: {err}")
