"""Refute known wrong bodies against preserved scalar contracts."""

import contract_exercise
import fault_difference
import fault_manifest
import review
from regression import require


def predicate_dependencies(nodes):
    # A clause can change meaning without its own syntax changing. Protect
    # every helper body it calls, directly or through another function.
    pending = [
        node[k] for node in nodes.values() for k in ("requires_graph", "ensures_graph")
    ]
    protected = set()
    while pending:
        item = pending.pop()
        if isinstance(item, list):
            pending.extend(item)
        elif isinstance(item, dict):
            if item.get("kind") == "call":
                key = item["callee"]
                if key in nodes and key not in protected:
                    protected.add(key)
                    pending.append(nodes[key]["body"])
            pending.extend(item.values())
    return protected


def refutation(proof):
    for row in proof["functions"]:
        for obligation in row.get("obligations", []):
            if obligation["status"] != "refuted":
                continue
            replay = obligation.get("replay", {})
            failure = replay.get("failure", {})
            if (
                replay.get("mode") in ("interpreter_trace", "interpreter_wrapper")
                and replay.get("trace")
                and replay.get("clause")
                and failure.get("phase") in ("requires", "ensures")
            ):
                return dict(root=row["id"], obligation=obligation)
    return None


def trial(compiler, source, graph, binary, item, protected, check, tools):
    target = item["target"]
    candidate = fault_manifest.edit(source, item)
    output = dict(name=item["name"], target=target, source=review.digest(candidate))
    if "equivalent" in item:
        output["equivalent_reason"] = item["equivalent"]
    if target in protected:
        return dict(output, status="invalid", reason="contract_dependency")
    try:
        raw, _ = review.compile_snapshot(compiler, candidate, binary)
    except ValueError as error:
        if not str(error).startswith("graph refused input"):
            raise
        return dict(output, status="invalid", reason="compiler_refused")
    output["graph"] = review.digest(raw)
    altered = review.decode(raw)
    try:
        fault_manifest.validate(graph, altered, target)
    except ValueError as error:
        return dict(output, status="invalid", reason=str(error))
    proof = check(compiler, candidate, raw, binary, tools)
    output.update(
        proof=review.digest(review.encode(proof)), static_status=proof["status"]
    )
    if proof["engine"] != "calls" or proof["status"] == "incomplete":
        return dict(output, status="inconclusive", reason="incomplete_analysis")
    if proof["status"] == "refuted":
        failure = refutation(proof)
        if failure is not None:
            return dict(output, status="rejected", **failure)
        # Traps and arithmetic failures cannot count as contract rejections.
        return dict(output, status="inconclusive", reason="no_replayed_clause")
    require(proof["status"] == "proved", "unknown candidate status")
    result = fault_difference.compare(
        compiler, source, candidate, graph, altered, target
    )
    if result["status"] == "different":
        return dict(output, status="survived", difference=result)
    return dict(output, **result)


def analyze(compiler, source, raw, binary, baseline, manifest, strict, check, tools):
    require(
        baseline["status"] == "proved"
        and baseline["engine"] == "calls"
        and not baseline.get("variants"),
        "expected proved scalar calls baseline",
    )
    items = fault_manifest.parse(manifest)
    graph = review.decode(raw)
    nodes = contract_exercise.inventory(graph)
    required = {row["id"] for row in baseline["functions"]}
    require(required == set(nodes) and required, "wrong baseline inventory")
    protected = predicate_dependencies(nodes)
    rows = []
    covered = set()
    passed = True
    for item in items:
        row = trial(compiler, source, graph, binary, item, protected, check, tools)
        rows.append(row)
        control = "equivalent" in item
        row["matched"] = row["status"] == ("equivalent" if control else "rejected")
        if not row["matched"]:
            passed = False
        elif not control:
            covered.add(item["target"])
    uncovered = sorted(required - covered)
    return dict(
        manifest=review.digest(manifest),
        strict=strict,
        uncovered=uncovered,
        status="passed" if passed and not (strict and uncovered) else "incomplete",
        trials=rows,
    )
