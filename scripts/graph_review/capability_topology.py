"""Compare bounded static filesystem call topology for explicit policy roots."""

import argparse
from collections import Counter, deque
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import capability_delta as delta
import capability_paths as paths
import impact
import regression
import review

MAX_WORK = 1000000
TOOL_FILES = (
    "capability_topology.py",
    "capability_delta.py",
    "capability_paths.py",
    "impact.py",
    "policy.py",
    "regression.py",
    "review.py",
)


def tool_receipt():
    directory = Path(__file__).resolve().parent
    return {name: regression.file_digest(directory / name) for name in TOOL_FILES}


def topology(data, source, binary, roots):
    meta, nodes, sites = paths.checked_graph(data, source, binary)
    adjacency = {
        name: sorted(set(review.names(node, "calls")) - paths.PURE_LEAVES)
        for name, node in nodes.items()
    }
    reverse = {name: [] for name in nodes}
    for name, targets in adjacency.items():
        for target in targets:
            reverse[target].append(name)
    operations = {}
    for owner, _, operation, effect in sites:
        operations.setdefault(owner, Counter())[(effect, operation)] += 1
    # Expand only from operation owners actually reachable from a requested
    # root. The union of reverse closures remains valid for later roots.
    reverse_by_effect = {}
    work = 0

    def closure(starts, edges, found=None):
        nonlocal work
        if found is None:
            found = set()
        pending = set(starts) - found
        found.update(pending)
        queue = deque(sorted(pending))
        while queue:
            name = queue.popleft()
            work += 1 + len(edges[name])
            paths.require(work <= MAX_WORK, "topology work exceeds limit")
            for target in edges[name]:
                if target not in found:
                    found.add(target)
                    queue.append(target)
        return found

    rows = []
    for root in roots:
        if root not in nodes:
            rows.append(dict(id=root, present=False, effects=[]))
            continue
        reachable = closure([root], adjacency)
        paths.require(
            all(nodes[name]["persistent"] is True for name in reachable),
            "reachable function lacks persistent identity",
        )
        effects = []
        by_effect = {}
        for name in reachable:
            for (effect, op), count in operations.get(name, {}).items():
                by_effect.setdefault(effect, Counter())[(name, op)] = count
        for effect, counts in sorted(by_effect.items()):
            can_reach = closure(
                {name for name, _ in counts},
                reverse,
                reverse_by_effect.setdefault(effect, set()),
            )
            edges = [
                [name, target]
                for name in sorted(reachable)
                for target in adjacency[name]
                if target in can_reach
            ]
            effects.append(
                dict(
                    effect=effect,
                    edges=edges,
                    operations=[
                        dict(owner=name, operation=op, count=count)
                        for (name, op), count in sorted(counts.items())
                    ],
                )
            )
        rows.append(dict(id=root, present=True, effects=effects))
    return meta, rows


