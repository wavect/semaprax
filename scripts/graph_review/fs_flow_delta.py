"""Compare explicitly paired labels in two revision-bound filesystem reviews."""

import argparse
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import fs_flow  # noqa: E402
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402


def key(row):
    return (row["source"], row["sink"], row["kind"], row["role"], row["branch"] or "")


def compare(old, new):
    fs_flow.require(
        old["function"] == new["function"]
        and old["sources"].keys() == new["sources"].keys()
        and old["sinks"].keys() == new["sinks"].keys(),
        "selection labels differ",
    )
    left = {key(row) for row in old["findings"]}
    right = {key(row) for row in new["findings"]}

    def row(value):
        return dict(
            zip(("source", "sink", "kind", "role", "branch"), value, strict=True)
        )

    return dict(
        schema="semaprax.fs-flow-delta.v1",
        authority="none",
        before=old,
        after=new,
        added=[row(x) for x in sorted(right - left)],
        removed=[row(x) for x in sorted(left - right)],
        nonclaims=[
            "caller_paired_labels_not_derived_identity",
            "no_noninterference_or_safety_proof",
        ],
    )


def generate(compiler, before, after, before_selection, after_selection, scratch):
    fs_flow.require(
        scratch.is_absolute() and scratch.is_dir(), "absolute scratch required"
    )
    inputs = [before, after, before_selection, after_selection]
    limits = [
        review.MAX_SOURCE,
        review.MAX_SOURCE,
        impact.MAX_INVENTORY,
        impact.MAX_INVENTORY,
    ]
    data = [
        review.read(path, limit) for path, limit in zip(inputs, limits, strict=True)
    ]
    fs_flow.require(
        fs_flow.parse_inventory(data[2])["source"] == review.digest(data[0])
        and fs_flow.parse_inventory(data[3])["source"] == review.digest(data[1]),
        "stale source selection",
    )
    old_graph, binary = fs_flow.snapshot(compiler, data[0], scratch)
    new_graph, binary2 = fs_flow.snapshot(compiler, data[1], scratch)
    fs_flow.require(binary == binary2, "compiler drift")
    old = fs_flow.inspect(old_graph, data[0], binary, data[2])
    new = fs_flow.inspect(new_graph, data[1], binary, data[3])
    result = review.encode(compare(old, new))
    fs_flow.require(len(result) <= review.MAX_REPORT, "report too large")
    fs_flow.require(
        all(
            review.read(path, limit) == value
            for path, limit, value in zip(inputs, limits, data, strict=True)
        )
        and regression.file_digest(compiler) == binary,
        "input drift",
    )
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in (
        "compiler",
        "before",
        "after",
        "before-selection",
        "after-selection",
        "scratch",
    ):
        p.add_argument("--" + key, type=Path, required=True)
    p.add_argument("--verify", type=Path)
    args = p.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(
            args.compiler,
            args.before,
            args.after,
            args.before_selection,
            args.after_selection,
            args.scratch,
        )
        fs_flow.require(prior is None or prior == result, "stale receipt")
        sys.stdout.buffer.write(result)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"filesystem flow delta refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
