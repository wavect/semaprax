"""Read one standalone source and emit an exact compact declaration inventory."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import outline
from positions import MAX_SOURCE
from projection import digest
from wire import compact, require

LIMIT = 4 << 20


def encode(source, rows, max_bytes, ident=None):
    """Preorder projection of verified rows. The selected root retains its owner ID."""
    require(type(max_bytes) is int and 0 < max_bytes <= LIMIT, "invalid byte limit")
    by_id = {}

    def visit(items, owner):
        for row in items:
            key = row["id"]
            require(key and key not in by_id, "missing or duplicate identity")
            by_id[key] = (row, owner)
            visit(row["children"], key)

    visit(rows, None)
    owner = None
    if ident is not None:
        require(type(ident) is str and ident in by_id, "unknown declaration")
        root, owner = by_id[ident]
        rows = [root]
    result = []

    def emit(items, parent):
        for row in items:
            index = len(result)
            result.append(
                [
                    parent,
                    row["kind"],
                    row["id"],
                    row["name"],
                    row["start"],
                    row["end"],
                    row["name_start"],
                    row["name_end"],
                ]
            )
            emit(row["children"], index)

    emit(rows, -1)
    raw = (
        compact(["semaprax.compact-outline.v1", digest(source), owner, result]) + b"\n"
    )
    require(len(raw) <= max_bytes, "outline exceeds byte limit")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--max-bytes", type=int, required=True)
    parser.add_argument("--id")
    args = parser.parse_args()
    try:
        require(0 < args.max_bytes <= LIMIT, "invalid byte limit")
        source = sys.stdin.buffer.read(MAX_SOURCE + 1)
        rows = outline.load(args.compiler, args.scratch, source)
        sys.stdout.buffer.write(encode(source, rows, args.max_bytes, args.id))
    except (ValueError, OSError, subprocess.SubprocessError) as exc:
        print(f"Outline unavailable: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
