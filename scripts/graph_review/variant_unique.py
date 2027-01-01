"""Ask for another admitted tag or active payload after module verification."""

import z3

from body_proof import _check as solve
import variant_unique_replay
from regression import require


def differs(cases, actual, alternative):
    # Raw tags have multiple encodings. Compare normalized tags and only
    # fields observable under the active constructor.
    differences = [actual.tag != alternative.tag]
    for index, fields in enumerate(cases.values()):
        for field in fields:
            differences.append(
                z3.And(
                    actual.tag == index,
                    actual.fields[field] != alternative.fields[field],
                )
            )
    return z3.Or(*differences)


def _contract_pair(profile, nodes, root, worker):
    # Induction already proved domain, safety and existence. A summary is
    # not an execution, so compare two independent *allowed* answers.
    # No call edge or recursive body is lowered in this query.
    node = nodes[root]
    kind = node["return_type_id"]
    worker.stack.append(root)
    env, conditions = {}, []
    for i, binding in enumerate(node["params"]):
        worker.binding(binding, env, worker.argument(i, binding["type_id"]))
    for clause in node["requires_graph"]:
        value, safe = worker.expr(clause, env, "bool")
        conditions.extend((safe, value))

    start = len(worker.slots)
    first = worker.argument(0, kind)
    middle = len(worker.slots)
    second = worker.argument(1, kind)
    # Only the fresh result slots are renamed. Inputs, including fields
    # with the same type as a result field, stay shared in both predicates.
    rename = list(zip(worker.slots[start:middle], worker.slots[middle:], strict=True))
    worker.binding(node["result"], env, first)
    for clause in node["ensures_graph"]:
        value, safe = worker.expr(clause, env, "bool")
        accepted = z3.And(safe, value)
        conditions.extend((accepted, z3.substitute(accepted, *rename)))
    conditions.append(differs(profile.types[kind][1], first, second))
    return conditions, start


def check(profile, nodes, root, module_status, *, inductive=False):
    row = dict(id=root, status="blocked", witness=None)
    if module_status != "proved":
        return row

    node = nodes[root]
    worker = profile.lowerer(nodes)
    if inductive:
        conditions, split = _contract_pair(profile, nodes, root, worker)
    else:
        conditions, split = _body_and_alternative(profile, nodes, root, worker)

    status, slots = solve(conditions, worker.slots)
    if status == "unsat":
        return dict(row, status="unique")
    if status != "sat":
        return dict(row, status="unknown")

    args = profile.witness(node, slots[:split])
    if inductive:
        answers = profile.witness({"params": [node["result"]] * 2}, slots[split:])
        variant_unique_replay.replay_pair(profile, nodes, root, args, answers)
        return dict(row, status="ambiguous", witness=dict(args=args, answers=answers))

    (alternative,) = profile.witness({"params": [node["result"]]}, slots[split:])
    actual = variant_unique_replay.replay(profile, nodes, root, args, alternative)
    require(actual != alternative, "indistinguishable alternative")
    witness = dict(args=args, actual=actual, alternative=alternative)
    return dict(row, status="ambiguous", witness=witness)


def _body_and_alternative(profile, nodes, root, worker):
    node = nodes[root]
    kind = node["return_type_id"]
    terms = worker.function(root)
    split = len(worker.slots)
    # Allocate fresh slots AFTER the arguments. Rebind the declaration's
    # result, never substitute into the body or any shared input subterm.
    answer = worker.argument(len(terms.args), kind)
    worker.stack.append(root)
    env = {}
    for binding, value in zip(node["params"], terms.args, strict=True):
        worker.binding(binding, env, value)
    worker.binding(node["result"], env, answer)
    conditions = [terms.body[1]]
    for value, safe in (*terms.pre, *terms.post):
        conditions.extend((safe, value))
    for clause in node["ensures_graph"]:
        value, safe = worker.expr(clause, env, "bool")
        conditions.extend((safe, value))
    conditions.append(differs(profile.types[kind][1], terms.body[0], answer))
    return conditions, split
