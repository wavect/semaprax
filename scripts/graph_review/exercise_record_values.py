"""Select optional and text record exercise inputs within the record model."""

import z3
import record_contracts as records
import review
from exercise_sampling import scalar, interleave
from regression import require


def _text(raw, choices):
    require(
        type(raw) is str and len(raw.encode("utf-8")) <= records.MAX_TEXT,
        "unsupported text length",
    )
    matches = [i for i, prefix in enumerate(choices) if raw.startswith(prefix)]
    require(matches, "missing empty prefix")
    index = max(matches, key=lambda i: len(choices[i]))
    return records.Text(z3.IntVal(len(raw.encode("utf-8"))), z3.IntVal(index), choices)


def _defaults(fields):
    return [
        (
            {"case": "core.option.none"}
            if optional
            else {"text": ""}
            if kind == "string"
            else "false"
            if kind == "bool"
            else "0"
        )
        for _, kind, optional in fields
    ]


def _from_solver(inputs, witness, exact=False):
    values = iter(witness)
    result = []
    for _, kind, optional in inputs.fields:
        present = next(values) == "true" if optional else True
        payload = next(values)
        if kind == "string":
            extra = next(values)
            if exact:
                require(not present or type(extra) is str, "unsupported solver text")
                payload = {"text": extra if present else ""}
            else:
                payload = (
                    {
                        "text": records.witness_text(
                            inputs.choices, int(extra), int(payload)
                        )
                    }
                    if present
                    else {"text": ""}
                )
        if optional:
            result.append(
                {"case": "core.option.some", "value": payload}
                if present
                else {"case": "core.option.none"}
            )
        else:
            result.append(payload)
    require(next(values, None) is None, "extra solver fields")
    return result


def _term(field, kind, optional, value, choices, exact):
    present = True
    if optional:
        require(
            type(value) is dict
            and value.get("case") in ("core.option.none", "core.option.some"),
            "invalid optional value",
        )
        present = value["case"] == "core.option.some"
        require(
            set(value) == ({"case", "value"} if present else {"case"}),
            "invalid optional shape",
        )
        value = (
            value["value"]
            if present
            else (
                {"text": ""} if kind == "string" else "false" if kind == "bool" else "0"
            )
        )
    if kind == "string":
        require(type(value) is dict and set(value) == {"text"}, "invalid text value")
        raw = value["text"]
        # _text also enforces the input bound for the exact byte model.
        text = _text(raw, choices)
        if exact:
            text = records.record_results.concrete_text(raw, choices)
        item = records.Term("string", text)
        rendered = records.quote_text(raw)
    elif kind == "bool":
        require(type(value) is str and value in ("true", "false"), "invalid boolean")
        item = records.Term(kind, z3.BoolVal(value == "true"))
        rendered = value
    else:
        require(type(value) is str and len(value) <= 20, "invalid integer")
        number = int(value)
        require(
            str(number) == value and records.LO <= number <= records.HI,
            "invalid integer",
        )
        item = records.Term(kind, z3.IntVal(number))
        rendered = value
    if optional:
        item = records.Term(field["type_id"], (z3.BoolVal(present), item))
        rendered = f"Some({rendered})" if present else "None"
    return item, rendered


