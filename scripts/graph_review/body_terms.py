"""Lower a bounded, pure checked-function graph into Z3 terms.

At most four i64 or bool parameters, immutable lets, conditionals and the listed scalar
operators are admitted. At most 512 expressions, 64 bindings, 32 clauses per
phase, and 80 levels of nesting are accepted. This module does not solve.
The safe term describes whether evaluation completes without arithmetic failure;
callers must combine clause truth, safety and execution order themselves.
"""

from dataclasses import dataclass
import re
import z3

LO, HI = -(1 << 63), (1 << 63) - 1


def require(condition, message):
    if not condition:
        raise ValueError(message)


@dataclass
class Terms:
    args: list
    pre: list
    body: tuple
    post: list
    preferred_body_inputs: object | None = None


class Lowerer:
    value_types = ("i64", "bool")
    select = staticmethod(z3.If)

    def __init__(self):
        self.count = 0
        self.bindings = set()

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
                (op == "-" and expected == "i64") or (op == "!" and expected == "bool"),
                "invalid unary",
            )
            a, sa = sub(e["value"], expected)
            return (
                (-a, z3.And(sa, a != z3.BitVecVal(LO, 64)))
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
        require(k == "binary", "unsupported expression")
        op = e.get("op")
        if op in ("+", "-", "*", "/", "%"):
            require(expected == "i64", "invalid arithmetic type")
            t = "i64"
        elif op in ("&&", "||"):
            require(expected == "bool", "invalid logical type")
            t = "bool"
        elif op in ("<", "<=", ">", ">=", "==", "!="):
            require(
                expected == "bool" and type(e.get("left")) is dict, "invalid comparison"
            )
            t = e["left"].get("type_id")
            require(
                t in ("i64", "bool") and (t == "i64" or op in ("==", "!=")),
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
            return (a / b if op == "/" else z3.SRem(a, b)), z3.And(safe, valid)
        return {
            "<": lambda: a < b,
            "<=": lambda: a <= b,
            ">": lambda: a > b,
            ">=": lambda: a >= b,
            "==": lambda: a == b,
            "!=": lambda: a != b,
        }[op](), safe


def lower(node):
    try:
        require(
            type(node) is dict
            and node.get("kind") == "function"
            and node.get("effects") == []
            and type(node.get("params")) is list
            and len(node["params"]) <= 4,
            "invalid function",
        )
        worker, env, args = Lowerer(), {}, []
        for p in node["params"]:
            require(
                type(p) is dict and p.get("type_id") in ("i64", "bool"),
                "invalid parameter",
            )
            value = (
                z3.BitVec(f"x{len(args)}", 64)
                if p["type_id"] == "i64"
                else z3.Bool(f"x{len(args)}")
            )
            worker.binding(p, env, value)
            args.append(value)
        result = node["result"]
        require(
            type(result) is dict
            and result.get("id") == node.get("result_id")
            and result.get("type_id") == node.get("return_type_id")
            and result.get("type_id") in ("i64", "bool"),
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
