"""Finite expansion of checked scalar range loops in compiler module graphs."""

from dataclasses import dataclass

import range_shape
from regression import require
import z3

MAX_WIDTH = 32


@dataclass(frozen=True)
class Step:
    loop: str
    predicate: str
    clause: str | None
    index: int

    def event(self, phase, outcome):
        return dict(
            function=self.predicate, phase=phase, clause=self.clause, outcome=outcome
        )


def conjunct(root, target):
    if root is target:
        return True
    return (
        root["kind"] == "binary"
        and root["op"] == "&&"
        and (conjunct(root["left"], target) or conjunct(root["right"], target))
    )


def literal(node):
    return node["kind"] == "int" or (
        node["kind"] == "unary" and node["op"] == "-" and node["value"]["kind"] == "int"
    )


def expand(lower, node, env):
    from record_contracts import bind, Term, LO, HI

    callee, args = node["callee"], node["args"]
    phase = lower.phase
    owner = lower.stack[-1]
    require(
        phase in ("requires", "ensures")
        and lower.step is None
        and callee.rsplit("#", 1)[0] == f"quantifier:{phase}:{owner}"
        and len(args) == len(lower.nodes[callee]["params"]) >= 2,
        "expected a direct quantified contract",
    )
    mode, at = range_shape.inspect_loop(lower.nodes, callee, phase)
    checked = mode == "checked"
    if checked:
        require(
            any(conjunct(c, node) for c in lower.nodes[owner][phase + "_graph"]),
            "checked forall must be a clause or conjunct",
        )
    high = args[1]
    require(
        literal(args[0])
        and (
            literal(high)
            or (
                high["kind"] == "binary"
                and high["op"] == "+"
                and literal(high["left"])
                and high["right"]["kind"] == "int"
                and high["right"]["value"] == "1"
            )
        ),
        "expected literal range bounds",
    )
    # Evaluate argument expressions once, even for an empty range.
    start, stop = [
        z3.simplify(lower.scalar(arg, env, "i64")).as_long() for arg in args[:2]
    ]
    require(
        LO <= start <= HI and LO <= stop <= HI and stop - start <= MAX_WIDTH,
        "range overflow or width limit",
    )
    captures = [lower.expr(arg, env) for arg in args[2:]]
    lower.expanded.update((callee, at["id"]))
    predicate = at[phase + "_graph"][0] if checked else at["body"]["tail"]
    universal = mode != "any"
    result = z3.BoolVal(universal)
    previous = lower.path
    # The validated loop increments only when index < stop <= i64::MAX.
    # A decisive predicate disables all later faults and trace events.
    for index in range(start, stop):
        local = {}
        values = [Term("i64", z3.IntVal(index)), *captures]
        for param, value in zip(at["params"], values, strict=True):
            bind(local, param, value)
        lower.path = z3.And(previous, result if universal else z3.Not(result))
        lower.step = Step(callee, at["id"], predicate["id"] if checked else None, index)
        try:
            test = lower.scalar(predicate, local, "bool")
            if checked:
                # A false root precondition excludes the input. A callee's
                # precondition, like any postcondition, must hold on entry.
                if phase == "ensures" or len(lower.stack) > 1:
                    lower.fail_if(z3.And(lower.path, z3.Not(test)))
                require(len(lower.events) < 64, "quantified contract event budget")
                lower.events.append((lower.path, lower.step.event(phase, "passed")))
            result = z3.And(result, test) if universal else z3.Or(result, test)
        finally:
            lower.path, lower.step = previous, None
    return Term("bool", result)
