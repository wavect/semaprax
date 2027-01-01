"""Inventory of scalar contract operations and the concrete rows that cover them.

Supported combinations are not copied from the encoder by hand. The operator,
kind and type vocabulary is read from its syntax tree, every combination is
offered to the encoder, and each accepted one must have a concrete form below.
"""

import ast
from dataclasses import dataclass
from pathlib import Path
import re
import sys

if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import body_terms  # noqa: E402
import call_eval  # noqa: E402
import call_terms  # noqa: E402

HERE = Path(__file__).resolve().parent
RANGES = {
    "i64": (-(1 << 63), (1 << 63) - 1),
    "i32": (-(1 << 31), (1 << 31) - 1),
    "u8": (0, (1 << 8) - 1),
    "usize": (0, (1 << 64) - 1),
}
WORDS = tuple(RANGES)
TYPES = (*WORDS, "bool")
OTHER_TYPES = ("char", "f32", "f64", "string")
ARITHMETIC = ("+", "-", "*", "/", "%")
ORDER = ("<", "<=", ">", ">=")
EQUALITY = ("==", "!=")
LOGICAL = ("&&", "||")
ENCODED = (*ARITHMETIC, *ORDER, *EQUALITY, *LOGICAL)
NO_BINARY = ("&", "|", "^", "<<", ">>", "!", "~")
OPERATORS = (*ENCODED, *NO_BINARY)
LITERALS = (
    ("int", "0"),
    ("int32", 0),
    ("uint8", 0),
    ("usize", "0"),
    ("bool", False),
)
EXPRESSIONS = {"place", "unary", "binary", "if", "block", "call"}
STRUCTURE = {"let", "function"}

COVERED = ("body_terms", "call_terms")
_DERIVED = (
    "extends or calls the covered scalar lowering; its recursion, fold, variant "
    "or relational terms have no rows here"
)
_STRUCTURED = (
    "separate structured, text or collection domain; empty data, UTF-8 and "
    "index bounds there need rows of their own"
)
_FLOAT = "separate binary floating-point domain"
_QUERY = "builds queries, trials or inputs; not inventoried operation by operation"
_COMPARISON = "separate bounded comparison tool, not a contract proof engine"
EXCLUDED = {
    **dict.fromkeys(
        (
            "induct_variants",
            "induction",
            "induction_terms",
            "refinement_terms",
            "scalar_matches",
            "variant_calls",
        ),
        _DERIVED,
    ),
    **dict.fromkeys(
        (
            "action_records",
            "first_match_law",
            "list_law_induction",
            "list_laws",
            "map_contracts",
            "owned_variants",
            "range_contracts",
            "record_induction",
            "record_results",
            "record_unique",
            "text_list_elements",
            "vector_reverse_law",
        ),
        _STRUCTURED,
    ),
    **dict.fromkeys(("float_contracts", "float_terms", "tuple_float"), _FLOAT),
    **dict.fromkeys(
        (
            "behavior_preview",
            "body_proof",
            "call_proof",
            "conflict_sets",
            "contradiction",
            "exercise_induction",
            "exercise_inputs",
            "exercise_record_scalar",
            "exercise_record_values",
            "exercise_records",
            "fault_difference",
            "mutant_suite",
            "pair_campaign",
            "pair_trials",
            "palette_trials",
            "prefix_eight",
            "prove_body",
            "refinement_queries",
            "scalar_unique",
            "trial_inputs",
            "variant_unique",
        ),
        _QUERY,
    ),
    **dict.fromkeys(("periodic", "smt_compare"), _COMPARISON),
    "operation_coverage": "this differential checker",
    "encoder_inventory": "probe supported IEEE combinations",
    "operation_floats": "differential checks for IEEE terms",
    "operation_induction": "concrete checks for scalar and variant induction",
    "operation_tuples": "differential checks for tuple fields and operators",
    "operation_joins": "differential checks for aggregate choices and patterns",
    "variant_terms": "local Copy variants tested separately by operation_variants",
    "operation_variants": "differential checks for local variant expansion",
    "fold_contracts": "affine loop summaries tested separately by operation_folds",
    "operation_folds": "differential checks for fixed and runtime affine folds",
    "operation_data": "differential checks for text, vector and map terms",
    "operation_lists": "differential checks for text lists and integer sorting",
    "list_contracts": "ground integer list terms and sort in operation_lists",
    "text_list_contracts": "ground text list terms in operation_lists",
    "operation_map_scalars": "operator comparison for map terms",
    "map_terms": "map builtins in operation_data and operators in operation_map_scalars",
    "record_contracts": "text rows in operation_data and pattern rows in operation_joins",
    "record_utf8": "UTF-8 observations tested by operation_data",
    "list_lookup": "concrete vector reads tested by operation_data",
}


