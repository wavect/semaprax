"""Ordered Web changes with relational contracts over the complete result."""

from dataclasses import dataclass

import z3

import body_proof
import body_terms
import call_eval
import call_terms
from regression import require


class Evaluator(call_eval.BitwiseEvaluator):
    def __init__(self, nodes, root, fields):
        super().__init__(nodes)
        self.action = nodes[root]
        self.fields = fields
        self.answer = None

    def expr(self, e, env, expected, depth=0):
        if e is not self.action["body"]:
            return super().expr(e, env, expected, depth)
        # A proposed alternative replaces only the root body. Both its
        # preconditions and postconditions still run through the evaluator.
        if self.answer is not None:
            return self.answer
        result = {}
        for entry in e["fields"]:
            field = self.fields[entry["field"]]
            try:
                result[field["name"]] = self.expr(entry["value"], env, field["type_id"])
            except call_eval.Fault as exc:
                exc.failure["initializer"] = field["name"]
                raise
        return result

    def bind(self, env, binding, value):
        if binding is not self.action["result"]:
            return super().bind(env, binding, value)
        for field in self.fields.values():
            super().bind(env, field, value[field["name"]])


@dataclass
class Action:
    root: str
    fields: dict
    allow_bitwise = True

    def worker(self, nodes):
        return Evaluator(nodes, self.root, self.fields)

    def terms(self, nodes, *, arbitrary=False):
        node = nodes[self.root]
        worker = call_terms.Lowerer(nodes, allow_bitwise=True)
        worker.stack.append(self.root)
        env, args = {}, []
        require(len(node["params"]) <= 4, "argument limit")
        for i, p in enumerate(node["params"]):
            arg = worker.argument(i, p["type_id"])
            worker.binding(p, env, arg)
            args.append(arg)

        def clauses(name):
            items = node[name]
            require(type(items) is list and len(items) <= 8, "invalid clauses")
            return [worker.expr(item, env, "bool") for item in items]

        pre = clauses("requires_graph")
        values, safety = {}, []
        if arbitrary:
            for i, field in enumerate(self.fields.values(), len(args)):
                values[field["id"]] = worker.argument(i, field["type_id"])
        else:
            for entry in node["body"]["fields"]:
                key = entry["field"]
                value, safe = worker.expr(
                    entry["value"], env, self.fields[key]["type_id"]
                )
                values[key] = value
                # Preserve the scalar solver's bounded fallback for an
                # eager helper call. Never lift a check out of a guard.
                if z3.is_and(safe):
                    safety.extend(safe.children())
                else:
                    safety.append(safe)
        # All initializers are eager, including fields omitted by every
        # guarantee. Only complete records reach the postconditions.
        for key, field in self.fields.items():
            worker.binding(field, env, values[key])
        body = (values, z3.And(*safety))
        return body_terms.Terms(args, pre, body, clauses("ensures_graph"))

    def replay(self, nodes, args, answers):
        require(len(answers) == 2 and answers[0] != answers[1], "expected two records")
        for answer in answers:
            worker = self.worker(nodes)
            typed = {
                f["name"]: worker.argument(f["type_id"], answer[f["name"]])
                for f in self.fields.values()
            }
            require(typed.keys() == answer.keys(), "unexpected fields")
            worker.answer = typed
            result = call_eval.evaluate(nodes, self.root, args, worker=worker)
            require(
                result["outcome"] == dict(kind="returned", value=typed),
                "record failed contract replay",
            )

    def uniqueness(self, nodes, status):
        row = dict(id=self.root, status="blocked", witness=None)
        if status != "proved":
            return row
        terms = self.terms(nodes, arbitrary=True)
        args = terms.args
        conditions = [term for value, safe in terms.pre for term in (safe, value)]
        # Keep inputs shared. Replace every field at once, so guarantees
        # relating two or more fields describe one consistent proposal.
        left = list(terms.body[0].values())
        right = [z3.Const(f"y{i}", v.sort()) for i, v in enumerate(left)]
        pairs = list(zip(left, right, strict=True))
        for value, safe in terms.post:
            accepted = z3.And(safe, value)
            conditions.extend((accepted, z3.substitute(accepted, *pairs)))
        conditions.append(z3.Or(*(a != b for a, b in pairs)))
        state, values = body_proof._check(
            conditions, [*args, *left, *right], direct_smt=True
        )
        if state == "unsat":
            return dict(row, status="unique")
        if state != "sat":
            return dict(row, status="unknown")

        # Prefer a small reproducible pair when possible. A narrower
        # query can never establish uniqueness or erase a counterexample.
        symbols = [*args, *left, *right]
        if any(len(v) > 5 for v in values):
            small = [z3.And(v >= -2, v <= 2) for v in symbols if z3.is_bv(v)]
            retry, candidate = body_proof._check(
                conditions + small, symbols, direct_smt=True
            )
            if retry == "sat":
                values = candidate

        names = [f["name"] for f in self.fields.values()]
        first = len(args)
        middle = first + len(names)
        answers = [
            dict(zip(names, group, strict=True))
            for group in (values[first:middle], values[middle:])
        ]
        witness = dict(args=values[:first], answers=answers)
        self.replay(nodes, **witness)
        return dict(row, status="ambiguous", witness=witness)
