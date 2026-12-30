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
    index: z3.ArithRef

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


def iterations(lower, start, stop):
    """Justify a complete expansion before assuming anything about its result."""
    from record_contracts import solve

    # This difference is a mathematical proof term. The checked program only
    # compares its bounds and increments the counter on the taken path.
    width = z3.simplify(stop - start)
    if z3.is_int_value(width):
        require(width.as_long() <= MAX_WIDTH, "range width limit")
        return max(0, width.as_long())
    # If an earlier expression faulted then control cannot reach the loop.
    # Those faults still have independent obligations in execution order.
    query = [*lower.range_facts, lower.path, width > MAX_WIDTH]
    query.extend(z3.Not(fault) for fault, _ in lower.faults)
    state, _, _ = solve(query, [])
    require(state == "unsat", "range width not proved")
    return MAX_WIDTH


def expand(lower, node, env):
    from record_contracts import bind, Term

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
    # Evaluate argument expressions once, even for an empty range.
    start, stop = [lower.scalar(arg, env, "i64") for arg in args[:2]]
    captures = [lower.expr(arg, env) for arg in args[2:]]
    lower.expanded.update((callee, at["id"]))
    predicate = at[phase + "_graph"][0] if checked else at["body"]["tail"]
    universal = mode != "any"
    result = z3.BoolVal(universal)
    previous = lower.path
    # The validated loop increments only when index < stop <= i64::MAX.
    # A decisive predicate disables all later faults and trace events.
    for offset in range(iterations(lower, start, stop)):
        index = z3.simplify(start + offset)
        active = index < stop
        local = {}
        values = [Term("i64", index), *captures]
        for param, value in zip(at["params"], values, strict=True):
            bind(local, param, value)
        lower.path = z3.And(previous, active, result if universal else z3.Not(result))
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
            # A padded slot is neutral for the fold and cannot produce a
            # fault or a trace event, even when its index exceeds i64::MAX.
            result = (
                z3.And(result, z3.Implies(active, test))
                if universal
                else z3.Or(result, z3.And(active, test))
            )
        finally:
            lower.path, lower.step = previous, None
    return Term("bool", result)
