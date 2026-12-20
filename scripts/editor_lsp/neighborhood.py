"""Emit a source-bound compact direct-call neighborhood from stdin."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from positions import Index, MAX_SOURCE
from projection import digest
from wire import compact, require

LIMIT = 4 << 20


def encode(source, report, ident, max_bytes) -> bytes:
    """Project a verified symbol inventory with the selected function at index zero."""
    from navigation import _sites

    require(
        type(source) is bytes and type(report) is dict, "invalid source or inventory"
    )
    require(type(ident) is str and bool(ident), "invalid identity")
    require(type(max_bytes) is int and 0 < max_bytes <= LIMIT, "invalid byte limit")
    try:
        funcs = _sites(source, Index(source, "utf-8"), report)
        require(ident in funcs, "unknown function")
        calls = [
            row
            for row in report["calls"]
            if row["caller"] == ident or row["target"] == ident
        ]
        neighbors = {ident}
        for call in calls:
            neighbors.add(call["caller"])
            neighbors.add(call["target"])
        ordered = [ident] + sorted(
            neighbors - {ident}, key=lambda key: funcs[key]["start"]
        )
        indexes = {key: i for i, key in enumerate(ordered)}
        functions = [
            [key, funcs[key]["name"], funcs[key]["start"], funcs[key]["end"]]
            for key in ordered
        ]
        edges = [
            [indexes[c["caller"]], indexes[c["target"]], c["start"], c["end"]]
            for c in calls
        ]
        raw = (
            compact(
                [
                    "semaprax.compact-call-neighborhood.v1",
                    digest(source),
                    functions,
                    edges,
                ]
            )
            + b"\n"
        )
        require(len(raw) <= max_bytes, "neighborhood exceeds byte limit")
        return raw
    except (KeyError, TypeError, UnicodeError, RecursionError, OverflowError) as exc:
        raise ValueError("invalid symbol inventory") from exc


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--id", required=True)
    parser.add_argument("--max-bytes", type=int, required=True)
    args = parser.parse_args()
    try:
        from navigation import _project
        from actions import _resident

        require(0 < args.max_bytes <= LIMIT, "invalid byte limit")
        _resident.regular(args.compiler)
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        source = sys.stdin.buffer.read(MAX_SOURCE + 1)
        require(len(source) <= MAX_SOURCE, "source exceeds limit")
        report = _project(args.compiler, args.scratch, source, "symbols")
        sys.stdout.buffer.write(encode(source, report, args.id, args.max_bytes))
        return 0
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        print(f"Call neighborhood unavailable: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
