"""Lower a bounded, pure checked-function graph into Z3 terms.

At most four i64 or bool parameters, immutable lets, conditionals and the listed scalar
operators are admitted. At most 512 expressions, 64 bindings, 32 clauses per
phase, and 80 levels of nesting are accepted. This module does not solve.
The safe term describes whether evaluation completes without arithmetic or conversion failure;
callers must combine clause truth, safety and execution order themselves.
"""

from dataclasses import dataclass
import re
import z3

LO, HI = -(1 << 63), (1 << 63) - 1
INTEGER_CASTS = {
    "core.num.usize_from_i64": ("i64", "usize"),
    "core.num.i64_from_usize": ("usize", "i64"),
    "core.num.u8_from_i64": ("i64", "u8"),
    "core.num.i64_from_u8": ("u8", "i64"),
    "core.num.usize_from_u8": ("u8", "usize"),
    "core.num.i64_from_i32": ("i32", "i64"),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def magnitude(value, depth=0):
    # Push magnitude through at most two selections (e.g. a signed
    # clamp). This exposes constant arms without splitting solver queries
    # or duplicating the safety checks of either operand.
    if depth < 2 and z3.is_app_of(value, z3.Z3_OP_ITE):
        return z3.If(
            value.arg(0),
            magnitude(value.arg(1), depth + 1),
            magnitude(value.arg(2), depth + 1),
        )
    return z3.If(value < 0, -value, value)


@dataclass
class Terms:
    args: list
    pre: list
    body: tuple
    post: list
    preferred_body_inputs: object | None = None


class Lowerer:
    value_types = ("i64", "i32", "u8", "usize", "bool")
    select = staticmethod(z3.If)

    def __init__(self, *, allow_bitwise=False):
        self.allow_bitwise = allow_bitwise
        # Keep strong AST references. Every recorded bound holds for the
        # bit-vector value itself, independent of path and operand safety.
        self.ranges = {}
        self.count = 0
        self.bindings = set()

    def bounds(self, term):
        if z3.is_bv_value(term):
            n = term.as_signed_long()
            return n, n
        return self.ranges.get(term, (LO, HI))

    def bitwise(self, e, expected, sub):
        from call_eval import BITWISE_ARITY

        args = e.get("args")
        name = e.get("callee")
        require(
            expected == "i64"
            and type(args) is list
            and type(name) is str
            and name in BITWISE_ARITY
            and len(args) == BITWISE_ARITY[name],
            "invalid bitwise call",
        )
        a, sa = sub(args[0], "i64")
        if name == "core.num.i64_bit_not":
            return ~a, sa
        if name == "core.num.i64_abs":
            # Bit-vector negation wraps at MIN. The language traps instead.
            return magnitude(a), z3.And(sa, a != LO)
        b, sb = sub(args[1], "i64")
        if name in ("core.num.i64_min", "core.num.i64_max"):
            # Signed comparisons select the result. Both operands are eager.
            def select(x):
                outside = x > b if name == "core.num.i64_min" else x < b
                return z3.If(outside, b, x)

            # Distribute over one prior selection so the comparison uses
            # the underlying value directly, including for variable bounds.
            if z3.is_app_of(a, z3.Z3_OP_ITE):
                value = z3.If(a.arg(0), select(a.arg(1)), select(a.arg(2)))
            else:
                value = select(a)
            return value, z3.And(sa, sb)
        if name in ("core.num.i64_shl", "core.num.i64_shr", "core.num.i64_ushr"):
            # Z3 defines even out-of-range shifts. SEMAPRAX rejects them.
            # An unsigned bound excludes all negative signed counts too.
            safe = z3.And(sa, sb, z3.ULT(b, 64))
            if name == "core.num.i64_shl":
                return a << b, safe
            if name == "core.num.i64_shr":
                return a >> b, safe
            return z3.LShR(a, b), safe
        al, ah = self.bounds(a)
        bl, bh = self.bounds(b)
        if name == "core.num.i64_bit_and":
            value = a & b
            # Any nonnegative operand clears the sign bit. AND can only
            # remove more of its set bits.
            if al >= 0 or bl >= 0:
                self.ranges[value] = (
                    0,
                    min(ah if al >= 0 else HI, bh if bl >= 0 else HI),
                )
        else:
            require(
                name in ("core.num.i64_bit_or", "core.num.i64_bit_xor"),
                "invalid word operation",
            )
            value = a | b if name == "core.num.i64_bit_or" else a ^ b
            if al >= 0 and bl >= 0:
                self.ranges[value] = (0, (1 << max(ah, bh).bit_length()) - 1)
        return value, z3.And(sa, sb)

    def bounded_arithmetic(self, op, a, b):
        # The extrema of a bilinear product on a rectangle occur at its
        # corners. Use unbounded Python integers for the bounds themselves.
        al, ah = self.bounds(a)
        bl, bh = self.bounds(b)
        if op == "*":
            corners = (al * bl, al * bh, ah * bl, ah * bh)
            low, high = min(corners), max(corners)
        elif op == "+":
            low, high = al + bl, ah + bh
        else:
            low, high = al - bh, ah - bl
        if LO <= low <= high <= HI:
            value = a * b if op == "*" else a + b if op == "+" else a - b
            self.ranges[value] = (low, high)
            return value
        return None

    def binding(self, b, env, value):
        require(
            type(b) is dict
            and type(b.get("id")) is str
            and b["id"]
            and b["id"] not in self.bindings
            and b.get("ownership_mode") == "value"
            and b.get("type_id") in self.value_types,
            "invalid binding",
        )
        require(len(self.bindings) < 64, "binding limit")
        self.bindings.add(b["id"])
        env[b["id"]] = (b["type_id"], value)

    def expr(self, e, env, expected, depth=0):
        self.count += 1
        require(
            self.count <= 512
            and depth <= 80
            and type(e) is dict
            and e.get("type_id") == expected
            and e.get("ownership_mode") == "value",
            "invalid or excessive expression",
        )

        def sub(x, t, scope=env):
            return self.expr(x, scope, t, depth + 1)

        k = e.get("kind")
        ok = z3.BoolVal(True)
        if k == "int":
            v = e.get("value")
            require(
                expected == "i64"
                and type(v) is str
                and len(v) <= 20
                and re.fullmatch(r"0|-?[1-9][0-9]*", v) is not None,
                "invalid integer",
            )
            n = int(v)
            require(LO <= n <= HI, "integer out of range")
            return z3.BitVecVal(n, 64), ok
        if k in ("uint8", "usize"):
            value = e.get("value")
            width = 8 if k == "uint8" else 64
            require(
                expected == ("u8" if k == "uint8" else "usize")
                and (
                    (type(value) is int and k == "uint8")
                    or (
                        type(value) is str
                        and k == "usize"
                        and re.fullmatch(r"0|[1-9][0-9]*", value)
                    )
                )
                and 0 <= int(value) < (1 << width),
                "invalid unsigned literal",
            )
            return z3.BitVecVal(int(value), width), ok
        if k == "int32":
            value = e.get("value")
            require(
                expected == "i32"
                and type(value) is int
                and -(1 << 31) <= value < (1 << 31),
                "invalid i32",
            )
            return z3.BitVecVal(value, 32), ok
        if k == "bool":
            require(
                expected == "bool" and type(e.get("value")) is bool, "invalid boolean"
            )
            return z3.BoolVal(e["value"]), ok
        if k == "place":
            p = e.get("place")
            require(
                type(p) is dict
                and p.get("projections") == []
                and type(p.get("root")) is str
                and p["root"] in env
                and env[p["root"]][0] == expected,
                "invalid place",
            )
            return env[p["root"]][1], ok
        if k == "unary":
            op = e.get("op")
            require(
                (op == "-" and expected in ("i64", "i32"))
                or (op == "!" and expected == "bool"),
                "invalid unary",
            )
            a, sa = sub(e["value"], expected)
            return (
                (-a, z3.And(sa, a != z3.BitVecVal(-(1 << (a.size() - 1)), a.size())))
                if op == "-"
                else (z3.Not(a), sa)
            )
        if k == "if":
            c, sc = sub(e["condition"], "bool")
            a, sa = sub(e["then"], expected)
            b, sb = sub(e["else"], expected)
            return self.select(c, a, b), z3.And(sc, z3.If(c, sa, sb))
        if k == "block":
            statements = e.get("statements")
            require(type(statements) is list and len(statements) <= 64, "invalid block")
            scope = dict(env)
            safe = ok
            for stmt in statements:
                require(
                    type(stmt) is dict
                    and stmt.get("kind") == "let"
                    and stmt.get("mutable", False) is False
                    and type(stmt.get("binding")) is dict,
                    "unsupported statement",
                )
                b = stmt["binding"]
                t = b.get("type_id")
                require(t in self.value_types, "invalid local type")
                v, s = sub(stmt["value"], t, scope)
                safe = z3.And(safe, s)
                self.binding(b, scope, v)
            v, s = sub(e["tail"], expected, scope)
            return v, z3.And(safe, s)
        if k == "call" and e.get("callee") in INTEGER_CASTS:
            src, dst = INTEGER_CASTS[e["callee"]]
            require(
                expected == dst and type(e.get("args")) is list and len(e["args"]) == 1,
                "invalid integer conversion",
            )
            value, safe = sub(e["args"][0], src)
            if src == "i64" and dst == "usize":
                return value, z3.And(safe, value >= 0)
            if src == "usize" and dst == "i64":
                return value, z3.And(safe, z3.ULE(value, (1 << 63) - 1))
            if src == "i64" and dst == "u8":
                return z3.Extract(7, 0, value), z3.And(safe, value >= 0, value <= 255)
            return (
                z3.SignExt(32, value) if src == "i32" else z3.ZeroExt(56, value)
            ), safe
        if k == "call" and self.allow_bitwise:
            return self.bitwise(e, expected, sub)
        require(k == "binary", "unsupported expression")
        op = e.get("op")
        if op in ("+", "-", "*", "/", "%"):
            require(
                expected in ("i64", "i32", "u8", "usize"), "invalid arithmetic type"
            )
            t = expected
        elif op in ("&&", "||"):
            require(expected == "bool", "invalid logical type")
            t = "bool"
        elif op in ("<", "<=", ">", ">=", "==", "!="):
            require(
                expected == "bool" and type(e.get("left")) is dict, "invalid comparison"
            )
            t = e["left"].get("type_id")
            require(
                t in ("i64", "i32", "u8", "usize", "bool")
                and (t != "bool" or op in ("==", "!=")),
                "invalid comparison type",
            )
        else:
            raise ValueError("unsupported operator")
        a, sa = sub(e["left"], t)
        b, sb = sub(e["right"], t)
        if op in ("&&", "||"):
            return (
                z3.And(a, b) if op == "&&" else z3.Or(a, b),
                z3.And(sa, z3.Implies(a if op == "&&" else z3.Not(a), sb)),
            )
        safe = z3.And(sa, sb)
        if t in ("u8", "usize"):
            if op in ("+", "-", "*"):
                width = a.size()
                wa, wb = z3.ZeroExt(width, a), z3.ZeroExt(width, b)
                wide = {
                    "+": lambda: wa + wb,
                    "-": lambda: wa - wb,
                    "*": lambda: wa * wb,
                }[op]()
                value = {"+": lambda: a + b, "-": lambda: a - b, "*": lambda: a * b}[
                    op
                ]()
                return value, z3.And(safe, wide == z3.ZeroExt(width, value))
            if op in ("/", "%"):
                return (z3.UDiv(a, b) if op == "/" else z3.URem(a, b)), z3.And(
                    safe, b != 0
                )
            if op in ("<", "<=", ">", ">="):
                return {"<": z3.ULT, "<=": z3.ULE, ">": z3.UGT, ">=": z3.UGE}[op](
                    a, b
                ), safe
        if t == "i32" and op in ("+", "-", "*"):
            wide_a, wide_b = z3.SignExt(32, a), z3.SignExt(32, b)
            wide = {
                "+": lambda: wide_a + wide_b,
                "-": lambda: wide_a - wide_b,
                "*": lambda: wide_a * wide_b,
            }[op]()
            value = {"+": lambda: a + b, "-": lambda: a - b, "*": lambda: a * b}[op]()
            return value, z3.And(safe, wide == z3.SignExt(32, value))
        if t == "i32" and op in ("/", "%"):
            valid = z3.And(
                b != 0, z3.Not(z3.And(a == z3.BitVecVal(-(1 << 31), 32), b == -1))
            )
            return (a / b if op == "/" else z3.SRem(a, b)), z3.And(safe, valid)
        if self.allow_bitwise and self.ranges and op in ("+", "-", "*"):
            bounded = self.bounded_arithmetic(op, a, b)
            if bounded is not None:
                return bounded, safe
        if op in ("+", "-") and z3.is_bv_value(b):
            # Compute the offset as a mathematical integer. In particular,
            # subtracting MIN adds 2**63, so only negative inputs are safe.
            offset = b.as_signed_long() * (1 if op == "+" else -1)
            if offset == 0:
                return a, safe
            fits = a <= HI - offset if offset > 0 else a >= LO - offset
            return (a + b if op == "+" else a - b), z3.And(safe, fits)
        if op in ("+", "-", "*"):
            wide_a, wide_b = z3.SignExt(64, a), z3.SignExt(64, b)
            wide = {
                "+": lambda: wide_a + wide_b,
                "-": lambda: wide_a - wide_b,
                "*": lambda: wide_a * wide_b,
            }[op]()
            value = {"+": lambda: a + b, "-": lambda: a - b, "*": lambda: a * b}[op]()
            return value, z3.And(safe, wide == z3.SignExt(64, value))
        if op in ("/", "%"):
            valid = z3.And(b != 0, z3.Not(z3.And(a == z3.BitVecVal(LO, 64), b == -1)))
            # A defined zero dividend has zero quotient and remainder. Keep
            # both operands' safety and the divisor check even in this case.
            if z3.is_bv_value(a) and a.as_long() == 0:
                return a, z3.And(safe, valid)
            # Syntactically identical terms have equal values when defined.
            # Their evaluation conditions can still differ (e.g. unused lets).
            if z3.eq(a, b):
                return z3.BitVecVal(1 if op == "/" else 0, 64), z3.And(safe, valid)
            # For ±1 only divisors ±1 yield a nonzero quotient. Recognize
            # literal negation without simplifying arbitrary operand trees.
            literal = a.arg(0) if z3.is_app_of(a, z3.Z3_OP_BNEG) else a
            if z3.is_bv_value(literal) and abs(literal.as_signed_long()) == 1:
                if op == "/":
                    value = z3.If(b == 1, a, z3.If(b == -1, -a, 0))
                else:
                    value = z3.If(z3.Or(b == 1, b == -1), 0, a)
                return value, z3.And(safe, valid)
            return (a / b if op == "/" else z3.SRem(a, b)), z3.And(safe, valid)
        return self.comparison(op, a, b), safe

    def comparison(self, op, a, b):
        return {
            "<": lambda: a < b,
            "<=": lambda: a <= b,
            ">": lambda: a > b,
            ">=": lambda: a >= b,
            "==": lambda: a == b,
            "!=": lambda: a != b,
        }[op]()


def lower(node, *, allow_bitwise=False):
    try:
        require(
            type(node) is dict
            and node.get("kind") == "function"
            and node.get("effects") == []
            and type(node.get("params")) is list
            and len(node["params"]) <= 4,
            "invalid function",
        )
        worker, env, args = Lowerer(allow_bitwise=allow_bitwise), {}, []
        for p in node["params"]:
            require(
                type(p) is dict
                and p.get("type_id") in ("i64", "i32", "u8", "usize", "bool"),
                "invalid parameter",
            )
            value = (
                z3.BitVec(
                    f"x{len(args)}{'u' if p['type_id'] in ('u8', 'usize') else ''}",
                    {"i32": 32, "i64": 64, "u8": 8, "usize": 64}[p["type_id"]],
                )
                if p["type_id"] in ("i64", "i32", "u8", "usize")
                else z3.Bool(f"x{len(args)}")
            )
            worker.binding(p, env, value)
            args.append(value)
        result = node["result"]
        require(
            type(result) is dict
            and result.get("id") == node.get("result_id")
            and result.get("type_id") == node.get("return_type_id")
            and result.get("type_id") in ("i64", "i32", "u8", "usize", "bool"),
            "invalid result",
        )

        def clauses(key, scope):
            items = node[key]
            require(type(items) is list and len(items) <= 32, "invalid clauses")
            return [worker.expr(item, scope, "bool") for item in items]

        pre = clauses("requires_graph", env)
        body = worker.expr(node["body"], env, result["type_id"])
        worker.binding(result, env, body[0])
        post = clauses("ensures_graph", env)
        return Terms(args, pre, body, post)
    except (KeyError, TypeError, RecursionError, z3.Z3Exception) as exc:
        raise ValueError("invalid function graph") from exc
