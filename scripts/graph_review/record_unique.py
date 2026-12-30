"""Two independent return values for one proved record contract."""

import call_eval
import z3

from regression import require


class Replay(call_eval.Evaluator):
    """Check proposed answers against the original graph without using Z3."""

    def __init__(self, nodes, node, record, values, answer):
        super().__init__(nodes)
        self.node = node
        self.answer = self.argument(node["return_type_id"], answer)
        self.fields = {}
        for key, value in zip(record["fields"], values, strict=True):
            ty = nodes[key]["type_id"]
            self.fields[key] = (ty, self.argument(ty, value))

    def bind(self, env, binding, value):
        if binding is self.node["params"][0]:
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
                and env[path["root"]][1] is self.fields,
                "expected direct record projection",
            )
            ty, value = self.fields[parts[0]["field"]]
            require(expected == e["type_id"] == ty, "unexpected projected field type")
            return value
        return super().expr(e, env, expected, depth)


def check(nodes, node, proved):
    import record_contracts as records

    row = dict(id=node["id"], status="blocked", witness=None)
    if not proved:
        return row
    param = node["params"][0]
    inputs = records.Input(nodes, param, [""])
    require(
        all(t in records.SCALARS and not optional for _, t, optional in inputs.fields),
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
    answers = []
    for name in ("left_result", "right_result"):
        answer = z3.Bool(name) if ty == "bool" else z3.Int(name)
        if ty == "i64":
            conditions.extend([answer >= records.LO, answer <= records.HI])
        answers.append(answer)
        local = dict(env)
        records.bind(local, node["result"], records.Term(ty, answer))
        for post in node["ensures_graph"]:
            _, faults = lower.segment(post, local, "ensures")
            # Includes both the predicate's false result and checked
            # arithmetic failures on the path needed to evaluate it.
            conditions.extend(z3.Not(condition) for condition, _ in faults)
    conditions.append(answers[0] != answers[1])
    state, model, _ = records.solve(conditions, [*inputs.symbols, *answers])
    if state == "unsat":
        return dict(row, status="unique")
    if state != "sat":
        return dict(row, status="unknown")

    values, proposed = model[:-2], model[-2:]
    require(proposed[0] != proposed[1], "repeated record answer")
    for answer in proposed:
        worker = Replay(nodes, node, inputs.row, values, answer)
        try:
            result = worker.call(node["id"], [worker.fields])
        except call_eval.Fault as exc:
            raise ValueError("record answer failed independent replay") from exc
        require(result == worker.answer, "record replay changed answer")
    return dict(
        row,
        status="ambiguous",
        witness=dict(args=[inputs.literal(values)], answers=proposed),
    )
