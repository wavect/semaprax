"""Produce explicit revision-bound filesystem source and sink selectors."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fs_flow  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402


def generate(compiler, source_path, function, scratch):
    fs_flow.require(
        scratch.is_absolute() and scratch.is_dir(), "absolute scratch required"
    )
    source = review.read(source_path, review.MAX_SOURCE)
    graph_wire, binary = fs_flow.snapshot(compiler, source, scratch)
    graph, _, facts = fs_flow.graph_function(graph_wire, source, function)
    reads = sorted(key for key, (op, _) in facts.items() if op == fs_flow.READ)
    writes = sorted(key for key, (op, _) in facts.items() if op == fs_flow.WRITE)
    fs_flow.require(reads, "no filesystem read sites")
    fs_flow.require(len(reads) <= 64 and len(writes) <= 64, "too many selection sites")
    fs_flow.require(
        source == review.read(source_path, review.MAX_SOURCE)
        and regression.file_digest(compiler) == binary,
        "input drift",
    )
    return review.encode(
        dict(
            schema="semaprax.fs-flow-selection.v1",
            source=review.digest(source),
            revision=graph["revision"],
            function=function,
            sources={f"source-{i}": v for i, v in enumerate(reads)},
            sinks={f"sink-{i}": v for i, v in enumerate(writes)},
        )
    )


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "source", "scratch"):
        p.add_argument("--" + key, type=Path, required=True)
    p.add_argument("--function", required=True)
    args = p.parse_args()
    try:
        sys.stdout.buffer.write(
            generate(args.compiler, args.source, args.function, args.scratch)
        )
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"filesystem selection refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
