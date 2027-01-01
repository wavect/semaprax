"""Bounded IEEE binary32/binary64 and Boolean expressions from checked graphs."""

import operator
import re
import z3


def term(expr, env, width, faults):
    """Lower one expression, collecting guarded conversion faults left to right."""
    remaining = [512]

    def need(ok):
        if not ok:
            raise ValueError("unsupported float expression")

    def lower(node, depth, guard):
        remaining[0] -= 1
        need(remaining[0] >= 0 and depth <= 80 and type(node) is dict)
        kind, ty = node.get("kind"), node.get("type_id")
        need(
            type(node.get("id")) is str
            and bool(node["id"])
            and ty in (("f32", "bool") if width == 32 else ("f64", "i64", "bool"))
            and node.get("ownership_mode") == "value"
        )

        def shape(fields):
            need(set(node) == {"id", "kind", "type_id", "ownership_mode", *fields})

        def sub(child, expected, path=guard):
            need(type(child) is dict and child.get("type_id") == expected)
            return lower(child, depth + 1, path)

        if kind in ("float32", "float64"):
            shape({"bits", "value"})
            need(kind == f"float{width}")
            expected = "f32" if width == 32 else "f64"
            bits = node["bits"]
            need(
                ty == expected
                and type(bits) is str
                and re.fullmatch(r"[0-9a-f]{" + str(width // 4) + r"}", bits)
                is not None
                and type(node["value"]) is str
            )
            return z3.fpBVToFP(
                z3.BitVecVal(int(bits, 16), width),
                z3.Float32() if width == 32 else z3.Float64(),
            )
        if kind == "int":
            shape({"value"})
            n = int(node["value"])
            need(ty == "i64" and -(1 << 63) <= n < 1 << 63 and str(n) == node["value"])
            return z3.BitVecVal(n, 64)
        if kind == "bool":
            shape({"value"})
            need(ty == "bool" and type(node["value"]) is bool)
            return z3.BoolVal(node["value"])
        if kind == "place":
            shape({"place"})
            place = node["place"]
            need(
                type(place) is dict
                and set(place) == {"root", "projections"}
                and place["projections"] == []
                and place["root"] in env
            )
            value = env[place["root"]]
            need(
                (ty == "bool" and z3.is_bool(value))
                or (ty == "i64" and z3.is_bv(value) and value.size() == 64)
                or (
                    ty in ("f32", "f64")
                    and z3.is_fp(value)
                    and value.sort() == (z3.Float32() if ty == "f32" else z3.Float64())
                )
            )
            return value
        if kind == "block":
            shape({"statements", "tail"})
            need(node["statements"] == [])
            return sub(node["tail"], ty)
        if kind == "if":
            shape({"condition", "then", "else"})
            condition = sub(node["condition"], "bool")
            return z3.If(
                condition,
                sub(node["then"], ty, z3.And(guard, condition)),
                sub(node["else"], ty, z3.And(guard, z3.Not(condition))),
            )
        if kind == "unary":
            shape({"op", "value"})
            if ty == "bool" and node["op"] == "!":
                return z3.Not(sub(node["value"], "bool"))
            if ty == "i64" and node["op"] == "-":
                # Only a literal magnitude, never a possibly overflowing negation.
                need(
                    node["value"]["kind"] == "int" and int(node["value"]["value"]) >= 0
                )
                return -sub(node["value"], "i64")
            need(ty in ("f32", "f64") and node["op"] == "-")
            return z3.fpNeg(sub(node["value"], ty))
        if kind == "call":
            shape({"callee", "args"})
            name, args = node["callee"], node["args"]
            need(type(args) is list and len(args) == 1)
            if name == "core.num.f64_from_i64":
                need(ty == "f64")
                return z3.fpSignedToFP(z3.RNE(), sub(args[0], "i64"), z3.Float64())
            if name == "core.num.i64_from_f64":
                need(ty == "i64")
                value = sub(args[0], "f64")
                # The upper endpoint rounds to +2^63 even for i64::MAX.
                edge = z3.FPVal(1 << 63, z3.Float64())
                faults.append((z3.And(guard, z3.fpIsNaN(value)), 2))
                faults.append(
                    (
                        z3.And(
                            guard,
                            z3.Or(
                                z3.fpLT(value, z3.fpNeg(edge)), z3.fpGEQ(value, edge)
                            ),
                        ),
                        1,
                    )
                )
                # Z3 leaves invalid results unspecified. The caller excludes
                # every such execution from subsequent conditions.
                return z3.fpToSBV(z3.RTZ(), value, z3.BitVecSort(64))
            need(
                ty == "f64"
                and name
                in (
                    "core.num.f64_abs",
                    "core.num.f64_sqrt",
                    "core.num.f64_ceil",
                    "core.num.f64_floor",
                    "core.num.f64_trunc",
                )
            )
            value = sub(args[0], "f64")
            if name == "core.num.f64_abs":
                return z3.fpAbs(value)
            if name == "core.num.f64_sqrt":
                return z3.fpSqrt(z3.RNE(), value)
            rounding = {
                "core.num.f64_ceil": z3.RTP,
                "core.num.f64_floor": z3.RTN,
                "core.num.f64_trunc": z3.RTZ,
            }[name]()
            return z3.fpRoundToIntegral(rounding, value)
        if kind == "binary":
            shape({"op", "left", "right"})
            op, left, right = node["op"], node["left"], node["right"]
            need(
                type(left) is dict
                and type(right) is dict
                and left.get("type_id") == right.get("type_id")
            )
            operand = left.get("type_id")
            need(operand in ("f32", "f64", "bool", "i64"))
            a = sub(left, operand)
            right_guard = guard
            if op in ("&&", "||"):
                need(operand == "bool")
                right_guard = z3.And(guard, a if op == "&&" else z3.Not(a))
            b = sub(right, operand, right_guard)
            if operand == "i64":
                comparisons = {
                    "==": operator.eq,
                    "!=": operator.ne,
                    "<": operator.lt,
                    "<=": operator.le,
                    ">": operator.gt,
                    ">=": operator.ge,
                }
                need(ty == "bool" and op in comparisons)
                return comparisons[op](a, b)
            if operand == "bool":
                need(ty == "bool" and op in ("&&", "||", "==", "!="))
                return {
                    "&&": lambda: z3.And(a, b),
                    "||": lambda: z3.Or(a, b),
                    "==": lambda: a == b,
                    "!=": lambda: a != b,
                }[op]()
            if op in ("+", "-", "*", "/"):
                need(ty == operand)
                return {"+": z3.fpAdd, "-": z3.fpSub, "*": z3.fpMul, "/": z3.fpDiv}[op](
                    z3.RNE(), a, b
                )
            need(ty == "bool" and op in ("==", "!=", "<", "<=", ">", ">="))
            return {
                "==": lambda: z3.fpEQ(a, b),
                "!=": lambda: z3.Not(z3.fpEQ(a, b)),
                "<": lambda: z3.fpLT(a, b),
                "<=": lambda: z3.fpLEQ(a, b),
                ">": lambda: z3.fpGT(a, b),
                ">=": lambda: z3.fpGEQ(a, b),
            }[op]()
        need(False)

    try:
        need(type(env) is dict)
        return lower(expr, 0, z3.BoolVal(True))
    except (
        KeyError,
        TypeError,
        IndexError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ) as error:
        raise ValueError("unsupported float expression") from error
