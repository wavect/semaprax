"""Measure four checked positions on one buffer via at, symbols and at-batch."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import measure as m  # noqa: E402

UNITS = ("bytes", *m.PINNED_TOKENIZERS)
QUERIES = ("first", "last", "declaration", "comment")


def batch_reply(compiler, source, args):
    with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
        proc = subprocess.run(
            [str(compiler), "editor-buffer", *args],
            input=source,
            stdout=out,
            stderr=err,
            timeout=30,
            env={"LC_ALL": "C"},
        )
        m.require(
            proc.returncode == 0 and err.tell() == 0 and 0 < out.tell() <= 4 * m.LIMIT,
            "at-batch refused or exceeded output bound",
        )
        out.seek(0)
        return out.read(4 * m.LIMIT)


def select(index, at):
    """Client-side selection after paying for the complete symbols response."""
    def contains(row):
        return row["start"] <= at < row["end"]

    call = next((row for row in index["calls"] if contains(row)), None)
    for function in index["functions"]:
        selected = function["id"] == call["target"] if call else contains(function)
        if selected:
            uses = sum(row["target"] == function["id"] for row in index["calls"])
            return {"function": function, "call": call, "uses": uses}
    return None


def totals(frames):
    return {
        "launches": len(frames),
        **{unit: sum(part[unit] for frame in frames for part in frame) for unit in UNITS},
    }


def row(compiler, counter, count, routes):
    source, functions, calls, comment = m.fixture(count)
    offsets = [calls[0]["start"], calls[-1]["start"], functions[0]["start"], comment]
    stdin = m.cost(counter, source)
    frames = {}

    def record(args, reply, expected):
        m.validate(reply, source, args[0], expected)
        command = ("semaprax editor-buffer " + " ".join(args) + "\n").encode()
        frames[" ".join(args)] = {
            "command": m.cost(counter, command),
            "reply": m.cost(counter, reply),
        }
        return m.decode(reply)["projection"]

    by_offset = {}
    singles = []
    for query, offset in zip(QUERIES, offsets, strict=True):
        args = ["at", str(offset)]
        expected = m.expected_projection(functions, calls, query)
        # One call means first and last coincide. Reuse its measured frames
        # and charge both the naive and deduplicated client below.
        if offset not in by_offset:
            reply = m.invoke(compiler, source, "at", offset)
            by_offset[offset] = record(args, reply, expected)["match"]
        m.require(m.identical(by_offset[offset], expected["match"]), "lookup drift")
        singles.append(" ".join(args))

    matches = [by_offset[at] for at in offsets]
    index = record(
        ["symbols"],
        m.invoke(compiler, source, "symbols"),
        m.expected_projection(functions, calls, "symbols"),
    )
    m.require(m.identical([select(index, at) for at in offsets], matches), "index drift")
    args = ["at-batch", *map(str, offsets)]
    record(args, batch_reply(compiler, source, args), {"matches": matches})
    costs = {}
    for route, keys in (
        ("at", singles),
        ("at_deduplicated", list(dict.fromkeys(singles))),
        ("symbols", ["symbols"]),
        ("at-batch", [" ".join(args)]),
    ):
        charged = [(frames[key]["command"], stdin, frames[key]["reply"]) for key in keys]
        routes.setdefault(route, []).extend(charged)
        costs[route] = totals(charged)
    return {
        "calls": count,
        "offsets": offsets,
        "stdin": stdin,
        "frames": frames,
        "totals": costs,
    }


def measure(compiler):
    m.require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")

    def pins():
        return {
            "compiler": m.file_sha(compiler),
            "batch.py": m.file_sha(Path(__file__)),
            "measure.py": m.file_sha(HERE / "measure.py"),
            "measure_source.py": m.file_sha(HERE.parent / "measure_source.py"),
            "audit_pairs.py": m.file_sha(HERE.parent / "audit_pairs.py"),
            "verify.py": m.file_sha(HERE.parent / "verify.py"),
            "common.py": m.file_sha(HERE.parents[1] / "repair_context" / "common.py"),
        }

    tools = pins()
    counter = m.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(
        all(t["package_version"] == "0.12.0" for t in tokenizers), "tokenizer version"
    )
    routes = {}
    rows = [row(compiler, counter, count, routes) for count in m.SIZES]
    m.require(pins() == tools, "compiler or script drift")
    return {
        "schema": "semaprax.kodo-editor-sites-batch.v1",
        "sha256": tools,
        "tokenizers": tokenizers,
        "queries": QUERIES,
        "accounting": "Count command with LF, full stdin and reply separately per "
        "launch. Each distinct command runs once per buffer. The at total charges "
        "the repeated one-call lookup twice. at_deduplicated charges it once.",
        "measured_launches": sum(len(r["frames"]) for r in rows),
        "rows": rows,
        "totals": {route: totals(frames) for route, frames in routes.items()},
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    result = measure(parser.parse_args().compiler)
    print(json.dumps(result, sort_keys=True, separators=(",", ":"), allow_nan=False))
