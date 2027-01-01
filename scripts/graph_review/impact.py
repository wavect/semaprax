"""Read-only paired checked-call impact and explicit test-root handoff."""

import argparse
from collections import deque
import json
from pathlib import Path
import subprocess
import sys

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import policy  # noqa: E402
import review  # noqa: E402

MAX_ROOTS = 4096
MAX_INVENTORY = 1 << 20


def roots_from_bytes(data):
    if len(data) > MAX_INVENTORY:
        raise ValueError("root inventory exceeds limit")
    roots = review.decode(data, MAX_INVENTORY)
    if (
        type(roots) is not list
        or len(roots) > MAX_ROOTS
        or any(
            type(x) is not str or not x or len(x.encode("utf-8")) > 4096 for x in roots
        )
        or len(set(roots)) != len(roots)
    ):
        raise ValueError("expected unique nonempty root IDs")
    return sorted(roots)


def checked(data, source, binary, *, allow_bitwise=False):
    if len(data) > review.MAX_GRAPH:
        raise ValueError("graph exceeds limit")
    # Module policy checks every callable, including disconnected declarations.
    snapshot, graph, nodes = policy.module_inventory(
        data, source, binary, None, "any", first_root=True, allow_bitwise=allow_bitwise
    )
    if not snapshot["complete"]:
        raise ValueError("unsupported callable forms")
    # Any other declaration change is uncertainty; never infer type/global impact.
    others = [n for n in graph["nodes"] if n.get("kind") != "function"]
    others.sort(key=review.encode)
    metadata = {k: v for k, v in graph.items() if k not in ("revision", "nodes")}
    return snapshot, nodes, review.digest(review.encode([metadata, others]))


def reverse_closure(snapshot, seeds):
    rows = snapshot["functions"]
    reverse = {key: [] for key in rows}
    for key, row in rows.items():
        for target in row["calls"]:
            if target in rows:
                reverse[target].append(key)
    for callers in reverse.values():
        callers.sort()
    result = {}
    queue = deque()
    for key in sorted(set(seeds) & rows.keys()):
        result[key] = dict(seed=key, distance=0, next=None)
        queue.append(key)
    while queue:
        target = queue.popleft()
        for caller in reverse[target]:
            if caller not in result:
                result[caller] = dict(
                    seed=result[target]["seed"],
                    distance=result[target]["distance"] + 1,
                    next=target,
                )
                queue.append(caller)
    return dict(sorted(result.items()))


def compare(old_data, old_source, new_data, new_source, binary, root_bytes):
    roots = roots_from_bytes(root_bytes)
    old, old_nodes, old_other = checked(old_data, old_source, binary)
    new, new_nodes, new_other = checked(new_data, new_source, binary)
    all_ids = old_nodes.keys() | new_nodes.keys()
    if any(key not in all_ids for key in roots):
        raise ValueError("unknown root ID")
    changes = []
    for key in sorted(all_ids):
        if key not in old_nodes:
            kind = "added"
        elif key not in new_nodes:
            kind = "removed"
        elif review.encode(old_nodes[key]) != review.encode(new_nodes[key]):
            kind = "changed"
        else:
            continue
        changes.append(dict(id=key, kind=kind))
    seeds = [row["id"] for row in changes]
    old_closure = reverse_closure(old, seeds)
    new_closure = reverse_closure(new, seeds)
    uncertainty = old_other != new_other
    rows = [
        dict(
            id=key,
            selected=uncertainty or key in old_closure or key in new_closure,
            old=old_closure.get(key),
            new=new_closure.get(key),
        )
        for key in roots
    ]
    selected = sum(row["selected"] for row in rows)
    document = dict(
        schema="semaprax.checked-call-impact.v1",
        authority="none",
        compiler=binary,
        inventory=review.digest(root_bytes),
        inventory_empty=not roots,
        before={k: old[k] for k in ("source", "graph", "revision")},
        after={k: new[k] for k in ("source", "graph", "revision")},
        noncall_change=uncertainty,
        changes=changes,
        old=old_closure,
        new=new_closure,
        roots=rows,
        total=len(rows),
        selected=selected,
        unselected=len(rows) - selected,
    )
    wire = review.encode(document)
    if len(wire) > review.MAX_REPORT:
        raise ValueError("impact report exceeds limit")
    return wire


