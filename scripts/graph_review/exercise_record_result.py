"""Compare one Option or string result inside an authenticated, single-call wrapper.

The wrapper returns 1 for an exact result, 0 for a wrong payload and 2 for a
wrong tag. The expected literal is checked again in the compiled graph.
"""

from record_results import NONE, OPTION, SOME, textual
from regression import require


def body(ty, call, expected, render):
    """Render a wrapper body. The caller has already validated `expected`."""
    if ty == "string":
        test = f"if spxValue == {render(ty, expected)} {{ 1 }} else {{ 0 }}"
    else:
        kind = OPTION[ty]
        subject = "own spxValue" if kind == "string" else "spxValue"
        if expected["case"] == NONE:
            arms = "Some(spxItem) => 2, None => 1,"
        else:
            payload = render(kind, expected["value"])
            arms = (
                f"Some(spxItem) => if spxItem == {payload} {{ 1 }} else {{ 0 }}, "
                "None => 2,"
            )
        test = f"match {subject} {{ {arms} }}"
    return f"let spxValue = {call}; {test}"


def _plain(expr):
    while expr["kind"] == "block":
        require(expr["statements"] == [], "unexpected wrapper statement")
        expr = expr["tail"]
    return expr


def _code(expr, value):
    expr = _plain(expr)
    require(
        expr["kind"] == "int" and expr["type_id"] == "i64" and expr["value"] == value,
        "wrapper result code differs",
    )


def _literal(expr, kind, value):
    require(expr["type_id"] == kind, "result literal type differs")
    if kind == "string":
        same = expr["kind"] == "string" and expr["value"] == value["text"]
    elif kind == "bool":
        same = expr["kind"] == "bool" and expr["value"] is (value == "true")
    else:
        if expr["kind"] == "unary":
            require(expr["op"] == "-" and value.startswith("-"), "wrong result sign")
            expr, value = expr["value"], value[1:]
        same = expr["kind"] == "int" and expr["value"] == value
    require(same, "wrapper result literal differs")


def _comparison(expr, binding, kind, value):
    expr = _plain(expr)
    require(expr["kind"] == "if", "result comparison missing")
    test = _plain(expr["condition"])
    require(
        test["kind"] == "binary"
        and test["op"] == "=="
        and test["left"]["kind"] == "place"
        and test["left"]["place"] == dict(root=binding["id"], projections=[]),
        "result comparison differs",
    )
    _literal(test["right"], kind, value)
    _code(expr["then"], "1")
    _code(expr["else"], "0")


def checked_call(block, node, expected):
    """Authenticate the complete body and return its only call."""
    ty = node["return_type_id"]
    require(
        block["kind"] == "block" and len(block["statements"]) == 1,
        "invalid result wrapper body",
    )
    statement, tail = block["statements"][0], block["tail"]
    require(
        statement["kind"] == "let"
        and "mutable" not in statement
        and statement["binding"]["type_id"] == ty
        and statement["binding"]["ownership_mode"]
        == ("own" if textual(ty) else "value"),
        "result not staged once",
    )
    binding = statement["binding"]
    if ty == "string":
        _comparison(tail, binding, ty, expected)
        return statement["value"]
    tail = _plain(tail)
    require(
        tail["kind"] == "match"
        and tail["exhaustive"] is True
        and tail["ownership_mode"] == ("own" if textual(ty) else "value")
        and tail["scrutinee"]["kind"] == "place"
        and tail["scrutinee"]["place"] == dict(root=binding["id"], projections=[])
        and len(tail["arms"]) == 2
        and all("guard" not in arm for arm in tail["arms"]),
        "result tag match differs",
    )
    arms = {arm["pattern"]["case"]: arm for arm in tail["arms"]}
    require(
        set(arms) == {NONE, SOME}
        and all(
            arm["pattern"]["kind"] == "variant_pattern"
            and arm["pattern"]["variant"] == "core.option"
            for arm in arms.values()
        )
        and arms[NONE]["pattern"]["fields"] == [],
        "result tags differ",
    )
    if expected["case"] == NONE:
        _code(arms[NONE]["value"], "1")
        _code(arms[SOME]["value"], "2")
    else:
        (field,) = arms[SOME]["pattern"]["fields"]
        require(field["field"] == SOME + ".value", "wrong result payload")
        _code(arms[NONE]["value"], "2")
        _comparison(
            arms[SOME]["value"], field["binding"], OPTION[ty], expected["value"]
        )
    return statement["value"]


def observation(outcome):
    if outcome["kind"] != "returned":
        return {}
    value = outcome["value"]
    require(value in ("0", "1", "2"), "invalid result comparison")
    found = dict(exact_result_match=value == "1")
    if value != "1":
        found["result_mismatch"] = "tag" if value == "2" else "payload"
    return found
