"""Check one reachable contract policy and optionally compare two live snapshots."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review  # noqa: E402

POLICIES = ("any", "ensures", "nonliteral-ensures")


def reason(row, rule):
    if rule not in POLICIES:
        raise ValueError("unknown contract policy")
    if row["requires"] + row["ensures"] == 0:
        return "missing-contract"
    if rule != "any" and not row["ensures"]:
        return "missing-ensures"
    if rule == "nonliteral-ensures" and not any(
        c["phase"] == "ensures" and c["finding"] == "unexamined" for c in row["clauses"]
    ):
        return "literal-only-ensures"
    return None


def snapshot(data, source, binary, root, rule):
    report = review.review(data, source, binary, root)
    functions = {
        node["id"]: node
        for node in json.loads(data)["nodes"]
        if node["kind"] == "function"
    }
    rows = {}
    for row in report["functions"]:
        node = functions[row["id"]]
        if node.get("persistent") is not True:
            raise ValueError("policy needs stable IDs on every reachable declaration")
        # Hash checked trees in phase and clause order. The checked identities
        # are part of this comparison. A digest change implies no logical order.
        clauses = [node["requires_graph"], node["ensures_graph"]]
        rows[row["id"]] = dict(
            path=row["path"],
            effects=row["effects"],
            calls=row["calls"],
            builtins=row.get("builtins", []),
            requires=row["requires"],
            ensures=row["ensures"],
            clause_digest=review.digest(review.encode(clauses)),
            literals=[
                [c["phase"], c["index"], c["finding"]]
                for c in row["clauses"]
                if c["finding"] != "unexamined"
            ],
            violation=reason(row, rule),
        )
    failed = sorted(key for key, row in rows.items() if row["violation"])
    return dict(
        source=report["source"],
        graph=report["graph"],
        revision=report["revision"],
        review=review.digest(review.encode(report)),
        functions=rows,
        violations=failed,
        reachable=len(rows),
        covered=len(rows) - len(failed),
    )


def compare(before, after):
    left, right = before["functions"], after["functions"]
    changed = {}
    for key in sorted(left.keys() & right.keys()):
        old, new = left[key], right[key]
        fields = [
            k
            for k in (
                "path",
                "calls",
                "requires",
                "ensures",
                "clause_digest",
                "effects",
                "violation",
            )
            if old[k] != new[k]
        ]
        if fields:
            changed[key] = dict(
                fields=fields,
                added_effects=sorted(set(new["effects"]) - set(old["effects"])),
            )
    return dict(
        added=sorted(right.keys() - left.keys()),
        removed=sorted(left.keys() - right.keys()),
        changed=changed,
        newly_uncovered=sorted(set(after["violations"]) - set(before["violations"])),
        newly_covered=sorted(
            set(before["violations"]) & right.keys() - set(after["violations"])
        ),
    )


def generate(compiler, path, root, rule, before=None):
    if rule not in POLICIES:
        raise ValueError("unknown contract policy")
    paths = [path] if before is None else [before, path]
    sources = [review.read(p, review.MAX_SOURCE) for p in paths]
    snapshots = []
    selected = None
    for source in sources:
        data, binary = review.compile_snapshot(compiler, source)
        if selected is not None and selected != binary:
            raise ValueError("compiler changed between snapshots")
        selected = binary
        snapshots.append(snapshot(data, source, binary, root, rule))
    current = snapshots[-1]
    result = dict(
        schema="semaprax.contract-coverage.v1",
        authority="none",
        compiler=selected,
        root=root,
        policy=rule,
        current=current,
    )
    if before is not None:
        result.update(before=snapshots[0], changes=compare(*snapshots))
    wire = review.encode(result)
    if len(wire) > review.MAX_REPORT:
        raise ValueError("coverage exceeds limit")
    if any(
        review.read(p, review.MAX_SOURCE) != s
        for p, s in zip(paths, sources, strict=True)
    ):
        raise ValueError("source changed during coverage check")
    return wire, 3 if current["violations"] else 0


def brief(full, budget):
    """Render a bounded prefix only after full, fresh coverage and replay."""
    if type(budget) is not int or not 1 <= budget <= review.MAX_REPORT:
        raise ValueError("invalid byte budget")
    doc = json.loads(full)
    current = doc["current"]
    failed = current["violations"]
    summary = dict(
        schema="semaprax.contract-coverage-brief.v1",
        authority="none",
        receipt=review.digest(full),
        root=doc["root"],
        policy=doc["policy"],
        covered=current["covered"],
        reachable=current["reachable"],
        violations=len(failed),
        omitted=len(failed),
        findings=[],
    )
    if "changes" in doc:
        summary["newly_uncovered"] = len(doc["changes"]["newly_uncovered"])
    size = len(review.encode(summary))
    if size > budget:
        raise ValueError("budget cannot hold coverage header")
    # Account for the LF, commas and the omitted counter changing digit width.
    for key in failed:
        row = current["functions"][key]
        item = [row["path"], row["violation"]]
        omitted = summary["omitted"]
        size += (
            len(review.encode(item))
            - 1
            + int(bool(summary["findings"]))
            + len(str(omitted - 1))
            - len(str(omitted))
        )
        if size > budget:
            break
        summary["findings"].append(item)
        summary["omitted"] -= 1
    return review.encode(summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("source", type=Path)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--root", required=True)
    parser.add_argument("--require", choices=POLICIES, required=True)
    parser.add_argument("--before", type=Path)
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--max-bytes", type=int)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire, status = generate(
            args.compiler, args.source, args.root, args.require, args.before
        )
        if prior is not None and prior != wire:
            raise ValueError("stale or different coverage receipt")
        if args.max_bytes is not None:
            wire = brief(wire, args.max_bytes)
        sys.stdout.buffer.write(wire)
        return status
    except (ValueError, OSError, subprocess.TimeoutExpired, RecursionError) as error:
        print(f"coverage refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
