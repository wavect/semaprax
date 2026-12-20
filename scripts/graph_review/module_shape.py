"""Summarize checked function structure, with optional stable-identity comparison."""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import policy
import regression
import review
from regression import require


def observe(item, component_size):
    local = sorted(set(item["calls"]) - set(item["builtins"]))
    recursion = "mutual" if component_size > 1 else "self" if item["cyclic"] else "none"
    return dict(
        reachable=item["reachable"],
        recursion=recursion,
        local_calls=local,
        builtins=item["builtins"],
        effects=item["effects"],
        literal_body=item["literal_body"]["finding"] == "literal-body",
        requires=item["requires"],
        ensures=item["ensures"],
        contract=item["violation"] or "nonliteral-ensures",
    )


def summarize(raw, data, compiler, root):
    require(len(raw) <= review.MAX_GRAPH, "graph exceeds limit")
    snap = policy.snapshot_module(raw, data, compiler, root, "nonliteral-ensures")
    require(snap["complete"], "unsupported callable forms")
    graph = json.loads(raw)
    other = {k: v for k, v in graph.items() if k not in ("revision", "nodes")}
    other["nodes"] = sorted(
        (n for n in graph["nodes"] if n["kind"] != "function"), key=review.encode
    )
    sizes = {group["id"]: len(group["members"]) for group in snap["components"]}
    rows = {
        key: observe(row, sizes[row["component"]])
        for key, row in snap["functions"].items()
    }
    counts = Counter()
    for r in rows.values():
        counts["reachable" if r["reachable"] else "disconnected"] += 1
        counts["effectful" if r["effects"] else "no-effects"] += 1
        counts["calls-local" if r["local_calls"] else "no-local-calls"] += 1
        counts[r["contract"]] += 1
        if r["recursion"] != "none":
            counts[r["recursion"] + "-recursive"] += 1
        if r["literal_body"]:
            counts["literal-body"] += 1
        if r["builtins"]:
            counts["calls-builtin"] += 1
    return dict(
        source=snap["source"],
        graph=snap["graph"],
        revision=snap["revision"],
        metadata=review.digest(review.encode(other)),
        total=len(rows),
        histogram=dict(sorted(counts.items())),
        functions=rows,
    )


def assemble(root, binary, tools, current, previous=None):
    rows = current["functions"]
    base = previous["functions"] if previous is not None else {}
    changes = []
    if previous is not None:
        for key in sorted(rows.keys() | base.keys()):
            if rows.get(key) != base.get(key):
                kind = (
                    "added"
                    if key not in base
                    else "removed"
                    if key not in rows
                    else "changed"
                )
                changes.append([key, kind])
    return dict(
        schema="semaprax.module-shape.v1",
        authority="none",
        root=root,
        compiler=binary,
        tools=tools,
        current=current,
        before=previous,
        metadata_changed=None
        if previous is None
        else current["metadata"] != previous["metadata"],
        changes=changes,
    )


def tools():
    return {
        p.name: regression.file_digest(p)
        for p in (
            Path(file).resolve()
            for file in (
                __file__,
                policy.__file__,
                review.__file__,
                regression.__file__,
                review.review_clauses.__code__.co_filename,
                review.review_divisors.__code__.co_filename,
            )
        )
    }


def generate(compiler, source, root, before=None):
    files = [source] if before is None else [source, before]
    data = [review.read(p, review.MAX_SOURCE) for p in files]
    pins = tools()
    binary = regression.file_digest(compiler)
    snapshots = []
    for value in data:
        raw, identity = review.compile_snapshot(compiler, value, binary)
        snapshots.append(summarize(raw, value, identity, root))
    result = assemble(root, binary, pins, *snapshots)
    require(
        binary == regression.file_digest(compiler)
        and pins == tools()
        and data == [review.read(p, review.MAX_SOURCE) for p in files],
        "input or tool drift",
    )
    return result


def brief(report, digest, budget):
    def totals(snap):
        return None if snap is None else {k: snap[k] for k in ("total", "histogram")}

    current, old = report["current"], report["before"]
    if old is None:
        details = [[k, current["functions"][k]] for k in sorted(current["functions"])]
    else:
        details = [
            [k, kind, old["functions"].get(k), current["functions"].get(k)]
            for k, kind in report["changes"]
        ]
    header = dict(
        schema="semaprax.module-shape-brief.v1",
        authority="none",
        full=digest,
        root=report["root"],
        current=totals(current),
        before=totals(old),
        metadata_changed=report["metadata_changed"],
        changes=dict(Counter(kind for _, kind in report["changes"])),
    )

    def encode(n):
        return review.encode(dict(**header, omitted=len(details) - n, rows=details[:n]))

    low, high = 0, len(details)
    require(len(encode(0)) <= budget, "summary exceeds budget")
    while low < high:
        n = (low + high + 1) // 2
        if len(encode(n)) <= budget:
            low = n
        else:
            high = n - 1
    return encode(low)


def render(doc, budget=None, prior=None):
    raw = review.encode(doc)
    require(len(raw) <= review.MAX_REPORT, "report limit")
    require(prior is None or raw == prior, "stale receipt")
    if budget is None:
        return raw
    require(type(budget) is int and 0 < budget <= review.MAX_REPORT, "invalid budget")
    return brief(doc, review.digest(raw), budget)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("source", "compiler", "scratch", "before", "verify"):
        parser.add_argument(
            "--" + name, type=Path, required=name not in ("before", "verify")
        )
    parser.add_argument("--root", required=True)
    parser.add_argument("--max-bytes", type=int)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report = generate(args.compiler, args.source, args.root, args.before)
        wire = render(report, args.max_bytes, prior)
        require(
            prior is None or prior == review.read(args.verify, review.MAX_REPORT),
            "receipt drift",
        )
        sys.stdout.buffer.write(wire)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Module shape refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
