"""Induct over pure Copy variant calls, independently of runtime stack limits."""

import z3

import body_terms
import call_eval
import call_replay
import induction
import variant_calls
from regression import require


def rank_indices(node, types, rank_prefix=None):
    indices = []
    remaining = rank_prefix
    for i, param in enumerate(node["params"]):
        t = param["type_id"]
        if t != "i64" and t not in types:
            continue
        indices.append(i)
        if remaining is None:
            continue
        width = 1
        if t in types:
            for fields in types[t][1].values():
                width = max(width, sum(ty == "i64" for ty in fields.values()))
        remaining -= width
        if remaining <= 0:
            break
    return indices


def rank(node, values, types):
    out = []
    for i in rank_indices(node, types):
        t = node["params"][i]["type_id"]
        value = values[i]
        if t == "i64":
            out.append(value)
            continue
        # Give each variant a fixed width across all its cases. The graph
        # validates declaration order. Short cases contribute trailing zeros,
        # so a following parameter cannot shift into an inactive field.
        zero = z3.BitVecVal(0, 64)
        payload = [zero]
        for tag, fields in enumerate(types[t][1].values()):
            integers = (field for field, ty in fields.items() if ty == "i64")
            for position, field in enumerate(integers):
                if position == len(payload):
                    payload.append(zero)
                payload[position] = z3.If(
                    value.tag == tag, value.fields[field], payload[position]
                )
        out.extend(payload)
    return out


def descent(before, after):
    if not before or len(before) != len(after):
        return None
    less = z3.BoolVal(False)
    for a, b in reversed(list(zip(before, after, strict=True))):
        less = z3.Or(b < a, z3.And(a == b, less))
    return z3.And(less, *(v >= 0 for v in before + after))


class Step(variant_calls.Lowerer):
    def __init__(self, nodes, types, *, allow_bitwise=False):
        super().__init__(nodes, types, allow_bitwise=allow_bitwise)
        self.sites = []
        self.edges = []
        self.input_count = None

    def expr(self, e, env, expected, depth=0):
        if e["kind"] != "call" or (
            self.allow_bitwise and e["callee"] in call_eval.BITWISE
        ):
            return super().expr(e, env, expected, depth)
        self.sites.append(e["id"])
        try:
            # Reuse the call argument, signature and evaluation-order checks.
            return super().expr(e, env, expected, depth)
        finally:
            self.sites.pop()

    def function(self, key, values=None):
        if values is None:
            return super().function(key)
        # Contracts may use word builtins but cannot call user functions. Each
        # user call site gets fresh slots even for identical arguments.
        if self.input_count is None:
            self.input_count = len(self.slots)
        node = self.nodes[key]
        require(node["ensures_graph"], "missing summary")
        value = self.argument(0, node["return_type_id"])
        old = self.bindings
        self.bindings = set()
        try:
            env = {}
            for param, arg in zip(node["params"], values, strict=True):
                self.binding(param, env, arg)
            pre = [self.expr(clause, env, "bool") for clause in node["requires_graph"]]
            self.binding(node["result"], env, value)
            post = [self.expr(clause, env, "bool") for clause in node["ensures_graph"]]
        finally:
            self.bindings = old
        marker = z3.Bool(f"edge{len(self.edges)}")
        self.edges.append(
            dict(
                site=self.sites[-1],
                target=key,
                marker=marker,
                arguments=values,
                summary=z3.And(*(z3.And(ok, v) for v, ok in post)),
            )
        )
        # No summary premise can mask a failed precondition or invalid rank.
        return body_terms.Terms([], pre, (value, marker), [])


def lower(nodes, key, types, *, allow_bitwise=False, rank_prefix=None):
    worker = Step(nodes, types, allow_bitwise=allow_bitwise)
    terms = worker.function(key)
    edges = worker.edges
    if edges:
        before = rank(nodes[key], terms.args, types)
        safety = terms.body[1]

        def enable(except_index=None):
            return z3.substitute(
                safety,
                *[
                    (e["marker"], z3.BoolVal(i != except_index))
                    for i, e in enumerate(edges)
                ],
            )

        terms.body = (terms.body[0], enable())
        assumptions = []
        for i, edge in enumerate(edges):
            # Once body safety is proved, switching this check off isolates
            # exactly the arms and lazy operands that require the call.
            guard = z3.Not(enable(i))
            edge["guard"] = guard
            after = rank(nodes[edge["target"]], edge["arguments"], types)
            if rank_prefix is not None:
                edge["descent"] = (
                    descent(before[:rank_prefix], after[:rank_prefix])
                    if len(before) >= rank_prefix and len(after) >= rank_prefix
                    else None
                )
            else:
                edge["descent"] = descent(before, after)
            assumptions.append(z3.Implies(guard, edge["summary"]))
        hypothesis = z3.And(*assumptions)
        terms.post = [
            (z3.Implies(hypothesis, z3.And(ok, v)), z3.BoolVal(True))
            for v, ok in terms.post
        ]
    terms.args = worker.slots[: worker.input_count]
    return terms, edges


def solve(compiler, data, info, nodes, profile, *, rank_prefix=None):
    profile.max_active = variant_calls.MAX_ACTIVE

    def replay(key, slots):
        args = profile.witness(nodes[key], slots)
        try:
            execution = call_eval.evaluate(
                nodes, key, args, worker=profile.worker(nodes)
            )
        except call_eval.RecursionLimit:
            return None
        failure = execution["failure"]
        if failure is None:
            return None
        phase, index = "body", 0
        clause = None
        if len(failure["stack"]) == 1 and failure["phase"] != "body":
            phase, index = failure["phase"], failure["index"]
            clause = nodes[key][phase + "_graph"][index]["id"]
        item = dict(
            status="refuted", phase=phase, index=index, clause=clause, args=args
        )
        return call_replay.replay(
            compiler,
            data,
            info,
            nodes,
            key,
            item,
            variants=True,
            profile=profile,
            allow_bitwise=profile.allow_bitwise,
        )

    rows = induction.solve(
        nodes, replay, variant_profile=profile, rank_prefix=rank_prefix
    )
    for row in rows:
        node = nodes[row["id"]]
        row["rank"] = rank_indices(node, profile.types, rank_prefix)
        for item in row["obligations"]:
            if item["args"] is not None:
                item["args"] = profile.witness(node, item["args"])
        if "replay" in row:
            row["replay"]["args"] = profile.witness(node, row["replay"]["args"])
    return rows
