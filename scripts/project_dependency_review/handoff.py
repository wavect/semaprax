"""Freeze or replay an existing Project Lock and the complete named subject closure."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review  # noqa: E402

MAX_LOCK = 1 << 20
SCHEMA = "semaprax.project-dependency-handoff.v1"
LINES = "semaprax.project-dependency-handoff-lines.v1"


def ordered(snapshot):
    """Emit the least ready package first. Every node keeps all of its paths."""
    by_name = {row["name"]: row for row in snapshot["subjects"]}
    roots = {row["name"]: row["range"] for row in snapshot["declared"]}
    review.require(
        len(roots) == len(snapshot["declared"]) and roots.keys() <= by_name.keys(),
        "direct dependency lacks a unique supplied subject",
    )
    edges, paths = review.impact_graph(snapshot)
    waiting = {
        name: {target for source, target in edges if source == name} for name in by_name
    }
    result = []
    while waiting:
        ready = [name for name, deps in waiting.items() if not deps]
        review.require(ready, "cyclic subject dependency graph")
        name = min(ready)
        del waiting[name]
        for deps in waiting.values():
            deps.discard(name)
        result.append(dict(by_name[name], direct=roots.get(name), paths=paths[name]))
    return result


def generate(compiler, project, scratch):
    review.require(
        project.is_absolute() and project.is_dir() and project.resolve() == project,
        "absolute canonical project directory required",
    )
    review.require(
        scratch.is_absolute()
        and scratch.is_dir()
        and not scratch.resolve().is_relative_to(project),
        "absolute scratch outside the project required",
    )
    binary = review.file_digest(compiler)
    lock = review.safe_read(project, "semaprax.lock", MAX_LOCK)
    snapshot = review.snapshot(compiler, project, scratch, binary, expected_lock=lock)
    snapshot["subjects"] = ordered(snapshot)
    wire = review.encode(
        dict(schema=SCHEMA, authority="none", compiler=binary, project=snapshot)
    )
    review.require(len(wire) <= review.MAX_REPORT, "handoff exceeds limit")
    review.require(
        review.safe_read(project, "semaprax.lock", MAX_LOCK) == lock,
        "project lock changed",
    )
    return wire


def listing(full, budget):
    """Render a fresh receipt, always including all subjects or none of the output."""
    report = review.json_unique(full)
    review.require(report["schema"] == SCHEMA, "wrong handoff schema")
    rows = report["project"]["subjects"]
    data = review.encode([LINES, review.digest(full), len(rows)]) + b"".join(
        review.encode(
            [row["name"], row["version"], row["direct"], row["subject_digest"]]
        )
        for row in rows
    )
    review.require(
        0 < len(data) <= budget <= review.MAX_REPORT, "listing exceeds budget"
    )
    return data


def receipt(path):
    review.require(path.is_absolute(), "absolute receipt path required")
    return review.safe_read(
        Path(path.anchor), path.relative_to(path.anchor).as_posix(), review.MAX_REPORT
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "project", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--verify", type=Path, metavar="FULL_RECEIPT")
    parser.add_argument("--max-bytes", type=int)
    args = parser.parse_args(argv)
    try:
        budget = args.max_bytes
        if budget is None:
            budget = review.MAX_REPORT if args.full else 1024
        review.require(0 < budget <= review.MAX_REPORT, "invalid output budget")
        expected = receipt(args.verify) if args.verify else None
        wire = generate(args.compiler, args.project, args.scratch)
        if expected is not None:
            # Evidence is opaque bytes. No field in it can select any input.
            review.require(
                wire == expected == receipt(args.verify), "stale or different handoff"
            )
        output = wire if args.full else listing(wire, budget)
        review.require(len(output) <= budget, "handoff exceeds budget")
        sys.stdout.buffer.write(output)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"dependency handoff refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