def generate(compiler, before, after, inventory):
    paths = [before, after, inventory]
    limits = [review.MAX_SOURCE, review.MAX_SOURCE, MAX_INVENTORY]
    inputs = [
        review.read(path, limit) for path, limit in zip(paths, limits, strict=True)
    ]
    first, binary = review.compile_snapshot(compiler, inputs[0])
    second, binary2 = review.compile_snapshot(compiler, inputs[1])
    if binary != binary2:
        raise ValueError("compiler changed between snapshots")
    wire = compare(first, inputs[0], second, inputs[1], binary, inputs[2])
    if any(
        review.read(path, limit) != data
        for path, limit, data in zip(paths, limits, inputs, strict=True)
    ):
        raise ValueError("input changed during impact computation")
    # Recheck executable bytes after all snapshots, without executing it.
    import hashlib

    with compiler.open("rb") as stream:
        last = "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()
    if last != binary:
        raise ValueError("compiler changed during impact computation")
    return wire


def packed_brief(full, budget):
    """Selected rows imply selected=True. Snapshot and edge fields are positional."""
    return brief(full, budget, packed=True)


def _pack_header(summary):
    def snapshot(row):
        return [row[key] for key in ("source", "graph", "revision")]

    return [
        "semaprax.checked-call-impact-packed.v1",
        summary["authority"],
        summary["receipt"],
        snapshot(summary["before"]),
        snapshot(summary["after"]),
        summary["compiler"],
        summary["inventory"],
        summary["inventory_empty"],
        summary["noncall_change"],
        summary["total"],
        summary["selected"],
        summary["unselected"],
        summary["omitted"],
        summary["roots"],
    ]


def _pack_root(row, previous):
    # A bare ID repeats the preceding selected row's exact witness pair.
    # Each nonempty prefix starts with both witnesses, even if both are null.
    if previous is not None and all(row[k] == previous[k] for k in ("old", "new")):
        return row["id"]

    def witness(item):
        return (
            None
            if item is None
            else [item[key] for key in ("seed", "distance", "next")]
        )

    return [row["id"], witness(row["old"]), witness(row["new"])]


def brief(full, budget, *, packed=False):
    if type(budget) is not int or not 1 <= budget <= review.MAX_REPORT:
        raise ValueError("invalid byte budget")
    doc = json.loads(full)
    selected = [row for row in doc["roots"] if row["selected"]]
    summary = dict(
        schema="semaprax.checked-call-impact-brief.v1",
        authority="none",
        receipt=review.digest(full),
        before=doc["before"],
        after=doc["after"],
        compiler=doc["compiler"],
        inventory=doc["inventory"],
        inventory_empty=doc["inventory_empty"],
        noncall_change=doc["noncall_change"],
        total=doc["total"],
        selected=doc["selected"],
        unselected=doc["unselected"],
        omitted=len(selected),
        roots=[],
    )

    def render():
        return review.encode(_pack_header(summary) if packed else summary)

    size = len(render())
    if size > budget:
        raise ValueError("budget cannot hold impact header")
    previous = None
    for row in selected:
        item = _pack_root(row, previous) if packed else row
        omitted = summary["omitted"]
        growth = (
            len(review.encode(item))
            - 1
            + int(bool(summary["roots"]))
            + len(str(omitted - 1))
            - len(str(omitted))
        )
        if size + growth > budget:
            break
        size += growth
        summary["roots"].append(item)
        summary["omitted"] -= 1
        previous = row
    return render()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--before", required=True, type=Path)
    parser.add_argument("--after", required=True, type=Path)
    parser.add_argument("--roots", required=True, type=Path)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--max-bytes", type=int)
    parser.add_argument("--packed", action="store_true")
    args = parser.parse_args()
    try:
        if args.packed and args.max_bytes is None:
            raise ValueError("--packed requires --max-bytes")
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire = generate(args.compiler, args.before, args.after, args.roots)
        if prior is not None and prior != wire:
            raise ValueError("stale or different impact receipt")
        if args.max_bytes is not None:
            wire = (packed_brief if args.packed else brief)(wire, args.max_bytes)
        sys.stdout.buffer.write(wire)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"impact refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
