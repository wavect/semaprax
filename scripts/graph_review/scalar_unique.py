"""Check whether two scalar results can satisfy one proved contract."""

import z3

from body_proof import _check as solve
import call_eval
import call_terms
from regression import require


def replay(nodes, root, args, answers, *, bitwise):
    """Check membership of each answer without evaluating the original body."""
    require(len(answers) == 2 and answers[0] != answers[1], "expected two answers")
    kind = nodes[root]["return_type_id"]
    for answer in answers:
        # Keep the original argument bindings and ordered contracts. Replacing
        # only the root body is safe here because lowering rejects re-entry
        # from a contract, including re-entry through a helper.
        value = call_eval.Evaluator(nodes).argument(kind, answer)
        literal = dict(
            type_id=kind,
            ownership_mode="value",
            kind="bool" if kind == "bool" else "int",
            value=value if kind == "bool" else answer,
        )
        trial = {**nodes, root: dict(nodes[root], body=literal)}
        worker = call_eval.BitwiseEvaluator(trial) if bitwise else None
        observed = call_eval.evaluate(trial, root, args, worker=worker)
        require(
            observed["outcome"] == dict(kind="returned", value=value),
            "scalar answer failed contract replay",
        )


def check(nodes, root, module_status, *, bitwise):
    row = dict(id=root, status="blocked", witness=None)
    if module_status != "proved":
        return row

    node = nodes[root]
    worker = call_terms.Lowerer(nodes, allow_bitwise=bitwise)
    worker.stack.append(root)
    env, args, conditions = {}, [], []
    for i, binding in enumerate(node["params"]):
        arg = worker.argument(i, binding["type_id"])
        worker.binding(binding, env, arg)
        args.append(arg)
    for clause in node["requires_graph"]:
        value, safe = worker.expr(clause, env, "bool")
        conditions.extend((safe, value))

    # Allocate distinct symbols after the shared inputs. Substitute only
    # the free result, never the body term (which may equal an input).
    kind = node["return_type_id"]
    left = worker.argument(len(args), kind)
    right = worker.argument(len(args) + 1, kind)
    worker.binding(node["result"], env, left)
    for clause in node["ensures_graph"]:
        value, safe = worker.expr(clause, env, "bool")
        accepted = z3.And(safe, value)
        conditions.extend((accepted, z3.substitute(accepted, (left, right))))
    conditions.append(left != right)
    status, values = solve(conditions, [*args, left, right], direct_smt=True)
    if status == "unsat":
        return dict(row, status="unique")
    if status != "sat":
        return dict(row, status="unknown")

    witness = dict(args=values[:-2], answers=values[-2:])
    replay(nodes, root, **witness, bitwise=bitwise)
    return dict(row, status="ambiguous", witness=witness)
