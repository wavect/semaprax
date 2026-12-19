"""One checked declaration, with syntactic result-use warnings only."""

import argparse
import json
from pathlib import Path
import sys
import tempfile

from common import CheckedFailure, compiler_argv, run_ok, sha256, strict_json

MAX_SOURCE = 1024 * 1024


def require(ok, reason):
    if not ok:
        raise CheckedFailure(reason, "contract focus refused")


def select(rows, identity):
    matches = [row for row in rows if row["id"] == identity]
    require(len(matches) == 1, "missing_or_ambiguous")
    row = matches[0]
    require(row["persistent"] is True and row["kind"] == "function", "unsupported_subject")
    return row


def is_result(expr, result):
    return expr.get("kind") == "place" and expr["place"] == {"root": result, "projections": []}


def mentions(expr, result):
    if isinstance(expr, list):
        return any(mentions(child, result) for child in expr)
    if isinstance(expr, dict):
        return is_result(expr, result) or any(mentions(child, result) for child in expr.values())
    return False


def focus(doc, graph, identity, digest, budget):
    require(
        doc["schema"] == "semaprax.doc.v1"
        and graph["schema"] == "semaprax.graph.v10"
        and doc["revision"] == graph["revision"],
        "projection_drift",
    )
    docs = select(doc["declarations"], identity)
    node = select(graph["nodes"], identity)
    result = node["result_id"]
    require(
        result
        and result == node["result"]["id"]
        and all(param["type_id"] in ("bool", "i64") for param in [*node["params"], node["result"]]),
        "unsupported_subject",
    )
    facts = {f["label"]: f["values"] for f in docs["facts"]}
    guards = facts.get("Requires", [])
    exits = facts.get("Ensures", [])
    require(
        len(guards) == len(node["requires_graph"]) and len(exits) == len(node["ensures_graph"]),
        "projection_drift",
    )
    uses = []
    warnings = []
    for i, expr in enumerate(node["ensures_graph"]):
        if mentions(expr, result):
            uses.append(i)
        if (
            expr.get("kind") == "binary"
            and expr["op"] in ("==", "<=", ">=")
            and all(is_result(expr[k], result) for k in ("left", "right"))
        ):
            warnings.append({"index": i, "warning": "reflexive_result_comparison"})
    status = (
        "no_postcondition" if not exits else "mentions_result" if uses else "result_independent"
    )
    data = dict(
        schema="semaprax.contract-focus.v1",
        source_sha256=digest,
        id=identity,
        inputs=[[p["name"], p["type_id"]] for p in node["params"]],
        returns=node["return_type_id"],
        effects=node["effects"],
        requires=guards,
        ensures=exits,
        result_use=status,
        result_indices=uses,
        warnings=warnings,
        assessment="syntax_only",
        proof_checked=False,
        executed=False,
    )
    payload = (json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n").encode()
    require(len(payload) <= budget, "budget_exceeded")
    return payload


def read_source(path, expected):
    require(path.is_file(), "invalid_source")
    with path.open("rb") as source:
        data = source.read(MAX_SOURCE + 1)
    require(len(data) <= MAX_SOURCE, "source_too_large")
    require(sha256(data) == expected, "stale_source")
    return data


def review(compiler, path, expected, identity, budget):
    require(256 <= budget <= 65536, "invalid_budget")
    source = read_source(path, expected)
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        pinned = root / "subject.spx"
        pinned.write_bytes(source)
        doc = run_ok([*compiler, "doc", str(pinned), "--json"], root, timeout=15)
        graph = run_ok([*compiler, "graph", str(pinned)], root, timeout=15)
        output = focus(
            strict_json(doc, "doc"), strict_json(graph, "graph"), identity, expected, budget
        )
        read_source(pinned, expected)
    read_source(path, expected)
    return output, doc, graph


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument("source", type=Path)
    parser.add_argument("--id", required=True)
    parser.add_argument("--expected-sha256", required=True)
    parser.add_argument("--max-bytes", type=int, default=4096)
    args = parser.parse_args()
    try:
        output, _, _ = review(
            compiler_argv(args.semaprax), args.source, args.expected_sha256, args.id, args.max_bytes
        )
    except (CheckedFailure, OSError, KeyError, ValueError, TypeError, RecursionError) as error:
        parser.exit(1, f"{error}\n")
    sys.stdout.buffer.write(output)


if __name__ == "__main__":
    main()
