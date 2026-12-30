"""Ask for another admitted tag or active payload after module verification."""

import z3

from body_proof import _check as solve
import variant_calls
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


def check(profile, nodes, root, module_status):
    row = dict(id=root, status="blocked", witness=None)
    if module_status != "proved":
        return row

    node = nodes[root]
    kind = node["return_type_id"]
    worker = variant_calls.Lowerer(nodes, profile.types)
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

    status, slots = solve(conditions, worker.slots)
    if status == "unsat":
        return dict(row, status="unique")
    if status != "sat":
        return dict(row, status="unknown")

    args = profile.witness(node, slots[:split])
    (alternative,) = profile.witness({"params": [node["result"]]}, slots[split:])
    actual = variant_unique_replay.replay(profile, nodes, root, args, alternative)
    require(actual != alternative, "indistinguishable alternative")
    witness = dict(args=args, actual=actual, alternative=alternative)
    return dict(row, status="ambiguous", witness=witness)
