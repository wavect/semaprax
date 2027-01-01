"""Cross-check proved scalar bodies against independently bound interpreter runs."""

from pathlib import Path
import tempfile
import subprocess

import call_inventory
import call_terms
import exercise_inputs
import exercise_sampling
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
        if row.get("reason") in ("empty_domain", "solver_unknown"):
            return row["reason"]
        for obligation in row.get("obligations", []):
            if obligation.get("reason") in ("empty domain", "solver unknown"):
                return obligation["reason"].replace(" ", "_")
        return "proof_" + row["status"]
    if not supported:
        return "unsupported_profile"
    return None


def exercise(
    compiler, data, raw, binary, proof, limit, strict, *, seed=None, table=None
):
    require(
        type(limit) is int and 1 <= limit <= 128 and type(strict) is bool,
        "invalid exercise options",
    )
    graph = review.decode(raw)
    engine = proof["engine"]
    functions = proof["functions"]
    profile = None
    records = engine == "record_contracts" and "scope" in proof
    variants = engine in ("variant_calls", "variant_recursion", "variant_induction")
    scalar = engine in ("calls", "induction") and not proof.get("variants")
    if records:
        import exercise_records
        import exercise_record_scalar
        import exercise_record_run
        import exercise_tuple
        import record_results

        nodes = {n["id"]: n for n in graph["nodes"]}
        roots = {
            n["id"]
            for n in graph["nodes"]
            if n["kind"] == "function"
            and not n["id"].startswith("quantifier:")
            and (n["requires_graph"] or n["ensures_graph"])
        }
        require(len(nodes) == len(graph["nodes"]), "duplicate record declaration")
    elif variants:
        import exercise_variants

        nodes, profile = exercise_variants.inventory(graph)
        roots = set(nodes)
    elif scalar:
        nodes = inventory(graph)
        roots = set(nodes)
    else:
        nodes = {}
    supported = records or variants or scalar
    if supported:
        require(
            roots == {r["id"] for r in functions} and len(roots) == len(functions),
            "exercise inventory mismatch",
        )
    words = scalar and prove_calls.uses_bitwise(nodes)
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
            sampling = {}
            if seed is not None:
                sampling["draws"] = exercise_sampling.proposals(table, limit - slots)
            record_scalar = records and node["params"][0]["type_id"] in ("bool", "i64")
            if records:
                record_selector = (
                    exercise_record_scalar if record_scalar else exercise_records
                )
                selected, reason = record_selector.select(
                    nodes, node, quota, **sampling
                )
            elif variants:
                selected, reason = exercise_variants.select(
                    nodes, profile, node, row, quota, **sampling
                )
            elif engine == "induction":
                import exercise_induction

                selected, reason = exercise_induction.select(
                    nodes, node, quota, **sampling
                )
            else:
                terms = call_terms.lower(nodes, key, allow_bitwise=words)
                (domain,) = [
                    o
                    for o in row["obligations"]
                    if o["phase"] == "domain" and o["status"] == "proved"
                ]
                selected = exercise_inputs.select(
                    terms, quota, domain["args"], **sampling
                )
            if reason:
                result["reason"] = reason
                continue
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
            if scalar or record_scalar:
                (work / "probe.spx").write_bytes(source)

            def observe(case):
                try:
                    if (
                        records
                        and node["return_type_id"] not in ("bool", "i64")
                        and not record_results.admitted(node["return_type_id"])
                    ):
                        observed = exercise_tuple.run(
                            compiler, work, data, binary, graph, node, case
                        )
                    elif records and not record_scalar:
                        observed = exercise_record_run.run(
                            compiler, work, data, binary, graph, node, case
                        )
                    elif variants:
                        observed = exercise_variants.run(
                            compiler, work, data, binary, graph, profile, node, case
                        )
                    else:
                        observed = regression.evaluate(
                            compiler,
                            work,
                            source,
                            {"revision": revision},
                            target,
                            case["args"],
                        )
                except subprocess.TimeoutExpired:
                    return dict(case, actual=dict(kind="timeout"))
                record = dict(
                    case,
                    actual=observed["outcome"],
                    interpreter=observed["interpreter"],
                )
                for field in (
                    "selector",
                    "wrapper",
                    "wrapper_suffix",
                    "exact_variant_match",
                    "exact_tuple_match",
                    "exact_result_match",
                    "result_mismatch",
                    "boolean_result",
                ):
                    if field in observed:
                        record[field] = observed[field]
                return record

            for case in selected:
                slots -= 1
                record = observe(case)
                result["cases"].append(record)
                kind = record["actual"]["kind"]
                if kind in ("fuel_exhausted", "call_depth_exceeded", "timeout"):
                    result.update(status="partial", reason=kind)
                    if kind == "timeout":
                        break
                    continue
                if _agrees(record):
                    continue
                result.update(status="contradicted", reason="runtime_disagreement")
                mismatch = dict(
                    record, id=key, selector=record.get("selector", target["id"])
                )
                if "wrapper_suffix" in result:
                    mismatch["wrapper_suffix"] = result["wrapper_suffix"]
                if kind == "returned" and (
                    records or variants or engine == "induction"
                ):

                    def smaller(probes, available):
                        if records:
                            return record_selector.select(
                                nodes, node, available, probes
                            )[0]
                        if variants:
                            return exercise_variants.select(
                                nodes, profile, node, row, available, probes
                            )[0]
                        return exercise_induction.select(
                            nodes, node, available, probes
                        )[0]

                    before = len(result["cases"])
                    budget = min(slots, 16 - before)
                    mismatch["reduction"] = _reduce(
                        record, result["cases"], smaller, observe, budget
                    )
                    slots -= len(result["cases"]) - before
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
        **(
            dict(
                seed=str(seed),
                sampling=exercise_sampling.POLICY,
                draws=review.digest(table),
            )
            if seed is not None
            else {}
        ),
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


