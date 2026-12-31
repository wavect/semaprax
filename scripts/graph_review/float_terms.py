"""Bounded IEEE binary64 and Boolean expressions from checked graphs."""

import re
import z3


def term(expr, env):
    """Lower a pure expression; caller supplies typed inputs and domain."""
    remaining = [512]

    def need(ok):
        if not ok:
            raise ValueError("unsupported float expression")

    def lower(node, depth):
        remaining[0] -= 1
        need(remaining[0] >= 0 and depth <= 80 and type(node) is dict)
        kind, ty = node.get("kind"), node.get("type_id")
        need(
            type(node.get("id")) is str
            and bool(node["id"])
            and ty in ("f64", "bool")
            and node.get("ownership_mode") == "value"
        )

        def shape(fields):
            need(set(node) == {"id", "kind", "type_id", "ownership_mode", *fields})

        def sub(child, expected):
            need(type(child) is dict and child.get("type_id") == expected)
            return lower(child, depth + 1)

        if kind == "float64":
            shape({"bits", "value"})
            bits = node["bits"]
            need(
                ty == "f64"
                and type(bits) is str
                and re.fullmatch(r"[0-9a-f]{16}", bits) is not None
                and type(node["value"]) is str
            )
            return z3.fpBVToFP(z3.BitVecVal(int(bits, 16), 64), z3.Float64())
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
                or (ty == "f64" and z3.is_fp(value) and value.sort() == z3.Float64())
            )
            return value
        if kind == "block":
            shape({"statements", "tail"})
            need(node["statements"] == [])
            return sub(node["tail"], ty)
        if kind == "if":
            shape({"condition", "then", "else"})
            return z3.If(
                sub(node["condition"], "bool"),
                sub(node["then"], ty),
                sub(node["else"], ty),
            )
        if kind == "unary":
            shape({"op", "value"})
            if ty == "bool" and node["op"] == "!":
                return z3.Not(sub(node["value"], "bool"))
            need(ty == "f64" and node["op"] == "-")
            return z3.fpNeg(sub(node["value"], "f64"))
        if kind == "binary":
            shape({"op", "left", "right"})
            op, left, right = node["op"], node["left"], node["right"]
            need(
                type(left) is dict
                and type(right) is dict
                and left.get("type_id") == right.get("type_id")
            )
            operand = left.get("type_id")
            need(operand in ("f64", "bool"))
            a, b = sub(left, operand), sub(right, operand)
            if operand == "bool":
                need(ty == "bool" and op in ("&&", "||", "==", "!="))
                return {
                    "&&": lambda: z3.And(a, b),
                    "||": lambda: z3.Or(a, b),
                    "==": lambda: a == b,
                    "!=": lambda: a != b,
                }[op]()
            if op in ("+", "-", "*", "/"):
                need(ty == "f64")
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
        return lower(expr, 0)
    except (
        KeyError,
        TypeError,
        IndexError,
        AttributeError,
        RecursionError,
        z3.Z3Exception,
    ) as error:
        raise ValueError("unsupported float expression") from error
