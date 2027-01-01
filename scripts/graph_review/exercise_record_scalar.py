"""Select scalar exercises through the record proof profile's exact model."""

import z3
import exercise_sampling
import record_contracts as records
from regression import require


def select(nodes, node, quota, probes=None, *, draws=None):
    """Return bounded modeled cases and an incomplete reason, if any.

    This is not execution evidence. The caller must replay every case against
    the checked interpreter and bind the result to the original source.
    """
    require(type(quota) is int and 1 <= quota <= 16, "invalid exercise quota")
    try:
        inputs = records.proof_input(nodes, node)
        if not isinstance(inputs, records.ScalarInput):
            return [], "unsupported_scalar"
        kind = node["params"][0]["type_id"]
        require(kind in ("i64", "bool"), "unsupported scalar")
        lower = records.Lower(nodes, node)
        lower.range_facts.extend(inputs.constraints)
        env = {node["params"][0]["id"]: inputs.term}
        domain = list(inputs.constraints)
        for clause in node["requires_graph"]:
            guard, faults = lower.segment(clause, env, "requires")
            domain.extend(z3.Not(fault) for fault, _ in faults)
            domain.append(guard.value)
            lower.range_facts = list(domain)
        state, witness, _ = records.solve(domain, inputs.symbols)
        if state == "unsat":
            return [], "empty_domain"
        if state != "sat":
            return [], "solver_unknown"
        body, faults = lower.segment(node["body"], env, "body")
        safe = [z3.Not(fault) for fault, _ in faults]
        records.bind(env, node["result"], body)
        for clause in node["ensures_graph"]:
            post, faults = lower.segment(clause, env, "ensures")
            safe.extend(z3.Not(fault) for fault, _ in faults)
            safe.append(post.value)

        def value_of(expression, constant):
            return z3.simplify(z3.substitute(expression, (inputs.symbols[0], constant)))

        def boolean(expression, constant):
            result = value_of(expression, constant)
            require(z3.is_true(result) or z3.is_false(result), "nonconcrete model")
            return z3.is_true(result)

        def concrete(values, origin):
            require(
                type(values) in (tuple, list)
                and len(values) == 1
                and type(values[0]) is str,
                "invalid scalar witness",
            )
            text = values[0]
            if kind == "bool":
                require(text in ("true", "false"), "invalid boolean witness")
                constant = z3.BoolVal(text == "true")
            else:
                number = int(text)
                require(
                    str(number) == text and records.LO <= number <= records.HI,
                    "invalid integer witness",
                )
                constant = z3.IntVal(number)
            if not all(boolean(c, constant) for c in domain):
                return None
            require(all(boolean(c, constant) for c in safe), "proved model failed")
            if body.kind not in records.SCALARS:
                expected = records.tuple_prediction(
                    nodes, body, lambda field: value_of(field, constant)
                )
                return dict(args=[text], expected=expected, origin=origin)
            result = value_of(body.value, constant)
            if z3.is_true(result):
                expected = "true"
            elif z3.is_false(result):
                expected = "false"
            else:
                require(
                    z3.is_int_value(result)
                    and records.LO <= result.as_long() <= records.HI,
                    "nonconcrete model result",
                )
                expected = str(result.as_long())
            return dict(args=[text], expected=expected, origin=origin)

        boundaries = (
            ("false", "true")
            if kind == "bool"
            else ("0", "1", "-1", str(records.LO), str(records.HI))
        )
        if probes is not None:
            proposals = ((values, "reduction") for values in probes)
        else:
            proposals = (([value], "boundary") for value in boundaries)
            if draws is not None:
                proposals = exercise_sampling.interleave(
                    proposals, exercise_sampling.arguments([kind], draws, witness)
                )
        found, seen = [], set()
        for values, origin in proposals:
            key = tuple(values)
            if key in seen:
                continue
            seen.add(key)
            item = concrete(values, origin)
            if item is not None:
                found.append(item)
                if len(found) == quota:
                    return found, None
        if probes is None and (tuple(witness) not in seen or not found):
            item = concrete(witness, "solver")
            require(item is not None, "invalid domain witness")
            found.append(item)
        return found, None if found else "no_admitted_cases"
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        RecursionError,
        z3.Z3Exception,
    ):
        return [], "unsupported_or_model_failure"