@dataclass(frozen=True)
class Form:
    """One source shape. `$0` is an operand and `$H` a module-unique suffix."""

    key: str
    name: str
    types: tuple
    result: str
    body: str
    cases: tuple
    inline: frozenset = frozenset()
    requires: tuple = ()
    ensures: tuple = ()
    helpers: str = ""

    @property
    def id(self):
        return f"{self.key}/{self.name}"


def typed(t, value):
    if t == "bool":
        return type(value) is bool
    return type(value) is int and RANGES[t][0] <= value <= RANGES[t][1]


def cast_key(name, source, result):
    return f"cast:{name}:{source}->{result}"


def builtin_key(name, arity):
    return f"builtin:{name}:{','.join(['i64'] * arity)}->i64"


def _pairs(t):
    if t == "bool":
        return tuple((a, b) for a in (False, True) for b in (False, True))
    lo, hi = RANGES[t]
    if lo:
        return (
            (lo, -1),
            (lo, 0),
            (lo, 1),
            (lo, lo),
            (hi, 1),
            (hi, -1),
            (hi, hi),
            (0, lo),
            (0, 0),
            (-1, 1),
            (7, 3),
            (-7, 3),
            (7, -3),
            (-7, -3),
        )
    half = hi // 2
    return (
        (0, 0),
        (0, 1),
        (0, hi),
        (1, hi),
        (hi, 0),
        (hi, 1),
        (hi, hi),
        (half, half + 1),
        (half + 1, half),
        (half + 1, half + 1),
        (7, 3),
        (3, 7),
    )


