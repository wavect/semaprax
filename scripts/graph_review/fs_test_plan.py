"""Plan static filesystem site coverage without executing candidate roots."""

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
from capability_paths import require

MAX_ROOTS = 16
MAX_WORK = 1_000_000
MAX_NAME = 256
EFFECTS = frozenset(paths.OPS.values())
STATES = ("selected", "budget", "policy", "unreachable")


def tools():
    modules = (
        sys.modules[__name__],
        delta,
        paths,
        impact,
        impact.policy,
        regression,
        review,
    )
    files = [Path(m.__file__).resolve() for m in modules]
    return {p.name: regression.file_digest(p) for p in files}


def choose(candidates, budget):
    """Enumerate subsets of eligible roots once. Masks index distinct sites."""
    require(type(budget) is int and 0 <= budget <= MAX_ROOTS, "invalid root budget")
    require(len(candidates) <= MAX_ROOTS, "too many candidates")
    rows = sorted(candidates.items())
    best = (0, 0, 0, ())

    def search(start, mask, privilege, chosen):
        nonlocal best
        best = min(best, (-mask.bit_count(), privilege, len(chosen), chosen))
        if len(chosen) == budget:
            return
        for index in range(start, len(rows)):
            root, (sites, cost) = rows[index]
            # Adding a redundant root cannot improve this or any later subset.
            if sites & ~mask:
                search(index + 1, mask | sites, privilege + cost, chosen + (root,))

    search(0, 0, 0, ())
    return list(best[3]), best[1]


def project(data, source, binary, policy, budget):
    permissions = delta.policy(policy)
    require(len(permissions) <= MAX_ROOTS, "too many candidates")
    meta, nodes, sites = paths.checked_graph(data, source, binary)
    require(set(meta["permits"]) <= EFFECTS, "unsupported module effect")
    require(all(len(s.encode()) <= MAX_NAME for s in nodes), "function ID too long")
    require(
        all(len(s[1].encode()) <= MAX_NAME for s in sites), "expression ID too long"
    )
    calls = {}
    for name, node in nodes.items():
        calls[name] = sorted(set(node["calls"]) - paths.PURE_LEAVES)
        require(set(node["effects"]) <= EFFECTS, "unsupported declaration effect")
    work = 0
    roots, eligible = {}, {}
    for root, allowed in permissions.items():
        require(set(allowed) <= EFFECTS, "unsupported policy effect")
        require(root in nodes, "unknown root")
        require(
            nodes[root].get("params") == []
            and nodes[root].get("return_type_id") == "bool",
            "expected a zero-argument bool root",
        )
        # A parent tree shares shortest witnesses across all sites for this root.
        parent = {root: None}
        queue = deque([root])
        required = set()
        while queue:
            name = queue.popleft()
            work += 1 + len(calls[name])
            require(work <= MAX_WORK, "call traversal exceeds limit")
            require(
                nodes[name]["persistent"], "nonpersistent function in candidate slice"
            )
            required.update(nodes[name]["effects"])
            for child in calls[name]:
                if child not in parent:
                    parent[child] = name
                    queue.append(child)
        indices = [i for i, site in enumerate(sites) if site[0] in parent]
        required.update(sites[i][3] for i in indices)
        excess = sorted(required.difference(allowed))
        roots[root] = dict(
            allowed=allowed,
            required=sorted(required),
            excess=excess,
            sites=indices,
            parent=parent,
        )
        if not excess:
            eligible[root] = (sum(1 << i for i in indices), len(allowed))
    chosen, privilege = choose(eligible, budget)
    states = ["unreachable"] * len(sites)
    for group, state in ((roots, "policy"), (eligible, "budget"), (chosen, "selected")):
        for root in group:
            for i in roots[root]["sites"]:
                states[i] = state
    counts = Counter(states)
    summary = dict(
        roots=len(roots),
        eligible=len(eligible),
        sites=len(sites),
        by_state={key: counts[key] for key in STATES},
        budget=budget,
        selected=chosen,
        allowed_pairs=privilege,
        all_sites_planned=bool(sites) and counts["selected"] == len(sites),
    )
    return dict(
        **meta,
        policy=review.digest(policy),
        summary=summary,
        roots=roots,
        sites=[
            dict(owner=o, expression=e, operation=op, effect=token, state=state)
            for (o, e, op, token), state in zip(sites, states, strict=True)
        ],
    )


def generate(compiler, source_path, policy_path, scratch, budget, compact=False):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    pinned = tools()
    source = review.read(source_path, review.MAX_SOURCE)
    policy = review.read(policy_path, impact.MAX_INVENTORY)
    previous = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        data, binary = review.compile_snapshot(compiler, source)
        report = project(data, source, binary, policy, budget)
        repeat, binary2 = review.compile_snapshot(compiler, source, binary)
        require(data == repeat and binary == binary2, "graph drift")
    finally:
        tempfile.tempdir = previous
    require(
        review.read(source_path, review.MAX_SOURCE) == source
        and review.read(policy_path, impact.MAX_INVENTORY) == policy
        and regression.file_digest(compiler) == binary
        and tools() == pinned,
        "input drift",
    )
    scope = dict(authority="none", evidence="static_reachability_only")
    full = review.encode(
        dict(schema="semaprax.fs-test-plan.v1", **scope, **report, tools=pinned)
    )
    require(len(full) <= review.MAX_REPORT, "report too large")
    if not compact:
        return full
    return review.encode(
        dict(
            schema="semaprax.compact-fs-test-plan.v1",
            **scope,
            full=review.digest(full),
            summary=report["summary"],
        )
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "source", "policy", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--budget", type=int, required=True)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    try:
        old = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire = generate(
            args.compiler,
            args.source,
            args.policy,
            args.scratch,
            args.budget,
            args.compact,
        )
        require(old is None or wire == old, "stale plan")
        require(len(wire) <= args.max_bytes, "plan exceeds byte budget")
        complete = paths.decode(wire)["summary"]["all_sites_planned"]
        sys.stdout.buffer.write(wire)
        return 0 if complete else 4
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as exc:
        print(f"filesystem test plan refused: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
