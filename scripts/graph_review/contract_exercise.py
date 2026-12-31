"""Cross-check proved scalar bodies against independently bound interpreter runs."""

from pathlib import Path
import tempfile

import call_inventory
import call_terms
import exercise_inputs
import prove_calls
import regression
import review
from regression import require


def inventory(graph):
    return call_inventory.inventory(
        graph,
        scalar_matches=graph["schema"] == "semaprax.graph.v16",
        allow_bitwise=graph["schema"]
        in ("semaprax.graph.v10", "semaprax.graph.v15", "semaprax.graph.v16"),
    )[0]


def concrete_caller(compiler, data, binary, nodes, node):
    """Select a concrete generic instance with a single typed forwarding call."""
    name = node["name"]
    require(name.isascii() and name.isidentifier(), "unsupported generic spelling")
    types = [call_inventory.scalar(t) for t in node["type_arguments"]]
    result = node["return_type_id"]
    args = [f"spxArg{i}" for i in range(len(node["params"]))]
    params = ", ".join(
        f"{a}: {p['type_id']}" for a, p in zip(args, node["params"], strict=True)
    )
    suffix = review.digest(data + review.encode(node["id"]))[7:23]
    selector = "proof.exercise." + suffix
    addition = f'\n@id("{selector}") fn spxExercise{suffix}({params}) -> {result} {{ {name}<{", ".join(types)}>({", ".join(args)}) }}\n'
    wrapped = data + addition.encode()
    require(len(wrapped) <= review.MAX_SOURCE, "exercise wrapper exceeds source bound")
    raw, found = review.compile_snapshot(compiler, wrapped)
    graph = review.decode(raw)
    actual = inventory(graph)
    require(
        found == binary
        and selector not in nodes
        and set(actual) == set(nodes) | {selector}
        and all(review.encode(actual[k]) == review.encode(n) for k, n in nodes.items()),
        "exercise wrapper changed checked functions",
    )
    helper = actual[selector]
    body = helper["body"]
    call = body["tail"]
    require(
        body["kind"] == "block"
        and not body["statements"]
        and not helper["requires_graph"]
        and not helper["ensures_graph"]
        and call["kind"] == "call"
        and call["callee"] == node["id"]
        and len(call["args"]) == len(helper["params"]) == len(args)
        and all(
            arg["kind"] == "place"
            and arg["place"] == dict(root=p["id"], projections=[])
            for arg, p in zip(call["args"], helper["params"], strict=True)
        ),
        "wrong exercise instance",
    )
    return wrapped, graph["revision"], helper, addition


def skip_reason(row, supported):
    if row["status"] != "proved":
        for obligation in row.get("obligations", []):
            if obligation.get("reason") in ("empty domain", "solver unknown"):
                return obligation["reason"].replace(" ", "_")
        return "proof_" + row["status"]
    if not supported:
        return "unsupported_profile"
    return None


def exercise(compiler, data, raw, binary, proof, limit, strict):
    require(
        type(limit) is int and 1 <= limit <= 128 and type(strict) is bool,
        "invalid exercise options",
    )
    graph = review.decode(raw)
    supported = proof["engine"] == "calls" and not proof.get("variants")
    nodes = inventory(graph) if supported else {}
    functions = proof["functions"]
    if supported:
        require(
            set(nodes) == {r["id"] for r in functions} and len(nodes) == len(functions),
            "exercise inventory mismatch",
        )
    words = prove_calls.uses_bitwise(nodes)
    rows = []
    slots = limit
    pending = sum(row["status"] == "proved" for row in functions)
    mismatch = None
    with tempfile.TemporaryDirectory(prefix="contract-exercise-") as directory:
        work = Path(directory)
        for row in functions:
            key = row["id"]
            result = dict(id=key, status="skipped", cases=[])
            rows.append(result)
            reason = skip_reason(row, supported)
            if reason or mismatch or slots == 0:
                result["reason"] = reason or (
                    "prior_contradiction" if mismatch else "case_limit"
                )
                continue
            node = nodes[key]
            quota = min(16, (slots + pending - 1) // pending)
            pending -= 1
            terms = call_terms.lower(nodes, key, allow_bitwise=words)
            (domain,) = [
                o
                for o in row["obligations"]
                if o["phase"] == "domain" and o["status"] == "proved"
            ]
            selected = exercise_inputs.select(terms, quota, domain["args"])
            require(0 < len(selected) <= quota, "invalid exercise selection")
            source, revision, target = data, graph["revision"], node
            if "template" in node:
                source, revision, target, added = concrete_caller(
                    compiler, data, binary, nodes, node
                )
                result.update(wrapper_suffix=added, wrapper=review.digest(source))
            result.update(
                selector=target["id"],
                return_type=node["return_type_id"],
                parameters=[p["type_id"] for p in node["params"]],
                status="passed",
            )
            (work / "probe.spx").write_bytes(source)
            for case in selected:
                observed = regression.evaluate(
                    compiler, work, source, {"revision": revision}, target, case["args"]
                )
                slots -= 1
                outcome = observed["outcome"]
                record = dict(case, actual=outcome, interpreter=observed["interpreter"])
                result["cases"].append(record)
                if outcome["kind"] in ("fuel_exhausted", "call_depth_exceeded"):
                    result.update(status="partial", reason=outcome["kind"])
                    continue
                if (
                    outcome["kind"] != "returned"
                    or outcome["value"] != case["expected"]
                ):
                    result.update(status="contradicted", reason="runtime_disagreement")
                    mismatch = dict(id=key, selector=target["id"], **record)
                    if "wrapper_suffix" in result:
                        mismatch["wrapper_suffix"] = result["wrapper_suffix"]
                    break
    passed = sum(row["status"] == "passed" for row in rows)
    status = (
        "contradicted"
        if mismatch
        else "passed"
        if rows and passed == len(rows)
        else "partial"
    )
    return dict(
        engine="interpreter",
        status=status,
        static_status=proof["status"],
        strict=strict,
        limit=limit,
        executions=limit - slots,
        covered=passed,
        functions=rows,
        contradiction=mismatch,
    )


def verdict(report):
    if report["status"] == "contradicted" or report["static_status"] == "refuted":
        return "refuted"
    if report["strict"] and report["status"] != "passed":
        return "incomplete"
    return report["static_status"]


def summary(report):
    return dict(
        report,
        functions=[
            dict(
                id=row["id"],
                status=row["status"],
                count=len(row["cases"]),
                **({"reason": row["reason"]} if "reason" in row else {}),
            )
            for row in report["functions"]
        ],
    )
