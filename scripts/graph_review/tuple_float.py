"""Exact IEEE-754 tuple values for proofs, witnesses and exercise receipts.

A receipt value is "f64:<16 hex digits>", "f32:<8 hex digits>" or the class
marker "<type>:nan". The tag keeps bits distinct from a decimal i64. NaN sign
and payload are unspecified by the language, so a payload is never accepted.
"""

import re

import z3

import float_replay
from regression import require

KINDS = ("f32", "f64")
RESOURCE_LIMIT = 1_000_000
MODEL = "ieee754_nearest_even_nan_class_only"
_WIDTH = {"f32": 32, "f64": 64}
_ONE = {"f32": "3f800000", "f64": "3ff0000000000000"}
_INFINITY = {"f32": "7f800000", "f64": "7ff0000000000000"}
_LARGEST = {"f32": "7f7fffff", "f64": "7fefffffffffffff"}


def sort(ty):
    require(ty in KINDS, "unsupported float type")
    return z3.Float32() if ty == "f32" else z3.Float64()


def symbol(name, ty):
    return z3.FP(name, sort(ty))


def _tag(ty, number):
    return f"{ty}:{number:0{_WIDTH[ty] // 4}x}"


def _negate(ty, bits):
    return f"{int(bits, 16) ^ (1 << (_WIDTH[ty] - 1)):0{_WIDTH[ty] // 4}x}"


def zero(ty):
    return _tag(ty, 0)


def one(ty):
    return f"{ty}:{_ONE[ty]}"


def boundaries(ty):
    """Signed zero and NaN come first so that small quotas still reach them."""
    return (
        f"{ty}:{_negate(ty, zero(ty)[4:])}",
        f"{ty}:nan",
        f"{ty}:{_INFINITY[ty]}",
        f"{ty}:{_negate(ty, _INFINITY[ty])}",
        _tag(ty, 1),
        f"{ty}:{_LARGEST[ty]}",
    )


def sample(ty, word):
    """Map one property word to a bit pattern, collapsing every NaN payload."""
    require(ty in KINDS and type(word) is int, "unsupported property kind")
    number = word & ((1 << _WIDTH[ty]) - 1)
    magnitude = number & ((1 << (_WIDTH[ty] - 1)) - 1)
    return f"{ty}:nan" if magnitude > int(_INFINITY[ty], 16) else _tag(ty, number)


def payload(ty, value):
    require(ty in KINDS and type(value) is str, "invalid floating value")
    require(value.startswith(ty + ":"), "invalid floating value type")
    bits = value[len(ty) + 1 :]
    # Checks the exact width and rejects NaN payloads.
    float_replay.spelling(bits, ty)
    return bits


def spelling(ty, value):
    """Return source that evaluates to this value, including its zero sign."""
    return float_replay.spelling(payload(ty, value), ty)


def constant(ty, value):
    bits = payload(ty, value)
    if bits == "nan":
        return z3.fpNaN(sort(ty))
    return z3.simplify(z3.fpBVToFP(z3.BitVecVal(int(bits, 16), _WIDTH[ty]), sort(ty)))


def literal(node, ty):
    require(
        ty in KINDS
        and node.get("kind") == ("float32" if ty == "f32" else "float64")
        and type(node.get("bits")) is str
        and node["bits"] != "nan",
        "unsupported float literal",
    )
    return constant(ty, f"{ty}:{node['bits']}")


def read(value, evaluate, ty=None):
    """Read a concrete value without using equality, which conflates zeros."""
    require(z3.is_fp(value), "unsupported floating witness")
    actual = next((k for k in KINDS if value.sort() == sort(k)), None)
    require(
        actual is not None and ty in (None, actual), "unsupported floating witness type"
    )
    nan = evaluate(z3.fpIsNaN(value))
    if z3.is_true(nan):
        return actual + ":nan"
    require(z3.is_false(nan), "unsupported floating witness class")
    bits = evaluate(z3.fpToIEEEBV(value))
    require(z3.is_bv_value(bits), "unsupported floating witness bits")
    return _tag(actual, bits.as_long())


def binary(op, ty, a, b):
    """Apply machine arithmetic or an IEEE comparison, never structural equality."""
    require(
        ty in KINDS and a.sort() == b.sort() == sort(ty), "unsupported float operands"
    )
    arithmetic = {"+": z3.fpAdd, "-": z3.fpSub, "*": z3.fpMul, "/": z3.fpDiv}
    if op in arithmetic:
        return ty, arithmetic[op](z3.RNE(), a, b)
    if op == "!=":
        return "bool", z3.Not(z3.fpEQ(a, b))
    comparisons = {
        "==": z3.fpEQ,
        "<": z3.fpLT,
        "<=": z3.fpLEQ,
        ">": z3.fpGT,
        ">=": z3.fpGEQ,
    }
    require(op in comparisons, "unsupported float operation")
    return "bool", comparisons[op](a, b)


def guard(place, ty, value):
    """Build a source test that holds for exactly this value or NaN class."""
    bits = payload(ty, value)
    suffix = "f32" if ty == "f32" else ""
    if bits == "nan":
        return f"({place} != {place})"
    if bits in (zero(ty)[4:], _negate(ty, zero(ty)[4:])):
        # The reciprocal is an infinity whose sign is the sign of the zero.
        sign = ">" if int(bits, 16) == 0 else "<"
        return f"{place} == 0.0{suffix} && 1.0{suffix} / {place} {sign} 0.0{suffix}"
    return f"{place} == {spelling(ty, value)}"


def render(expr, ty):
    """Decode one checked literal graph and return its only accepted spelling."""
    require(ty in KINDS and type(expr) is dict, "invalid floating literal graph")

    def bits(item):
        require(type(item) is dict, "invalid floating literal graph")
        if item.get("kind") == "unary":
            return _negate(ty, bits_of_literal(item.get("value")))
        return bits_of_literal(item)

    def bits_of_literal(item):
        require(
            type(item) is dict
            and type(item.get("bits")) is str
            and re.fullmatch(rf"[0-9a-f]{{{_WIDTH[ty] // 4}}}", item["bits"]),
            "invalid floating literal graph",
        )
        return item["bits"]

    if expr.get("kind") == "binary":
        named = {
            zero(ty)[4:]: "nan",
            _ONE[ty]: _INFINITY[ty],
            _negate(ty, _ONE[ty]): _negate(ty, _INFINITY[ty]),
        }
        value = named.get(bits(expr.get("left")))
        require(value is not None, "invalid nonfinite constructor")
    else:
        value = bits(expr)
    # Recheck every node, type, ownership mode and bit against that value.
    float_replay.argument(expr, value, width=_WIDTH[ty])
    return float_replay.spelling(value, ty)


def bind_argument(expr, argument):
    """Tie each float in a tuple constructor to its text in the witness."""
    fields = expr.get("fields")
    if expr.get("kind") != "construct_record" or type(fields) is not list:
        return
    if not any(f["value"].get("type_id") in KINDS for f in fields):
        return
    # A tuple with a float has no text field. Scalar spellings contain no comma.
    opening = argument.find(" { ")
    require(opening > 0 and argument.endswith(" }"), "invalid tuple argument")
    parts = argument[opening + 3 : -2].split(", ")
    require(len(parts) == len(fields), "tuple argument fields differ")
    for part, field in zip(parts, fields, strict=True):
        ty = field["value"].get("type_id")
        if ty in KINDS:
            _, separator, text = part.partition(": ")
            require(
                separator == ": " and text == render(field["value"], ty),
                "floating argument differs",
            )
