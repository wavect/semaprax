"""Two independent return values for one proved record contract."""

import call_eval
import z3

from regression import require


class Replay(call_eval.Evaluator):
    """Check proposed answers against the original graph without using Z3."""

    def __init__(self, nodes, node, record, values, answer):
        super().__init__(nodes)
        self.node = node
        if isinstance(answer, dict):
            self.answer = {
                key: (ty, self.argument(ty, value))
                for key, (ty, value) in answer.items()
            }
        else:
            self.answer = self.argument(node["return_type_id"], answer)
        self.fields = {}
        for key, value in zip(record["fields"], values, strict=True):
            ty = nodes[key]["type_id"]
            self.fields[key] = (ty, self.argument(ty, value))

    def bind(self, env, binding, value):
        if binding is self.node["result"] and isinstance(self.answer, dict):
            require(
                value is self.answer and binding["ownership_mode"] == "value",
                "tuple replay result",
            )
            env[binding["id"]] = (binding["type_id"], value)
            return
        if binding is self.node["params"][0] and self.fields:
            require(
                value is self.fields and binding["ownership_mode"] == "value",
                "record replay parameter",
            )
            env[binding["id"]] = (binding["type_id"], value)
            return
        super().bind(env, binding, value)

    def expr(self, e, env, expected, depth=0):
        if e is self.node["body"]:
            return self.answer
        if e["kind"] == "place" and e["place"]["projections"]:
            self.tick()
            path = e["place"]
            parts = path["projections"]
            require(
                len(parts) == 1
                and parts[0]["kind"] == "field"
                and (
                    env[path["root"]][1] is self.fields
                    or env[path["root"]][1] is self.answer
                ),
                "expected direct record projection",
            )
            ty, value = env[path["root"]][1][parts[0]["field"]]
            require(expected == e["type_id"] == ty, "unexpected projected field type")
            return value
        return super().expr(e, env, expected, depth)


def check(nodes, node, proved):
    import record_contracts as records

    row = dict(id=node["id"], status="blocked", witness=None)
    if not proved:
        return row
    param = node["params"][0]
    inputs = records.proof_input(nodes, node)
    require(
        isinstance(inputs, records.ScalarInput)
        or all(
            t in records.SCALARS and not optional for _, t, optional in inputs.fields
        ),
        "uniqueness requires plain boolean or signed fields",
    )
    # Keep concrete replay and the symbolic language in lockstep. The body
    # already proved can still contain record matches and helper calls.
    pending = [node["requires_graph"], node["ensures_graph"]]
    while pending:
        item = pending.pop()
        if isinstance(item, list):
            pending.extend(item)
        elif isinstance(item, dict):
            require(
                item.get("kind") not in {"match", "call", "construct_record", "string"},
                "uniqueness clauses require scalar operations and direct projections",
            )
            pending.extend(item.values())

    lower = records.Lower(nodes, node)
    conditions = list(inputs.constraints)
    env = {param["id"]: inputs.term}
    for pre in node["requires_graph"]:
        guard, faults = lower.segment(pre, env, "requires")
        conditions.extend(z3.Not(condition) for condition, _ in faults)
        conditions.append(guard.value)

    ty = node["return_type_id"]
    layout = records.tuple_layout(nodes, ty)
    require(
        layout is None or all(field["type_id"] in records.SCALARS for field in layout),
        "unsupported tuple uniqueness field",
    )
    require(ty in records.SCALARS or layout is not None, "unsupported tuple result")
    answers, symbols = [], []
    for side in ("left_result", "right_result"):
        fields = layout or [dict(id="scalar", type_id=ty)]
        terms = {}
        for field in fields:
            kind = field["type_id"]
            name = side + "_" + field["id"]
            value = z3.Bool(name) if kind == "bool" else z3.Int(name)
            if kind == "i64":
                conditions.extend([value >= records.LO, value <= records.HI])
            terms[field["id"]] = records.Term(kind, value)
            symbols.append(value)
        answer = records.Term(ty, terms if layout else terms["scalar"].value)
        answers.append(answer)
        local = dict(env)
        records.bind(local, node["result"], answer)
        for post in node["ensures_graph"]:
            _, faults = lower.segment(post, local, "ensures")
            conditions.extend(z3.Not(condition) for condition, _ in faults)
    conditions.append(
        z3.Or(
            *[
                answers[0].value[f["id"]].value != answers[1].value[f["id"]].value
                for f in layout
            ]
        )
        if layout
        else answers[0].value != answers[1].value
    )
    state, model, _ = records.solve(conditions, [*inputs.symbols, *symbols])
    if state == "unsat":
        return dict(row, status="unique")
    if state != "sat":
        return dict(row, status="unknown")
    count = len(inputs.symbols)
    values, proposed = model[:count], model[count:]
    width = len(layout) if layout else 1
    proposed = [proposed[:width], proposed[width:]]
    rendered = []
    for answer in proposed:
        if layout:
            concrete = {
                field["id"]: (field["type_id"], value)
                for field, value in zip(layout, answer, strict=True)
            }
            shown = dict(
                tuple=ty,
                fields=[
                    dict(id=f["id"], value=v)
                    for f, v in zip(layout, answer, strict=True)
                ],
            )
        else:
            concrete, shown = answer[0], answer[0]
        record = inputs.row if isinstance(inputs, records.Input) else {"fields": []}
        worker = Replay(
            nodes,
            node,
            record,
            values if isinstance(inputs, records.Input) else [],
            concrete,
        )
        argument = (
            worker.fields
            if isinstance(inputs, records.Input)
            else worker.argument(param["type_id"], values[0])
        )
        try:
            result = worker.call(node["id"], [argument])
        except call_eval.Fault as exc:
            raise ValueError("record answer failed independent replay") from exc
        require(result == worker.answer, "record replay changed answer")
        rendered.append(shown)
    require(rendered[0] != rendered[1], "repeated record answer")
    return dict(
        row,
        status="ambiguous",
        witness=dict(
            args=[inputs.literal(values)],
            answers=rendered,
            **(
                {
                    "differing_fields": [
                        f["id"]
                        for f, a, b in zip(
                            layout, proposed[0], proposed[1], strict=True
                        )
                        if a != b
                    ]
                }
                if layout
                else {}
            ),
        ),
    )
