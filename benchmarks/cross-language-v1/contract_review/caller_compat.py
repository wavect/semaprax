"""Directional contract review for an explicit, source-bound scalar surface."""

import argparse
from pathlib import Path
import sys

import checked_eval
import contract_delta
import graph_ir
import review
import smt_encode as smt
from z3_runner import Z3, file_sha256

LIMIT = 32
OBLIGATIONS = (
    "inputs.lost.rejected",
    "inputs.lost.fault",
    "results.newly_allowed.rejected",
    "results.newly_allowed.fault",
)


def signature(node):
    return [
        node["name"],
        [(p["name"], p["type_id"], p["ownership_mode"]) for p in node["params"]],
        node["return_type_id"],
    ]


def explicit(graph, key):
    matches = [n for n in graph["nodes"] if n["id"] == key]
    if len(matches) > 1:
        raise review.InputError("ambiguous surface identity")
    if not matches:
        return None
    node = matches[0]
    if node.get("kind") != "function" or node.get("persistent") is not True:
        raise graph_ir.Unsupported("expected_persistent_function")
    return node


def viable(old, new, solver):
    """Exclude wholly empty result relations, without claiming totality."""
    decls = []
    env = {f"p{i}": smt.leaves(f"p{i}", ty, decls) for i, (_, ty) in enumerate(old.params)}
    env["r"] = smt.leaves("r", old.ret, decls)
    enc = smt.Encoder()
    clauses = [old.requires, new.requires, new.ensures, old.ensures]
    script = smt.script(decls, [smt.accepted(enc.clauses(c, env)) for c in clauses])
    answer = solver.solve(script, decls)
    if answer["status"] == "unsat":
        return "empty_result_intersection"
    if answer["status"] != "sat":
        return "inconclusive"
    model = answer["model"]
    env = {f"p{i}": smt.rebuild(f"p{i}", ty, model) for i, (_, ty) in enumerate(old.params)}
    env["r"] = smt.rebuild("r", old.ret, model)
    if any(checked_eval.run_clauses(c, env)["outcome"] != "accepted" for c in clauses):
        return "replay_mismatch"
    return "nonempty"


def classify(old_graph, new_graph, key, solver):
    before = explicit(old_graph, key)
    if before is None:
        raise review.InputError("selected ID missing from baseline")
    after = explicit(new_graph, key)
    if after is None:
        return dict(status="breaking", reason="removed")
    if signature(before) != signature(after):
        return dict(status="breaking", reason="signature_changed")
    old, new = (graph_ir.load_function(g, key) for g in (old_graph, new_graph))
    if old.ret is None or any(
        isinstance(t, graph_ir.Record) for t in [old.ret, *[t for _, t in old.params]]
    ):
        raise graph_ir.Unsupported("scalar_only")
    delta = contract_delta.analyze(old, new, solver)
    if "queries" not in delta:
        return dict(status="unsupported", reason=delta.get("reason", "translation"))
    domains = {k: v["domain"] for k, v in delta["domains"].items()}
    checks = {
        row["query"]: row["outcome"] for row in delta["queries"] if row["query"] in OBLIGATIONS
    }
    failures = [q for q in OBLIGATIONS if checks[q] == "witness"]
    entry = dict(domains=domains, checks=checks)
    if failures:
        return dict(entry, status="breaking", replayed=failures)
    if domains["old"] == "empty":
        return dict(entry, status="vacuous", reason="empty_old_domain")
    if any(x != "nonempty" for x in domains.values()) or any(
        checks[q] != "established_none"
        and not (
            q.startswith("results.")
            and not old.ensures
            and not new.ensures
            and checks[q] == "not_applicable"
        )
        for q in OBLIGATIONS
    ):
        return dict(entry, status="inconclusive")
    feasibility = viable(old, new, solver)
    if feasibility == "empty_result_intersection":
        return dict(entry, status="vacuous", reason=feasibility)
    if feasibility != "nonempty":
        return dict(entry, status="inconclusive", reason=feasibility)
    return dict(entry, status="refines", result_intersection=feasibility)


def surface(old, new, ids, solver):
    if not 1 <= len(ids) <= LIMIT or len(set(ids)) != len(ids) or not all(ids):
        raise review.InputError("expected 1..32 distinct nonempty baseline IDs")
    rows = []
    for key in sorted(ids):
        try:
            row = classify(old, new, key, solver)
        except graph_ir.Unsupported as exc:
            row = dict(status="unsupported", reason=exc.reason)
        rows.append(dict(id=key, **row))
    statuses = {r["status"] for r in rows}
    return dict(
        status="breaking"
        if "breaking" in statuses
        else "refines"
        if statuses == {"refines"}
        else "unresolved",
        functions=rows,
    )


def compare(paths, pins, ids, compiler, z3):
    def checked():
        sources = [review.read_bytes(p) for p in paths]
        if [review.sha(s) for s in sources] != pins:
            raise review.InputError("source pin mismatch")
        return sources

    sources = checked()
    solver = Z3(z3, timeout_ms=2000)
    tools = dict(
        compiler=file_sha256(compiler),
        solver={k: v for k, v in solver.identity().items() if k != "path"},
        analyzer=review.analyzer_digest(),
        reviewer=file_sha256(__file__),
        timeout_ms=solver.timeout_ms,
    )
    wires = [review.compile_graph(compiler, data, "surface.spx") for data in sources]
    graphs = [graph_ir.load_graph_bytes(g) for g in wires]
    result = surface(*graphs, ids, solver)
    checked()
    if tools["compiler"] != file_sha256(compiler) or tools["solver"]["sha256"] != file_sha256(z3):
        raise review.InputError("tool drift")
    return dict(
        schema="semaprax.caller-compat.v1",
        authority="none",
        approval="not_granted",
        scope="selected_scalar_contracts_only",
        source_sha256=pins,
        graph_sha256=[review.sha(w) for w in wires],
        tools=tools,
        **result,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--old", type=Path, required=True)
    parser.add_argument("--new", type=Path, required=True)
    for name in ("old-sha256", "new-sha256", "semaprax", "z3"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--id", action="append", required=True)
    a = parser.parse_args()
    try:
        doc = compare([a.old, a.new], [a.old_sha256, a.new_sha256], a.id, a.semaprax, a.z3)
    except (review.InputError, graph_ir.Malformed, ValueError, OSError, RecursionError) as exc:
        parser.exit(2, f"{exc}\n")
    sys.stdout.buffer.write(review.canonical(doc))
    return {"refines": 0, "breaking": 1, "unresolved": 2}[doc["status"]]


if __name__ == "__main__":
    sys.exit(main())
