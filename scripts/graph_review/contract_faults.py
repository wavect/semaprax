"""Refute known wrong bodies against preserved scalar contracts."""

import call_inventory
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


def refutation(functions):
    for row in functions:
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


def trial(compiler, source, graph, binary, item, protected, check, tools, locations):
    target = item["target"]
    candidate = fault_manifest.edit(source, item, locations)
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
        instances = fault_manifest.validate(graph, altered, target)
    except ValueError as error:
        return dict(output, status="invalid", reason=str(error))
    proof = check(compiler, candidate, raw, binary, tools)
    output.update(
        proof=review.digest(review.encode(proof)), static_status=proof["status"]
    )
    if proof["engine"] != "calls":
        return dict(output, status="inconclusive", reason="incomplete_analysis")

    def classify(identity, status, functions):
        if status == "incomplete":
            return dict(status="inconclusive", reason="incomplete_analysis")
        if status == "refuted":
            failure = refutation(functions)
            if failure is not None:
                return dict(status="rejected", **failure)
            return dict(status="inconclusive", reason="no_replayed_clause")
        require(status == "proved", "unknown candidate status")
        result = fault_difference.compare(
            compiler, source, candidate, graph, altered, identity, binary
        )
        if result["status"] == "different":
            return dict(status="survived", difference=result)
        return result

    if not instances:
        return dict(output, **classify(target, proof["status"], proof["functions"]))
    # One specialization can fail while another proves. Never credit a
    # sibling for a failure in a caller or another instantiation.
    nodes = contract_exercise.inventory(altered)
    rows = {row["id"]: row for row in proof["functions"]}
    require(
        set(rows) == set(nodes) and len(rows) == len(proof["functions"]),
        "fault instance inventory drift",
    )
    cases = []
    for key in instances:
        root = rows[key]
        item_result = classify(key, root["status"], [root])
        types = [call_inventory.scalar(t) for t in nodes[key]["type_arguments"]]
        cases.append(dict(id=key, type_arguments=types, **item_result))
    kinds = {case["status"] for case in cases}
    status = cases[0]["status"] if len(kinds) == 1 else "mixed"
    if status == "equivalent" and proof["status"] != "proved":
        status = "inconclusive"
    return dict(output, status=status, instances=cases)


def analyze(compiler, source, raw, binary, baseline, manifest, strict, check, tools):
    require(
        baseline["status"] == "proved"
        and baseline["engine"] == "calls"
        and not baseline.get("variants"),
        "expected proved scalar calls baseline",
    )
    document = fault_manifest.parse(manifest)
    graph = review.decode(raw)
    nodes = contract_exercise.inventory(graph)
    required = {row["id"] for row in baseline["functions"]}
    require(required == set(nodes) and required, "wrong baseline inventory")
    locations = fault_manifest.spans(compiler, source, graph, document)
    protected = predicate_dependencies(nodes)
    protected.update(
        nodes[k]["template"] for k in tuple(protected) if "template" in nodes[k]
    )
    rows = []
    covered = set()
    passed = True
    for item in document["faults"]:
        row = trial(
            compiler, source, graph, binary, item, protected, check, tools, locations
        )
        rows.append(row)
        control = "equivalent" in item
        row["matched"] = row["status"] == ("equivalent" if control else "rejected")
        if not row["matched"]:
            passed = False
        if not control:
            if "instances" in row:
                covered.update(
                    case["id"]
                    for case in row["instances"]
                    if case["status"] == "rejected"
                )
            elif row["matched"]:
                covered.add(item["target"])
    uncovered = sorted(required - covered)
    return dict(
        manifest=review.digest(manifest),
        strict=strict,
        uncovered=uncovered,
        status="passed" if passed and not (strict and uncovered) else "incomplete",
        trials=rows,
    )


def summary(report):
    trials = []
    for row in report["trials"]:
        compact = {
            k: row[k]
            for k in ("name", "target", "matched", "status", "reason")
            if k in row
        }
        if "instances" in row:
            compact["instances"] = [
                {key: case[key] for key in ("id", "type_arguments", "status")}
                for case in row["instances"]
            ]
        trials.append(compact)
    return dict(report, trials=trials)
