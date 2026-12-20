"""Independent checked evaluator used to replay every solver witness.

It shares only the loaded expression tree with the SMT encoder. Integer ranges
are derived here from bit widths, evaluation is left to right, `&&`/`||` skip
their right operand when the left decides, and an out-of-range `+ - *` or
unary `-` is a fault rather than a wrapped value.
"""

_WIDTH = {"i64": (64, True), "i32": (32, True), "u8": (8, False), "usize": (64, False)}


def bounds(ty):
    bits, signed = _WIDTH[ty]
    if signed:
        return -(1 << (bits - 1)), (1 << (bits - 1)) - 1
    return 0, (1 << bits) - 1


class Fault(Exception):
    def __init__(self, expr_id, kind):
        super().__init__(f"{kind} at {expr_id}")
        self.expr_id, self.kind = expr_id, kind


def _checked(e, value):
    lo, hi = bounds(e.ty)
    if not lo <= value <= hi:
        raise Fault(e.id, "overflow")
    return value


def evaluate(e, env, trace=None):
    k = e.kind
    if k == "lit":
        return e.value
    if k == "var":
        return env[e.name]
    if k == "proj":
        return evaluate(e.kids[0], env, trace)[e.field]
    if k == "un":
        value = evaluate(e.kids[0], env, trace)
        return (not value) if e.op == "!" else _checked(e, -value)
    if k == "bin":
        op = e.op
        if op in ("&&", "||"):
            left = evaluate(e.kids[0], env, trace)
            if left is (op == "||"):
                if trace is not None:
                    trace.add((e.id, "short_circuit"))
                return left
            return evaluate(e.kids[1], env, trace)
        a = evaluate(e.kids[0], env, trace)
        b = evaluate(e.kids[1], env, trace)
        if op == "+":
            return _checked(e, a + b)
        if op == "-":
            return _checked(e, a - b)
        if op == "*":
            return _checked(e, a * b)
        return {"==": a == b, "!=": a != b, "<": a < b, "<=": a <= b, ">": a > b, ">=": a >= b}[op]
    if k == "if":
        condition = evaluate(e.kids[0], env, trace)
        if trace is not None:
            trace.add((e.id, "then" if condition else "else"))
        return evaluate(e.kids[1] if condition else e.kids[2], env, trace)
    if k == "let":
        inner = dict(env)
        inner[e.name] = evaluate(e.kids[0], env, trace)
        return evaluate(e.kids[1], inner, trace)
    if k == "rec":
        return {fid: evaluate(kid, env, trace) for fid, kid in zip(e.field, e.kids)}
    raise ValueError(k)


def run_clauses(clauses, env):
    """Ordered clause evaluation; the first non-true clause decides (sticky)."""
    for slot, expr in clauses:
        try:
            value = evaluate(expr, env)
        except Fault as fault:
            return {"outcome": "fault", "clause": slot, "expression": fault.expr_id, "fault": fault.kind}
        if value is not True:
            return {"outcome": "rejected", "clause": slot, "expression": expr.id}
    return {"outcome": "accepted"}


def run_body(body, env, trace=None):
    try:
        return {"outcome": "value", "value": evaluate(body, env, trace)}
    except Fault as fault:
        return {"outcome": "fault", "expression": fault.expr_id, "fault": fault.kind}