def _agrees(record):
    actual = record["actual"]
    return actual["kind"] == "returned" and record.get(
        "exact_variant_match",
        record.get(
            "exact_tuple_match",
            record.get(
                "exact_result_match",
                record.get("boolean_result", actual.get("value")) == record["expected"],
            ),
        ),
    )


def _simplifications(values):
    # Keep variant tags and every declaration identity fixed.
    for index, value in enumerate(values):
        if type(value) is dict:
            if "text" in value:
                text = value["text"]
                if text:
                    for part in ("", text[: len(text) // 2], text[:-1]):
                        yield values[:index] + [dict(text=part)] + values[index + 1 :]
                continue
            if value.get("case") == "core.option.none":
                continue
            if value.get("case") == "core.option.some":
                for (payload,) in _simplifications([value["value"]]):
                    yield (
                        values[:index]
                        + [dict(value, value=payload)]
                        + values[index + 1 :]
                    )
                continue
            fields = value["fields"]
            for candidate in _simplifications(list(fields.values())):
                replacement = dict(
                    value, fields=dict(zip(fields, candidate, strict=True))
                )
                yield values[:index] + [replacement] + values[index + 1 :]
        else:
            # Character literals and tagged float bits are already canonical;
            # keep them intact while reducing other fields. They are not
            # decimal integer witnesses.
            if isinstance(value, str) and (
                value.startswith(("'\\u{", "f32:", "f64:"))
                or value.endswith(("i32", "u8", "usize"))
            ):
                continue
            if value in ("false", "0"):
                continue
            if value == "true":
                smaller = ["false"]
            else:
                number = int(value)
                sign = 1 if number > 0 else -1
                smaller = [
                    str(n * sign)
                    for n in (0, 1, abs(number) // 2, abs(number) - 1)
                    if n < abs(number)
                ]
            for replacement in smaller:
                yield values[:index] + [replacement] + values[index + 1 :]


def _reduce(original, cases, select, observe, budget):
    """Retry smaller inputs within the original function and execution limits."""
    best = original

    def primitives(case):
        return (
            [f["value"] for f in case["fields"]] if "fields" in case else case["args"]
        )

    seen = {review.encode(primitives(r)) for r in cases}
    initial = len(cases)
    stop = "case_limit"
    while len(cases) - initial < budget:
        values = primitives(best)
        remaining = budget - (len(cases) - initial)
        proposals = select(
            (p for p in _simplifications(values) if review.encode(p) not in seen),
            remaining,
        )
        require(len(proposals) <= remaining, "reduction exceeds execution budget")
        for proposal in proposals:
            key = review.encode(primitives(proposal))
            if key in seen:
                continue
            seen.add(key)
            observed = observe(proposal)
            cases.append(observed)
            kind = observed["actual"]["kind"]
            if kind == "timeout":
                return dict(stop=kind, probes=len(cases) - initial, reduced=best)
            if kind == "returned" and not _agrees(observed):
                best = observed
                break
        else:
            stop = "bounded_pass"
            break
    return dict(stop=stop, probes=len(cases) - initial, reduced=best)
