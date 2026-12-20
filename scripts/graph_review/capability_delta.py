"""Compare checked filesystem capability paths against explicit policies."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import capability_paths as paths  # noqa: E402
import impact  # noqa: E402
import regression  # noqa: E402
import review  # noqa: E402


def policy(data):
    paths.require(len(data) <= impact.MAX_INVENTORY, "policy exceeds limit")
    doc = paths.decode(data)
    paths.require(type(doc) is dict and len(doc) <= paths.MAX_ROOTS, "invalid policy")
    for root, values in doc.items():
        paths.require(
            type(root) is str
            and 0 < len(root.encode()) <= 4096
            and type(values) is list
            and len(values) <= 256
            and all(type(v) is str and 0 < len(v.encode()) <= 4096 for v in values)
            and len(values) == len(set(values)),
            "invalid policy entry",
        )
    return {root: sorted(values) for root, values in sorted(doc.items())}


def compare(
    old_graph, old_source, new_graph, new_source, binary, old_policy, new_policy
):
    before_policy, after_policy = policy(old_policy), policy(new_policy)
    paths.require(before_policy.keys() == after_policy.keys(), "policy roots differ")
    roots = list(before_policy)
    before = paths.project(old_graph, old_source, binary, roots, absent_ok=True)
    after = paths.project(new_graph, new_source, binary, roots, absent_ok=True)
    changes = []
    for old, new in zip(before["roots"], after["roots"], strict=True):
        root = old["id"]
        paths.require(old["present"] or new["present"], "unknown root")
        left = {row["effect"]: row["witness"] for row in old["capabilities"]}
        right = {row["effect"]: row["witness"] for row in new["capabilities"]}
        old_excess = left.keys() - set(before_policy[root])
        new_excess = right.keys() - set(after_policy[root])
        changes.append(
            dict(
                id=root,
                before_present=old["present"],
                after_present=new["present"],
                before_declared=old["declared"],
                after_declared=new["declared"],
                before_policy=before_policy[root],
                after_policy=after_policy[root],
                policy_changed=before_policy[root] != after_policy[root],
                added=sorted(right.keys() - left.keys()),
                removed=sorted(left.keys() - right.keys()),
                before_excess=sorted(old_excess),
                after_excess=sorted(new_excess),
                new_excess=sorted(new_excess - old_excess),
                resolved_excess=sorted(old_excess - new_excess),
                before=old["capabilities"],
                after=new["capabilities"],
            )
        )
    wire = review.encode(
        dict(
            schema="semaprax.filesystem-capability-delta.v1",
            authority="none",
            compiler=binary,
            before_policy=review.digest(old_policy),
            after_policy=review.digest(new_policy),
            before={k: v for k, v in before.items() if k != "roots"},
            after={k: v for k, v in after.items() if k != "roots"},
            roots=changes,
            nonclaims=[
                "static_sites_not_execution",
                "filesystem_v1_only",
                "no_grant_or_enforcement",
            ],
        )
    )
    paths.require(len(wire) <= review.MAX_REPORT, "report too large")
    return wire


def generate(compiler, before, after, before_policy, after_policy, scratch):
    paths.require(
        scratch.is_absolute() and scratch.is_dir(), "absolute scratch required"
    )
    inputs = [before, after, before_policy, after_policy]
    limits = [
        review.MAX_SOURCE,
        review.MAX_SOURCE,
        impact.MAX_INVENTORY,
        impact.MAX_INVENTORY,
    ]
    data = [
        review.read(path, limit) for path, limit in zip(inputs, limits, strict=True)
    ]
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        old, binary = review.compile_snapshot(compiler, data[0])
        new, other = review.compile_snapshot(compiler, data[1])
        paths.require(binary == other, "compiler drift")
        result = compare(old, data[0], new, data[1], binary, data[2], data[3])
        old2, binary2 = review.compile_snapshot(compiler, data[0])
        new2, binary3 = review.compile_snapshot(compiler, data[1])
        paths.require(
            old == old2 and new == new2 and binary == binary2 == binary3, "graph drift"
        )
    finally:
        tempfile.tempdir = previous
    paths.require(
        all(
            review.read(path, limit) == value
            for path, limit, value in zip(inputs, limits, data, strict=True)
        )
        and regression.file_digest(compiler) == binary,
        "input drift",
    )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "compiler",
        "before",
        "after",
        "before-policy",
        "after-policy",
        "scratch",
    ):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        old = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(
            args.compiler,
            args.before,
            args.after,
            args.before_policy,
            args.after_policy,
            args.scratch,
        )
        paths.require(old is None or old == result, "stale receipt")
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
        print(f"capability delta refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