def select(nodes, node, inputs, quota, probes, draws, *, exact=False):
    fields = [nodes[key] for key in inputs.row["fields"]]
    lower = records.Lower(nodes, node)
    if exact:
        lower.text_choices = inputs.choices
    env = {node["params"][0]["id"]: inputs.term}
    constraints = list(inputs.constraints)
    for clause in node["requires_graph"]:
        lower.range_facts = list(constraints)
        value, faults = lower.segment(clause, env, "requires")
        constraints.extend(z3.Not(fault) for fault, _ in faults)
        constraints.append(value.value)
    state, witness, _ = records.solve(constraints, inputs.symbols)
    if state == "unsat":
        return [], "empty_domain"
    if state != "sat":
        return [], "solver_unknown"
    # Text payloads are reconstructed only within this explicit bounded profile.
    length_constraints = []
    offset = 0
    for _, kind, optional in inputs.fields:
        offset += int(optional)
        if kind == "string":
            length_constraints.extend(
                (
                    inputs.symbols[offset] >= 0,
                    inputs.symbols[offset] <= records.MAX_TEXT,
                )
            )
        offset += 1 + int(kind == "string")
    if length_constraints:
        state, witness, _ = records.solve(
            constraints + length_constraints, inputs.symbols, concrete_text=exact
        )
    if state == "unknown":
        return [], "solver_unknown"
    if state == "unsat":
        return [], "unsupported_text_bound"
    base = _defaults(inputs.fields)
    proposals = [(base, "base")]
    changed = []
    for _, kind, optional in inputs.fields:
        value = {"text": ""} if kind == "string" else "true" if kind == "bool" else "1"
        changed.append(
            {"case": "core.option.some", "value": value} if optional else value
        )
    proposals.append((changed, "step"))
    for index, (_, kind, optional) in enumerate(inputs.fields):
        choices = (
            [
                {"text": text}
                for text in dict.fromkeys(
                    ["", "é🙂", '\x00"\\', "A" * records.MAX_TEXT, *inputs.choices]
                )
            ]
            if kind == "string"
            else ["false", "true"]
            if kind == "bool"
            else ["0", "1", "2", "-1", str(records.HI), str(records.LO)]
        )
        if optional:
            choices = [{"case": "core.option.none"}] + [
                {"case": "core.option.some", "value": value} for value in choices
            ]
        for value in choices:
            candidate = list(base)
            candidate[index] = value
            proposals.append((candidate, "field_boundary"))
    proposals.append((_from_solver(inputs, witness, exact=exact), "solver"))
    if probes is not None:
        proposals = [(values, "reduction") for values in probes]
    elif draws is not None:
        require(
            type(draws) in (tuple, list)
            and len(draws) == 32
            and all(
                type(row) in (tuple, list)
                and len(row) == 8
                and all(type(word) is int and 0 <= word < 2**64 for word in row)
                for row in draws
            ),
            "invalid seeded draws",
        )
        seeded = []
        text_values = ["", "é🙂", '\x00"\\', "A" * records.MAX_TEXT, *inputs.choices]
        for iteration, words in enumerate(draws):
            values = []
            for i, (_, kind, optional) in enumerate(inputs.fields):
                word = words[i % 8]
                value = (
                    {"text": text_values[word % len(text_values)]}
                    if kind == "string"
                    else scalar(kind, word, iteration)
                )
                values.append(
                    (
                        {"case": "core.option.some", "value": value}
                        if word >> 63
                        else {"case": "core.option.none"}
                    )
                    if optional
                    else value
                )
            seeded.append((values, "seeded"))
        proposals = interleave(proposals, seeded)
    seen, found = set(), []
    skipped = "no_admitted_cases"
    for values, origin in proposals:
        require(
            type(values) in (tuple, list) and len(values) == len(fields),
            "invalid record values",
        )
        key = review.encode(values)
        if key in seen:
            continue
        seen.add(key)
        terms, parts = {}, []
        for field, (name, kind, optional), value in zip(
            fields, inputs.fields, values, strict=True
        ):
            term, rendered = _term(field, kind, optional, value, inputs.choices, exact)
            terms[field["id"]] = term
            parts.append(f"{name}: {rendered}")
        literal = inputs.row["name"] + " { " + ", ".join(parts) + " }"
        if len(literal.encode()) > 4096:
            skipped = "unsupported_record_literal"
            continue
        worker = records.Lower(nodes, node)
        if exact:
            worker.text_choices = inputs.choices
        env = {node["params"][0]["id"]: records.Term(inputs.term.kind, terms)}
        admitted = True
        for clause in node["requires_graph"]:
            result, faults = worker.segment(clause, env, "requires")
            failed = [z3.simplify(fault) for fault, _ in faults]
            require(
                all(z3.is_true(fault) or z3.is_false(fault) for fault in failed),
                "nonconcrete precondition fault",
            )
            if any(z3.is_true(fault) for fault in failed):
                admitted = False
                break
            truth = z3.simplify(result.value)
            require(z3.is_true(truth) or z3.is_false(truth), "nonconcrete precondition")
            if z3.is_false(truth):
                admitted = False
                break
        if not admitted:
            continue
        result, faults = worker.segment(node["body"], env, "body")
        require(
            all(z3.is_false(z3.simplify(fault)) for fault, _ in faults), "body fault"
        )
        records.bind(env, node["result"], result)
        for clause in node["ensures_graph"]:
            post, faults = worker.segment(clause, env, "ensures")
            require(
                all(z3.is_false(z3.simplify(fault)) for fault, _ in faults)
                and z3.is_true(z3.simplify(post.value)),
                "postcondition fault",
            )
        expected = records.record_results.prediction(result, records.MAX_TEXT)
        if expected is None:
            skipped = "unsupported_result_text"
            continue
        found.append(
            dict(
                args=[literal],
                expected=expected,
                origin=origin,
                fields=[
                    dict(id=f["id"], value=v)
                    for f, v in zip(fields, values, strict=True)
                ],
            )
        )
        if len(found) == quota:
            break
    return found, skipped if skipped in (
        "unsupported_record_literal",
        "unsupported_result_text",
    ) else (None if found else skipped)
