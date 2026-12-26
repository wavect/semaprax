"""Measure checked call neighborhoods from byte offsets on Kodo site fixtures."""

import argparse
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import batch  # noqa: E402
import measure as m  # noqa: E402

BUDGETS = (2048, 1024)
SCHEMA = "semaprax.calls.v1"


def check_page(raw, source, target, direction, neighbor, sites, start, budget):
    m.require(len(raw) <= budget, "page exceeds byte budget")
    groups = m.decode(raw)["projection"]["groups"]
    end = start + len(groups[0]["sites"])
    m.require(start < end <= len(sites), "empty page or extra sites")
    cursor = None
    if end < len(sites):
        binding = [SCHEMA, m.sha(source), target, direction, end]
        encoded = json.dumps(binding, separators=(",", ":")).encode()
        cursor = f"{end}." + m.sha(encoded).removeprefix("sha256:")
    expected = {
        "schema": SCHEMA,
        "id": target,
        "direction": direction,
        "neighbors": 1,
        "sites": len(sites),
        "offset": start,
        "next": cursor,
        "groups": [{"id": neighbor, "sites": sites[start:end]}],
    }
    m.validate(raw, source, "calls", expected)
    return end, cursor


def fixture(compiler, counter, count, totals):
    source, functions, calls, _ = m.fixture(count)
    stdin = m.cost(counter, source)
    replies = {}
    frames = {}

    def request(*args):
        key = " ".join(args)
        if key not in replies:
            raw = batch.batch_reply(compiler, source, args)
            command = ("semaprax editor-buffer " + key + "\n").encode()
            frames[key] = {"command": m.cost(counter, command), "reply": m.cost(counter, raw)}
            replies[key] = raw
        return key, replies[key]

    symbols, raw = request("symbols")
    m.validate(raw, source, "symbols", m.expected_projection(functions, calls, "symbols"))
    index = m.decode(raw)["projection"]
    tasks = []
    for direction, offset in (
        ("incoming", calls[0]["start"]),
        ("outgoing", functions[1]["start"]),
    ):
        # Count independent offset queries, even though a client could cache
        # symbols to answer both. Charge that reuse separately as well.
        at, raw = request("at", str(offset))
        match = batch.select(index, offset)
        m.validate(raw, source, "at", {"match": match})
        target = m.decode(raw)["projection"]["match"]["function"]["id"]
        root, other = ("target", "caller") if direction == "incoming" else ("caller", "target")
        selected = [c for c in index["calls"] if c[root] == target]
        m.require(len(selected) == count, "wrong offset or direction")
        (neighbor,) = {c[other] for c in selected}
        sites = [[c["start"], c["end"]] for c in selected]
        for budget in BUDGETS:
            routes = {"at+calls": [at], "calls-at": [], "symbols": [symbols]}
            start, cursor = 0, None
            while start < count:
                tail = [direction, str(budget)]
                if cursor is not None:
                    tail.append(cursor)
                old, page = request("calls", target, *tail)
                new, direct = request("calls-at", str(offset), *tail)
                m.require(page == direct, "calls-at differs from calls")
                start, cursor = check_page(
                    page, source, target, direction, neighbor, sites, start, budget
                )
                routes["at+calls"].append(old)
                routes["calls-at"].append(new)
            pages = len(routes["calls-at"])
            m.require((pages > 1) == (count == 128 and budget == 1024), "paging drift")
            costs = {}
            for route, keys in routes.items():
                charged = [(frames[k]["command"], stdin, frames[k]["reply"]) for k in keys]
                costs[route] = batch.totals(charged)
                bucket = totals.setdefault(budget, {})
                bucket.setdefault(route, []).extend(charged)
                if route == "symbols" and direction == "incoming":
                    bucket.setdefault("symbols_shared", []).extend(charged)
            tasks.append({
                "direction": direction, "offset": offset, "budget": budget,
                "pages": pages, "requests": routes, "totals": costs,
            })
    return {"calls": count, "stdin": stdin, "frames": frames, "tasks": tasks}


def measure(compiler):
    m.require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")

    def pins():
        paths = [
            Path(__file__), HERE / "batch.py", HERE / "measure.py",
            HERE.parent / "measure_source.py", HERE.parent / "audit_pairs.py",
            HERE.parent / "verify.py", HERE.parents[1] / "repair_context" / "common.py",
        ]
        return {"compiler": m.file_sha(compiler), **{p.name: m.file_sha(p) for p in paths}}

    tools = pins()
    counter = m.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(all(t["package_version"] == "0.12.0" for t in tokenizers), "tokenizer version")
    totals = {}
    rows = [fixture(compiler, counter, count, totals) for count in m.SIZES]
    m.require(pins() == tools, "compiler or script drift")
    return {
        "schema": "semaprax.kodo-editor-calls-at.v1",
        "sha256": tools,
        "tokenizers": tokenizers,
        "accounting": "Independent budgets. Each distinct command runs once per buffer. "
        "Charge normalized command with LF, full stdin and reply separately per "
        "launch, including cursor pages. Each direction starts cold except "
        "symbols_shared, which reuses one symbols reply for both directions.",
        "measured_launches": sum(len(r["frames"]) for r in rows),
        "rows": rows,
        "totals": {
            budget: {route: batch.totals(frames) for route, frames in bucket.items()}
            for budget, bucket in totals.items()
        },
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    print(json.dumps(measure(parser.parse_args().compiler), sort_keys=True,
                     separators=(",", ":"), allow_nan=False))
