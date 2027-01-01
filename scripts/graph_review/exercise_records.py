"""Select bounded concrete record cases from a proved recursive function.

This produces model expectations only. The caller must independently execute
and bind the generated literal to the actual interpreter before using a case.
"""

import re
import z3
import record_contracts as records
import record_induction
import exercise_record_values
from exercise_sampling import scalar, interleave


def select(nodes, node, quota, probes=None, *, draws=None):
    if type(quota) is not int or not 1 <= quota <= 16:
        raise ValueError("invalid record exercise quota")
    try:
        exact = records.record_utf8.needs_bytes(node, nodes) or (
            records.record_results.admitted(node["return_type_id"])
            and records.record_results.textual(node["return_type_id"])
        )
        inputs = records.proof_input(nodes, node, exact=exact)
        if not isinstance(inputs, records.Input):
            return [], "unsupported_record"
        fields = [nodes[key] for key in inputs.row["fields"]]
        floats = records.tuple_float.KINDS
        if node["return_type_id"] in records.SCALARS and any(
            f["type_id"] in floats for f in fields
        ):
            # The scalar-result runner has no exact float input check.
            return [], "unsupported_float_scalar_result"
        if records.record_results.admitted(node["return_type_id"]) or any(
            f["type_id"] not in records.TUPLE_SCALARS for f in fields
        ):
            return exercise_record_values.select(
                nodes, node, inputs, quota, probes, draws, exact=exact
            )
        if len(inputs.symbols) != len(fields):
            return [], "unsupported_record_fields"
        lower = records.Lower(nodes, node)
        lower.range_facts.extend(inputs.constraints)
        env = {node["params"][0]["id"]: inputs.term}
        constraints = list(inputs.constraints)
        for clause in node["requires_graph"]:
            guard, faults = lower.segment(clause, env, "requires")
            constraints.extend(z3.Not(fault) for fault, _ in faults)
            constraints.append(guard.value)
            lower.range_facts = list(constraints)
        state, witness, _ = records.solve(constraints, inputs.symbols)
        if state == "unsat":
            return [], "empty_domain"
        if state != "sat":
            return [], "solver_unknown"

        def initial(ty, step):
            if ty == "bool":
                return "true" if step else "false"
            if ty in floats:
                model = records.tuple_float
                return model.one(ty) if step else model.zero(ty)
            return "1" if step else "0"

        zero = [initial(f["type_id"], False) for f in fields]
        proposals = [(zero, "base")]
        # Exercise branch combinations without exponential enumeration.
        proposals.append(([initial(f["type_id"], True) for f in fields], "step"))
        for index, field in enumerate(fields):
            choices = (
                ("true",)
                if field["type_id"] == "bool"
                else records.tuple_float.boundaries(field["type_id"])
                if field["type_id"] in floats
                else ("1", "127", "55295", "57344", "128512", "1114111")
                if field["type_id"] == "char"
                else ("1", "2", str(2**63), str(2**64 - 1))
                if field["type_id"] == "usize"
                else ("1", "127", "255")
                if field["type_id"] == "u8"
                else ("1", "2", "-1", str(2**31 - 1), str(-(2**31)))
                if field["type_id"] == "i32"
                else ("1", "2", "-1", str(records.HI), str(records.LO))
            )
            for choice in choices:
                case = list(zero)
                case[index] = choice
                proposals.append((case, "field_boundary"))
        proposals.append((witness, "solver"))
        if probes is not None:
            proposals = [
                (
                    [
                        str(records.char_value(value))
                        if f["type_id"] == "char"
                        else str(int(value[: -len(f["type_id"])]))
                        if f["type_id"] in ("i32", "u8", "usize")
                        else value
                        for f, value in zip(fields, values, strict=True)
                    ],
                    "reduction",
                )
                for values in probes
            ]
        elif draws is not None:
            seeded = [
                (
                    [
                        scalar(field["type_id"], words[i % 8], iteration)
                        for i, field in enumerate(fields)
                    ],
                    "seeded",
                )
                for iteration, words in enumerate(draws)
            ]
            proposals = interleave(proposals, seeded)
        found, seen, limited = [], set(), None
        for values, origin in proposals:
            key = tuple(values)
            if key in seen:
                continue
            seen.add(key)
            if any(
                f["type_id"] == "char"
                and (
                    type(v) is not str
                    or not v.isdecimal()
                    or str(int(v)) != v
                    or int(v) > 0x10FFFF
                    or 0xD800 <= int(v) <= 0xDFFF
                )
                for f, v in zip(fields, values, strict=True)
            ):
                continue
            if any(
                f["type_id"] in ("i32", "u8", "usize")
                and (
                    type(v) is not str
                    or re.fullmatch(r"0|-?[1-9][0-9]*", v) is None
                    or str(int(v)) != v
                    or not records.WIDTH_BOUNDS[f["type_id"]][0]
                    <= int(v)
                    <= records.WIDTH_BOUNDS[f["type_id"]][1]
                )
                for f, v in zip(fields, values, strict=True)
            ):
                continue
            terms = {}
            for field, value in zip(fields, values, strict=True):
                terms[field["id"]] = records.Term(
                    field["type_id"], records.constant(field["type_id"], value)
                )
            evaluator = record_induction.Concrete(nodes, node)
            env = {node["params"][0]["id"]: records.Term(inputs.term.kind, terms)}
            try:
                if not all(
                    z3.is_true(
                        z3.simplify(evaluator.evaluate(c, env, "requires").value)
                    )
                    for c in node["requires_graph"]
                ):
                    continue
                result = evaluator.evaluate(node["body"], env, "body")
                records.bind(env, node["result"], result)
                for clause in node["ensures_graph"]:
                    evaluator.evaluate(clause, env, "ensures")
                if result.kind not in records.SCALARS:
                    expected = records.tuple_prediction(nodes, result, z3.simplify)
                else:
                    value = z3.simplify(result.value)
                    if z3.is_true(value):
                        expected = "true"
                    elif z3.is_false(value):
                        expected = "false"
                    elif (
                        z3.is_int_value(value)
                        and records.LO <= value.as_long() <= records.HI
                    ):
                        expected = str(value.as_long())
                    else:
                        return found, "nonconcrete_result"
            except record_induction.Incomplete as error:
                if str(error) == "recursive_replay_limit":
                    limited = (
                        "fuel_limit"
                        if evaluator.remaining <= 0 or len(evaluator.events) >= 64
                        else "depth_limit"
                    )
                else:
                    limited = str(error)
                continue
            except record_induction.Reproduced:
                return found, "model_failure"
            literal = inputs.literal(values)
            if literal is None:
                return found, "unsupported_record_literal"
            found.append(
                dict(
                    args=[literal],
                    expected=expected,
                    origin=origin,
                    fields=[
                        dict(
                            id=f["id"],
                            value=records.char_literal(int(v))
                            if f["type_id"] == "char"
                            else records.width_literal(f["type_id"], int(v))
                            if f["type_id"] in ("i32", "u8", "usize")
                            else v,
                        )
                        for f, v in zip(fields, values, strict=True)
                    ],
                )
            )
            if len(found) == quota:
                return found, None
        return found, None if found else (limited or "no_admitted_cases")
    except (
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        RecursionError,
        z3.Z3Exception,
    ):
        return [], "unsupported_record"
