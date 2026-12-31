"""Bounded, fail-closed proof of ordered checked scalar function obligations."""

import z3
import body_terms

MAX_CLAUSES = 8
TIMEOUT_MS = 1000
RESOURCE_LIMIT = 100000


def _item(phase, index, status, reason, args=None):
    return dict(phase=phase, index=index, status=status, reason=reason, args=args)


def _obviously_false(term):
    if not z3.is_not(term):
        return z3.is_false(term)
    inner = term.arg(0)
    # A block or binary expression with two trivially safe parts. Inspect
    # only these direct children, never simplify an arithmetic condition.
    if z3.is_and(inner):
        return (
            inner.num_args() == 2
            and z3.is_true(inner.arg(0))
            and z3.is_true(inner.arg(1))
        )
    if not z3.is_eq(inner):
        return z3.is_true(inner)
    # Equality of lowered values says nothing about evaluation safety.
    # Those obligations are checked separately, in source order.
    left, right = inner.arg(0), inner.arg(1)
    scalar = z3.is_bool(left) or (z3.is_bv(left) and left.size() == 64)
    return scalar and z3.eq(left, right)


def _negates_premise(conditions):
    # At most two terms per requires/ensures plus the body's safety.
    if not 2 <= len(conditions) <= 4 * MAX_CLAUSES + 1 or not z3.is_not(conditions[-1]):
        return False
    premise = conditions[-1].arg(0)
    return any(z3.eq(conditions[i], premise) for i in range(len(conditions) - 1))


def _check(conditions, args, *, direct_smt=False):
    try:
        # Validate the entire input before considering any shortcut so
        # malformed or foreign-context terms still fail closed.
        if isinstance(conditions, (tuple, list)) and all(
            z3.is_bool(c) and c.ctx == z3.main_ctx() for c in conditions
        ):
            if any(_obviously_false(c) for c in conditions) or _negates_premise(
                conditions
            ):
                return "unsat", None
        if direct_smt:
            return _solve(conditions, args, direct_smt=True)
        return _solve(conditions, args)
    except (z3.Z3Exception, TypeError, ValueError):
        return "unknown", None


def _solve(conditions, args, *, direct_smt=False):
    solver = z3.Tactic("smt").solver() if direct_smt else z3.Solver()
    solver.set(timeout=TIMEOUT_MS, rlimit=RESOURCE_LIMIT, random_seed=0)
    solver.add(*conditions)
    result = solver.check()
    if result == z3.unsat:
        return "unsat", None
    if result != z3.sat:
        return "unknown", None
    model = solver.model()
    values = []
    for arg in args:
        value = model.eval(arg, model_completion=True)
        if z3.is_bool(arg):
            values.append("true" if z3.is_true(value) else "false")
        elif z3.is_bv(arg) and arg.size() in (8, 32, 64) and z3.is_bv_value(value):
            n = value.as_long()
            values.append(
                str(
                    n
                    if str(arg).endswith("u") or n < 2 ** (arg.size() - 1)
                    else n - 2 ** arg.size()
                )
            )
        else:
            return "unknown", None
    return "sat", values


def _word_fault(node, item):
    # The symbolic safety predicate covers both operand arithmetic and
    # the count check. Only concrete, ordered evaluation selects the fault.
    import call_eval

    root = node["id"]
    nodes = {root: node}
    observed = call_eval.evaluate(
        nodes, root, item["args"], worker=call_eval.BitwiseEvaluator(nodes)
    )
    site = observed["failure"]
    if not site or (site["function"], site["phase"], site["index"]) != (
        root,
        item["phase"],
        item["index"],
    ):
        raise ValueError("word witness did not reproduce the failing obligation")
    domain = observed["outcome"]["status"]["domain_id"]
    if domain == "semaprax.convert.v1":
        return "conversion"
    if domain == "semaprax.arithmetic.v1":
        return "arithmetic"
    raise ValueError("expected an evaluation fault")


