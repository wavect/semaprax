"""Read-only contract review of two complete checked module snapshots."""

import argparse
from collections import OrderedDict
import json
import hashlib
from pathlib import Path
import subprocess
import sys

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import api_diff
import contract_order as order
import impact
import review
import strength

SCHEMA = "semaprax.module-contract-review.v1"
MAX_IDS = 256
# Each operation independently precharges at most 8M units. Reserve that
# much before starting one, so even the last attempted analysis stays bounded.
MAX_WORK = 32_000_000
EXIT = {"compatible": 0, "breaking": 3, "inconclusive": 4}


def tool_ids():
    tools = order.tool_ids()
    for path in (Path(__file__), Path(strength.__file__)):
        tools[path.name] = order.review_module_digest(path)
    return tools


def shape(sig):
    return (
        [(p["type_id"], p["ownership_mode"]) for p in sig["params"]],
        sig["return_type_id"],
        sig["return_ownership_mode"],
    )


class Budget:
    def __init__(self):
        self.used = 0

    def run(self, fn, *models):
        if self.used + max(strength.MAX_WORK, order.MAX_STEPS) > MAX_WORK:
            raise ValueError("module valuation budget")
        result = fn(*models)
        self.used += result["work_upper"]
        return result


def short_witness(witness, constants):
    """Preserve comparisons by moving distinct nonconstant integers as a group.

    A valuation of order predicates depends only on order and equality with
    literals and other slots. Keep booleans and literal anchors untouched.
    Never use this for absence of a possible result, which depends on gap sizes.
    """
    args = witness["args"]
    values = (
        args
        + witness.get("results", [])
        + ([witness["result"]] if "result" in witness else [])
    )
    points = sorted(set(x for x in values if type(x) is int))
    remap = {}
    for lo, hi in zip(constants, constants[1:]):
        gap = [n for n in points if lo < n < hi]
        start = max(lo + 1, min(0, hi - len(gap)))
        remap.update((n, start + i) for i, n in enumerate(gap))

    def move(n):
        return remap.get(n, n) if type(n) is int else n

    return {
        k: [move(n) for n in v] if type(v) is list else move(v)
        for k, v in witness.items()
    }


def anchors(*models):
    # Exclusive sentinels allow shortening even an endpoint when it
    # never occurs as a literal or folded constant in the predicates.
    return [
        order.LO - 1,
        *sorted(set().union(*(m.literals for m in models))),
        order.HI + 1,
    ]


def shorten_strength(result, model):
    constants = anchors(model)
    for name, witness in result["witnesses"].items():
        if name != "empty_result":
            result["witnesses"][name] = short_witness(witness, constants)
    for phase in result["clauses"].values():
        for clause in phase:
            if "witness" in clause:
                clause["witness"] = short_witness(clause["witness"], constants)


def assess(node, budget):
    if node is None:
        return None, None
    try:
        model = strength.Model(node)
    except ValueError as exc:
        return None, dict(status="unsupported", reason=str(exc))
    try:
        result = budget.run(strength.analyze, model)
        shorten_strength(result, model)
    except ValueError as exc:
        result = dict(status="unexamined", reason=str(exc))
    return model, result


def row(identity, old, new, unique, budget):
    delta = api_diff.observe(identity, old, new)
    before, after = [
        api_diff.signature(n) if n is not None else None for n in (old, new)
    ]
    kind = "added" if old is None else "removed" if new is None else "matched"
    added = delta["effects_added"] if delta else []
    removed = delta["effects_removed"] if delta else []
    breaks, pending = [], []
    left, first = assess(old, budget)
    right, last = assess(new, budget)
    comparison = None
    if kind == "removed":
        breaks.append("removed_function")
    elif kind == "matched":
        if before["name"] != after["name"]:
            breaks.append("renamed_function")
        if added:
            breaks.append("expanded_effects")
        if shape(before) != shape(after):
            breaks.append("changed_signature")
        elif left is not None and right is not None:
            try:
                comparison = budget.run(order.compare, left, right)
                for key, witness in comparison["witnesses"].items():
                    if key in (
                        "added_input",
                        "removed_input",
                        "added_result",
                        "removed_result",
                    ):
                        comparison["witnesses"][key] = short_witness(
                            witness, anchors(left, right)
                        )
            except ValueError as exc:
                comparison = dict(status="unexamined", reason=str(exc))
            if comparison["status"] == "inconclusive":
                pending.extend(comparison["problems"])
            elif comparison["status"] == "unexamined":
                pending.append("unexamined_comparison")
            else:
                breaks.extend(comparison["breaks"])
        else:
            pending.append("unsupported_comparison")
    for side, assessment in (("before", first), ("after", last)):
        if assessment and assessment["status"] != "feasible":
            pending.append(side + "_" + assessment["status"])
    if unique and last and last["status"] == "feasible" and last["ambiguous"]:
        breaks.append("multiple_results")
    status = verdict(breaks, pending)
    return dict(
        id=identity,
        kind=kind,
        status=status,
        breaks=breaks,
        incomplete=pending,
        before_signature=before,
        after_signature=after,
        effects_before=review.names(old, "effects") if old else [],
        effects_after=review.names(new, "effects") if new else [],
        effects_added=added,
        effects_removed=removed,
        clause_delta=delta["clauses"] if delta else None,
        strength_before=first,
        strength_after=last,
        comparison=comparison,
    )


def verdict(breaks, incomplete):
    return "breaking" if breaks else "inconclusive" if incomplete else "compatible"


