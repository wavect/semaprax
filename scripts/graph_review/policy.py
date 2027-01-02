"""Check one reachable contract policy and optionally compare two live snapshots."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

if "bundle_loader" not in sys.modules:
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
    _, functions, report = review.checked_module(data, source, binary, root)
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


def literal_body(node):
    """Report only a statement-free literal body, never infer intent."""
    body = node.get("body")
    if type(body) is not dict or type(body.get("kind")) is not str:
        raise ValueError("invalid function body")
    if body["kind"] != "block":
        return {"finding": "unexamined"}
    statements = body.get("statements")
    tail = body.get("tail")
    if type(statements) is not list or (tail is not None and type(tail) is not dict):
        raise ValueError("invalid checked block")
    if statements or tail is None or tail.get("kind") not in ("int", "bool"):
        return {"finding": "unexamined"}
    kind = tail["kind"]
    if (
        type(tail.get("id")) is not str
        or not tail["id"]
        or tail.get("ownership_mode") != "value"
    ):
        raise ValueError("invalid literal identity")
    value = tail.get("value")
    if kind == "bool":
        if tail.get("type_id") != "bool" or type(value) is not bool:
            raise ValueError("invalid boolean literal")
    else:
        if tail.get("type_id") != "i64" or type(value) is not str:
            raise ValueError("invalid integer literal")
        import re

        if (
            not re.fullmatch(r"(?:0|[1-9][0-9]*|-[1-9][0-9]*)", value)
            or not -(2**63) <= int(value) < 2**63
        ):
            raise ValueError("invalid integer value")
    return {
        "finding": "literal-body",
        "id": tail["id"],
        "type_id": tail["type_id"],
        "value": value,
    }


def snapshot_module(data, source, binary, root, rule):
    """Inspect every ordinary declaration; flag unsupported callable shapes."""
    return module_inventory(data, source, binary, root, rule)[0]


def module_inventory(
    data, source, binary, root, rule, *, first_root=False, allow_bitwise=False
):
    if rule not in POLICIES:
        raise ValueError("unknown contract policy")
    graph, nodes, report = review.checked_module(
        data, source, binary, root, first_root=first_root, allow_bitwise=allow_bitwise
    )
    reachable = {row["id"]: row for row in report["functions"]}
    unsupported = {}
    for node in graph["nodes"]:
        kind = node.get("kind")
        if kind in ("function_template", "function_instance"):
            unsupported[kind] = unsupported.get(kind, 0) + 1
    vector = graph["schema"] == "semaprax.graph.v81"
    calls_by_id = {}
    edges = {}
    for identity, node in nodes.items():
        if node.get("persistent") is not True:
            raise ValueError("module policy requires persistent declaration identities")
        calls = (
            reachable[identity]["calls"]
            if identity in reachable
            else review.names(node, "calls")
        )
        calls_by_id[identity] = calls
        edges[identity] = []
        for target in calls:
            if (vector and target in review.VECTOR_BUILTINS) or (
                allow_bitwise and target in review.BITWISE_BUILTINS
            ):
                continue
            if target not in nodes:
                raise ValueError("unsupported call target")
            edges[identity].append(target)
    # Iterative strongly connected components avoid recursion on disconnected cycles.
    reverse = {key: [] for key in nodes}
    for key, targets in edges.items():
        for target in targets:
            reverse[target].append(key)
    seen, order = set(), []
    for start in sorted(nodes):
        if start in seen:
            continue
        seen.add(start)
        stack = [(start, iter(edges[start]))]
        while stack:
            key, children = stack[-1]
            target = next(children, None)
            if target is None:
                order.append(key)
                stack.pop()
            elif target not in seen:
                seen.add(target)
                stack.append((target, iter(edges[target])))
    groups, assigned = [], set()
    for start in reversed(order):
        if start in assigned:
            continue
        assigned.add(start)
        members, stack = [], [start]
        while stack:
            key = stack.pop()
            members.append(key)
            for target in reverse[key]:
                if target not in assigned:
                    assigned.add(target)
                    stack.append(target)
        members.sort()
        groups.append(
            dict(
                id=members[0],
                members=members,
                cyclic=len(members) > 1 or members[0] in edges[members[0]],
            )
        )
    groups.sort(key=lambda group: group["id"])
    membership = {key: group for group in groups for key in group["members"]}
    rows = {}
    remaining = review.MAX_REPORT
    for identity in sorted(nodes):
        node = nodes[identity]
        prior = reachable.get(identity)
        clauses = prior["clauses"] if prior else review.review_clauses(node)
        divisors = (
            prior["divisors"]
            if prior
            else review.review_divisors(node, vector_profile=vector)
        )
        calls = calls_by_id[identity]
        row = dict(
            reachable=identity in reachable,
            component=membership[identity]["id"],
            cyclic=membership[identity]["cyclic"],
            path=reachable[identity]["path"] if identity in reachable else None,
            effects=prior["effects"] if prior else review.names(node, "effects"),
            calls=calls,
            builtins=[
                target
                for target in calls
                if (vector and target in review.VECTOR_BUILTINS)
                or (allow_bitwise and target in review.BITWISE_BUILTINS)
            ],
            requires=len(node["requires_graph"]),
            ensures=len(node["ensures_graph"]),
            clause_digest=review.digest(
                review.encode([node["requires_graph"], node["ensures_graph"]])
            ),
            body_digest=review.digest(review.encode(node["body"])),
            literal_body=literal_body(node),
            literals=[
                [c["phase"], c["index"], c["finding"]]
                for c in clauses
                if c["finding"] != "unexamined"
            ],
            divisor_sites=len(divisors),
        )
        row["violation"] = reason(
            {
                "requires": row["requires"],
                "ensures": row["ensures"],
                "clauses": clauses,
            },
            rule,
        )
        remaining -= len(review.encode(row))
        if remaining < 0:
            raise ValueError("module coverage exceeds limit")
        rows[identity] = row
    failed = sorted(key for key, row in rows.items() if row["violation"])
    snapshot = dict(
        source=report["source"],
        graph=report["graph"],
        revision=report["revision"],
        root=report["root"],
        functions=rows,
        violations=failed,
        total=len(rows),
        reachable=len(reachable),
        covered=len(rows) - len(failed),
        complete=not unsupported,
        unsupported_kinds=dict(sorted(unsupported.items())),
        components=groups,
    )
    return snapshot, graph, nodes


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
                "reachable",
                "body_digest",
                "literal_body",
                "component",
                "cyclic",
            )
            if k in old and k in new and old[k] != new[k]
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


def generate(compiler, path, root, rule, before=None, *, module=False):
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
        snapshots.append(
            (snapshot_module if module else snapshot)(data, source, binary, root, rule)
        )
    current = snapshots[-1]
    result = dict(
        schema="semaprax.module-contract-coverage.v1"
        if module
        else "semaprax.contract-coverage.v1",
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
    return wire, 3 if current["violations"] else 4 if module and not current[
        "complete"
    ] else 0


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
    if doc.get("schema") == "semaprax.module-contract-coverage.v1":
        summary.update(
            scope="module",
            total=current["total"],
            complete=current["complete"],
            unsupported_kinds=current["unsupported_kinds"],
        )
    if "changes" in doc:
        summary["newly_uncovered"] = len(doc["changes"]["newly_uncovered"])
    size = len(review.encode(summary))
    if size > budget:
        raise ValueError("budget cannot hold coverage header")
    # Account for the LF, commas and the omitted counter changing digit width.
    for key in failed:
        row = current["functions"][key]
        item = (
            [key, row["path"], row["violation"]]
            if doc.get("schema") == "semaprax.module-contract-coverage.v1"
            else [row["path"], row["violation"]]
        )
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
    parser.add_argument(
        "--module", action="store_true", help="inspect every ordinary function"
    )
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--max-bytes", type=int)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        wire, status = generate(
            args.compiler,
            args.source,
            args.root,
            args.require,
            args.before,
            module=args.module,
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
