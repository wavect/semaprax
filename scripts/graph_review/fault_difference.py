"""Compare safe concrete returns of two already-proved scalar bodies."""

from pathlib import Path
import tempfile

import z3
import body_proof
import call_terms
import contract_exercise
import prove_calls
import regression
from regression import require


def _value(term, args, values):
    constants = []
    for arg, value in zip(args, values, strict=True):
        if z3.is_bool(arg):
            require(value in ("true", "false"), "invalid boolean witness")
            constants.append(z3.BoolVal(value == "true"))
        else:
            number = int(value)
            require(
                str(number) == value and -(1 << 63) <= number < (1 << 63),
                "invalid integer witness",
            )
            constants.append(z3.BitVecVal(number, 64))
    result = (
        z3.simplify(z3.substitute(term, *zip(args, constants)))
        if args
        else z3.simplify(term)
    )
    if z3.is_true(result):
        return "true"
    if z3.is_false(result):
        return "false"
    require(z3.is_bv_value(result) and result.size() == 64, "nonconcrete result")
    number = result.as_long()
    return str(number if number < 1 << 63 else number - (1 << 64))


def compare(compiler, before, after, original, candidate, target, binary):
    """Return equivalent, replayed different, or inconclusive.

    The caller binds both freshly checked graphs to the same compiler and
    proves them before asking for a distinguishing input.
    """
    compiler = Path(compiler)
    require(
        type(before) is bytes and type(after) is bytes and type(target) is str,
        "invalid comparison input",
    )
    left, right = (
        contract_exercise.inventory(original),
        contract_exercise.inventory(candidate),
    )
    require(
        left.keys() == right.keys() and target in left, "changed callable inventory"
    )
    a, b = left[target], right[target]
    try:
        words = prove_calls.uses_bitwise(left) or prove_calls.uses_bitwise(right)
        x = call_terms.lower(left, target, allow_bitwise=words)
        y = call_terms.lower(right, target, allow_bitwise=words)
        require(
            len(x.args) == len(y.args)
            and all(z3.eq(p, q) for p, q in zip(x.args, y.args)),
            "symbolic argument drift",
        )
        conditions = [part for pair in x.pre for part in (pair[1], pair[0])]
        conditions += [part for pair in y.pre for part in (pair[1], pair[0])]
        conditions += [x.body[1], y.body[1], x.body[0] != y.body[0]]
        status, args = body_proof._check(conditions, x.args)
    except (ValueError, KeyError, TypeError, RecursionError, z3.Z3Exception):
        return {"status": "inconclusive", "reason": "unsupported_or_limit"}
    if status == "unsat":
        return {"status": "equivalent"}
    if status != "sat":
        return {"status": "inconclusive", "reason": "solver_unknown"}
    predicted = [_value(x.body[0], x.args, args), _value(y.body[0], y.args, args)]
    require(predicted[0] != predicted[1], "solver witness disagreement")
    observed = []
    with tempfile.TemporaryDirectory(prefix="fault-difference-") as directory:
        work = Path(directory)
        for source, graph, node, nodes in (
            (before, original, a, left),
            (after, candidate, b, right),
        ):
            revision = graph["revision"]
            if "template" in node:
                source, revision, node, _ = contract_exercise.concrete_caller(
                    compiler, source, binary, nodes, node
                )
            (work / "probe.spx").write_bytes(source)
            observed.append(
                regression.evaluate(
                    compiler, work, source, {"revision": revision}, node, args
                )
            )
    for item, expected in zip(observed, predicted, strict=True):
        outcome = item["outcome"]
        if outcome["kind"] in ("fuel_exhausted", "call_depth_exceeded"):
            return {"status": "inconclusive", "reason": outcome["kind"]}
        require(
            outcome["kind"] == "returned" and outcome["value"] == expected,
            "interpreter and solver disagree",
        )
    return {
        "status": "different",
        "args": args,
        "before": {"value": predicted[0], "interpreter": observed[0]["interpreter"]},
        "after": {"value": predicted[1], "interpreter": observed[1]["interpreter"]},
    }
