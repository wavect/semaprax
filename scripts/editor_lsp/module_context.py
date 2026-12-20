"""Bounded, source-bound direct-call neighborhood across standalone modules."""

import argparse
import base64
import hashlib
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from actions import _resident
import modules

from wire import compact, decode, require

LIMIT = 4 << 20
INPUT_LIMIT = 2 << 20
SOURCE_LIMIT = 256 << 10


def digest(data):
    """Unpadded base64url of all 32 SHA-256 bytes, with no truncation."""
    return (
        base64.urlsafe_b64encode(hashlib.sha256(data).digest())
        .rstrip(b"=")
        .decode("ascii")
    )


def parse(raw):
    require(type(raw) is bytes and len(raw) <= INPUT_LIMIT, "input limit")
    doc = decode(raw)
    require(
        type(doc) is dict
        and set(doc) == {"modules"}
        and type(doc["modules"]) is list
        and 2 <= len(doc["modules"]) <= 16
        and all(type(s) is str for s in doc["modules"]),
        "invalid modules input",
    )
    sources = [s.encode("utf-8") for s in doc["modules"]]
    require(sum(map(len, sources)) <= SOURCE_LIMIT, "source limit")
    return sources, compact(doc)


def encode(sources, request, report, ident, max_bytes):
    require(
        type(ident) is str and bool(ident) and len(ident.encode()) <= 256,
        "invalid identity",
    )
    require(type(max_bytes) is int and 0 < max_bytes <= LIMIT, "invalid byte limit")
    require(
        isinstance(report, dict) and set(report) == {"functions", "calls", "imports"},
        "invalid inventory",
    )
    functions = {row["id"]: row for row in report["functions"]}
    require(
        ident in functions and len(functions) == len(report["functions"]),
        "unknown identity",
    )
    edges = [
        row
        for row in report["calls"]
        if row["caller"] == ident or row["target"] == ident
    ]
    neighbors = {ident}
    for row in edges:
        neighbors.update((row["caller"], row["target"]))
    require(neighbors <= functions.keys(), "unknown neighbor")
    ordered = [ident] + sorted(
        neighbors - {ident},
        key=lambda key: (functions[key]["doc"], functions[key]["start"], key),
    )
    indexes = {key: i for i, key in enumerate(ordered)}
    nodes = [
        [
            functions[key][field]
            for field in ("doc", "id", "name", "start", "end", "name_start", "name_end")
        ]
        for key in ordered
    ]
    calls = [
        [
            row["doc"],
            indexes[row["caller"]],
            indexes[row["target"]],
            row["name"],
            row["start"],
            row["end"],
        ]
        for row in edges
    ]
    imports = [
        [row["doc"], indexes[row["target"]], row["name"], row["start"], row["end"]]
        for row in report["imports"]
        if row["target"] in indexes
    ]
    result = (
        compact(
            [
                "semaprax.compact-modules-neighborhood.v1",
                digest(request),
                [digest(s) for s in sources],
                nodes,
                calls,
                imports,
            ]
        )
        + b"\n"
    )
    require(len(result) <= max_bytes, "neighborhood exceeds byte limit")
    return result


def run(compiler, scratch, raw, ident, max_bytes):
    sources, request = parse(raw)
    require(type(max_bytes) is int and 0 < max_bytes <= LIMIT, "invalid byte limit")
    _resident.regular(compiler)
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    rc, response = _resident.invoke(
        [str(compiler), "check", "--session-json", "--editor-json"],
        request + b"\n",
        scratch,
        LIMIT,
    )
    require(
        rc == 0 and response.endswith(b"\n") and response.count(b"\n") == 1,
        "compiler refused modules",
    )
    report = modules.validate(sources, request, decode(response))
    require(report is not None, "compiler refused modules")
    return encode(sources, request, report, ident, max_bytes)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--id", required=True)
    parser.add_argument("--max-bytes", type=int, required=True)
    args = parser.parse_args()
    try:
        raw = sys.stdin.buffer.read(INPUT_LIMIT + 1)
        sys.stdout.buffer.write(
            run(args.compiler, args.scratch, raw, args.id, args.max_bytes)
        )
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        UnicodeError,
        OSError,
        RecursionError,
        OverflowError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"Module neighborhood unavailable: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