def compare(
    old_graph, old_source, new_graph, new_source, binary, old_policy, new_policy, tools
):
    left_policy, right_policy = delta.policy(old_policy), delta.policy(new_policy)
    paths.require(left_policy.keys() == right_policy.keys(), "policy roots differ")
    roots = list(left_policy)
    old_meta, before = topology(old_graph, old_source, binary, roots)
    new_meta, after = topology(new_graph, new_source, binary, roots)
    rows = []
    for old, new in zip(before, after, strict=True):
        root = old["id"]
        paths.require(old["present"] or new["present"], "unknown root")
        a = {x["effect"]: x for x in old["effects"]}
        b = {x["effect"]: x for x in new["effects"]}
        changes = []
        for effect in sorted(a.keys() | b.keys()):
            x, y = a.get(effect, {}), b.get(effect, {})
            ae = {tuple(e) for e in x.get("edges", [])}
            be = {tuple(e) for e in y.get("edges", [])}
            ac = {
                (r["owner"], r["operation"]): r["count"]
                for r in x.get("operations", [])
            }
            bc = {
                (r["owner"], r["operation"]): r["count"]
                for r in y.get("operations", [])
            }
            changes.append(
                dict(
                    effect=effect,
                    added_edges=[list(e) for e in sorted(be - ae)],
                    removed_edges=[list(e) for e in sorted(ae - be)],
                    count_changes=[
                        dict(
                            owner=k[0],
                            operation=k[1],
                            before=ac.get(k, 0),
                            after=bc.get(k, 0),
                        )
                        for k in sorted(ac.keys() | bc.keys())
                        if ac.get(k, 0) != bc.get(k, 0)
                    ],
                )
            )
        old_excess = a.keys() - set(left_policy[root])
        new_excess = b.keys() - set(right_policy[root])
        rows.append(
            dict(
                id=root,
                before_present=old["present"],
                after_present=new["present"],
                before_policy=left_policy[root],
                after_policy=right_policy[root],
                policy_changed=left_policy[root] != right_policy[root],
                added=sorted(b.keys() - a.keys()),
                removed=sorted(a.keys() - b.keys()),
                before_excess=sorted(old_excess),
                after_excess=sorted(new_excess),
                new_excess=sorted(new_excess - old_excess),
                resolved_excess=sorted(old_excess - new_excess),
                before=old["effects"],
                after=new["effects"],
                changes=changes,
            )
        )
    result = dict(
        schema="semaprax.filesystem-capability-topology.v1",
        authority="none",
        compiler=binary,
        tools=tools,
        before_policy=review.digest(old_policy),
        after_policy=review.digest(new_policy),
        before=old_meta,
        after=new_meta,
        roots=rows,
        nonclaims=[
            "static_sites_not_execution",
            "filesystem_v1_only",
            "no_grant_or_enforcement",
            "no_call_multiplicity_or_site_identity",
        ],
    )
    wire = review.encode(result)
    paths.require(len(wire) <= review.MAX_REPORT, "report too large")
    return wire


def generate(
    compiler,
    before,
    after,
    before_policy,
    after_policy,
    scratch,
    compact=False,
    max_bytes=review.MAX_REPORT,
):
    paths.require(
        scratch.is_absolute() and scratch.is_dir(), "absolute scratch required"
    )
    paths.require(0 < max_bytes <= review.MAX_REPORT, "invalid output limit")
    inputs = [before, after, before_policy, after_policy]
    limits = [
        review.MAX_SOURCE,
        review.MAX_SOURCE,
        impact.MAX_INVENTORY,
        impact.MAX_INVENTORY,
    ]
    data = [review.read(p, n) for p, n in zip(inputs, limits, strict=True)]
    tools = tool_receipt()
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        old, binary = review.compile_snapshot(compiler, data[0])
        new, other = review.compile_snapshot(compiler, data[1])
        paths.require(binary == other, "compiler drift")
        result = compare(old, data[0], new, data[1], binary, data[2], data[3], tools)
        old2, binary2 = review.compile_snapshot(compiler, data[0])
        new2, binary3 = review.compile_snapshot(compiler, data[1])
        paths.require(
            old == old2 and new == new2 and binary == binary2 == binary3, "graph drift"
        )
    finally:
        tempfile.tempdir = previous
    paths.require(
        all(
            review.read(p, n) == value
            for p, n, value in zip(inputs, limits, data, strict=True)
        )
        and regression.file_digest(compiler) == binary
        and tool_receipt() == tools,
        "input drift",
    )
    if compact:
        full = paths.decode(result)
        result = review.encode(
            dict(
                schema="semaprax.filesystem-capability-topology-compact.v1",
                authority="none",
                full_report=review.digest(result),
                roots=[
                    dict(
                        id=r["id"],
                        policy_changed=r["policy_changed"],
                        added=r["added"],
                        removed=r["removed"],
                        new_excess=r["new_excess"],
                        resolved_excess=r["resolved_excess"],
                        topology_changed=any(
                            c["added_edges"] or c["removed_edges"] or c["count_changes"]
                            for c in r["changes"]
                        ),
                    )
                    for r in full["roots"]
                ],
            )
        )
    paths.require(len(result) <= max_bytes, "report exceeds output limit")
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
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    try:
        previous = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(
            args.compiler,
            args.before,
            args.after,
            args.before_policy,
            args.after_policy,
            args.scratch,
            args.compact,
            args.max_bytes,
        )
        paths.require(previous is None or previous == result, "stale receipt")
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
        print(f"capability topology refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
