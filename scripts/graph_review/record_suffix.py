"""Recognize the checked, source-provided suffix helper by its behavior."""


def is_suffix_helper(node):
    try:
        return _matches(node)
    except (KeyError, TypeError, IndexError, ValueError):
        return False


def _matches(node):
    if (
        node["kind"] != "function"
        or node["return_type_id"] != "bool"
        or node["effects"] != []
        or node["requires_graph"] != []
        or node["ensures_graph"] != []
        or len(node["params"]) != 2
        or node["result"]["type_id"] != "bool"
        or node["result"]["ownership_mode"] != "value"
    ):
        return False
    params = node["params"]
    if any(p["type_id"] != "str" or p["ownership_mode"] != "borrow" for p in params):
        return False
    body = node["body"]
    if not shape(body, "block", "bool", "value", {"statements", "tail"}):
        return False
    statements = body["statements"]
    if len(statements) != 3:
        return False
    ids = [p["id"] for p in params]
    for i, ty in enumerate(("string", "string", "i64")):
        statement = statements[i]
        if set(statement) != {"kind", "binding", "value"} or statement["kind"] != "let":
            return False
        binding = statement["binding"]
        if binding["type_id"] != ty or binding["ownership_mode"] != (
            "own" if i < 2 else "value"
        ):
            return False
        ids.append(binding["id"])
    if any(not isinstance(i, str) or not i for i in ids) or len(set(ids)) != 5:
        return False
    p, q, whole, end, offset = ids
    a, b, c = (s["value"] for s in statements)
    if not (
        call(a, "core.string.from_str", "string", "own", [place(p, "str", "borrow")])
        and call(
            b, "core.string.from_str", "string", "own", [place(q, "str", "borrow")]
        )
    ):
        return False

    def length(root):
        return lambda n: call(
            n, "core.string.len", "i64", "value", [place(root, "string", "own")]
        )

    diff = binary(c, "-", "i64", length(whole), length(end))

    def guard(n):
        return binary(n, ">=", "bool", place(offset, "i64", "value"), zero)

    def find(n):
        return call(
            n,
            "core.string.find",
            "i64",
            "value",
            [
                place(whole, "string", "own"),
                place(end, "string", "own"),
                place(offset, "i64", "value"),
            ],
        )

    def equal(n):
        return binary(n, "==", "bool", find, place(offset, "i64", "value"))

    return diff and binary(body["tail"], "&&", "bool", guard, equal)


def shape(n, kind, ty, mode, fields):
    return (
        isinstance(n, dict)
        and set(n) == {"id", "kind", "type_id", "ownership_mode"} | fields
        and isinstance(n["id"], str)
        and bool(n["id"])
        and n["kind"] == kind
        and n["type_id"] == ty
        and n["ownership_mode"] == mode
    )


def place(root, ty, mode):
    return lambda n: (
        shape(n, "place", ty, mode, {"place"})
        and n["place"] == {"root": root, "projections": []}
    )


def call(n, callee, ty, mode, args):
    return (
        shape(n, "call", ty, mode, {"callee", "args"})
        and n["callee"] == callee
        and isinstance(n["args"], list)
        and len(n["args"]) == len(args)
        and all(check(arg) for check, arg in zip(args, n["args"]))
    )


def binary(n, op, ty, left, right):
    return (
        shape(n, "binary", ty, "value", {"op", "left", "right"})
        and n["op"] == op
        and left(n["left"])
        and right(n["right"])
    )


def zero(n):
    return shape(n, "int", "i64", "value", {"value"}) and n["value"] == "0"