class _RowCache:
    """Private to one tool-pinned session. Never import rows from receipts."""

    LIMIT = 1 << 20
    COUNT = 128

    def __init__(self):
        self.rows = OrderedDict()
        self.bytes = self.hits = 0

    def clone(self):
        """Copy transaction state; keys and serialized rows are immutable bytes."""
        clone = _RowCache()
        clone.rows = self.rows.copy()
        clone.bytes, clone.hits = self.bytes, self.hits
        return clone

    def evaluate(self, identity, old, new, unique, budget):
        if old is None or new is None:
            return row(identity, old, new, unique, budget)

        # Contract and signature assessment reads no implementation body.
        # Keep *every* other field, including expression and binder IDs.
        inputs = [{k: v for k, v in node.items() if k != "body"} for node in (old, new)]
        start = budget.used
        key = review.digest(
            review.encode(
                [
                    identity,
                    inputs,
                    unique,
                    start,
                    MAX_WORK,
                    strength.MAX_WORK,
                    order.MAX_STEPS,
                ]
            )
        ).encode("ascii")
        if key in self.rows:
            self.hits += 1
            self.rows.move_to_end(key)
            end, item = json.loads(self.rows[key])
            budget.used = end
            return item

        item = row(identity, old, new, unique, budget)
        if item["status"] == "compatible":
            wire = review.encode([budget.used, item])
            size = len(key) + len(wire)
            if size <= self.LIMIT:
                while len(self.rows) >= self.COUNT or self.bytes + size > self.LIMIT:
                    k, v = self.rows.popitem(last=False)
                    self.bytes -= len(k) + len(v)
                self.bytes += size
                self.rows[key] = wire
        return item


def compare(old, new, other_changed, unique, *, cache=None):
    evaluate = row if cache is None or other_changed else cache.evaluate
    ids = sorted(set(old) | set(new))
    order.require(0 < len(ids) <= MAX_IDS, "module function limit")
    budget = Budget()
    rows = []
    remaining = review.MAX_REPORT
    for identity in ids:
        item = evaluate(identity, old.get(identity), new.get(identity), unique, budget)
        remaining -= len(review.encode(item))
        order.require(remaining >= 0, "report limit")
        rows.append(item)
    incomplete = ["module_metadata_changed"] if other_changed else []
    status = verdict(
        any(r["breaks"] for r in rows), incomplete or any(r["incomplete"] for r in rows)
    )
    return dict(
        status=status,
        rows=rows,
        incomplete=incomplete,
        require_unique=unique,
        work_upper=budget.used,
        work_limit=MAX_WORK,
    )


def generate(compiler, before, after, unique=False):
    paths = (before, after)
    sources = [review.read(p, review.MAX_SOURCE) for p in paths]
    tools = tool_ids()
    sides = []
    inventories = []
    others = []
    binaries = []
    for source in sources:
        graph, binary = review.compile_snapshot(compiler, source)
        snapshot, nodes, extra = impact.checked(graph, source, binary)
        order.require(set(nodes) == set(snapshot["functions"]), "partial inventory")
        sides.append(
            dict(
                source=review.digest(source),
                graph=review.digest(graph),
                revision=snapshot["revision"],
                other=extra,
            )
        )
        inventories.append(nodes)
        binaries.append(binary)
        others.append(extra)
    order.require(binaries[0] == binaries[1], "compiler changed")
    result = compare(*inventories, others[0] != others[1], unique)
    with compiler.open("rb") as f:
        actual = "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()
    order.require(actual == binaries[0] and tool_ids() == tools, "tool drift")
    order.require(
        all(review.read(p, review.MAX_SOURCE) == s for p, s in zip(paths, sources)),
        "source drift",
    )
    result.update(
        schema=SCHEMA,
        authority="none",
        profile=order.PROFILE,
        compiler=actual,
        tools=tools,
        before=sides[0],
        after=sides[1],
    )
    return result


def packed_strength(a):
    if not a:
        return None
    if "reason" in a:
        return [a["status"], a["reason"]]
    return [
        a["status"],
        a["ambiguous"],
        {k: v for k, v in a["witnesses"].items() if k in ("empty_result", "ambiguous")},
        *[
            [[v["status"], v.get("witness")] for v in a["clauses"][phase]]
            for phase in ("requires", "ensures")
        ],
    ]


def packed(row):
    c = row["comparison"]
    old, new = row["before_signature"], row["after_signature"]
    return [
        row["id"],
        row["kind"],
        row["status"],
        row["breaks"],
        row["incomplete"],
        [old, new] if old != new else None,
        row["effects_added"],
        row["effects_removed"],
        [c["status"], c.get("reason"), c.get("witnesses", {})] if c else None,
        "="
        if row["strength_before"]
        and review.encode(row["strength_before"])
        == review.encode(row["strength_after"])
        else packed_strength(row["strength_before"]),
        packed_strength(row["strength_after"]),
    ]


def render(doc, compact, limit, prior=None):
    order.require(
        type(limit) is int and 0 < limit <= review.MAX_REPORT, "invalid byte limit"
    )
    full = review.encode(doc)
    order.require(len(full) <= review.MAX_REPORT, "report limit")
    order.require(prior is None or full == prior, "stale receipt")
    data = (
        review.encode(
            dict(
                schema="semaprax.compact-module-contract-review.v1",
                receipt=review.digest(full),
                status=doc["status"],
                require_unique=doc["require_unique"],
                incomplete=doc["incomplete"],
                rows=[packed(r) for r in doc["rows"]],
            )
        )
        if compact
        else full
    )
    order.require(len(data) <= limit, "response limit")
    return data


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after"):
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--require-unique", action="store_true")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        doc = generate(args.compiler, args.before, args.after, args.require_unique)
        wire = render(doc, args.compact, args.max_bytes, prior)
        sys.stdout.buffer.write(wire)
        return EXIT[doc["status"]]
    except (
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        OSError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"Contract review refused. {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