def _edges(t):
    if t == "bool":
        return (False, True)
    lo, hi = RANGES[t]
    return (lo, -1, 0, 1, hi) if lo else (0, 1, hi // 2, hi // 2 + 1, hi)


def _singles(values):
    return tuple((v,) for v in values)


def _forms():
    lo, hi = RANGES["i64"]
    first = frozenset({0})
    second = frozenset({1})
    for t in TYPES:
        edges = _edges(t)
        ends = (edges[0], edges[-1])
        yield Form(f"literal:{t}", "extrema", (t,), t, "$0", _singles(edges), first)
        yield Form(f"place:{t}", "params", (t,), t, "$0", _singles(edges))
        yield Form(
            f"let:{t}", "params", (t,), t, "let v = $0; v", _singles(edges)
        )
        yield Form(
            f"if:{t}",
            "params",
            ("bool", t, t),
            t,
            "if $0 { $1 } else { $2 }",
            ((True, *ends), (False, *ends)),
        )
        yield Form(
            f"call:{t}",
            "params",
            (t,),
            t,
            "helper_$H($0)",
            _singles(edges),
            helpers=f'@id("ops.helper.$H") fn helper_$H(v: {t}) -> {t} {{ v }}\n',
        )
        operators = EQUALITY + (LOGICAL if t == "bool" else ARITHMETIC + ORDER)
        for op in operators:
            yield Form(
                f"binary:{op}:{t}",
                "params",
                (t, t),
                t if op in ARITHMETIC else "bool",
                f"$0 {op} $1",
                _pairs(t),
            )
    for t in ("i64", "i32"):
        yield Form(f"unary:-:{t}", "params", (t,), t, "-$0", _singles(_edges(t)))
    yield Form("unary:!:bool", "params", ("bool",), "bool", "!$0", ((False,), (True,)))

    casts = {
        "usize_from_i64": ("i64", "usize", (lo, -1, 0, 1, hi)),
        "i64_from_usize": ("usize", "i64", (0, 1, hi, hi + 1, (1 << 64) - 1)),
        "u8_from_i64": ("i64", "u8", (lo, -1, 0, 127, 128, 255, 256, hi)),
        "i64_from_u8": ("u8", "i64", (0, 127, 128, 255)),
        "usize_from_u8": ("u8", "usize", (0, 127, 128, 255)),
        "i64_from_i32": ("i32", "i64", _edges("i32")),
    }
    for name, (source, result, values) in casts.items():
        key = cast_key("core.num." + name, source, result)
        yield Form(
            key, "params", (source,), result, f"{name}($0)", _singles(values)
        )

    words = ((lo, hi), (lo, lo), (hi, lo), (-1, 0), (0, -1), (-6, 3), (12, 10))
    shifts = (
        (1, 0),
        (1, 63),
        (-1, 63),
        (lo, 0),
        (lo, 1),
        (lo, 63),
        (hi, 1),
        (-8, 1),
        (5, 64),
        (5, -1),
        (5, lo),
    )
    for name in ("i64_bit_not", "i64_abs"):
        yield Form(
            builtin_key("core.num." + name, 1),
            "params",
            ("i64",),
            "i64",
            f"{name}($0)",
            _singles((lo, lo + 1, -1, 0, 1, hi)),
        )
    for name in (
        "i64_min",
        "i64_max",
        "i64_bit_and",
        "i64_bit_or",
        "i64_bit_xor",
        "i64_shl",
        "i64_shr",
        "i64_ushr",
    ):
        yield Form(
            builtin_key("core.num." + name, 2),
            "params",
            ("i64", "i64"),
            "i64",
            f"{name}($0, $1)",
            shifts if "sh" in name else words,
        )

    def i64(key, name, body, cases, **options):
        types = options.pop("types", None) or ("i64",) * len(cases[0])
        result = options.pop("result", "i64")
        return Form(key, name, types, result, body, cases, **options)

    # Encoder fast paths. A parameter-only row never reaches these branches.
    yield i64(
        "binary:+:i64",
        "literal_right",
        "$0 + $1",
        ((hi, 1), (hi - 1, 1), (lo, -1), (lo + 1, -1), (hi, 0), (-1, lo), (0, lo)),
        inline=second,
    )
    yield i64(
        "binary:-:i64",
        "literal_right",
        "$0 - $1",
        ((lo, 1), (lo + 1, 1), (hi, -1), (hi - 1, -1), (lo, 0), (-1, lo), (0, lo)),
        inline=second,
    )
    dividends = (
        (0, 0),
        (0, 5),
        (0, -1),
        (1, 0),
        (1, 1),
        (1, -1),
        (1, 2),
        (-1, 1),
        (-1, -1),
        (-1, 3),
        (lo, -1),
        (lo, 3),
    )
    for op in ("/", "%"):
        key = f"binary:{op}:i64"
        yield i64(key, "literal_left", f"$0 {op} $1", dividends, inline=first)
        yield i64(key, "same_operand", f"$0 {op} $0", ((0,), (-1,), (5,), (lo,)))
    for op in ("+", "-", "*"):
        mask = "i64_bit_and($%d, 63)"
        yield i64(
            f"binary:{op}:i64",
            "bounded",
            f"{mask % 0} {op} {mask % 1}",
            ((-1, -1), (0, -1), (-1, 0), (5, 9), (lo, hi)),
        )
        yield i64(
            f"binary:{op}:i64",
            "half_bounded",
            f"{mask % 0} {op} $1",
            ((-1, hi), (-1, lo), (1, hi), (2, 3)),
        )
    for name in ("i64_bit_or", "i64_bit_xor"):
        yield i64(
            builtin_key("core.num." + name, 2),
            "bounded",
            f"{name}(i64_bit_and($0, 63), i64_bit_and($1, 31))",
            ((-1, -1), (32, 31), (0, 0)),
        )
    yield i64(
        builtin_key("core.num.i64_abs", 1),
        "selected",
        "i64_abs(i64_max($0, $1))",
        ((lo, lo), (lo, -5), (3, 4)),
    )
    for name, other in (("i64_min", "i64_max"), ("i64_max", "i64_min")):
        yield i64(
            builtin_key("core.num." + name, 2),
            "selected",
            f"{name}({other}($0, $1), $2)",
            ((lo, 3, 2), (lo, 3, 4), (hi, 3, 5)),
        )

    # Lazy operands, eager bindings, left-to-right faults and clause sites.
    for op in LOGICAL:
        yield i64(
            f"binary:{op}:bool",
            "lazy",
            f"$0 {op} 8 / $1 == 4",
            tuple((a, b) for a in (False, True) for b in (0, 1, 2)),
            types=("bool", "i64"),
            result="bool",
        )
    yield i64(
        "if:i64",
        "lazy",
        "if $0 { 8 / $1 } else { 1 }",
        ((False, 0), (True, 0), (True, 2)),
        types=("bool", "i64"),
    )
    yield i64(
        "let:i64",
        "eager",
        "let v = 8 / $0; if $0 == 0 { 1 } else { v }",
        ((0,), (2,)),
    )
    yield i64(
        "binary:+:i64",
        "fault_order",
        "1 / $0 + (9223372036854775807 + $1)",
        ((0, 1), (1, 1), (1, 0), (-1, 0)),
    )
    yield i64(
        "binary:/:i64",
        "requires",
        "$0",
        ((-1,), (0,), (1,), (2,)),
        requires=("$0 >= 0", "8 / $0 == 4"),
    )
    yield i64(
        "binary:/:i64",
        "ensures",
        "$0",
        ((0,), (1,), (2,)),
        ensures=("result == $0", "8 / result == 4"),
    )
    yield i64(
        "call:i64",
        "contract",
        "helper_$H($0)",
        ((-1,), (0,), (1,), (2,)),
        helpers='@id("ops.helper.$H") fn helper_$H(v: i64) -> i64 '
        "requires v >= 0 ensures 8 / result >= 8 { v }\n",
    )


FORMS = tuple(_forms())
FAULTING = frozenset(
    [f"binary:{op}:{t}" for op in ARITHMETIC for t in WORDS]
    + ["unary:-:i64", "unary:-:i32"]
    + [
        cast_key("core.num." + name, source, result)
        for name, source, result in (
            ("usize_from_i64", "i64", "usize"),
            ("i64_from_usize", "usize", "i64"),
            ("u8_from_i64", "i64", "u8"),
        )
    ]
    + [builtin_key("core.num.i64_abs", 1)]
    + [
        builtin_key("core.num." + name, 2)
        for name in ("i64_shl", "i64_shr", "i64_ushr")
    ]
)


def sources():
    return {name: (HERE / f"{name}.py").read_text("utf-8") for name in COVERED}


def _strings(node):
    if isinstance(node, ast.Constant):
        return {node.value} if type(node.value) is str else set()
    if isinstance(node, (ast.Tuple, ast.List, ast.Set)):
        return set().union(*map(_strings, node.elts))
    if isinstance(node, ast.Dict):
        return set().union(*(_strings(k) for k in node.keys if k is not None))
    return set()


def _role(node):
    names = {
        "op": "operators",
        "k": "kinds",
        "kind": "kinds",
        "name": "callees",
        "callee": "callees",
    }
    if isinstance(node, ast.Name):
        return names.get(node.id)
    field = None
    if isinstance(node, ast.Subscript):
        field = node.slice
    elif (
        isinstance(node, ast.Call)
        and isinstance(node.func, ast.Attribute)
        and node.func.attr == "get"
        and node.args
    ):
        field = node.args[0]
    if isinstance(field, ast.Constant) and field.value in ("op", "kind", "callee"):
        return names[field.value]
    return None


def vocabulary(modules):
    """Collect the strings which the encoder source compares or dispatches on."""
    found = {key: set() for key in ("operators", "kinds", "callees", "types")}
    for text in modules.values():
        for node in ast.walk(ast.parse(text)):
            if isinstance(node, ast.Compare):
                role = _role(node.left)
                for operator, other in zip(node.ops, node.comparators, strict=True):
                    if role and isinstance(
                        operator, (ast.Eq, ast.NotEq, ast.In, ast.NotIn)
                    ):
                        found[role] |= _strings(other)
            elif isinstance(node, ast.Match) and _role(node.subject):
                for case in node.cases:
                    for pattern in ast.walk(case.pattern):
                        if isinstance(pattern, ast.MatchValue):
                            found[_role(node.subject)] |= _strings(pattern.value)
            elif isinstance(node, ast.Subscript) and isinstance(node.value, ast.Dict):
                role = _role(node.slice)
                if role:
                    found[role] |= _strings(node.value)
            if isinstance(node, (ast.Tuple, ast.List, ast.Set, ast.Dict)):
                values = _strings(node)
                if "i64" in values:
                    found["types"] |= values
    return found


def _value(t, **fields):
    return dict(fields, id="e", type_id=t, ownership_mode="value")


def _place(index, t):
    return _value(t, kind="place", place={"root": f"p{index}", "projections": []})


def _function(types, result, body, key="probe"):
    def binding(name, t):
        return dict(id=name, name=name, type_id=t, ownership_mode="value")

    return dict(
        id=key,
        kind="function",
        effects=[],
        params=[binding(f"p{i}", t) for i, t in enumerate(types)],
        result=binding("r", result),
        result_id="r",
        return_type_id=result,
        requires_graph=[],
        ensures_graph=[],
        body=body,
    )


def candidates(key):
    """Yield minimal checked-graph shapes that would express one combination."""
    family, _, rest = key.partition(":")
    subject, _, t = rest.rpartition(":")
    nodes = None
    if family == "literal":
        for kind, value in LITERALS:
            yield {"probe": _function([], t, _value(t, kind=kind, value=value))}
    elif family == "place":
        nodes = [_function([t], t, _place(0, t))]
    elif family == "let":
        local = dict(id="l", name="l", type_id=t, ownership_mode="value")
        body = _value(
            t,
            kind="block",
            statements=[dict(kind="let", binding=local, value=_place(0, t))],
            tail=_value(t, kind="place", place={"root": "l", "projections": []}),
        )
        nodes = [_function([t], t, body)]
    elif family == "if":
        body = _value(t, kind="if", condition=_place(0, "bool"))
        body.update({"then": _place(1, t), "else": _place(2, t)})
        nodes = [_function(["bool", t, t], t, body)]
    elif family == "call":
        nodes = [
            _function(
                [t], t, _value(t, kind="call", callee="helper", args=[_place(0, t)])
            ),
            _function([t], t, _place(0, t), "helper"),
        ]
    elif family in ("cast", "builtin"):
        inputs, _, result = t.partition("->")
        types = inputs.split(",")
        args = [_place(i, x) for i, x in enumerate(types)]
        body = _value(result, kind="call", callee=subject, args=args)
        nodes = [_function(types, result, body)]
    elif family == "unary":
        body = _value(t, kind="unary", op=subject, value=_place(0, t))
        nodes = [_function([t], t, body)]
    elif family == "binary":
        for result in dict.fromkeys((t, "bool")):
            body = _value(
                result, kind="binary", op=subject, left=_place(0, t), right=_place(1, t)
            )
            yield {"probe": _function([t, t], result, body)}
    else:
        raise ValueError("unknown operation family")
    if nodes is not None:
        yield {node["id"]: node for node in nodes}


def accepted(key, lower):
    """Return the first admitted shape, or None when the encoder rejects all."""
    for nodes in candidates(key):
        try:
            lower(nodes, "probe", allow_bitwise=True)
        except ValueError:
            continue
        return nodes
    return None


def combinations(found):
    types = sorted(found["types"] | set(TYPES) | set(OTHER_TYPES))
    operators = sorted(found["operators"] | set(OPERATORS))
    for t in types:
        for family in ("literal", "place", "let", "if", "call"):
            yield f"{family}:{t}"
        for op in operators:
            yield f"unary:{op}:{t}"
            yield f"binary:{op}:{t}"
    for name, (source, result) in body_terms.INTEGER_CASTS.items():
        yield cast_key(name, source, result)
    for name, arity in call_eval.BITWISE_ARITY.items():
        yield builtin_key(name, arity)


def explain(key):
    """State why a rejected combination is outside the encoder, if known."""
    family, _, rest = key.partition(":")
    op, _, t = rest.rpartition(":")
    if family in ("cast", "builtin"):
        return None
    if t not in TYPES:
        return (
            "type has no scalar word encoding"
            if t in OTHER_TYPES
            else None
        )
    if family == "unary":
        if op not in OPERATORS:
            return None
        if op not in ("-", "!"):
            return "not an encoded unary operator"
        if op == "!" and t != "bool":
            return "logical negation takes bool"
        if op == "-" and t not in ("i64", "i32"):
            return "arithmetic negation takes a signed integer"
    if family == "binary":
        if op in NO_BINARY:
            return "no binary encoding; named word builtins have separate rows"
        if op in ARITHMETIC and t == "bool":
            return "arithmetic takes integers"
        if op in ORDER and t == "bool":
            return "bool supports equality only"
        if op in LOGICAL and t != "bool":
            return "logical operators take bool"
    return None


def encoder_modules(directory=HERE):
    """Find modules that import Z3 or define a lowering by local convention."""
    found = set()
    for path in sorted(Path(directory).glob("*.py")):
        if path.name.startswith(("test_", "._")):
            continue
        encodes = path.stem.endswith("_terms")
        for node in ast.walk(ast.parse(path.read_text("utf-8"))):
            if isinstance(node, ast.Import):
                encodes |= any(a.name.split(".")[0] == "z3" for a in node.names)
            elif isinstance(node, ast.ImportFrom):
                encodes |= (node.module or "").split(".")[0] == "z3"
            elif isinstance(node, ast.ClassDef):
                encodes |= node.name in ("Lower", "Lowerer", "Fragment")
        if encodes:
            found.add(path.stem)
    return found


def check(forms=FORMS, *, lower=call_terms.lower, modules=None, encoders=None):
    """Compare the encoder's accepted combinations with the concrete rows."""
    found = vocabulary(sources() if modules is None else modules)
    encoders = encoder_modules() if encoders is None else encoders
    supported, unsupported, problems = [], {}, []

    def problem(kind, subject):
        problems.append({"kind": kind, "subject": subject})

    for kind in sorted(
        found["kinds"] - {k for k, _ in LITERALS} - EXPRESSIONS - STRUCTURE
    ):
        problem("unclassified_kind", kind)
    for name in sorted(
        found["callees"] - set(body_terms.INTEGER_CASTS) - call_eval.BITWISE
    ):
        problem("unclassified_callee", name)
    for key in combinations(found):
        if accepted(key, lower) is not None:
            supported.append(key)
            continue
        reason = explain(key)
        if reason is None:
            problem("unexplained_rejection", key)
        else:
            unsupported.setdefault(reason, []).append(key)
    rows, names = {}, set()
    for form in forms:
        if form.id in names:
            problem("duplicate_form", form.id)
        names.add(form.id)
        for values in form.cases:
            if len(values) != len(form.types) or not all(
                map(typed, form.types, values)
            ):
                problem("invalid_case", form.id)
        if form.cases:
            rows[form.key] = rows.get(form.key, 0) + len(form.cases)
        else:
            problem("empty_form", form.id)
    for key in supported:
        if key not in rows:
            problem("missing_row", key)
    for key in sorted(set(rows) - set(supported)):
        problem("stale_row", key)
    listed = set(COVERED) | set(EXCLUDED)
    for name in sorted(encoders - listed):
        problem("unclassified_encoder", name)
    for name in sorted(listed - encoders):
        problem("stale_encoder", name)
    return dict(
        status="incomplete" if problems else "complete",
        problems=problems,
        covered_encoders=list(COVERED),
        excluded_encoders=EXCLUDED,
        supported={key: rows.get(key, 0) for key in supported},
        unsupported=unsupported,
    )


def branch_sites(modules):
    """Name every return and non-raising branch in the scalar lowerers."""
    result = {}
    for module, text in modules.items():
        for owner in ast.parse(text).body:
            if not (
                isinstance(owner, ast.ClassDef)
                and owner.name == "Lowerer"
                or isinstance(owner, ast.FunctionDef)
                and owner.name == "magnitude"
            ):
                continue
            for node in ast.walk(owner):
                starts = [node] if isinstance(node, ast.Return) else []
                if isinstance(node, ast.If):
                    starts += [part[0] for part in (node.body, node.orelse) if part]
                for start in starts:
                    if isinstance(start, ast.Raise):
                        continue
                    end = start.end_lineno
                    if isinstance(start, ast.If):
                        end = start.test.end_lineno
                    elif hasattr(start, "body"):
                        end = start.lineno
                    result[f"{module}:{start.lineno}"] = (module, start.lineno, end)
    return result


def _spell(t, value):
    if t == "bool":
        return "true" if value else "false"
    return str(value) if t == "i64" else f"{value}{t}"


def encoded(t, value):
    """Map a scalar to the i64 that its zero-argument case returns."""
    if t == "bool":
        return int(value)
    return value - (1 << 64) if value >= 1 << 63 else value


def _wrap(t, call):
    if t == "i64":
        return call
    if t == "bool":
        return f"if {call} {{ 1 }} else {{ 0 }}"
    if t != "usize":
        return f"i64_from_{t}({call})"
    return (
        f"let word = {call}; if word <= 9223372036854775807usize "
        "{ i64_from_usize(word) } else "
        "{ i64_from_usize(word - 9223372036854775808usize)"
        " - 9223372036854775807 - 1 }"
    )


@dataclass(frozen=True)
class Entry:
    form: Form
    values: tuple
    target: str
    case: str
    call: str
    args: tuple


def module(items, main=None):
    """Render checked source for (form, values) pairs and describe each case."""
    declarations, entries, seen = [], [], {}
    for index, (form, values) in enumerate(items):
        tag = f"c{index}"

        def expand(text):
            def operand(match):
                part = match[1]
                if part == "H":
                    return tag
                i = int(part)
                if i in form.inline:
                    return _spell(form.types[i], values[i])
                return f"a{i}"

            return re.sub(r"\$(H|\d)", operand, text)

        names = [i for i in range(len(form.types)) if i not in form.inline]
        literals = tuple(values[i] for i in sorted(form.inline))
        shared = (form.id, literals)
        if shared not in seen:
            seen[shared] = tag
            params = ", ".join(f"a{i}: {form.types[i]}" for i in names)
            clauses = "".join(
                f"    {phase} {expand(clause)}\n"
                for phase, texts in (
                    ("requires", form.requires),
                    ("ensures", form.ensures),
                )
                for clause in texts
            )
            declarations.append(
                expand(form.helpers)
                + f'@id("ops.target.{tag}") fn target_{tag}({params}) -> {form.result}\n'
                + clauses
                + f"{{ {expand(form.body)} }}\n"
            )
        owner = seen[shared]
        args = tuple(values[i] for i in names)
        spelled = ", ".join(_spell(form.types[i], values[i]) for i in names)
        call = _wrap(form.result, f"target_{owner}({spelled})")
        declarations.append(
            f'@id("ops.case.{tag}") fn case_{tag}() -> i64 {{ {call} }}\n'
        )
        entries.append(
            Entry(
                form,
                tuple(values),
                f"ops.target.{owner}",
                f"ops.case.{tag}",
                f"case_{tag}()",
                args,
            )
        )
    body = "0" if main is None else main(entries)
    source = (
        "module ops;\n"
        + "".join(declarations)
        + f'@id("app.main") fn main() -> i64 {{ {body} }}\n'
    )
    return source.encode(), entries
