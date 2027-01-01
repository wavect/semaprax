"""Directed scalar contract queries on two independently proved implementations."""

import re

import z3

import body_proof


NAMES = (
    "lost_input",
    "gained_input",
    "added_result",
    "removed_result",
    "before_ambiguous",
    "after_ambiguous",
    "changed_return",
    "shared_input",
)


def _aligned(left, right):
    """Both lowerings must refer to the same independent positional variables."""
    inputs = [*left.args, left.result]
    other = [*right.args, right.result]
    if len(inputs) != len(other) or len(inputs) > 5:
        raise ValueError("refinement arity mismatch")
    for i, (x, y) in enumerate(zip(inputs, other, strict=True)):
        if not (
            z3.is_const(x)
            and z3.is_const(y)
            and x.ctx == y.ctx == z3.main_ctx()
            and x.decl().kind() == z3.Z3_OP_UNINTERPRETED
            and (z3.is_bool(x) or (z3.is_bv(x) and x.size() == 64))
            and x.eq(y)
            and all(not x.eq(previous) for previous in inputs[:i])
        ):
            raise ValueError("unaligned refinement variable")
    for side in (left, right):
        predicates = (side.domain, side.permits, side.safe)
        if not (
            all(z3.is_bool(p) and p.ctx == z3.main_ctx() for p in predicates)
            and z3.is_expr(side.actual)
            and side.actual.ctx == z3.main_ctx()
            and side.actual.sort().eq(side.result.sort())
        ):
            raise ValueError("invalid refinement terms")


def _constant(symbol, text):
    if type(text) is str:
        if z3.is_bool(symbol):
            if text in ("true", "false"):
                return z3.BoolVal(text == "true")
        elif re.fullmatch(r"0|-?[1-9][0-9]{0,18}", text):
            number = int(text)
            if -(1 << 63) <= number < 1 << 63:
                return z3.BitVecVal(number, 64)
    raise ValueError("invalid refinement model scalar")


def _pin(symbol, text):
    return symbol == _constant(symbol, text)


def _query(name, conditions, args, result=None):
    symbols = list(args)
    if result is not None:
        symbols.append(result)
    # Each call uses the body proof limits and its own solver. Keep a timeout
    # local to one direction, including when rechecking the serialized model.
    status, model = body_proof._check(conditions, symbols)
    row = dict(name=name, status=status, arguments=None, value=None)
    if status in ("unsat", "unknown"):
        return row
    if status != "sat" or type(model) is not list or len(model) != len(symbols):
        raise ValueError("invalid refinement model")
    pins = [_pin(s, v) for s, v in zip(symbols, model, strict=True)]
    checked, _ = body_proof._check([*conditions, *pins], [])
    if checked == "unknown":
        row["status"] = "unknown"
        return row
    if checked != "sat":
        raise ValueError("refinement model did not replay")
    row["arguments"] = model[: len(args)]
    if result is not None:
        row["value"] = model[-1]
    return row


def _recover(rows, questions, args):
    """A pinned example can establish existence, never absence."""
    # A newly permitted result may also demonstrate that the new answer
    # is not unique. Try the symmetric pairing on the original contract.
    related = {
        "added_result": "after_ambiguous",
        "removed_result": "before_ambiguous",
        "after_ambiguous": "added_result",
        "before_ambiguous": "removed_result",
    }
    known = {row["name"]: row for row in rows if row["status"] == "sat"}
    for row, (conditions, result) in zip(rows, questions, strict=True):
        source = known.get(related.get(row["name"]))
        if row["status"] != "unknown" or source is None:
            continue
        # Substitute all variables before bit-blasting expensive operators.
        # Include every original condition, including safety and both domains.
        values = [*source["arguments"], source["value"]]
        bindings = [
            (sym, _constant(sym, val))
            for sym, val in zip([*args, result], values, strict=True)
        ]
        grounded = [z3.substitute(c, *bindings) for c in conditions]
        state, _ = body_proof._check(grounded, [])
        if state == "sat":
            row.update(
                status="sat",
                arguments=list(source["arguments"]),
                value=source["value"],
                recovered_from=source["name"],
            )


def _ambiguity(side):
    return [side.domain, side.safe, side.permits, side.actual != side.result]


def ambiguity(side, proposal=None):
    """Search after the body has proved over a nonempty admitted domain."""
    _aligned(side, side)
    conditions = _ambiguity(side)
    if proposal is None:
        row = _query("ambiguous", conditions, side.args, side.result)
        if row["status"] == "unknown":
            # The verified body supplies one permitted result on every
            # admitted input. Exclude a second one without expanding the
            # body again. Only the answer changes, never the arguments.
            other = z3.FreshConst(side.result.sort())
            permits_other = z3.substitute(side.permits, (side.result, other))
            status, _ = body_proof._check(
                [side.domain, side.permits, permits_other, side.result != other],
                [],
                direct_smt=True,
            )
            # A satisfiable pair has no replayed witness against the real
            # return. Keep the original inconclusive result in that case.
            if status == "unsat":
                row.update(status="unsat", recovered_from="independent_results")
        return row
    symbols = [*side.args, side.result]
    values = [*proposal["arguments"], proposal["value"]]
    bindings = [
        (symbol, _constant(symbol, value))
        for symbol, value in zip(symbols, values, strict=True)
    ]
    grounded = [z3.substitute(c, *bindings) for c in conditions]
    state, _ = body_proof._check(grounded, [])
    return dict(name="example", status=state, **proposal)


def only_example_changed(left, right, arguments):
    """Check that the demonstration leaves all other admitted returns intact."""
    _aligned(left, right)
    same = [_pin(sym, text) for sym, text in zip(left.args, arguments, strict=True)]
    if not same:
        return "unsat"
    return body_proof._check(
        [left.domain, z3.Not(z3.And(*same)), left.actual != right.actual], []
    )[0]


def compare(left, right):
    """Ask whether a distinguishing input or permitted answer exists per direction.

    Only call after proving each body safe and satisfying its own contract on
    a nonempty domain. Its actual answer then witnesses existence, so finding
    a distinct permitted answer is exactly a counterexample to uniqueness.
    """
    _aligned(left, right)
    shared = [left.domain, right.domain]
    questions = (
        ([left.domain, z3.Not(right.domain)], None),
        ([right.domain, z3.Not(left.domain)], None),
        ([*shared, right.permits, z3.Not(left.permits)], left.result),
        ([*shared, left.permits, z3.Not(right.permits)], left.result),
        *((_ambiguity(side), side.result) for side in (left, right)),
        ([*shared, left.safe, right.safe, left.actual != right.actual], None),
        (shared, None),
    )
    rows = [
        _query(name, conditions, left.args, result)
        for name, (conditions, result) in zip(NAMES, questions, strict=True)
    ]
    _recover(rows, questions, left.args)
    return rows