def prove(node, *, allow_bitwise=False):
    pre = node.get("requires_graph", [])
    post = node.get("ensures_graph", [])
    pre = pre if isinstance(pre, list) else []
    post = post if isinstance(post, list) else []
    slots = [("requires", i) for i in range(len(pre))]
    slots += [("domain", 0), ("body", 0)]
    slots += [("ensures", i) for i in range(len(post))]
    result = {"id": node["id"], "status": "incomplete", "obligations": []}
    out = result["obligations"]
    try:
        if len(pre) > MAX_CLAUSES or len(post) > MAX_CLAUSES:
            raise ValueError("clause limit")
        terms = (
            body_terms.lower(node, allow_bitwise=True)
            if allow_bitwise
            else body_terms.lower(node)
        )
        if len(terms.pre) != len(pre) or len(terms.post) != len(post):
            raise ValueError("clause mismatch")
    except (ValueError, TypeError, KeyError, AttributeError, z3.Z3Exception):
        result["obligations"] = [
            _item(p, i, "incomplete", "unsupported") for p, i in slots
        ]
        return result

    assumptions = []
    blocked = False
    for index, (value, safe) in enumerate(terms.pre):
        if blocked:
            out.append(_item("requires", index, "blocked", "earlier obligation"))
            continue
        state, witness = _check(assumptions + [z3.Not(safe)], terms.args)
        if state == "unsat":
            out.append(_item("requires", index, "proved", "safe"))
            assumptions.extend([safe, value])
        else:
            out.append(
                _item(
                    "requires",
                    index,
                    "refuted" if state == "sat" else "incomplete",
                    "arithmetic" if state == "sat" else "solver unknown",
                    witness,
                )
            )
            blocked = True

    if blocked:
        out.append(_item("domain", 0, "blocked", "earlier obligation"))
    else:
        state, witness = _check(assumptions, terms.args)
        if state == "sat":
            out.append(_item("domain", 0, "proved", "satisfiable", witness))
        else:
            out.append(
                _item(
                    "domain",
                    0,
                    "incomplete",
                    "impossible preconditions"
                    if state == "unsat"
                    else "solver unknown",
                )
            )
            blocked = True

    if blocked:
        out.append(_item("body", 0, "blocked", "earlier obligation"))
    else:
        value, safe = terms.body
        state, witness = _check(assumptions + [z3.Not(safe)], terms.args)
        if state == "unsat":
            out.append(_item("body", 0, "proved", "safe"))
            assumptions.append(safe)
        else:
            out.append(
                _item(
                    "body",
                    0,
                    "refuted" if state == "sat" else "incomplete",
                    "arithmetic" if state == "sat" else "solver unknown",
                    witness,
                )
            )
            blocked = True

    for index, (value, safe) in enumerate(terms.post):
        if blocked:
            out.append(_item("ensures", index, "blocked", "earlier obligation"))
            continue
        state, witness = _check(assumptions + [z3.Not(safe)], terms.args)
        if state == "unsat":
            state, witness = _check(assumptions + [safe, z3.Not(value)], terms.args)
            reason = "postcondition"
        else:
            reason = "arithmetic"
        if state == "unsat":
            out.append(_item("ensures", index, "proved", "holds"))
            assumptions.extend([safe, value])
        else:
            out.append(
                _item(
                    "ensures",
                    index,
                    "refuted" if state == "sat" else "incomplete",
                    reason if state == "sat" else "solver unknown",
                    witness,
                )
            )
            blocked = True
    if allow_bitwise:
        for item in out:
            if item["status"] == "refuted" and item["reason"] == "arithmetic":
                item["reason"] = _word_fault(node, item)
    if any(item["status"] == "refuted" for item in out):
        result["status"] = "refuted"
    elif post and all(item["status"] == "proved" for item in out):
        result["status"] = "proved"
    return result
