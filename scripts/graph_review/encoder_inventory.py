"""Checked operation inventory for the scalar IEEE contract encoder.

Keys identify operator and operand type, or a builtin and its signature. The
encoder is probed directly, while source pins make unrecognised changes fail
closed until the probes and the concrete rows have been reviewed. This is a
bounded inventory, not evidence that any row executed or agreed.
"""

import ast
import hashlib
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import z3  # noqa: E402
import float_terms  # noqa: E402

SOURCE_DIGESTS = {
    "float_terms.py": "7dbad5bf1ce8c042b41e1b14670efba6e0672ab1844e89408d0a2fa4078d959b",
    "float_contracts.py": "5749b47592bd9576b1fe072189bc41e343b811bedbb5e3ed338f9ba32f6e00eb",
}
TYPES = ("f32", "f64", "i64", "bool")
OPERATORS = ("+", "-", "*", "/", "==", "!=", "<", "<=", ">", ">=", "&&", "||")
UNARY = ("-", "!")
BUILTINS = {
    "core.num.f64_from_i64": ("i64", "f64"),
    "core.num.i64_from_f64": ("f64", "i64"),
    **{
        f"core.num.f64_{name}": ("f64", "f64")
        for name in ("abs", "sqrt", "ceil", "floor", "trunc")
    },
}


def _node(ty, kind, **fields):
    return dict(id="inventory", kind=kind, type_id=ty, ownership_mode="value", **fields)


def _place(ty):
    return _node(ty, "place", place={"root": ty, "projections": []})


def _env():
    return {
        "f32": z3.FP("inventory_f32", z3.Float32()),
        "f64": z3.FP("inventory_f64", z3.Float64()),
        "i64": z3.BitVec("inventory_i64", 64),
        "bool": z3.Bool("inventory_bool"),
    }


def _accepted(node, width):
    try:
        float_terms.term(node, _env(), width, [])
        return True
    except ValueError:
        return False


def _combinations():
    """Probe both admitted widths; i64 unary negation requires a literal."""
    for ty in TYPES:
        widths = (32,) if ty == "f32" else (64,) if ty in ("f64", "i64") else (32, 64)
        for op in OPERATORS:
            result = ty if op in ("+", "-", "*", "/") else "bool"
            node = _node(result, "binary", op=op, left=_place(ty), right=_place(ty))
            yield f"binary:{op}:{ty}", any(_accepted(node, w) for w in widths)
        for op in UNARY:
            operand = _node("i64", "int", value="1") if ty == "i64" else _place(ty)
            node = _node(ty, "unary", op=op, value=operand)
            yield f"unary:{op}:{ty}", any(_accepted(node, w) for w in widths)
    for name, (argument, result) in BUILTINS.items():
        node = _node(result, "call", callee=name, args=[_place(argument)])
        yield f"builtin:{name}:{argument}->{result}", _accepted(node, 64)


def _reason(key):
    family, op, ty = key.split(":", 2)
    if family == "builtin":
        return "declared builtin signature rejected by float encoder"
    if family == "unary":
        return "logical negation requires bool; arithmetic negation requires a float or i64 literal"
    if ty == "bool":
        return "bool operands admit equality and lazy logical operators only"
    if ty == "i64":
        return "i64 operands admit comparisons only in the float encoder"
    return "float operands admit arithmetic and comparisons, not logical operators"


def _vocabulary(source):
    tree = ast.parse(source)
    strings = {
        n.value
        for n in ast.walk(tree)
        if isinstance(n, ast.Constant) and type(n.value) is str
    }
    return {s for s in strings if s.startswith("core.num.")}, {
        s for s in strings if s and all(c in "+-*/%<>=!&|^~" for c in s)
    }


def check(rows):
    """Return a deterministic JSON-ready inventory; rows expose .name and .key.

    Source pins deliberately refuse *any* changes to the lowerer or admission
    wrapper, including nonsemantic edits. Reviewing a change requires updating
    the probes, concrete rows, exclusions and pins together.
    """
    problems = []
    for name, expected in SOURCE_DIGESTS.items():
        try:
            source = (HERE / name).read_bytes()
        except OSError:
            problems.append({"kind": "missing_source", "subject": name})
            continue
        if hashlib.sha256(source).hexdigest() != expected:
            problems.append({"kind": "source_changed", "subject": name})
        if name == "float_terms.py":
            try:
                builtins, operators = _vocabulary(source.decode("utf-8"))
            except (SyntaxError, UnicodeError):
                problems.append({"kind": "invalid_source", "subject": name})
                continue
            for name in sorted(builtins - BUILTINS.keys()):
                problems.append({"kind": "unclassified_builtin", "subject": name})
            for op in sorted(operators - set(OPERATORS) - set(UNARY)):
                problems.append({"kind": "unclassified_operator", "subject": op})
    supported, unsupported = [], {}
    for key, accepted in _combinations():
        if accepted:
            supported.append(key)
        else:
            unsupported[key] = _reason(key)
    counts, names = {}, set()
    for row in rows:
        if row.name in names:
            problems.append({"kind": "duplicate_row", "subject": row.name})
        names.add(row.name)
        counts[row.key] = counts.get(row.key, 0) + 1
    for key in sorted(set(supported) - counts.keys()):
        problems.append({"kind": "missing_row", "subject": key})
    for key in sorted(counts.keys() - set(supported)):
        problems.append({"kind": "stale_row", "subject": key})
    return {
        "status": "incomplete" if problems else "complete",
        "encoder": "float_terms.term",
        "supported": {key: counts.get(key, 0) for key in sorted(supported)},
        "unsupported": dict(sorted(unsupported.items())),
        "exclusions": {
            "i64 unary variable": "only a nonnegative literal magnitude is admitted",
            "f32 conversion builtins": "float encoder only admits the listed f64 builtins",
            "float_contracts signature": "only f32 parameters, or f64/i64 parameters, are admitted; bool parameters are excluded",
            "other encoders": "this inventory excludes scalar integer, structured, recursive and tuple proof routes",
        },
        "problems": problems,
    }


def missing_row_control(rows, key):
    """Remove every row for key and verify the inventory detects the omission."""
    rows = tuple(rows)
    if key not in {row.key for row in rows}:
        return False
    report = check(row for row in rows if row.key != key)
    return {"kind": "missing_row", "subject": key} in report["problems"]
